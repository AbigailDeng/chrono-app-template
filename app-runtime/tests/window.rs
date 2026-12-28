//! A replica may skip windows. Only the fenced publication is official.
use chrono_app_runtime::commands::ExclusiveJob;
use chrono_app_runtime::periodic::{
    Audience, Completion, PeriodicSnapshot, PeriodicTradeoff, ReadError,
};
use chrono_kameo_es::StoreResult;
use mongodb::{
    bson::{doc, oid::ObjectId, Document},
    Client, Database,
};
use std::{
    num::NonZeroU32,
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};
use tokio::{
    sync::{watch, Notify},
    time::{sleep, timeout},
};

// Synthetic UTC drives the window number. Tokio keeps its own monotonic clock.
const START: u64 = 1_700_000_000_000;
const WIDTH: u64 = 100;
const MAX_SOURCE_AGE: u64 = 200;
const TABLE: &str = "standings";
const LEASE_A_MS: u32 = 100;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Scores {
    revision: u64,
    sampled_ms: u64,
    points: [i32; 3],
}

type Input = (u64, Option<Scores>);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Leader {
    sampled_ms: u64,
    points: i32,
}

impl Leader {
    fn at(self, now: u64) -> Option<i32> {
        (now.checked_sub(self.sampled_ms)? <= MAX_SOURCE_AGE).then_some(self.points)
    }
}

struct Replica {
    view: PeriodicSnapshot<Leader>,
    loaded: Arc<Notify>,
    sampled: watch::Receiver<u64>,
    reads: Arc<AtomicUsize>,
}

fn replica(source: &watch::Sender<Input>) -> Replica {
    let clock = source.subscribe();
    let data = source.subscribe();
    let (tick, sampled) = watch::channel(0);
    let reads = Arc::new(AtomicUsize::new(0));
    let counter = reads.clone();
    let loaded = Arc::new(Notify::new());
    let signal = loaded.clone();
    let view = PeriodicSnapshot::start(
        Duration::from_millis(WIDTH),
        PeriodicTradeoff::SkipIntermediateWithin(Duration::from_secs(5)),
        Audience::Always,
        move || {
            let now = clock.borrow().0;
            tick.send_replace(now);
            now
        },
        move |_| {
            counter.fetch_add(1, Ordering::Relaxed);
            let (now, input) = *data.borrow();
            signal.notify_one();
            async move {
                let scores = input?;
                // Reading the same old data again must not renew its source deadline.
                let leader = Leader {
                    sampled_ms: scores.sampled_ms,
                    points: scores.points.into_iter().max()?,
                };
                leader.at(now)?;
                Some((scores.revision, leader))
            }
        },
    )
    .unwrap();
    Replica {
        view,
        sampled,
        reads,
        loaded,
    }
}

#[tokio::test]
async fn a_cached_read_cannot_extend_the_source_deadline() {
    timeout(Duration::from_secs(5), async {
        let valid = Scores {
            revision: 7,
            sampled_ms: START - MAX_SOURCE_AGE,
            points: [11, 42, 6],
        };
        let (input, _) = watch::channel((START, Some(valid)));
        let mut a = replica(&input);
        let mut events = a.view.subscribe().unwrap();
        events
            .wait_for(|v| *v == Completion::Published(7))
            .await
            .unwrap();
        let first = a.view.read().await.unwrap().snapshot;
        assert_eq!(first.value.at(START), Some(42));
        assert_eq!(first.value.at(START + 1), None);
        input.send_replace((START - WIDTH, Some(valid)));
        a.sampled.wait_for(|t| *t == START - WIDTH).await.unwrap();
        // Skip a whole window. The same revision has now exceeded the source budget.
        input.send_replace((START + 2 * WIDTH, Some(valid)));
        events.changed().await.unwrap();
        assert_eq!(*events.borrow_and_update(), Completion::Failed);
        input.send_replace((START + 3 * WIDTH, None));
        events.changed().await.unwrap();
        assert_eq!(*events.borrow(), Completion::Failed);
        let last = a.view.read().await.unwrap();
        assert!(last.stale);
        assert_eq!(last.snapshot.published_at, first.published_at);
        assert_eq!(last.snapshot.value, first.value);
        assert_eq!(last.snapshot.value.at(input.borrow().0), None);
        let reads = a.reads.load(Ordering::Relaxed);
        assert_eq!(reads, 3);
        println!(
            "source_reads={reads} last_revision={} stale={} published_at_unchanged={}",
            last.snapshot.revision,
            last.stale,
            last.snapshot.published_at == first.published_at
        );
        a.view.shutdown().await;
        assert!(matches!(a.view.read().await, Err(ReadError::Stopped)));
    })
    .await
    .unwrap();
}

fn claim(ms: u32) -> ExclusiveJob {
    ExclusiveJob::PauseWritesOnLostOwnership {
        lease_ms: NonZeroU32::new(ms).unwrap(),
    }
}

