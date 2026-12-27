//! One reconstructible view per actor. Stream processing and exclusive cross-replica
//! publication need their own durable commit protocol.
use crate::periodic_policy::{self as policy, Dispatch, Freshness};
use futures_util::FutureExt;
use kameo::{
    actor::{ActorRef, Spawn, WeakActorRef},
    error::{ActorStopReason, Infallible},
    message::{Context, Message},
    Actor, Reply,
};
use std::{
    collections::BTreeSet, future::Future, panic::AssertUnwindSafe, pin::Pin, sync::Arc,
    time::Duration,
};
use tokio::{
    sync::watch,
    task::JoinHandle,
    time::{self, Instant},
};

pub enum PeriodicTradeoff {
    /// Every intermediate revision can be reconstructed from the authoritative source.
    SkipIntermediateWithin(Duration),
}

pub enum Audience {
    Always,
    /// With no subscribers, skip loads until a subsequent window or invalidation.
    WhileSubscribed,
}

pub enum Change {
    /// A higher revision covers all previous revisions of the entire view.
    Revision(u64),
    /// Each distinct key must be inspected, even if another key changes later.
    Key(u64),
}

#[derive(Debug, PartialEq, Eq)]
pub enum Scope {
    All,
    Keys(BTreeSet<u64>),
}

#[derive(Debug)]
pub struct Refresh {
    pub minimum: u64,
    /// An incremental loader still returns a complete replacement view.
    pub scope: Scope,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Completion {
    Waiting,
    Published(u64),
    Failed,
}

#[derive(Debug)]
pub struct Snapshot<T> {
    pub revision: u64,
    pub value: T,
    pub published_at: Instant,
}

#[derive(Debug)]
pub struct Reading<T> {
    pub snapshot: Arc<Snapshot<T>>,
    pub stale: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub enum ReadError {
    Cold,
    Expired,
    Stopped,
}

pub struct PeriodicSnapshot<T: Send + Sync + 'static> {
    actor: ActorRef<Board<T>>,
    completed: std::sync::Weak<watch::Sender<Completion>>,
}

type Load<T> = Pin<Box<dyn Future<Output = Option<(u64, T)>> + Send>>;

struct Board<T> {
    width_ms: u64,
    max_age: Duration,
    audience: Audience,
    clock: Box<dyn Fn() -> u64 + Send>,
    load: Arc<dyn Fn(Refresh) -> Load<T> + Send + Sync>,
    completed: Arc<watch::Sender<Completion>>,
    visited: Option<u64>,
    timer: Option<JoinHandle<()>>,
    loading: Option<JoinHandle<()>>,
    latest: Option<Arc<Snapshot<T>>>,
    failed: bool,
    minimum: u64,
    // Last attempted minimum, raised when the source already covered a newer revision.
    attempted: u64,
    pending: Option<Scope>,
}

impl<T: Send + Sync + 'static> PeriodicSnapshot<T> {
    /// Start a clock-aligned reader. Supply UTC milliseconds and a cancellation-safe
    /// asynchronous loader that yields during I/O. A failure returns None and
    /// allows a full retry on the next window. A panic that unwinds in the loader
    /// counts as a failure. Set source-specific I/O timeouts inside the loader.
    /// Keep side effects and durable writes out of the loader.
    ///
    /// Snapshot consumers explicitly accept skipping intermediate versions.
    /// ```compile_fail,E0061
    /// use app_runtime::periodic::{PeriodicSnapshot, Audience};
    /// use std::time::Duration;
    /// let _ = PeriodicSnapshot::<u64>::start(Duration::from_secs(1), Audience::Always,
    ///     || 0, |_| async { Some((1, 1)) });
    /// ```
    ///
    /// ```compile_fail,E0308
    /// use app_runtime::periodic::{PeriodicSnapshot, Audience};
    /// use std::time::Duration;
    /// let _ = PeriodicSnapshot::<u64>::start(Duration::from_secs(1), true, Audience::Always,
    ///     || 0, |_| async { Some((1, 1)) });
    /// ```
    // verus-boundary 486f60cc9f96a670a73b852ae8c61f87c4a7eb920ad92505867c655d9d88cad0 Converts Duration fields and starts Kameo with the interval returned by width and a weak Tokio observer.
    pub fn start<F>(
        period: Duration,
        tradeoff: PeriodicTradeoff,
        audience: Audience,
        unix_millis: impl Fn() -> u64 + Send + 'static,
        load: impl Fn(Refresh) -> F + Send + Sync + 'static,
    ) -> Result<Self, &'static str>
    where
        F: Future<Output = Option<(u64, T)>> + Send + 'static,
    {
        let PeriodicTradeoff::SkipIntermediateWithin(max_age) = tradeoff;
        let width_ms = policy::width(period.as_nanos(), max_age.as_nanos())
            .ok_or("expected a positive whole-millisecond interval and positive age budget")?;
        let completed = Arc::new(watch::Sender::new(Completion::Waiting));
        let actor = Board::spawn(Board {
            width_ms,
            max_age,
            audience,
            clock: Box::new(unix_millis),
            load: Arc::new(move |request| Box::pin(load(request))),
            completed: completed.clone(),
            visited: None,
            timer: None,
            loading: None,
            latest: None,
            failed: false,
            minimum: 0,
            attempted: 0,
            pending: None,
        });
        Ok(Self {
            actor,
            completed: Arc::downgrade(&completed),
        })
    }

