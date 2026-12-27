use app_runtime::periodic::{
    Audience, Change, Completion, PeriodicSnapshot, PeriodicTradeoff::SkipIntermediateWithin,
    ReadError, Refresh, Scope,
};
use kameo::{
    actor::Spawn,
    error::SendError,
    mailbox,
    message::{Context, Message},
    Actor,
};
use std::{
    future::pending,
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};
use tokio::{
    sync::{mpsc, oneshot, watch},
    time::{advance, timeout},
};

const PERIOD: Duration = Duration::from_secs(10);

struct Work(Refresh, oneshot::Sender<Option<(u64, String)>>);

struct Fixture {
    now: Arc<AtomicU64>,
    board: PeriodicSnapshot<String>,
    jobs: mpsc::UnboundedReceiver<Work>,
}

impl Fixture {
    fn new(audience: Audience) -> Self {
        let now = Arc::new(AtomicU64::new(0));
        let utc = now.clone();
        let (tx, jobs) = mpsc::unbounded_channel();
        let board = PeriodicSnapshot::start(
            PERIOD,
            SkipIntermediateWithin(PERIOD * 2),
            audience,
            move || utc.load(Ordering::SeqCst),
            move |request| {
                let (done, reply) = oneshot::channel();
                tx.send(Work(request, done)).unwrap();
                async move { reply.await.unwrap() }
            },
        )
        .unwrap();
        Self { now, board, jobs }
    }

    async fn job(&mut self) -> Work {
        timeout(PERIOD / 2, self.jobs.recv())
            .await
            .unwrap()
            .unwrap()
    }

    async fn tick(&self, wall_ms: u64, elapsed: Duration) {
        self.now.store(wall_ms, Ordering::SeqCst);
        advance(elapsed).await;
        tokio::task::yield_now().await;
        let _ = self.board.read().await;
    }
}

async fn finish(work: Work, version: Option<u64>, signal: &mut watch::Receiver<Completion>) {
    work.1
        .send(version.map(|v| (v, format!("revision-{v}"))))
        .unwrap();
    timeout(PERIOD / 2, signal.changed())
        .await
        .unwrap()
        .unwrap();
}

