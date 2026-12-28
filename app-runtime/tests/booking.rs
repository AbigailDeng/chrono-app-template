//! Pair two isolated copies of one request. Only the queued copy has an admission time.
//! See booking.zh.md for recovery, service requirements and the scope of the timings.
#![cfg(feature = "commands")]

use chrono_app_runtime::commands::{
    Accepted, Committed, DurableCommand, History, QueuedCommand, Request,
};
use chrono_kameo_es::{
    messaging::RedisStream,
    projection::{MongoProjection, QueryResult},
    Aggregate, Journal, StoreResult,
};
use mongodb::{bson::oid::ObjectId, Client, Database};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    env,
    time::{Duration, Instant},
};

const IDLE: Duration = Duration::from_secs(30);

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
struct Key {
    tenant: u32,
    resource: u32,
    request: u32,
}

type Booking = Request<Key, u32>;

// Each sample has one independent two-seat reservation. The upstream exercise
// covers the two-event ledger, replays, withdrawals and interrupted handoffs.
#[derive(Default, Serialize, Deserialize)]
struct Seat(Option<Booking>);

impl Aggregate for Seat {
    type Event = Booking;

    fn apply(&mut self, event: Booking) -> StoreResult<()> {
        assert!(self.0.is_none());
        self.0 = Some(event);
        Ok(())
    }
}

struct Pair {
    db: Database,
    commands: RedisStream<Booking>,
    notices: RedisStream<Committed<Key>>,
    view: MongoProjection,
}

#[derive(Clone, Copy, Debug)]
enum Route {
    Direct,
    Queued,
}

#[derive(Default)]
struct Measurements {
    accepted: Vec<u128>,
    committed: Vec<u128>,
    visible: Vec<u128>,
}

impl Pair {
    async fn observe(
        &self,
        input: &Booking,
        route: Route,
        samples: &mut Measurements,
    ) -> StoreResult<()> {
        // Separate journals keep the second path from measuring replay of the first.
        let stream = format!("{route:?}/{}/{}", input.key.tenant, input.key.resource);
        let start = Instant::now();
        let delivery = if matches!(route, Route::Queued) {
            let receipt: Accepted<Key> = QueuedCommand::AcceptRedeliveryAndDelayedVisibility
                .enqueue(&self.commands, input)
                .await?;
            samples.accepted.push(start.elapsed().as_micros());
            assert_eq!(receipt.key, input.key);
            assert!(!receipt.message_id.is_empty());
            if input.key.resource == 4 {
                println!(
                    "key={:?} accepted={} commit=unknown",
                    receipt.key, receipt.message_id
                );
            }
            let job = self
                .commands
                .receive("writers", "writer", IDLE)
                .await?
                .ok_or("command missing")?;
            assert_eq!(job.message, *input);
            Some(job)
        } else {
            None
        };
        let request = delivery.as_ref().map_or(input, |job| &job.message);
        let journal = Journal::mongo(&self.db, &stream)?;
        let mut writer = DurableCommand::WaitForCommitOrReportUnknown.open::<Seat>(journal.clone());
        let saved = writer
            .commit(request, |seat, incoming| History {
                head: i64::from(seat.0.is_some()),
                previous: seat
                    .0
                    .as_ref()
                    .filter(|old| old.key == incoming.key)
                    .map(|old| (1, old == incoming)),
            })
            .await?;
        samples.committed.push(start.elapsed().as_micros());
        assert_eq!(saved.key, input.key);
        assert_eq!(saved.revision, 1);
        self.notices.publish(&saved).await?;
        if let Some(job) = delivery {
            job.acknowledge().await?;
        }

        let notice = self
            .notices
            .receive("readers", "projector", IDLE)
            .await?
            .ok_or("notice missing")?;
        assert_eq!(notice.message, saved);
        let min = notice.message.revision;
        if input.key.resource == 4 {
            assert_eq!(
                self.view.get::<Value>(&stream, min).await?,
                QueryResult::Missing
            );
            println!(
                "route={route:?} key={:?} committed={min} projection=Missing",
                saved.key
            );
        }
        journal
            .project_at_least::<Seat>(&self.view, &stream, min, |seat| json!({"booking": seat.0}))
            .await?;
        let visible = self.view.get::<Value>(&stream, min).await?;
        samples.visible.push(start.elapsed().as_micros());
        assert_eq!(
            visible,
            QueryResult::Ready {
                revision: min,
                value: json!({"booking": input})
            }
        );
        if input.key.resource == 4 {
            println!("route={route:?} ready={min} seats={}", input.input);
        }
        notice.acknowledge().await?;
        Ok(())
    }
}

