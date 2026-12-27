//! One instance per independent source. A caller supplies the freshness rule,
//! the retry window and a lazy future. Only the lock holder polls that future.
use crate::refresh_policy::{after_wait, fallback, Action};
use std::{future::Future, sync::Arc, time::Duration};
use tokio::{
    sync::{Mutex, RwLock},
    time::Instant,
};

#[derive(Clone, Copy, Debug)]
pub enum RefreshTradeoff {
    /// Return the fetch or cooldown error when a fresh value is unavailable.
    RejectExpired,
    /// After failure or during cooldown, accept the previous success up to
    /// this inclusive age. Use only when the older data is safe to serve.
    ServeLastSuccessUpTo(Duration),
}

/// Cancellation releases the fetch slot but preserves the attempt timestamp.
/// No background work is started.
///
/// ```compile_fail,E0061
/// use app_runtime::refresh::OnDemandRefresh;
/// let cache = OnDemandRefresh::<u64>::new();
/// ```
#[cfg_attr(
    feature = "commands",
    doc = r#"
```compile_fail,E0308
use app_runtime::{commands::QueuedCommand, refresh::OnDemandRefresh};
let cache = OnDemandRefresh::<u64>::new(QueuedCommand::AcceptRedeliveryAndDelayedVisibility);
```
"#
)]
pub struct OnDemandRefresh<T> {
    snapshot: RwLock<Option<(Instant, Arc<T>)>>,
    last_attempt: Mutex<Option<Instant>>,
    fallback_limit_ns: Option<u128>,
}

impl<T> OnDemandRefresh<T> {
    // verus-boundary 3a3b15bad513dd385d8cbe2c291430b31ea64faa4e0a17edd21b177bd0c97a6c Allocates two empty Tokio locks and converts the caller's inclusive duration to nanoseconds.
    pub fn new(strategy: RefreshTradeoff) -> Self {
        Self {
            snapshot: RwLock::new(None),
            last_attempt: Mutex::new(None),
            fallback_limit_ns: match strategy {
                RefreshTradeoff::RejectExpired => None,
                RefreshTradeoff::ServeLastSuccessUpTo(limit) => Some(limit.as_nanos()),
            },
        }
    }

    // verus-boundary 115f4c53d4af89512865ce0972df43c5260dc7e94ae0c0f053e9d76b8825108c Samples the Tokio clock while holding the read guard and shares an Arc only when the caller's predicate accepts it.
    async fn cached(&self, accept: impl Fn(&T, Duration) -> bool) -> Option<Arc<T>> {
        let snapshot = self.snapshot.read().await;
        let (at, value) = snapshot.as_ref()?;
        accept(value, at.elapsed()).then(|| value.clone())
    }

    /// Keep predicates cheap and free of side effects. The retry clock starts
    /// at completion, or at dispatch if the fetch is cancelled.
    // verus-boundary 7e7078133bb2042e1ad8f4b7acc200b23e7aba94cce3aa230b2530029e5995dd Serializes the supplied future with a Tokio mutex, rechecks under the guard via after_wait, timestamps attempts before polling and after completion, publishes only successes and samples fallback age at failure.
    pub async fn get_or_refresh<E>(
        &self,
        fresh: impl Fn(&T, Duration) -> bool,
        retry_ready: impl FnOnce(Option<Duration>) -> bool,
        fetch: impl Future<Output = Result<T, E>>,
        cooldown_error: E,
    ) -> Result<Arc<T>, E> {
        if let Some(value) = self.cached(&fresh).await {
            return Ok(value);
        }
        let mut last = self.last_attempt.lock().await;
        let cached = self.cached(fresh).await;
        let error = match after_wait(cached.is_some(), retry_ready(last.map(|at| at.elapsed()))) {
            Action::Reuse => return cached.ok_or(cooldown_error),
            Action::Cooldown => cooldown_error,
            Action::Fetch => {
                *last = Some(Instant::now());
                let result = fetch.await;
                let at = Instant::now();
                *last = Some(at);
                match result {
                    Ok(value) => {
                        let value = Arc::new(value);
                        *self.snapshot.write().await = Some((at, value.clone()));
                        return Ok(value);
                    }
                    Err(error) => error,
                }
            }
        };
        self.cached(|_, age| fallback(age.as_nanos(), self.fallback_limit_ns))
            .await
            .ok_or(error)
    }
}
