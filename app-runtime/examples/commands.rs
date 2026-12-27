//! One reservation, three choices. Run explicitly with TEST_MONGODB_URI and
//! TEST_REDIS_URL (Redis 7.2+, AOF, no eviction). The example owns a fresh
//! database and streams. Never use its drop/delete permissions for a service.
//!
//! A stream belongs to one (tenant, resource). A request number is unique
//! within that stream. Equal input means identical change AND expected version.
//! Only a reserve at 0 and a withdrawal at 1 are legal. Keep both receipts.
//! In production derive tenant from the authenticated principal. Give the
//! publisher only its command stream, the writer the journal and notification
//! stream, and the query service read-only access to the projection.
use chrono_app_runtime::{
    command_policy::Decision,
    commands::{
        Committed, DurableCommand, DurableWriter, ExclusiveJob, History, QueuedCommand, Request,
    },
};
use chrono_kameo_es::{
    messaging::{Consumer, MissingPredecessor, RedisStream},
    projection::{MongoProjection, ProjectionStore, QueryResult},
    queue::RedisQueue,
    Aggregate, CommandError, Entity, Journal, StoreResult,
};
use kameo::{
    actor::Spawn,
    error::SendError,
    message::{Context, Message},
    Actor,
};
use mongodb::{
    bson::{doc, oid::ObjectId, DateTime, Document},
    Client, Database,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    num::{NonZeroU32, NonZeroUsize},
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::sync::Notify;

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
struct Key {
    tenant: u32,
    resource: u32,
    request: u32,
}

impl Key {
    fn stream(&self) -> String {
        format!("reserve/{}/{}", self.tenant, self.resource)
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
enum Change {
    Reserve(u32),
    Withdraw,
}

type Command = Request<Key, Change>;
type Notice = Committed<Key>;

fn reservation(tenant: u32) -> Command {
    Request {
        key: Key {
            tenant,
            resource: 4,
            request: 1,
        },
        expected_revision: 0,
        input: Change::Reserve(2),
    }
}

fn withdrawal(booking: &Command) -> Command {
    Request {
        key: Key {
            request: 2,
            ..booking.key
        },
        expected_revision: 1,
        input: Change::Withdraw,
    }
}

#[derive(Default, Serialize, Deserialize)]
struct Ledger {
    reserved: Option<Command>,
    withdrawn: Option<Command>,
}

impl Ledger {
    fn history(&self, incoming: &Command) -> History {
        let slots = [(1, self.reserved.as_ref()), (2, self.withdrawn.as_ref())];
        History {
            head: i64::from(self.reserved.is_some()) + i64::from(self.withdrawn.is_some()),
            previous: slots.into_iter().find_map(|(version, stored)| {
                let event = stored?;
                (event.key == incoming.key).then_some((version, event == incoming))
            }),
        }
    }
}

impl Aggregate for Ledger {
    type Event = Command;

    fn apply(&mut self, event: Command) -> StoreResult<()> {
        match (event.expected_revision, &event.input) {
            (0, Change::Reserve(1..)) if self.reserved.is_none() => self.reserved = Some(event),
            (1, Change::Withdraw) if self.reserved.is_some() && self.withdrawn.is_none() => {
                self.withdrawn = Some(event)
            }
            _ => return Err("invalid reservation event".into()),
        }
        Ok(())
    }
}

// Re-evaluation and recovery only fold events. External I/O is outside the
// decision callback. A long-lived service reuses one actor per hot stream.
#[derive(Actor)]
struct Booking(DurableWriter<Ledger>);

impl Message<Command> for Booking {
    type Reply = Result<i64, CommandError<Decision>>;

    async fn handle(
        &mut self,
        request: Command,
        _: &mut Context<Self, Self::Reply>,
    ) -> Self::Reply {
        self.0
            .commit(&request, Ledger::history)
            .await
            .map(|receipt| receipt.revision)
    }
}

async fn submit(db: &Database, request: &Command) -> StoreResult<Notice> {
    if !matches!(
        (&request.input, request.expected_revision),
        (Change::Reserve(1..), 0) | (Change::Withdraw, 1)
    ) {
        return Err(CommandError::Rejected(Decision::Conflict).into());
    }
    let journal = Journal::mongo(db, &request.key.stream())?;
    let actor = Booking::spawn(Booking(
        DurableCommand::WaitForCommitOrReportUnknown.open(journal),
    ));
    let reply = actor.ask(request.clone()).await;
    let stopped = actor.stop_gracefully().await;
    let exited = actor.wait_for_shutdown_result().await;
    if stopped.is_err() || exited.is_err() {
        eprintln!("booking actor failed to shut down cleanly");
    }
    match reply {
        Ok(revision) => Ok(Notice {
            key: request.key.clone(),
            revision,
        }),
        Err(SendError::HandlerError(CommandError::Rejected(Decision::MissingPredecessor))) => {
            Err(MissingPredecessor.into())
        }
        Err(SendError::HandlerError(error)) => Err(error.into()),
        Err(_) => Err("actor reply lost, commit unknown".into()),
    }
}

async fn synchronous(db: &Database) -> StoreResult<()> {
    let booking = reservation(1);
    let (first, concurrent) = tokio::try_join!(submit(db, &booking), submit(db, &booking))?;
    assert_eq!(first, concurrent);
    assert_eq!(first.revision, 1);
    let other = Request {
        input: Change::Reserve(3),
        ..booking.clone()
    };
    let conflict = submit(db, &other).await.unwrap_err();
    assert!(matches!(
        conflict.downcast_ref::<CommandError<Decision>>(),
        Some(CommandError::Rejected(Decision::Conflict))
    ));
    assert_eq!(submit(db, &reservation(2)).await?.revision, 1);
    assert_eq!(submit(db, &withdrawal(&booking)).await?.revision, 2);
    assert_eq!(submit(db, &booking).await?, first);
    let (reopened, _) = Journal::mongo(db, &booking.key.stream())?
        .restore::<Ledger>()
        .await?;
    assert_eq!(reopened.revision, 2);
    assert_eq!(reopened.state.reserved, Some(booking));
    Ok(())
}

async fn rebuild(db: &Database, view: &MongoProjection, notice: &Notice) -> StoreResult<i64> {
    let stream = notice.key.stream();
    Journal::mongo(db, &stream)?
        .project_at_least::<Ledger>(
            view,
            &stream,
            notice.revision,
            |ledger| json!({"active": ledger.reserved.is_some() && ledger.withdrawn.is_none()}),
        )
        .await
}

const WRITERS: &str = "booking-writers";
const READERS: &str = "booking-projection";
// The example prints the observed commit / notify / ACK duration and rejects
// a budget overrun. Remeasure with the target deployment's actual load.
const TAKEOVER: Duration = Duration::from_secs(30);

// Each consumer stops accepting after one job and drains it. For a service,
// supply the host shutdown signal and keep the same group across restarts.
async fn worker(
    db: &Database,
    commands: &RedisStream<Command>,
    notices: Arc<RedisStream<Notice>>,
    instance: &str,
) -> StoreResult<()> {
    let stop = Notify::new();
    let mut failures = Vec::new();
    commands
        .consume(
            Consumer {
                group: WRITERS,
                consumer: instance,
                min_idle: TAKEOVER,
                max_in_flight: NonZeroUsize::MIN,
            },
            stop.notified(),
            |job| {
                stop.notify_one();
                let db = db.clone();
                let notices = notices.clone();
                async move {
                    let committed = submit(&db, &job).await?;
                    notices.publish(&committed).await?;
                    Ok(()) // consume issues XACK only here
                }
            },
            |error| failures.push(error),
        )
        .await?;
    if let Some(error) = failures.pop() {
        return Err(error.into());
    }
    Ok(())
}

async fn queued(db: &Database, url: &str, keys: &[String; 4]) -> StoreResult<()> {
    use QueuedCommand::AcceptRedeliveryAndDelayedVisibility as Queue;
    let commands = RedisStream::<Command>::connect(url, &keys[0]).await?;
    let notices = Arc::new(RedisStream::<Notice>::connect(url, &keys[1]).await?);
    let view = MongoProjection(db.collection("summary"));
    let booking = reservation(3);
    let id = booking.key.stream();
    let accepted = Queue.enqueue(&commands, &booking).await?;
    assert_eq!(accepted.key, booking.key);
    assert!(!accepted.message_id.is_empty());
    assert_eq!(view.get::<Value>(&id, 1).await?, QueryResult::Missing);

    // Crash immediately after the write. No notification or ACK.
    let first = commands
        .receive(WRITERS, "a", TAKEOVER)
        .await?
        .ok_or("missing command")?;
    let receipt = submit(db, &first.message).await?;
    drop(first);
    // Only use zero idle in this isolated exercise after the old worker has
    // stopped. A live service uses TAKEOVER and leaves exhausted IDs pending.
    let next = commands
        .receive(WRITERS, "b", Duration::ZERO)
        .await?
        .ok_or("missing retry")?;
    let same = submit(db, &next.message).await?;
    assert_eq!(same, receipt);
    notices.publish(&same).await?;
    drop(next); // crash after publishing, before command ACK
    let retry = commands
        .receive(WRITERS, "c", Duration::ZERO)
        .await?
        .ok_or("missing retry")?;
    let same = submit(db, &retry.message).await?;
    assert_eq!(same, receipt);
    notices.publish(&same).await?;
    retry.acknowledge().await?;
    assert!(commands
        .receive(WRITERS, "c", Duration::ZERO)
        .await?
        .is_none());

    // An unavailable projection cannot consume the notice. A second worker
    // repairs the corrupt backend record before redelivery.
    view.0
        .insert_one(doc! {"_id":&id,"revision":"corrupt"})
        .await?;
    assert!(view.get::<Value>(&id, 1).await.is_err());
    let failed = notices
        .receive(READERS, "a", TAKEOVER)
        .await?
        .ok_or("missing notice")?;
    assert!(rebuild(db, &view, &failed.message).await.is_err());
    drop(failed);
    view.0
        .delete_one(doc! {"_id":&id,"revision":"corrupt"})
        .await?;
    for _ in 0..2 {
        let notice = notices
            .receive(READERS, "b", Duration::ZERO)
            .await?
            .ok_or("missing notice")?;
        assert_eq!(rebuild(db, &view, &notice.message).await?, 1);
        notice.acknowledge().await?;
    }
    assert!(notices
        .receive(READERS, "b", Duration::ZERO)
        .await?
        .is_none());
    assert_eq!(
        view.get::<Value>(&id, 1).await?,
        QueryResult::Ready {
            revision: 1,
            value: json!({"active":true})
        }
    );
    let withdrawn = submit(db, &withdrawal(&booking)).await?; // missed notice
    assert_eq!(
        view.get::<Value>(&id, 2).await?,
        QueryResult::Behind { revision: 1 }
    );
    assert_eq!(rebuild(db, &view, &withdrawn).await?, 2);
    view.put(&id, 1, json!({"active":true})).await?; // late projector
    assert_eq!(
        view.get::<Value>(&id, 2).await?,
        QueryResult::Ready {
            revision: 2,
            value: json!({"active":false})
        }
    );

    // A predecessor is missing. Its dependent command must stay pending
    // while two independent keys are assigned to different live instances.
    let late = reservation(4);
    Queue.enqueue(&commands, &withdrawal(&late)).await?;
    let gap = commands
        .receive(WRITERS, "a", TAKEOVER)
        .await?
        .ok_or("missing command")?;
    assert!(submit(db, &gap.message)
        .await
        .unwrap_err()
        .is::<MissingPredecessor>());
    drop(gap);
    Queue.enqueue(&commands, &late).await?;
    Queue.enqueue(&commands, &reservation(5)).await?;
    let start = Instant::now();
    tokio::time::timeout(TAKEOVER, async {
        tokio::try_join!(
            worker(db, &commands, notices.clone(), "a"),
            worker(db, &commands, notices.clone(), "b")
        )
    })
    .await??;
    eprintln!(
        "workers=2 max_in_flight=1 takeover={TAKEOVER:?} commit_to_ack_batch={:?}",
        start.elapsed()
    );
    let retry = commands
        .receive(WRITERS, "c", Duration::ZERO)
        .await?
        .ok_or("gap disappeared")?;
    let fixed = submit(db, &retry.message).await?;
    assert_eq!(fixed.revision, 2);
    notices.publish(&fixed).await?;
    retry.acknowledge().await?;
    for _ in 0..3 {
        let notice = notices
            .receive(READERS, "a", TAKEOVER)
            .await?
            .ok_or("missing notice")?;
        rebuild(db, &view, &notice.message).await?;
        notice.acknowledge().await?;
    }
    assert_eq!(
        view.get::<Value>(&late.key.stream(), 2).await?,
        QueryResult::Ready {
            revision: 2,
            value: json!({"active":false})
        }
    );
    Ok(())
}

async fn exclusive(db: &Database) -> StoreResult<()> {
    let claim = || ExclusiveJob::PauseWritesOnLostOwnership {
        lease_ms: NonZeroU32::new(30_000).unwrap(),
    };
    let key = reservation(6).key.stream();
    let table = "ownership";
    let first = claim()
        .acquire(db, table, &key)
        .await?
        .ok_or("claim failed")?;
    assert!(claim().acquire(db, table, &key).await?.is_none());
    assert!(first.renew().await?);
    // Simulate lease expiry without waiting or changing a shared clock.
    let rows = db.collection::<Document>(table);
    rows.update_one(
        doc! {"_id":&key},
        doc! {"$set":{"expires":DateTime::from_millis(0)}},
    )
    .await?;
    let result = doc! {"seats":2};
    assert!(!first.publish(result.clone()).await?);
    assert!(!first.renew().await?);
    let (contender, rival) = tokio::try_join!(
        claim().acquire(db, table, &key),
        claim().acquire(db, table, &key)
    )?;
    assert_ne!(contender.is_some(), rival.is_some());
    let second = contender.or(rival).ok_or("takeover failed")?;
    assert!(!first.release().await?);
    assert!(!first.publish(result.clone()).await?);
    assert!(second.release().await?);
    let third = claim()
        .acquire(db, table, &key)
        .await?
        .ok_or("reclaim failed")?;
    assert!(third.publish(result.clone()).await?);
    assert!(!first.publish(doc! {"seats":3}).await?);
    assert!(!third.publish(doc! {"seats":4}).await?);
    assert!(claim().acquire(db, table, &key).await?.is_none());
    let row = rows
        .find_one(doc! {"_id":&key})
        .await?
        .ok_or("missing result")?;
    assert_eq!(row.get_document("result")?, &result);
    assert_eq!(row.get_i64("generation")?, 3);
    Ok(())
}

async fn single_writer(db: &Database, url: &str, name: &str) -> StoreResult<()> {
    let booking = reservation(7);
    let id = booking.key.stream();
    let journal = Journal::mongo(db, &id)?;
    let view = MongoProjection(db.collection("summary"));
    let fifo = Arc::new(RedisQueue::connect(url, name, 0).await?);
    // Model the old owner in its own runtime. Joining it after flush also
    // terminates its background writer before the new owner opens the FIFO.
    let old_fifo = fifo.clone();
    let old_journal = journal.clone();
    let request = booking.clone();
    let queued = tokio::task::spawn_blocking(move || {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?
            .block_on(async move {
                let mut writer = Entity::<Ledger>::write_behind_with_queue(
                    old_journal,
                    NonZeroUsize::MIN,
                    false,
                    old_fifo,
                )
                .await?;
                let queued = writer
                    .execute(|_| Ok::<_, Decision>(request.clone()))
                    .await?;
                // This only acknowledges the FIFO. Stop ingress before draining it.
                writer.flush().await?;
                StoreResult::Ok(queued)
            })
    })
    .await??;
    assert_eq!(Arc::strong_count(&fifo), 1);
    let (restored, _) = journal.restore::<Ledger>().await?;
    assert_eq!(restored.revision, queued);
    assert_eq!(view.get::<Value>(&id, queued).await?, QueryResult::Missing);
    let next =
        Entity::<Ledger>::write_behind_with_queue(journal, NonZeroUsize::MIN, false, fifo).await?;
    next.flush().await?;
    drop(next);
    let confirmed = Notice {
        key: booking.key,
        revision: restored.revision,
    };
    assert_eq!(rebuild(db, &view, &confirmed).await?, queued);
    Ok(())
}

// Keep the synchronous writer in service until the dedicated broker is ready.
// Never downgrade TLS to make a managed instance work with a URL-only API.
fn broker(url: Option<&str>, private_ca: bool) -> StoreResult<redis::Client> {
    let url = url.ok_or("missing Redis URL, keep synchronous writes")?;
    if private_ca {
        return Err("RedisStream v0.7 requires URL trust, keep synchronous writes".into());
    }
    let client = redis::Client::open(url).map_err(|_| "invalid broker address")?;
    if matches!(
        client.get_connection_info().addr(),
        redis::ConnectionAddr::TcpTls { insecure: true, .. }
    ) {
        return Err("TLS verification required".into());
    }
    Ok(client)
}

async fn preflight(conn: &mut redis::aio::MultiplexedConnection) -> StoreResult<()> {
    let settings: std::collections::HashMap<String, String> = redis::cmd("CONFIG")
        .arg("GET")
        .arg("appendonly")
        .arg("maxmemory-policy")
        .query_async(conn)
        .await?;
    if settings.get("appendonly").map(String::as_str) != Some("yes")
        || settings.get("maxmemory-policy").map(String::as_str) != Some("noeviction")
    {
        return Err("unverified persistence or eviction, keep synchronous writes".into());
    }
    let (local, _): (u64, u64) = redis::cmd("WAITAOF")
        .arg(1)
        .arg(0)
        .arg(1000)
        .query_async(conn)
        .await?;
    if local != 1 {
        return Err("unconfirmed local persistence".into());
    }
    Ok(())
}

// Simulate one route switching writers. No old calls are in flight when
// admission opens. Before rollback, close admission and drain BOTH groups.
async fn handoff(db: &Database, url: &str, keys: &[String; 4]) -> StoreResult<()> {
    let request = reservation(8);
    assert!(broker(None, false).is_err());
    let original = submit(db, &request).await?;
    let commands = RedisStream::<Command>::connect(url, &keys[0]).await?;
    let notices = Arc::new(RedisStream::<Notice>::connect(url, &keys[1]).await?);
    let accepted = QueuedCommand::AcceptRedeliveryAndDelayedVisibility
        .enqueue(&commands, &request)
        .await?;
    assert_eq!(accepted.key, original.key);
    worker(db, &commands, notices.clone(), "handoff").await?;
    let notice = notices
        .receive(READERS, "handoff", TAKEOVER)
        .await?
        .ok_or("missing delivery")?;
    assert_eq!(notice.message, original);
    let view = MongoProjection(db.collection("summary"));
    assert_eq!(rebuild(db, &view, &notice.message).await?, 1);
    notice.acknowledge().await?;
    // Zero idle is safe only here, after every old consumer has exited.
    assert!(commands
        .receive(WRITERS, "drain", Duration::ZERO)
        .await?
        .is_none());
    assert!(notices
        .receive(READERS, "drain", Duration::ZERO)
        .await?
        .is_none());
    assert_eq!(submit(db, &request).await?, original);
    let (state, _) = Journal::mongo(db, &request.key.stream())?
        .restore::<Ledger>()
        .await?;
    assert_eq!(state.revision, 1);
    println!(
        "handoff accepted={} committed={} rollback={} pending=0",
        accepted.message_id, original.revision, state.revision
    );
    Ok(())
}

#[test]
fn reject_unsupported_brokers_before_connecting() {
    assert!(broker(None, false).is_err());
    assert!(broker(Some("rediss://localhost:6379/"), true).is_err());
    assert!(broker(Some("rediss://localhost:6379/#insecure"), false).is_err());
}

async fn exercise() -> StoreResult<()> {
    let url = std::env::var("TEST_REDIS_URL")?;
    let client = broker(Some(&url), std::env::var_os("TEST_REDIS_CA_FILE").is_some())?;
    let mut conn = client.get_multiplexed_async_connection().await?;
    preflight(&mut conn).await?;
    let db = Client::with_uri_str(std::env::var("TEST_MONGODB_URI")?)
        .await?
        .database(&format!("rt_cmd_{}", ObjectId::new().to_hex()));
    let name = db.name();
    let fifo = format!("chrono:write-queue:v1:{name}");
    let keys = [
        format!("{name}:commands"),
        format!("{name}:notices"),
        fifo.clone(),
        format!("chrono:confirm:{fifo}"),
    ];
    let result = async {
        synchronous(&db).await?;
        queued(&db, &url, &keys).await?;
        handoff(&db, &url, &keys).await?;
        exclusive(&db).await?;
        single_writer(&db, &url, name).await
    }
    .await;
    let removed = redis::cmd("DEL")
        .arg(&keys)
        .query_async::<u64>(&mut conn)
        .await;
    let dropped = db.drop().await;
    result?;
    removed?;
    dropped?;
    Ok(())
}

#[cfg(not(test))]
#[tokio::main]
async fn main() -> StoreResult<()> {
    exercise().await
}

#[tokio::test]
#[ignore = "needs isolated TEST_MONGODB_URI and Redis 7.2+ with AOF at TEST_REDIS_URL"]
async fn reservation_with_interruptions() -> StoreResult<()> {
    exercise().await
}

#[test]
fn a_retry_is_not_a_second_transition() {
    use chrono_app_runtime::command_policy::decide;
    use Decision::*;
    assert_eq!(decide(0, 0, None), Append);
    assert_eq!(decide(2, 0, Some((1, true))), Replay(1));
    assert_eq!(decide(2, 0, Some((1, false))), Conflict);
    assert_eq!(decide(2, 1, Some((1, true))), Conflict);
    assert_eq!(decide(2, 1, None), Conflict);
    assert_eq!(decide(0, 1, None), MissingPredecessor);
    assert_eq!(decide(0, -1, None), Conflict);
    assert_eq!(decide(i64::MAX, i64::MAX, None), Conflict);
    assert_eq!(decide(2, 2, Some((3, true))), Conflict);
}

#[cfg(all(test, not(debug_assertions)))]
#[path = "commands/faults.rs"]
mod faults;

#[cfg(all(test, not(debug_assertions)))]
#[path = "commands/load.rs"]
mod load;