async fn exercise(rounds: u32) -> StoreResult<()> {
    let url = env::var("TEST_REDIS_URL")?;
    let broker = redis::Client::open(url.as_str())?;
    if env::var_os("TEST_REDIS_CA_FILE").is_some()
        || matches!(
            broker.get_connection_info().addr(),
            redis::ConnectionAddr::TcpTls { insecure: true, .. }
        )
    {
        return Err("RedisStream requires URL trust and verified TLS for rediss".into());
    }
    let mut conn = broker.get_multiplexed_async_connection().await?;
    let settings: std::collections::HashMap<String, String> = redis::cmd("CONFIG")
        .arg("GET")
        .arg("appendonly")
        .arg("maxmemory-policy")
        .query_async(&mut conn)
        .await?;
    if settings.get("appendonly").map(String::as_str) != Some("yes")
        || settings.get("maxmemory-policy").map(String::as_str) != Some("noeviction")
    {
        return Err("requires AOF and noeviction".into());
    }
    let (synced, _): (u64, u64) = redis::cmd("WAITAOF")
        .arg(1)
        .arg(0)
        .arg(1_000)
        .query_async(&mut conn)
        .await?;
    if synced != 1 {
        return Err("local persistence unavailable".into());
    }
    let db = Client::with_uri_str(env::var("TEST_MONGODB_URI")?)
        .await?
        .database(&format!("booking_{}", ObjectId::new()));
    let keys = [
        format!("{}:1:commands", db.name()),
        format!("{}:1:notices", db.name()),
    ];
    let pair = Pair {
        db: db.clone(),
        commands: RedisStream::connect(&url, &keys[0]).await?,
        notices: RedisStream::connect(&url, &keys[1]).await?,
        view: MongoProjection(db.collection("summary")),
    };
    println!("run={}", db.name());
    // Keep cleanup outside the task so an assertion failure also releases the fixtures.
    let result = tokio::spawn(async move {
        for round in 0..=rounds {
            for route in [Route::Direct, Route::Queued] {
                let mut samples = Measurements::default();
                let start = Instant::now();
                for index in 0..if round == 0 { 1 } else { 128 } {
                    let booking = Request {
                        key: Key {
                            tenant: 1,
                            resource: 4 + round * 128 + index,
                            request: 1,
                        },
                        expected_revision: 0,
                        input: 2,
                    };
                    pair.observe(&booking, route, &mut samples).await?;
                }
                if round != 0 {
                    samples.report(round, route, start.elapsed());
                }
            }
        }
        assert!(pair
            .commands
            .receive("writers", "drain", Duration::ZERO)
            .await?
            .is_none());
        assert!(pair
            .notices
            .receive("readers", "drain", Duration::ZERO)
            .await?
            .is_none());
        StoreResult::Ok(())
    })
    .await;
    let removed = redis::cmd("DEL")
        .arg(&keys)
        .query_async::<u64>(&mut conn)
        .await;
    let dropped = db.drop().await;
    dropped?;
    let deleted = removed?;
    result??;
    assert_eq!(deleted, 2);
    println!("pending=0 removed_streams={deleted} dropped={}", db.name());
    Ok(())
}

impl Measurements {
    fn report(self, round: u32, route: Route, elapsed: Duration) {
        let n = self.visible.len();
        assert_eq!(self.committed.len(), n);
        assert_eq!(
            self.accepted.len(),
            if matches!(route, Route::Queued) { n } else { 0 }
        );
        println!(
            "round={round} route={route:?} n={n} elapsed_us={} ready_per_s={:.2}",
            elapsed.as_micros(),
            n as f64 / elapsed.as_secs_f64()
        );
        for (phase, mut values) in [
            ("accepted", self.accepted),
            ("committed", self.committed),
            ("ready", self.visible),
        ] {
            if !values.is_empty() {
                let raw = format!("{values:?}");
                values.sort_unstable();
                let p = [50, 95, 99].map(|q| values[(q * n).div_ceil(100) - 1]);
                println!("round={round} route={route:?} phase={phase} p_us={p:?} raw_us={raw}");
            }
        }
    }
}

#[tokio::test]
#[ignore = "isolated TEST_MONGODB_URI and Redis 7.2+ with AOF at TEST_REDIS_URL"]
async fn paired_receipts() -> StoreResult<()> {
    exercise(0).await
}

#[cfg(not(debug_assertions))]
#[tokio::test]
#[ignore = "release timings on isolated TEST_MONGODB_URI and TEST_REDIS_URL"]
async fn paired_latency() -> StoreResult<()> {
    exercise(3).await
}