async fn local(source: &watch::Sender<Input>) -> (u64, Leader, usize) {
    let participant = replica(source);
    // No HTTP request, subscriber or invalidation before the first load.
    participant.loaded.notified().await;
    let mut events = participant.view.subscribe().unwrap();
    let finished = *events
        .wait_for(|v| *v != Completion::Waiting)
        .await
        .unwrap();
    let read = participant.view.read().await.unwrap();
    assert_eq!(finished, Completion::Published(read.snapshot.revision));
    let reads = participant.reads.load(Ordering::Relaxed);
    participant.view.shutdown().await;
    (read.snapshot.revision, read.snapshot.value, reads)
}

async fn exercise(a: Database, b: Database) -> StoreResult<Vec<(String, Document)>> {
    let mut expected = Vec::new();
    for round in 0..=3_u64 {
        let now = START + round * WIDTH;
        let scores = Scores {
            revision: 7 + round,
            sampled_ms: now,
            points: [11, 42 + round as i32, 6],
        };
        let (source, _) = watch::channel((now, Some(scores)));
        let key = format!("demo/tenant1/top/{}", now / WIDTH);
        let start = Instant::now();
        let baseline = local(&source).await;
        let local_us = start.elapsed().as_micros();
        assert_eq!(baseline.0, scores.revision);
        assert_eq!(baseline.1.at(now), Some(scores.points[1]));
        assert_eq!(baseline.2, 1);

        let start = Instant::now();
        let (left, right) = tokio::join!(local(&source), local(&source));
        let pair_us = start.elapsed().as_micros();
        assert_eq!(left, baseline);
        assert_eq!(right, baseline);

        // Freeze the test input, not MongoDB's clock. A has a hard stop, no renewal.
        let old = claim(LEASE_A_MS)
            .acquire(&a, TABLE, &key)
            .await?
            .ok_or("A lost")?;
        let paused = Instant::now();
        sleep(Duration::from_millis(u64::from(LEASE_A_MS) + 10)).await;
        let expired = old.publish(doc! {"by":"A", "top":left.1.points}).await?;
        assert!(!expired, "a first write must still check expiration");
        let owner = claim(30_000)
            .acquire(&b, TABLE, &key)
            .await?
            .ok_or("B lost")?;
        let takeover_us = paused.elapsed().as_micros();

        let top = right.1.at(source.borrow().0).ok_or("source expired")?;
        let result = doc! {"by":"B", "revision":i64::try_from(right.0)?, "top":top};
        assert!(owner.publish(result.clone()).await?);
        let commit_us = start.elapsed().as_micros();
        // Even a valid local snapshot does not authorize a late or second write.
        let late = old.publish(doc! {"by":"A", "top":left.1.points}).await?;
        let duplicate = owner.publish(result.clone()).await?;
        assert!(!late && !duplicate);
        let published = a
            .collection::<Document>(TABLE)
            .count_documents(doc! {"_id":&key, "generation":2_i64, "result":&result})
            .await?;
        assert_eq!(published, 1);
        println!(
            "round={round} key={key} local_reads={} pair_reads={} top={top} local_us={local_us} pair_us={pair_us} takeover_us={takeover_us} commit_us={commit_us} published={published} expired_write={expired} late_write={late} duplicate={duplicate}",
            baseline.2, left.2 + right.2
        );
        expected.push((key, result));
    }
    Ok(expected)
}

async fn restart(uri: &str, name: &str) -> StoreResult<()> {
    let a = Client::with_uri_str(uri).await?;
    let b = Client::with_uri_str(uri).await?;
    let results = exercise(a.database(name), b.database(name)).await;
    a.shutdown().await;
    b.shutdown().await;
    let expected = results?;
    let db = Client::with_uri_str(uri).await?.database(name);
    let rows = db.collection::<Document>(TABLE);
    let n = rows.count_documents(doc! {}).await?;
    assert_eq!(n, 4);
    for (key, result) in expected {
        let stored = rows
            .find_one(doc! {"_id":&key})
            .await?
            .ok_or("missing winner")?;
        assert_eq!(stored.get_document("result")?, &result);
        assert!(claim(30_000).acquire(&db, TABLE, &key).await?.is_none());
    }
    println!("recovered={n}");
    Ok(())
}

#[tokio::test]
#[ignore = "needs isolated TEST_MONGODB_URI with create and drop permission"]
async fn publish_after_takeover_then_reopen() -> StoreResult<()> {
    let uri = std::env::var("TEST_MONGODB_URI")?;
    let name = format!("board_{}", ObjectId::new().to_hex());
    let db = Client::with_uri_str(&uri).await?.database(&name);
    println!("isolated_db={name}");
    // Join before cleanup, including when an assertion fails.
    let run =
        tokio::spawn(async move { timeout(Duration::from_secs(30), restart(&uri, &name)).await? })
            .await;
    db.drop().await?;
    println!("dropped={}", db.name());
    run?
}