    /// Watch completions without fetching data. Inspect read() for freshness.
    /// Copy the watch value before awaiting so its read lock cannot stall publication.
    // verus-boundary c5e4894ad1a901cfe33cb36bfbd5c9b5ebb512d82072a8128e9dce354d9289c7 Acquires a Tokio watch receiver only while the publishing actor owns the sender.
    pub fn subscribe(&self) -> Option<watch::Receiver<Completion>> {
        self.completed.upgrade().map(|sender| sender.subscribe())
    }

    // verus-boundary fd7a075e6ea68f244c8d403d4e8dc8102f1bccc68c685fe38a210e9a596473b5 Asks Kameo for a reading and maps disconnected mailboxes to Stopped.
    pub async fn read(&self) -> Result<Reading<T>, ReadError> {
        self.actor
            .ask(Read)
            .await
            .map_err(|_| ReadError::Stopped)?
            .0
    }

    /// Acknowledges recording the change. Publication can follow later.
    // verus-boundary 42061a0180e25848128836d868e4d29b0da564675c39623bf1aa36100e1493fb Forwards a change through Kameo and waits for the scheduling acknowledgment.
    pub async fn invalidate(&self, change: Change) -> Result<(), ReadError> {
        self.actor.ask(change).await.map_err(|_| ReadError::Stopped)
    }

    // verus-boundary a979dc6a2f63815b5b2ca1bcfa269560f5b04cd6ef96c067e615afba558a5fd1 Requests a graceful Kameo stop and joins the actor, including the on_stop hook.
    pub async fn shutdown(&self) {
        let _ = self.actor.stop_gracefully().await;
        self.actor.wait_for_shutdown().await;
    }
}

struct Tick;
struct Loaded<T>(Option<(u64, T)>);

impl<T: Send + Sync + 'static> Board<T> {
    // verus-boundary 5b5f794d00ef5825ddc07746f803c57ac95955ddb0a9a339ba00e84017a83630 Samples watch demand, applies dispatch and runs one user future on Tokio with unwinding reported as load failure.
    fn dispatch(&mut self, actor: &ActorRef<Self>) {
        let scope = match policy::dispatch(
            self.pending.is_some(),
            !policy::covers(self.attempted, self.minimum),
            self.loading.is_some(),
            matches!(self.audience, Audience::WhileSubscribed),
            self.completed.receiver_count(),
            self.failed,
        ) {
            Dispatch::Wait => return,
            Dispatch::Pending => self.pending.take().expect("pending load checked"),
            Dispatch::Full => {
                self.pending = None;
                Scope::All
            }
        };
        self.attempted = self.minimum;
        let requested = self.attempted;
        let load = self.load.clone();
        let recipient = actor.downgrade();
        self.loading = Some(tokio::spawn(async move {
            // Only the loader crosses the unwind boundary. Its state is separate
            // from the actor and no snapshot is published until it returns.
            let job = async move {
                load(Refresh {
                    minimum: requested,
                    scope,
                })
                .await
            };
            let result = AssertUnwindSafe(job).catch_unwind().await.unwrap_or(None);
            if let Some(owner) = recipient.upgrade() {
                let _ = owner.tell(Loaded(result)).await;
            }
        }));
    }

    // verus-boundary 6ed55c559907e1dae918c8c514afca4a4ea56ea1d37e1f8c1a384a93bc1a6fac Samples the supplied UTC clock and arms one Tokio sleep using the delay and scan decision from window.
    fn schedule(&mut self, actor: &ActorRef<Self>) {
        let (window, delay) = policy::window((self.clock)(), self.width_ms, self.visited);
        if window.is_some() {
            self.visited = window;
            self.pending = Some(Scope::All);
            self.dispatch(actor);
        }
        let recipient = actor.downgrade();
        let alarm = time::sleep(Duration::from_millis(delay));
        self.timer = Some(tokio::spawn(async move {
            alarm.await;
            if let Some(owner) = recipient.upgrade() {
                let _ = owner.tell(Tick).await;
            }
        }));
    }
}

