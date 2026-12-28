//! One row holds both the latest requested check and its pending work.
#![cfg(feature = "commands")]

use chrono_app_runtime::command_policy::matched_one;
use chrono_kameo_es::StoreResult;
use mongodb::{
    bson::{doc, oid::ObjectId, Document},
    options::{Acknowledgment, CollectionOptions, ReturnDocument, WriteConcern},
    Client, Collection, Database,
};
use std::{
    env,
    future::Future,
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};
use tokio::{sync::Semaphore, task::JoinSet};

fn checks(db: &Database) -> Collection<Document> {
    let concern = WriteConcern::builder()
        .w(Acknowledgment::Majority)
        .journal(true)
        .build();
    db.collection_with_options(
        "checks",
        CollectionOptions::builder().write_concern(concern).build(),
    )
}

fn key(user: &str, project: i32) -> Document {
    doc! {"tenant": "example", "user": user, "project": project}
}

// The returned row is authoritative. An older or conflicting input must
// compare it with its request, not treat a successful round trip as admission.
async fn request(
    rows: &Collection<Document>,
    id: &Document,
    version: i32,
    input: &str,
) -> StoreResult<Document> {
    let next = doc! {"_id": id, "version": version, "input": input, "pending": true};
    let newer = doc! {"$lt": [{"$ifNull": ["$version", 0]}, version]};
    let update = doc! {"$replaceWith": {"$cond": [newer, {"$literal": next}, "$$ROOT"]}};
    Ok(rows
        .find_one_and_update(doc! {"_id": id}, vec![update])
        .upsert(true)
        .return_document(ReturnDocument::After)
        .await?
        .ok_or("missing acknowledged target")?)
}

async fn publish(rows: &Collection<Document>, work: &Document) -> StoreResult<bool> {
    let current = doc! {
        "_id": work.get_document("_id")?,
        "version": work.get_i32("version")?,
        "input": work.get_str("input")?,
        "pending": true,
    };
    let result = doc! {"version": work.get_i32("version")?, "checked": work.get_str("input")?};
    Ok(matched_one(
        rows.update_one(current, doc! {"$set": {"pending": false, "result": result}})
            .await?
            .matched_count,
    ))
}

async fn out_of_order(rows: Collection<Document>) -> StoreResult<()> {
    let id = key("alice", 1);
    let slots = Semaphore::new(2);
    let seven = request(&rows, &id, 7, "source-7").await?;
    let _running = slots.acquire().await?;
    let eight = request(&rows, &id, 8, "source-8").await?;
    let _next = slots.acquire().await?;
    assert_eq!(request(&rows, &id, 7, "source-7").await?, eight);
    assert_eq!(request(&rows, &id, 8, "changed").await?, eight);
    let mut wrong_input = eight.clone();
    wrong_input.insert("input", "changed");
    assert!(!publish(&rows, &wrong_input).await?);
    assert!(publish(&rows, &eight).await?);
    let late = publish(&rows, &seven).await?;
    let row = rows.find_one(doc! {"_id": &id}).await?.unwrap();
    let result = row.get_document("result")?;
    println!("late_matches={} latest={result}", u8::from(late));
    assert_eq!(result.get_i32("version")?, 8);
    assert_eq!(result.get_str("checked")?, "source-8");
    assert!(!late);
    assert_eq!(request(&rows, &id, 8, "source-8").await?, row);
    assert!(!publish(&rows, &eight).await?);
    let mut other = id.clone();
    other.insert("tenant", "other");
    let separate = request(&rows, &other, 7, "different source").await?;
    assert!(publish(&rows, &separate).await?);
    assert_eq!(rows.find_one(doc! {"_id": id}).await?, Some(row));
    Ok(())
}

