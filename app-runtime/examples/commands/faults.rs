//! Fault-injection fixtures for dedicated Redis instances. Run individually
//! in release mode against the three URLs documented in each ignore reason.
use super::*;
use chrono_kameo_es::messaging::FailureKind;
use redis::{
    aio::MultiplexedConnection,
    streams::{StreamPendingCountReply, StreamRangeReply},
};
use QueuedCommand::AcceptRedeliveryAndDelayedVisibility as Queue;

async fn pending(
    conn: &mut MultiplexedConnection,
    key: &str,
    group: &str,
) -> StoreResult<StreamPendingCountReply> {
    Ok(redis::cmd("XPENDING")
        .arg(key)
        .arg(group)
        .arg("-")
        .arg("+")
        .arg(16)
        .query_async(conn)
        .await?)
}

async fn original(conn: &mut MultiplexedConnection, key: &str, id: &str) -> StoreResult<Vec<u8>> {
    let page: StreamRangeReply = redis::cmd("XRANGE")
        .arg(key)
        .arg(id)
        .arg(id)
        .query_async(conn)
        .await?;
    assert_eq!(page.ids.len(), 1);
    assert_eq!(page.ids[0].id, id);
    Ok(page.ids[0].get("message").ok_or("missing payload")?)
}

#[tokio::test]
#[ignore = "TEST_REDIS_NO_AOF_URL (AOF off), TEST_REDIS_DENIED_URL (AOF on, noeviction, maxmemory 1) and TEST_REDIS_URL"]
async fn no_receipt_without_durability() -> StoreResult<()> {
    let job = reservation(18);
    let key = format!("fault:{}", ObjectId::new());
    let failed = Instant::now();
    // Isolate a refused local connection without stopping any live service.
    let socket = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let closed = format!("redis://{}/", socket.local_addr()?);
    drop(socket);
    let offline = tokio::time::timeout(
        Duration::from_millis(500),
        RedisStream::<Command>::connect(&closed, &key),
    )
    .await;
    assert!(!matches!(offline, Ok(Ok(_))));
    for (variable, expected_count, cause) in [
        ("TEST_REDIS_NO_AOF_URL", 1, "AOF"),
        ("TEST_REDIS_DENIED_URL", 0, "OOM"),
    ] {
        let url = std::env::var(variable)?;
        let stream = RedisStream::<Command>::connect(&url, &key).await?;
        let error = Queue.enqueue(&stream, &job).await.unwrap_err();
        let mut conn = redis::Client::open(url.as_str())?
            .get_multiplexed_async_connection()
            .await?;
        let len: u64 = redis::cmd("XLEN").arg(&key).query_async(&mut conn).await?;
        redis::cmd("DEL")
            .arg(&key)
            .query_async::<u64>(&mut conn)
            .await?;
        eprintln!("fault={cause} xlen={len} accepted=false error={error}");
        assert!(error.to_string().to_uppercase().contains(cause));
        assert_eq!(len, expected_count);
    }
    let url = std::env::var("TEST_REDIS_URL")?;
    let stream = RedisStream::<Command>::connect(&url, &key).await?;
    let invalid = Request {
        expected_revision: -1,
        ..job.clone()
    };
    assert!(Queue.enqueue(&stream, &invalid).await.is_err());
    // For the isolated test, recovery follows reconciliation of the old key.
    let accepted = Queue.enqueue(&stream, &job).await?;
    assert_eq!(accepted.key, job.key);
    let mut conn = redis::Client::open(url.as_str())?
        .get_multiplexed_async_connection()
        .await?;
    assert_eq!(
        redis::cmd("XLEN")
            .arg(&key)
            .query_async::<u64>(&mut conn)
            .await?,
        1
    );
    redis::cmd("DEL")
        .arg(&key)
        .query_async::<u64>(&mut conn)
        .await?;
    eprintln!(
        "offline_budget=500ms recovery_through_confirmed_publish={:?}",
        failed.elapsed()
    );
    Ok(())
}