#[tokio::test(start_paused = true)]
async fn windows_skip_missed_and_rolled_back_ticks_without_changing_success_age() {
    let mut f = Fixture::new(Audience::Always);
    let mut signal = f.board.subscribe().unwrap();
    assert_eq!(f.board.read().await.unwrap_err(), ReadError::Cold);
    assert_eq!(*signal.borrow(), Completion::Waiting);
    finish(f.job().await, None, &mut signal).await;
    assert_eq!(*signal.borrow(), Completion::Failed);
    assert_eq!(f.board.read().await.unwrap_err(), ReadError::Cold);
    f.tick(9999, PERIOD - Duration::from_millis(1)).await;
    assert!(f.jobs.is_empty());
    f.tick(10000, Duration::from_millis(1)).await;
    finish(f.job().await, Some(7), &mut signal).await;
    let first = f.board.read().await.unwrap();
    assert!(!first.stale);
    f.tick(20000, PERIOD).await;
    finish(f.job().await, None, &mut signal).await;
    let old = f.board.read().await.unwrap();
    assert!(old.stale);
    assert_eq!(old.snapshot.published_at, first.snapshot.published_at);
    f.tick(10000, PERIOD).await;
    assert!(f.jobs.is_empty());
    assert_eq!(f.board.read().await.unwrap().snapshot.revision, 7);
    f.tick(10001, Duration::from_millis(1)).await;
    assert_eq!(f.board.read().await.unwrap_err(), ReadError::Expired);
    f.tick(80000, PERIOD * 6).await;
    finish(f.job().await, Some(12), &mut signal).await;
    assert_eq!(f.board.read().await.unwrap().snapshot.value, "revision-12");
    assert!(f.jobs.is_empty());
    f.board.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn slow_load_coalesces_newer_versions_while_another_key_can_finish() {
    let mut f = Fixture::new(Audience::Always);
    let mut signal = f.board.subscribe().unwrap();
    finish(f.job().await, Some(6), &mut signal).await;
    f.board.invalidate(Change::Revision(7)).await.unwrap();
    let slow = f.job().await;
    assert_eq!(slow.0.minimum, 7);
    for version in [7, 9, 8] {
        f.board.invalidate(Change::Revision(version)).await.unwrap();
    }
    assert_eq!(f.board.read().await.unwrap().snapshot.revision, 6);
    assert!(f.jobs.is_empty());
    let mut peer = Fixture::new(Audience::Always);
    let mut other = peer.board.subscribe().unwrap();
    finish(peer.job().await, Some(1), &mut other).await;
    peer.tick(10000, PERIOD).await;
    finish(peer.job().await, Some(2), &mut other).await;
    assert_eq!(peer.board.read().await.unwrap().snapshot.revision, 2);
    finish(slow, Some(7), &mut signal).await;
    let latest = f.job().await;
    assert_eq!(latest.0.minimum, 9);
    finish(latest, Some(9), &mut signal).await;
    f.board.invalidate(Change::Revision(8)).await.unwrap();
    assert_eq!(f.board.read().await.unwrap().snapshot.revision, 9);
    assert!(f.jobs.is_empty());
    f.board.shutdown().await;
    peer.board.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn load_that_already_covers_pending_revision_skips_redundant_scan() {
    let mut f = Fixture::new(Audience::Always);
    let mut signal = f.board.subscribe().unwrap();
    finish(f.job().await, Some(6), &mut signal).await;
    f.board.invalidate(Change::Revision(7)).await.unwrap();
    let slow = f.job().await;
    f.board.invalidate(Change::Revision(9)).await.unwrap();
    finish(slow, Some(9), &mut signal).await;
    let current = f.board.read().await.unwrap();
    assert_eq!(current.snapshot.revision, 9);
    assert!(!current.stale);
    assert!(f.jobs.is_empty());
    f.board.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn bounded_dirty_set_rechecks_every_key_or_requests_a_full_read() {
    let mut f = Fixture::new(Audience::Always);
    let mut signal = f.board.subscribe().unwrap();
    let initial = f.job().await;
    for key in [4, 5, 4] {
        f.board.invalidate(Change::Key(key)).await.unwrap();
    }
    finish(initial, Some(1), &mut signal).await;
    let partial = f.job().await;
    assert_eq!(partial.0.scope, Scope::Keys([4, 5].into_iter().collect()));
    for key in 1..=64 {
        f.board.invalidate(Change::Key(key)).await.unwrap();
    }
    finish(partial, Some(2), &mut signal).await;
    let limit = f.job().await;
    assert_eq!(limit.0.scope, Scope::Keys((1..=64).collect()));
    for key in 1..=65 {
        f.board.invalidate(Change::Key(key)).await.unwrap();
    }
    finish(limit, Some(2), &mut signal).await;
    let full = f.job().await;
    assert_eq!(full.0.scope, Scope::All);
    finish(full, Some(1), &mut signal).await;
    let retained = f.board.read().await.unwrap();
    assert!(retained.stale);
    assert_eq!(retained.snapshot.revision, 2);
    f.board.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn last_subscription_releases_periodic_query_demand() {
    let mut f = Fixture::new(Audience::WhileSubscribed);
    assert_eq!(f.board.read().await.unwrap_err(), ReadError::Cold);
    assert!(f.jobs.is_empty());
    let mut listener = f.board.subscribe().unwrap();
    f.tick(10000, PERIOD).await;
    finish(f.job().await, Some(1), &mut listener).await;
    drop(listener);
    f.tick(20000, PERIOD).await;
    f.board.invalidate(Change::Revision(8)).await.unwrap();
    assert!(f.jobs.is_empty());
    let mut resumed = f.board.subscribe().unwrap();
    f.tick(30000, PERIOD).await;
    let work = f.job().await;
    assert_eq!(work.0.minimum, 8);
    finish(work, Some(8), &mut resumed).await;
    assert_eq!(f.board.read().await.unwrap().snapshot.revision, 8);
    f.board.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn publisher_runs_with_zero_subscribers_before_first_read() {
    let mut f = Fixture::new(Audience::Always);
    let mut signal = f.board.subscribe().unwrap();
    finish(f.job().await, Some(7), &mut signal).await;
    drop(signal);
    f.now.store(10000, Ordering::SeqCst);
    advance(PERIOD).await;
    let background = f.job().await;
    let mut completed = f.board.subscribe().unwrap();
    finish(background, Some(9), &mut completed).await;
    assert_eq!(*completed.borrow(), Completion::Published(9));
    assert_eq!(f.board.read().await.unwrap().snapshot.revision, 9);
    f.board.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn shutdown_cancels_and_joins_running_load_and_pending_timer() {
    let metrics = tokio::runtime::Handle::current().metrics();
    let baseline = metrics.num_alive_tasks();
    let mut f = Fixture::new(Audience::Always);
    let mut signal = f.board.subscribe().unwrap();
    let current = f.job().await;
    f.tick(10000, PERIOD).await;
    assert!(metrics.num_alive_tasks() > baseline);
    f.board.shutdown().await;
    assert_eq!(metrics.num_alive_tasks(), baseline);
    assert_eq!(Arc::strong_count(&f.now), 1);
    assert!(current.1.send(Some((42, "late".into()))).is_err());
    assert!(timeout(PERIOD, signal.changed()).await.unwrap().is_err());
    assert_eq!(f.board.read().await.unwrap_err(), ReadError::Stopped);
    assert!(f.board.invalidate(Change::Key(1)).await.is_err());
    assert!(f.jobs.recv().await.is_none());
}

#[tokio::test]
async fn invalid_budget_never_starts_a_worker() {
    let start = |window, age| {
        PeriodicSnapshot::<String>::start(
            window,
            SkipIntermediateWithin(age),
            Audience::Always,
            || 0,
            |_| pending(),
        )
    };
    assert!(start(Duration::ZERO, PERIOD).is_err());
    assert!(start(PERIOD, Duration::ZERO).is_err());
    assert!(start(Duration::from_nanos(1_000_001), PERIOD).is_err());
    assert!(start(Duration::MAX, PERIOD).is_err());
}

#[tokio::test(start_paused = true)]
async fn failed_partial_rechecks_the_entire_source_before_becoming_fresh() {
    let mut f = Fixture::new(Audience::Always);
    let mut signal = f.board.subscribe().unwrap();
    finish(f.job().await, Some(5), &mut signal).await;
    f.board.invalidate(Change::Key(4)).await.unwrap();
    let lost = f.job().await;
    assert_eq!(lost.0.scope, Scope::Keys([4].into_iter().collect()));
    f.board.invalidate(Change::Key(5)).await.unwrap();
    finish(lost, None, &mut signal).await;
    assert_eq!(*signal.borrow(), Completion::Failed);
    let recovery = f.job().await;
    assert_eq!(recovery.0.scope, Scope::All);
    assert!(f.board.read().await.unwrap().stale);
    finish(recovery, Some(6), &mut signal).await;
    let reading = f.board.read().await.unwrap();
    assert!(!reading.stale);
    assert_eq!(reading.snapshot.revision, 6);
    f.board.shutdown().await;
}

#[derive(Actor)]
struct Inbox;
struct Hold(oneshot::Sender<()>, oneshot::Receiver<()>);

impl Message<Hold> for Inbox {
    type Reply = ();

    async fn handle(&mut self, hold: Hold, _: &mut Context<Self, ()>) {
        hold.0.send(()).unwrap();
        hold.1.await.unwrap();
    }
}

#[tokio::test(start_paused = true)]
async fn blocked_inbox_and_many_missed_windows_allow_one_follow_up() {
    let inbox = Inbox::spawn_with_mailbox(Inbox, mailbox::bounded(1));
    let (started, blocked) = oneshot::channel();
    let (unblock, release) = oneshot::channel();
    inbox.tell(Hold(started, release)).await.unwrap();
    blocked.await.unwrap();
    let (queued, received) = oneshot::channel();
    let (done, wait) = oneshot::channel();
    inbox.tell(Hold(queued, wait)).try_send().unwrap();
    let overflow = Hold(oneshot::channel().0, oneshot::channel().1);
    assert!(matches!(
        inbox.tell(overflow).try_send(),
        Err(SendError::MailboxFull(_))
    ));

    let mut f = Fixture::new(Audience::Always);
    let mut signal = f.board.subscribe().unwrap();
    finish(f.job().await, Some(1), &mut signal).await;
    f.tick(10000, PERIOD).await;
    let slow = f.job().await;
    f.tick(20000, PERIOD).await;
    f.tick(80000, PERIOD * 6).await;
    assert!(f.jobs.is_empty());
    finish(slow, Some(2), &mut signal).await;
    finish(f.job().await, Some(3), &mut signal).await;
    assert!(f.jobs.is_empty());
    assert_eq!(f.board.read().await.unwrap().snapshot.revision, 3);

    unblock.send(()).unwrap();
    received.await.unwrap();
    done.send(()).unwrap();
    inbox.stop_gracefully().await.unwrap();
    inbox.wait_for_shutdown().await;
    f.board.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn panic_during_load_is_failure_and_does_not_wedge_the_next_window() {
    let mut f = Fixture::new(Audience::Always);
    let mut signal = f.board.subscribe().unwrap();
    let dropped = f.job().await;
    // Dropping the reply deliberately trips the loader's unwrap.
    drop(dropped);
    timeout(PERIOD / 2, signal.changed())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(*signal.borrow(), Completion::Failed);
    f.tick(10000, PERIOD).await;
    finish(f.job().await, Some(2), &mut signal).await;
    assert_eq!(f.board.read().await.unwrap().snapshot.revision, 2);
    f.board.shutdown().await;
}

#[tokio::test]
async fn measure_reads_while_a_refresh_is_stalled() {
    let mut f = Fixture::new(Audience::Always);
    let mut signal = f.board.subscribe().unwrap();
    finish(f.job().await, Some(1), &mut signal).await;
    f.board.invalidate(Change::Revision(2)).await.unwrap();
    let stalled = f.job().await;
    for _ in 0..64 {
        assert!(f.board.read().await.unwrap().stale);
    }
    let mut max_age = Duration::ZERO;
    for round in 1..=3 {
        let mut ns = Vec::with_capacity(1000);
        let wall = Instant::now();
        for _ in 0..1000 {
            let start = Instant::now();
            let value = f.board.read().await.unwrap();
            ns.push(start.elapsed().as_nanos());
            assert!(value.stale);
            assert_eq!(value.snapshot.revision, 1);
            max_age = max_age.max(value.snapshot.published_at.elapsed());
        }
        let elapsed = wall.elapsed().as_nanos();
        ns.sort_unstable();
        eprintln!(
            "periodic round={round} concurrency=1 warmup=64 ok=1000 rejected=0 elapsed_ns={elapsed} p50_ns={} p95_ns={} p99_ns={}",
            ns[499], ns[949], ns[989]
        );
    }
    assert!(f.jobs.is_empty());
    finish(stalled, Some(2), &mut signal).await;
    assert_eq!(f.board.read().await.unwrap().snapshot.revision, 2);
    assert!(f.jobs.is_empty());
    eprintln!(
        "periodic loads=2 max_observed_staleness_ns={}",
        max_age.as_nanos()
    );
    f.board.shutdown().await;
}