#[tokio::test]
async fn cancellation_returns_capacity() {
    let alice = Arc::new(Semaphore::new(2));
    let bob = Semaphore::new(2);
    let first = alice.clone().try_acquire_owned().unwrap();
    let (started, running) = tokio::sync::oneshot::channel();
    let task = tokio::spawn(async move {
        let _slot = first;
        started.send(()).unwrap();
        std::future::pending::<()>().await;
    });
    running.await.unwrap();
    let second = alice.try_acquire().unwrap();
    let third = alice.acquire();
    tokio::pin!(third);
    tokio::select! {
        biased;
        _ = &mut third => panic!("three Alice jobs admitted"),
        slot = bob.acquire() => drop(slot.unwrap()),
    }
    task.abort();
    assert!(task.await.unwrap_err().is_cancelled());
    let replacement = tokio::time::timeout(Duration::from_secs(2), third)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(alice.available_permits(), 0);
    drop((second, replacement));
    assert_eq!(alice.available_permits(), 2);

    // Two independent executors can both admit this same user twice.
    let replica = Semaphore::new(2);
    let _a = alice.try_acquire_many(2).unwrap();
    let _b = replica.try_acquire_many(2).unwrap();
    println!("alice peak=2 cancelled=1 replaced=1 bob=admitted independent_pools=2+2");
}

async fn connect(run: ObjectId) -> StoreResult<Database> {
    Ok(Client::with_uri_str(env::var("TEST_MONGODB_URI")?)
        .await?
        .database(&format!("latest_{run}")))
}

#[tokio::test]
#[ignore = "needs an isolated TEST_MONGODB_URI"]
async fn restart_before_dispatch() -> StoreResult<()> {
    // Either reconnect here or let a second test process continue with the
    // random ticket. No in-memory work message survives the handoff.
    let ticket = env::var("LATEST_HANDOFF").ok();
    let run = match ticket.as_deref() {
        Some("submit") | None => {
            let run = ObjectId::new();
            let db = connect(run).await?;
            let rows = checks(&db);
            let id = key("alice", 42);
            let old = request(&rows, &id, 7, "source-7").await?;
            let target = request(&rows, &id, 8, &run.to_hex()).await?;
            assert_eq!(target.get_i32("version")?, 8);
            assert!(!publish(&rows, &old).await?);
            println!("pid={} pending=8 ticket={run}", std::process::id());
            if ticket.is_some() {
                return Ok(());
            }
            run
        }
        Some(value) => ObjectId::parse_str(value)?,
    };
    let db = connect(run).await?;
    let rows = checks(&db);
    assert_eq!(db.list_collection_names().await?, ["checks"]);
    assert_eq!(rows.count_documents(doc! {}).await?, 1);
    // This fixture has just one target. Scan durable work without assuming
    // the executor retained any project or message identifiers.
    let work = match rows.find_one(doc! {"pending": true}).await? {
        Some(work) => work,
        None => rows
            .find_one(doc! {"pending": false})
            .await?
            .ok_or("missing target")?,
    };
    assert_eq!(work.get_str("input")?, run.to_hex());
    assert_eq!(work.get_document("_id")?, &key("alice", 42));
    assert_eq!(work.get_i32("version")?, 8);
    // A restart can also happen after MongoDB committed the result.
    assert_eq!(publish(&rows, &work).await?, work.get_bool("pending")?);
    let row = rows
        .find_one(doc! {"_id": key("alice", 42)})
        .await?
        .unwrap();
    let result = row.get_document("result")?;
    assert_eq!(result.get_i32("version")?, 8);
    assert_eq!(result.get_str("checked")?, run.to_hex());
    let pending = rows.count_documents(doc! {"pending": true}).await?;
    assert_eq!(pending, 0);
    println!(
        "pid={} recovered={result} pending={pending}",
        std::process::id()
    );
    let deleted = rows
        .delete_one(doc! {
            "_id": key("alice", 42), "input": run.to_hex(), "version": 8, "pending": false
        })
        .await?;
    assert_eq!(deleted.deleted_count, 1);
    assert_eq!(db.list_collection_names().await?, ["checks"]);
    assert_eq!(rows.count_documents(doc! {}).await?, 0);
    db.drop().await?;
    Ok(())
}

async fn isolated<F>(test: impl FnOnce(Collection<Document>) -> F) -> StoreResult<()>
where
    F: Future<Output = StoreResult<()>> + Send + 'static,
{
    // Join even a panicking test driver before dropping its private database.
    let db = connect(ObjectId::new()).await?;
    let run = tokio::spawn(test(checks(&db))).await;
    db.drop().await?;
    run?
}

#[tokio::test]
#[ignore = "needs an isolated TEST_MONGODB_URI"]
async fn latest_check() -> StoreResult<()> {
    isolated(out_of_order).await
}

const PROJECTS: i32 = 8;

