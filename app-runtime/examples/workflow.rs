//! Run with TEST_MONGODB_URI set to a disposable local MongoDB. Only the randomly
//! named database created here is touched. The external service is in memory.
use chrono_app_runtime::workflow::{
    Effect, Evidence, Operation, Phase, Progress, RecoverableWorkflow, WorkflowTradeoff,
};
use mongodb::{
    bson::{doc, oid::ObjectId, DateTime},
    Client, Database,
};
use std::{
    collections::BTreeMap,
    num::{NonZeroU16, NonZeroU32},
    sync::Mutex,
    time::{Duration, Instant},
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
const INPUT: &str = "manifest-v1";
const TIMEOUT_MS: u32 = 40;

async fn worker(db: &Database, scope: &str, max_retries: u16) -> Result<RecoverableWorkflow> {
    RecoverableWorkflow::new(
        db,
        scope,
        WorkflowTradeoff::PauseUntilReconciled {
            timeout_ms: NonZeroU32::new(TIMEOUT_MS).unwrap(),
            max_retries,
        },
    )
    .await
}

fn later(ms: i64) -> DateTime {
    DateTime::from_millis(DateTime::now().timestamp_millis() + ms)
}

// MongoDB compares due and quota deadlines with $$NOW. A local VM's clock
// can differ from the host's by more than the simulated retry window.
async fn server_time(db: &Database) -> Result<i64> {
    let hello = db.run_command(doc! {"hello": 1}).await?;
    Ok(hello.get_datetime("localTime")?.timestamp_millis())
}

async fn on_due(db: &Database, p: &Progress) -> Result<()> {
    let left = (p.due.timestamp_millis() - server_time(db).await?).max(0);
    tokio::time::sleep(Duration::from_millis(left as u64 + 2)).await;
    Ok(())
}

async fn no_send(_: &Progress) -> Effect {
    panic!("unexpected external write")
}
async fn no_probe(_: &Progress) -> Evidence {
    panic!("unexpected lookup")
}
async fn inconclusive(_: &Progress) -> Evidence {
    Evidence::Observed(Effect::Unknown)
}

// Counts actual effects separately from duplicate calls at the provider.
type StepKey = (String, String, usize);
#[derive(Default)]
struct Provider(Mutex<BTreeMap<StepKey, (usize, usize)>>);

impl Provider {
    fn apply(&self, p: &Progress, deduplicate: bool) -> Effect {
        let id = (
            p.operation.scope.clone(),
            p.operation.key.clone(),
            p.receipts.len(),
        );
        let mut entries = self.0.lock().unwrap();
        let (calls, effects) = entries.entry(id).or_default();
        *calls += 1;
        if !deduplicate || *effects == 0 {
            *effects += 1;
        }
        Effect::Applied(format!("receipt-{}", p.receipts.len()))
    }

    fn counts(&self, key: &str, step: usize) -> (usize, usize) {
        self.0
            .lock()
            .unwrap()
            .get(&("tenant".into(), key.into(), step))
            .copied()
            .unwrap_or_default()
    }

    async fn probe(&self, p: &Progress) -> Evidence {
        let step = p.receipts.len();
        assert_eq!(self.counts(&p.operation.key, step).1, 1);
        Evidence::Observed(Effect::Applied(format!("receipt-{step}")))
    }
}

async fn ordered_batch(db: &Database, remote: &Provider) -> Result<()> {
    let run = worker(db, "tenant", 1).await?;
    let steps = NonZeroU16::new(2).unwrap();
    let key = "batch";
    run.register(key, INPUT, steps).await?;
    assert!(run.register(key, "other-content", steps).await.is_err());
    assert!(run.register(key, INPUT, NonZeroU16::MIN).await.is_err());
    // Missing material, known rejection before any send. The durable deadline
    // survives a lost wake-up and a new process with no in-memory scheduler.
    let retry_at = DateTime::from_millis(server_time(db).await? + 80);
    let waiting = run
        .drive(
            key,
            async |_| Effect::StoppedWithoutEffect { retry_at },
            no_probe,
        )
        .await?;
    assert_eq!(waiting.phase, Phase::Ready);
    assert_eq!(waiting.attempt, 1);
    assert_eq!(remote.counts(key, 0), (0, 0));
    assert_eq!(
        run.drive(key, no_send, no_probe).await?.revision,
        waiting.revision
    );
    on_due(db, &waiting).await?;
    let replica = worker(db, "tenant", 1).await?;
    let mut scan = replica.due().await?;
    assert!(scan.advance().await?);
    assert_eq!(scan.deserialize_current()?.operation.key, key);
    let unknown = replica
        .drive(
            key,
            async |p| {
                remote.apply(p, false);
                Effect::Unknown // Provider committed, reply lost.
            },
            no_probe,
        )
        .await?;
    assert_eq!(unknown.phase, Phase::Unknown);
    on_due(db, &unknown).await?;
    let paused = run.drive(key, no_send, inconclusive).await?;
    assert_eq!(paused.phase, Phase::Unknown);
    assert_eq!(paused.attempt, 2);
    on_due(db, &paused).await?;
    let recovered = replica
        .drive(key, no_send, async |p| remote.probe(p).await)
        .await?;
    assert_eq!(recovered.receipts[0].attempt, 2);
    assert_eq!(remote.counts(key, 0), (1, 1));

    // Both workers race to do the second step. A stale revision cannot undo it.
    let send = async |p: &Progress| {
        assert_eq!(p.receipts[0].reference, "receipt-0");
        remote.apply(p, false)
    };
    let (a, b) = tokio::join!(
        run.drive(key, send, inconclusive),
        replica.drive(key, send, inconclusive)
    );
    a?;
    b?;
    let done = run.register(key, INPUT, steps).await?;
    assert_eq!(done.phase, Phase::Completed);
    assert_eq!(done.receipts[1].attempt, 3);
    assert_eq!(remote.counts(key, 1), (1, 1));
    assert_eq!(
        run.drive(key, no_send, no_probe).await?.revision,
        done.revision
    );
    println!(
        "key=batch phase={:?} attempts={} receipts={}",
        done.phase,
        done.attempt,
        done.receipts.len()
    );
    Ok(())
}

async fn write_failure(db: &Database, remote: &Provider) -> Result<()> {
    let run = worker(db, "tenant", 0).await?;
    let key = "write-failed";
    run.register(key, INPUT, NonZeroU16::MIN).await?;
    // Reject the local commit after a genuine external effect. Scope the fault
    // to just this operation and restore the validator before checking recovery.
    db.run_command(
        doc! {"collMod":"workflow_v1","validator":{"$nor":[{"_id.key":key,"phase":"Completed"}]}},
    )
    .await?;
    let failed = run
        .drive(key, async |p| remote.apply(p, false), no_probe)
        .await;
    db.run_command(doc! {"collMod":"workflow_v1","validator":{}})
        .await?;
    let err = failed.err().ok_or("validator failed to reject commit")?;
    let error = err
        .downcast_ref::<mongodb::error::Error>()
        .ok_or("unexpected failure")?;
    assert!(
        matches!(&*error.kind,mongodb::error::ErrorKind::Command(command) if command.code==121)
    );
    let pending = run.progress(key).await?;
    assert_eq!(pending.phase, Phase::Unknown);
    assert_eq!(remote.counts(key, 0), (1, 1));
    on_due(db, &pending).await?;
    let replica = worker(db, "tenant", 0).await?;
    let start = Instant::now();
    let probe = async |p: &Progress| remote.probe(p).await;
    let (a, b) = tokio::join!(
        run.drive(key, no_send, probe),
        replica.drive(key, no_send, probe)
    );
    a?;
    b?;
    let done = replica.progress(key).await?;
    assert_eq!(done.phase, Phase::Completed);
    assert_eq!(done.receipts.len(), 1);
    assert_eq!(remote.counts(key, 0), (1, 1));
    println!(
        "key=write-failed mongo_code=121 phase={:?} replicas=2 effects=1 recovery_us={}",
        done.phase,
        start.elapsed().as_micros()
    );
    Ok(())
}

fn protected(p: &Progress, input_ref: &str, expires_at: DateTime) -> Evidence {
    Evidence::IdempotentUntil {
        operation: Operation {
            scope: p.operation.scope.clone(),
            key: p.operation.key.clone(),
        },
        step: p.receipts.len(),
        input_ref: input_ref.into(),
        expires_at,
    }
}

async fn replay(db: &Database, remote: &Provider) -> Result<()> {
    let run = worker(db, "tenant", 1).await?;
    let key = "protected";
    run.register(key, INPUT, NonZeroU16::MIN).await?;
    let mut pending = run
        .drive(
            key,
            async |p| {
                remote.apply(p, true);
                std::future::pending().await
            },
            no_probe,
        )
        .await?;
    assert_eq!(pending.phase, Phase::Unknown);
    for (input, ms) in [("v2", 5000), (INPUT, -1), (INPUT, 5)] {
        on_due(db, &pending).await?;
        pending = run
            .drive(key, no_send, async |p| protected(p, input, later(ms)))
            .await?;
        assert_eq!((pending.attempt, &pending.phase), (1, &Phase::Unknown));
    }
    on_due(db, &pending).await?;
    let done = run
        .drive(
            key,
            async |p| remote.apply(p, true),
            async |p| protected(p, INPUT, later(5000)),
        )
        .await?;
    assert_eq!(done.phase, Phase::Completed);
    assert_eq!(done.attempt, 2);
    assert_eq!(remote.counts(key, 0), (2, 1));
    Ok(())
}

async fn quota_and_budget(db: &Database) -> Result<()> {
    let a = worker(db, "scope-a", 0).await?;
    let b = worker(db, "scope-b", 1).await?;
    let peer = worker(db, "scope-a", 0).await?;
    let key = "publish";
    for worker in [&a, &b] {
        worker.register(key, INPUT, NonZeroU16::MIN).await?;
    }
    let deadline = DateTime::from_millis(server_time(db).await? + 150);
    a.defer_scope(deadline).await?;
    peer.defer_scope(DateTime::from_millis(0)).await?;
    assert_eq!(peer.drive(key, no_send, no_probe).await?.attempt, 0);
    let stopped = async |_: &Progress| Effect::StoppedWithoutEffect {
        retry_at: DateTime::from_millis(0),
    };
    assert_eq!(b.drive(key, stopped, no_probe).await?.phase, Phase::Ready);
    assert_eq!(
        b.drive(key, stopped, no_probe).await?.phase,
        Phase::Exhausted
    );
    assert_eq!(b.drive(key, no_send, no_probe).await?.attempt, 2);
    assert!(server_time(db).await? < deadline.timestamp_millis());
    tokio::time::sleep(Duration::from_millis(151)).await;
    assert_eq!(
        a.drive(key, stopped, no_probe).await?.phase,
        Phase::Exhausted
    );
    println!(
        "quota=scope-a delayed_ms=150 blocked_attempts=0 independent_attempts=2 exhausted=true"
    );
    Ok(())
}

async fn slow_receiver(db: &Database, remote: &Provider) -> Result<()> {
    let run = RecoverableWorkflow::new(
        db,
        "tenant",
        WorkflowTradeoff::PauseUntilReconciled {
            timeout_ms: NonZeroU32::new(500).unwrap(),
            max_retries: 0,
        },
    )
    .await?;
    for key in ["slow", "ready"] {
        run.register(key, INPUT, NonZeroU16::MIN).await?;
    }
    let started = tokio::sync::Notify::new();
    let blocked = run.drive(
        "slow",
        async |p| {
            remote.apply(p, false);
            started.notify_one();
            std::future::pending().await
        },
        no_probe,
    );
    let independent = async {
        started.notified().await;
        let mut scan = run.due().await?;
        assert!(scan.advance().await?);
        let key = scan.deserialize_current()?.operation.key;
        assert_eq!(key, "ready");
        run.drive(&key, async |p| remote.apply(p, false), no_probe)
            .await
    };
    // The ready operation must finish before the slow one. Drop the unfinished
    // future to model a worker disappearing while waiting for a remote reply.
    tokio::select! {
        result=blocked=>{result?; panic!("slow operation ran to timeout before a due sibling");}
        ready=independent=>assert_eq!(ready?.phase,Phase::Completed),
    }
    let pending = run.progress("slow").await?;
    assert_eq!(pending.phase, Phase::Unknown);
    on_due(db, &pending).await?;
    let replica = worker(db, "tenant", 0).await?;
    let restored = replica
        .drive("slow", no_send, async |p| remote.probe(p).await)
        .await?;
    assert_eq!(restored.phase, Phase::Completed);
    assert_eq!(remote.counts("slow", 0), (1, 1));
    assert_eq!(remote.counts("ready", 0), (1, 1));
    println!("key=slow cancelled=Unknown sibling=Completed restored=Completed effects=1");
    Ok(())
}

async fn compensate_draft(db: &Database, remote: &Provider) -> Result<()> {
    let run = worker(db, "tenant", 0).await?;
    let key = "draft-release";
    run.register(key, INPUT, NonZeroU16::new(2).unwrap())
        .await?;
    run.drive(key, async |p| remote.apply(p, false), no_probe)
        .await?;
    let rejected = run
        .drive(
            key,
            async |_| Effect::StoppedWithoutEffect { retry_at: later(0) },
            no_probe,
        )
        .await?;
    // Business rule: only a draft that definitively did not publish may be
    // withdrawn. Retain the original history and separately record the reversal.
    for original in [rejected, run.progress("batch").await?] {
        if original.phase == Phase::Exhausted && original.receipts.len() == 1 {
            let undo = format!("withdraw-{}", original.operation.key);
            run.register(&undo, &original.receipts[0].reference, NonZeroU16::MIN)
                .await?;
            let receipt = run
                .drive(&undo, async |p| remote.apply(p, false), no_probe)
                .await?;
            assert_eq!(receipt.phase, Phase::Completed);
        }
    }
    assert_eq!(remote.counts("withdraw-draft-release", 0), (1, 1));
    assert_eq!(remote.counts("withdraw-batch", 0), (0, 0));
    assert_eq!(run.progress(key).await?.receipts.len(), 1);
    assert_eq!(run.progress("batch").await?.receipts.len(), 2);
    Ok(())
}

async fn exercise(db: &Database) -> Result<()> {
    let remote = Provider::default();
    ordered_batch(db, &remote).await?;
    write_failure(db, &remote).await?;
    replay(db, &remote).await?;
    slow_receiver(db, &remote).await?;
    compensate_draft(db, &remote).await?;
    quota_and_budget(db).await
}

async fn isolated(run: impl AsyncFnOnce(&Database) -> Result<()> + Send + 'static) -> Result<()> {
    let mut options =
        mongodb::options::ClientOptions::parse(std::env::var("TEST_MONGODB_URI")?).await?;
    options.max_pool_size = Some(8);
    let client = Client::with_options(options)?;
    let db = client.database(&format!("workflow_test_{}", ObjectId::new().to_hex()));
    let build = db.run_command(doc! {"buildInfo":1}).await?;
    println!("database={} mongo={}", db.name(), build.get_str("version")?);
    let target = db.clone();
    let result = tokio::task::spawn_local(async move { run(&target).await }).await;
    db.drop().await?;
    println!("database={} dropped=true", db.name());
    result?
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<()> {
    tokio::task::LocalSet::new()
        .run_until(isolated(exercise))
        .await
}

#[test]
#[ignore = "requires a disposable TEST_MONGODB_URI"]
fn recover_external_effects() -> Result<()> {
    main()
}

/// One warm-up round and two recorded rounds per competing-worker count.
/// Measure from wake-up of a due operation until the completed read, excluding
/// the deliberate probe delay. A failed reconciliation invalidates the run.
#[cfg(test)]
async fn measure(db: &Database) -> Result<()> {
    let a = worker(db, "tenant", 0).await?;
    let b = worker(db, "tenant", 0).await?;
    let remote = Provider::default();
    for workers in [1, 2] {
        for round in 0..=2 {
            let n = if round == 0 { 8 } else { 100 };
            let mut keys = Vec::with_capacity(n);
            for id in 0..n {
                let key = format!("sample-{workers}-{round}-{id}");
                a.register(&key, INPUT, NonZeroU16::MIN).await?;
                let p = a
                    .drive(
                        &key,
                        async |p| {
                            remote.apply(p, false);
                            Effect::Unknown
                        },
                        no_probe,
                    )
                    .await?;
                if id + 1 == n {
                    on_due(db, &p).await?;
                }
                keys.push(key);
            }
            let mut samples = Vec::with_capacity(n);
            let start = Instant::now();
            for key in keys {
                let begin = Instant::now();
                let probe = async |p: &Progress| remote.probe(p).await;
                if workers == 1 {
                    a.drive(&key, no_send, probe).await?;
                } else {
                    tokio::try_join!(a.drive(&key, no_send, probe), b.drive(&key, no_send, probe))?;
                }
                let p = a.progress(&key).await?;
                samples.push(begin.elapsed().as_micros());
                assert_eq!(
                    (p.phase, p.attempt, p.receipts.len()),
                    (Phase::Completed, 1, 1)
                );
                assert_eq!(remote.counts(&key, 0), (1, 1));
            }
            let elapsed = start.elapsed().as_micros();
            if round > 0 {
                println!("workers={workers} round={round} samples_us={samples:?}");
                samples.sort_unstable();
                println!("workers={workers} round={round} count={n} losses=0 duplicates=0 elapsed_us={elapsed} p50_us={} p95_us={} p99_us={}",samples[49],samples[94],samples[98]);
            }
        }
    }
    Ok(())
}

#[tokio::test(flavor = "current_thread")]
#[ignore = "measures recovery against a disposable TEST_MONGODB_URI"]
async fn measure_reconciliation() -> Result<()> {
    tokio::task::LocalSet::new()
        .run_until(isolated(measure))
        .await
}
