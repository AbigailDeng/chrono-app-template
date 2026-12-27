use app_runtime::refresh::{OnDemandRefresh, RefreshTradeoff::*};
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc,
};
use tokio::time::{advance, timeout, Duration};

const SECOND: Duration = Duration::from_secs(1);

#[tokio::test(start_paused = true)]
async fn age_is_checked_again_at_failure_and_during_cooldown() {
    for (strategy, expected) in [
        (RejectExpired, Err("failed")),
        (ServeLastSuccessUpTo(5 * SECOND), Ok(1)),
    ] {
        let cache = OnDemandRefresh::new(strategy);
        let read = |fetch| {
            cache.get_or_refresh(
                |_, t| t < SECOND,
                |age| age.is_none_or(|t| t >= SECOND),
                fetch,
                "cooldown",
            )
        };
        assert_eq!(*read(std::future::ready(Ok(1))).await.unwrap(), 1);
        advance(4 * SECOND).await;
        assert_eq!(
            read(std::future::ready(Err("failed"))).await.map(|v| *v),
            expected
        );
        advance(SECOND).await;
        assert_eq!(
            read(std::future::ready(Err("failed"))).await.map(|v| *v),
            expected
        );
        advance(Duration::from_nanos(1)).await;
        assert_eq!(read(std::future::ready(Ok(2))).await, Err("cooldown"));
        advance(SECOND).await;
        assert_eq!(
            cache
                .get_or_refresh(
                    |_, _| false,
                    |_| true,
                    async {
                        advance(SECOND).await;
                        Err("late")
                    },
                    "cooldown"
                )
                .await,
            Err("late")
        );
    }
}

#[tokio::test(start_paused = true)]
async fn slow_refresh_does_not_block_hits_and_waiters_recheck() {
    let cache = OnDemandRefresh::new(RejectExpired);
    let hits = AtomicUsize::new(0);
    let read = |wanted| {
        cache.get_or_refresh(
            move |v, _| *v == wanted,
            |_| true,
            async {
                hits.fetch_add(1, Ordering::Relaxed);
                tokio::time::sleep(5 * SECOND).await;
                Ok(2)
            },
            "cooldown",
        )
    };
    cache
        .get_or_refresh(|_, _| false, |_| true, async { Ok(1) }, "cooldown")
        .await
        .unwrap();
    let (first, second) = tokio::join!(biased; read(2), async {
        assert_eq!(*timeout(SECOND,read(1)).await.expect("blocked a fresh read").unwrap(),1);
        assert!(timeout(SECOND,read(2)).await.is_err());
        read(2).await
    });
    assert_eq!(hits.load(Ordering::Relaxed), 1, "duplicate fetch");
    assert!(Arc::ptr_eq(&first.unwrap(), &second.unwrap()));
}

#[tokio::test(start_paused = true)]
async fn cancellation_leaves_cooldown_but_no_permanent_lock() {
    let cache = OnDemandRefresh::new(RejectExpired);
    let ready = |age: Option<Duration>| age.is_none_or(|t| t >= 5 * SECOND);
    let blocked = cache.get_or_refresh(|_, _| false, ready, std::future::pending(), "cooldown");
    assert!(timeout(SECOND, blocked).await.is_err());
    let read = || cache.get_or_refresh(|_, _| false, ready, async { Ok(1) }, "cooldown");
    assert_eq!(
        read().await,
        Err("cooldown"),
        "cancelled fetch retried early"
    );
    advance(4 * SECOND).await;
    assert_eq!(*read().await.unwrap(), 1);
}