// Each run has the same two users and sixteen independent project targets.
// Each target has one obsolete computation and one current computation.
async fn trial(rows: Collection<Document>, round: u32, limit: usize) -> StoreResult<()> {
    let mut batch = Vec::new();
    let users = ["alice", "bob"];
    for project in 1..=PROJECTS {
        for (user, name) in users.iter().enumerate() {
            for version in [7, 8] {
                let work = request(
                    &rows,
                    &key(name, project),
                    version,
                    &format!("{name}-{project}-{version}"),
                )
                .await?;
                batch.push((user, work));
            }
        }
    }
    let slots = users.map(|_| Arc::new(Semaphore::new(limit)));
    let counts = users.map(|_| Arc::new(AtomicUsize::new(0)));
    let mut tasks = JoinSet::new();
    let start = Instant::now();
    for (user, work) in batch {
        let rows = rows.clone();
        let pool = slots[user].clone();
        let count = counts[user].clone();
        tasks.spawn(async move {
            let _permit = pool.acquire().await?;
            let wait = start.elapsed().as_micros();
            let active = count.fetch_add(1, Ordering::Relaxed) + 1;
            // Model cancellable I/O. One obsolete job per user is cancelled
            // at its first await point. Other late results reach the real DB.
            let version = work.get_i32("version")?;
            let project = work.get_document("_id")?.get_i32("project")?;
            let result = tokio::select! {
                biased;
                receipt = async {
                    tokio::time::sleep(Duration::from_millis(4)).await;
                    publish(&rows, &work).await
                } => Some(receipt?),
                _ = std::future::ready(()), if version == 7 && project == 1 => None,
            };
            count.fetch_sub(1, Ordering::Relaxed);
            StoreResult::Ok((user, active, wait, version, result))
        });
    }
    let mut waits = [Vec::new(), Vec::new()];
    let mut peak = [0; 2];
    let mut published = [0; 2];
    let mut cancelled = [0; 2];
    let mut stale = [0; 2];
    let mut receipts = Vec::new();
    while let Some(joined) = tasks.join_next().await {
        receipts.push(joined);
    }
    let window = start.elapsed().as_micros();
    for joined in receipts {
        let (user, active, wait, version, result) = joined??;
        waits[user].push(wait);
        peak[user] = peak[user].max(active);
        match (version, result) {
            (8, Some(true)) => published[user] += 1,
            (7, None) => cancelled[user] += 1,
            (7, Some(false)) => stale[user] += 1,
            mismatch => panic!("unexpected write result {mismatch:?}"),
        }
    }
    for (user, name) in users.iter().enumerate() {
        assert_eq!(slots[user].available_permits(), limit);
        assert_eq!(counts[user].load(Ordering::Relaxed), 0);
        assert_eq!(peak[user], limit);
        assert_eq!(
            (published[user], stale[user], cancelled[user]),
            (PROJECTS, PROJECTS - 1, 1)
        );
        assert_eq!(waits[user].len(), 2 * PROJECTS as usize);
        for project in 1..=PROJECTS {
            let row = rows
                .find_one(doc! {"_id": key(name, project)})
                .await?
                .unwrap();
            let result = row.get_document("result")?;
            assert_eq!(result.get_i32("version")?, 8);
            assert_eq!(result.get_str("checked")?, format!("{name}-{project}-8"));
            assert!(!row.get_bool("pending")?);
        }
        println!("round={round} user={name} limit={limit} window_us={window} peak={} published={} stale={} cancelled={} max_wait_us={} waits_us={:?}",
            peak[user], published[user], stale[user], cancelled[user], waits[user].iter().max().unwrap(), waits[user]);
    }
    let pending = rows.count_documents(doc! {"pending": true}).await?;
    assert_eq!(pending, 0);
    println!(
        "round={round} limit={limit} projects={} latest=8 pending={pending}",
        users.len() * PROJECTS as usize
    );
    Ok(())
}

#[tokio::test]
#[ignore = "needs an isolated TEST_MONGODB_URI"]
async fn compare_user_limits() -> StoreResult<()> {
    for round in 0..=3 {
        for limit in if round % 2 == 0 { [1, 2] } else { [2, 1] } {
            isolated(move |rows| trial(rows, round, limit)).await?;
        }
    }
    Ok(())
}