impl<T: Send + Sync + 'static> Actor for Board<T> {
    type Args = Self;
    type Error = Infallible;

    // verus-boundary d159bbfcad2a6505693a65ff00c6dec52bddb68938c774f2b956c38208d30ae1 Kameo startup delegates the first clock sample to schedule.
    async fn on_start(mut board: Self, actor: ActorRef<Self>) -> Result<Self, Infallible> {
        board.schedule(&actor);
        Ok(board)
    }

    // verus-boundary d2acda38e919348c099f7667ed1ebfd1bd728b995b55f2a35ea39411458fce83 Cancels and awaits both Tokio task handles before Kameo releases the watch sender.
    async fn on_stop(
        &mut self,
        _: WeakActorRef<Self>,
        _: ActorStopReason,
    ) -> Result<(), Infallible> {
        for task in [self.timer.take(), self.loading.take()]
            .into_iter()
            .flatten()
        {
            task.abort();
            let _ = task.await;
        }
        Ok(())
    }
}

impl<T: Send + Sync + 'static> Message<Tick> for Board<T> {
    type Reply = ();

    // verus-boundary eb2204d94e7740773ca16f55774f9b64733aead0026cda9ef29ab62f2010d364 Joins the completed Tokio alarm before scheduling its successor via the actor context.
    async fn handle(&mut self, _: Tick, ctx: &mut Context<Self, ()>) {
        if let Some(timer) = self.timer.take() {
            let _ = timer.await;
        }
        self.schedule(ctx.actor_ref());
    }
}

impl<T: Send + Sync + 'static> Message<Change> for Board<T> {
    type Reply = ();

    // verus-boundary 4ec5f2b68e7324bb881dec6b61866d883c05cbed8191342dd86e62770ae478a0 Mutates the actor-owned BTreeSet and applies newest and full_scan to schedule the next batch.
    async fn handle(&mut self, change: Change, ctx: &mut Context<Self, ()>) {
        match change {
            Change::Revision(number) => {
                self.minimum = policy::newest(self.minimum, number);
            }
            Change::Key(key) => {
                if let Scope::Keys(keys) = self
                    .pending
                    .get_or_insert_with(|| Scope::Keys(BTreeSet::new()))
                {
                    keys.insert(key);
                    if policy::full_scan(keys.len()) {
                        self.pending = Some(Scope::All);
                    }
                }
            }
        }
        self.dispatch(ctx.actor_ref());
    }
}

impl<T: Send + Sync + 'static> Message<Loaded<T>> for Board<T> {
    type Reply = ();

    // verus-boundary 9c4308442501e573aa9e926ddfbd5ab456bd0ba39cf75a3ec47073bf4bebc688 Joins the worker, applies covers and newest, timestamps accepted Arc values and notifies Tokio observers.
    async fn handle(&mut self, update: Loaded<T>, ctx: &mut Context<Self, ()>) {
        if let Some(load) = self.loading.take() {
            let _ = load.await;
        }
        let outcome = match update.0 {
            Some((revision, value)) if policy::covers(revision, self.attempted) => {
                self.attempted = revision;
                self.minimum = policy::newest(self.minimum, revision);
                self.latest = Some(Arc::new(Snapshot {
                    revision,
                    value,
                    published_at: Instant::now(),
                }));
                self.failed = false;
                Completion::Published(revision)
            }
            _ => {
                self.failed = true;
                // A failed partial batch requires a full reload at the next opportunity.
                Completion::Failed
            }
        };
        self.completed.send_replace(outcome);
        self.dispatch(ctx.actor_ref());
    }
}

struct Read;

#[derive(Reply)]
struct Observation<T: Send + Sync + 'static>(Result<Reading<T>, ReadError>);

impl<T: Send + Sync + 'static> Message<Read> for Board<T> {
    type Reply = Observation<T>;

    // verus-boundary a0a3493cfdf3b288b6e0e4f7d24ad6b3f832afb7d0ec12f43b33c0c56c5fb0c6 Samples monotonic Tokio time and clones a published Arc only when freshness allows the read.
    async fn handle(&mut self, _: Read, _: &mut Context<Self, Self::Reply>) -> Self::Reply {
        let Some(snapshot) = self.latest.as_ref() else {
            return Observation(Err(ReadError::Cold));
        };
        let state = policy::freshness(
            snapshot.published_at.elapsed().as_nanos(),
            self.max_age.as_nanos(),
            Duration::from_millis(self.width_ms).as_nanos(),
            self.pending.is_some(),
            !policy::covers(self.attempted, self.minimum),
            self.loading.is_some(),
            self.failed,
        );
        match state {
            Freshness::Expired => Observation(Err(ReadError::Expired)),
            _ => Observation(Ok(Reading {
                snapshot: snapshot.clone(),
                stale: matches!(state, Freshness::Stale),
            })),
        }
    }
}