#[tokio::test]
#[ignore = "TEST_MONGODB_URI and TEST_REDIS_URL with isolated AOF Redis"]
async fn same_key_takeover_and_lost_replies() -> StoreResult<()> {
    let url = std::env::var("TEST_REDIS_URL")?;
    let db = Client::with_uri_str(std::env::var("TEST_MONGODB_URI")?)
        .await?
        .database(&format!("rt_fault_{}", ObjectId::new()));
    let key = format!("{}:commands", db.name());
    let out = format!("{}:notifications", db.name());
    let mut conn = redis::Client::open(url.as_str())?
        .get_multiplexed_async_connection()
        .await?;
    let stream = RedisStream::<Command>::connect(&url, &key).await?;
    let notices = RedisStream::<Notice>::connect(&url, &out).await?;
    let booking = reservation(19);
    // The HTTP process dies before returning the admission receipt. The
    // client can repeat the business key without knowing the old stream ID.
    let lost = Queue.enqueue(&stream, &booking).await?.message_id;
    let retried = Queue.enqueue(&stream, &booking).await?.message_id;
    assert_ne!(lost, retried);
    let stalled = stream
        .receive(WRITERS, "stalled", TAKEOVER)
        .await?
        .ok_or("missing stalled job")?;
    let committed = submit(&db, &stalled.message).await?;
    // The notice cannot be written. Keep the old task paused beyond the
    // takeover deadline using Redis's explicit IDLE for this single entry.
    redis::cmd("SET")
        .arg(&out)
        .arg("wrong-type")
        .query_async::<()>(&mut conn)
        .await?;
    assert!(notices.publish(&committed).await.is_err());
    let held = pending(&mut conn, &key, WRITERS).await?;
    assert_eq!(held.ids[0].id, lost);
    assert_eq!(
        original(&mut conn, &key, &lost).await?,
        serde_json::to_vec(&booking)?
    );
    redis::cmd("DEL")
        .arg(&out)
        .query_async::<u64>(&mut conn)
        .await?;
    let ids: Vec<String> = redis::cmd("XCLAIM")
        .arg(&key)
        .arg(WRITERS)
        .arg("stalled")
        .arg(0)
        .arg(&lost)
        .arg("IDLE")
        .arg(31_000)
        .arg("JUSTID")
        .query_async(&mut conn)
        .await?;
    assert_eq!(ids, [lost.as_str()]);
    let recovery = Instant::now();
    let next = stream
        .receive(WRITERS, "takeover", TAKEOVER)
        .await?
        .ok_or("missing takeover")?;
    let same = submit(&db, &next.message).await?;
    assert_eq!(same, committed);
    notices.publish(&same).await?;
    drop(next); // recoverer interrupted before ACK
    assert_eq!(
        pending(&mut conn, &key, WRITERS).await?.ids[0].times_delivered,
        2
    );
    drop(stalled);
    drop(stream);
    let reopened = RedisStream::<Command>::connect(&url, &key).await?;
    for _ in 0..2 {
        let message = reopened
            .receive(WRITERS, "repair", Duration::ZERO)
            .await?
            .ok_or("missing redelivery")?;
        let result = submit(&db, &message.message).await?;
        assert_eq!(result, committed);
        notices.publish(&result).await?;
        message.acknowledge().await?;
    }
    assert!(pending(&mut conn, &key, WRITERS).await?.ids.is_empty());
    let projection = MongoProjection(db.collection("reservations"));
    let id = booking.key.stream();
    projection
        .0
        .insert_one(doc! {"_id":&id,"revision":"invalid"})
        .await?;
    let failed = notices
        .receive(READERS, "failed", TAKEOVER)
        .await?
        .ok_or("missing notice")?;
    assert!(rebuild(&db, &projection, &failed.message).await.is_err());
    drop(failed);
    let held = pending(&mut conn, &out, READERS).await?;
    assert_eq!(held.ids.len(), 1);
    assert_eq!(
        original(&mut conn, &out, &held.ids[0].id).await?,
        serde_json::to_vec(&committed)?
    );
    projection.0.delete_one(doc! {"_id":&id}).await?;
    for _ in 0..3 {
        let message = notices
            .receive(READERS, "repair", Duration::ZERO)
            .await?
            .ok_or("missing projection input")?;
        assert_eq!(rebuild(&db, &projection, &message.message).await?, 1);
        message.acknowledge().await?;
    }
    assert!(pending(&mut conn, &out, READERS).await?.ids.is_empty());
    let (state, _) = Journal::mongo(&db, &id)?.restore::<Ledger>().await?;
    assert_eq!(state.revision, 1);
    assert_eq!(
        projection.get::<Value>(&id, 1).await?,
        QueryResult::Ready {
            revision: 1,
            value: json!({"active":true})
        }
    );
    eprintln!(
        "db={} lost={lost} retry={retried} commits=1 notices=3 pending=0 version=1 recovery={:?}",
        db.name(),
        recovery.elapsed()
    );
    redis::cmd("DEL")
        .arg(&key)
        .arg(&out)
        .query_async::<u64>(&mut conn)
        .await?;
    db.drop().await?;
    Ok(())
}

#[tokio::test]
#[ignore = "TEST_REDIS_URL with isolated AOF Redis"]
async fn exhausted_inputs_remain_recoverable_for_each_group() -> StoreResult<()> {
    let url = std::env::var("TEST_REDIS_URL")?;
    let key = format!("pending:{}", ObjectId::new());
    let mut conn = redis::Client::open(url.as_str())?
        .get_multiplexed_async_connection()
        .await?;
    let stream = RedisStream::<Command>::connect(&url, &key).await?;
    let first = Queue.enqueue(&stream, &reservation(20)).await?;
    let slow = stream
        .receive("audit", "slow", TAKEOVER)
        .await?
        .ok_or("missing audit item")?;
    drop(slow);
    let damaged: String = redis::cmd("XADD")
        .arg(&key)
        .arg("*")
        .arg("message")
        .arg("{")
        .query_async(&mut conn)
        .await?;
    let gap = withdrawal(&reservation(21));
    let missing = Queue.enqueue(&stream, &gap).await?;
    // This transport fixture uses an independent validation group. A valid
    // input only acknowledges validation, never a business command.
    for attempt in 1..=4 {
        Queue.enqueue(&stream, &reservation(21 + attempt)).await?;
        let reader = RedisStream::<Command>::connect(&url, &key).await?;
        let stop = Notify::new();
        let mut errors = Vec::new();
        let service = reader.consume(
            Consumer {
                group: "validate",
                consumer: "restart",
                min_idle: Duration::ZERO,
                max_in_flight: NonZeroUsize::MIN,
            },
            stop.notified(),
            |request| {
                if request.key.tenant == 21 + attempt {
                    stop.notify_one();
                }
                async move {
                    if request.expected_revision != 0 {
                        return Err(MissingPredecessor.into());
                    }
                    Ok(())
                }
            },
            |err| errors.push(err),
        );
        tokio::time::timeout(Duration::from_secs(10), service).await??;
        if attempt < 4 {
            assert_eq!(errors.len(), 2);
            assert_eq!(errors[0].reason, FailureKind::InvalidMessage);
            assert_eq!(errors[1].reason, FailureKind::MissingPredecessor);
        } else {
            assert!(errors.is_empty());
        }
    }
    let rows = pending(&mut conn, &key, "validate").await?;
    assert_eq!(rows.ids.len(), 2);
    assert_eq!(rows.ids[0].id, damaged);
    assert_eq!(rows.ids[1].id, missing.message_id);
    assert!(rows.ids.iter().all(|row| row.times_delivered == 3));
    assert_eq!(original(&mut conn, &key, &damaged).await?, b"{");
    assert_eq!(
        original(&mut conn, &key, &missing.message_id).await?,
        serde_json::to_vec(&gap)?
    );
    // The slow group's first ID pins the entire prefix. No trim is safe.
    let slow = pending(&mut conn, &key, "audit").await?;
    assert_eq!(slow.ids[0].id, first.message_id);
    assert_eq!(
        original(&mut conn, &key, &first.message_id).await?,
        serde_json::to_vec(&reservation(20))?
    );
    let retained: u64 = redis::cmd("XLEN").arg(&key).query_async(&mut conn).await?;
    assert_eq!(retained, 7);
    eprintln!(
        "slow_group_first={} invalid={damaged} gap={} deliveries=3 retained={retained}",
        first.message_id, missing.message_id
    );
    // Destroy the complete synthetic fixture only after the retention checks.
    redis::cmd("DEL")
        .arg(key)
        .query_async::<u64>(&mut conn)
        .await?;
    Ok(())
}
