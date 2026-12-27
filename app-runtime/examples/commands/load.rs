//! Run in isolation with --release --ignored --test-threads=1 --nocapture.
//! Round zero warms the service. Preserve the remaining raw samples. Each
//! "host" is an independently pooled client in one test process.
use super::*;
use redis::aio::MultiplexedConnection;
use std::sync::atomic::{AtomicUsize, Ordering};
use tokio::{sync::mpsc, task::JoinSet, time::interval};
use QueuedCommand::AcceptRedeliveryAndDelayedVisibility as Queue;

fn percentiles(mut micros: Vec<u128>) -> [u128; 3] {
    micros.sort_unstable();
    [50, 95, 99].map(|p| micros[(micros.len() * p).div_ceil(100) - 1])
}

async fn contention(
    hosts: &[Database],
    round: u32,
    mode: &'static str,
    first: u32,
) -> StoreResult<()> {
    let db = &hosts[0];
    let job = reservation(first);
    let key = job.key.stream();
    let claim = || ExclusiveJob::PauseWritesOnLostOwnership {
        lease_ms: NonZeroU32::new(30_000).unwrap(),
    };
    if mode == "lease" {
        let original = claim()
            .acquire(db, "jobs", &key)
            .await?
            .ok_or("no initial lease")?;
        assert!(original.release().await?);
    }
    let peak = Arc::new(AtomicUsize::new(0));
    let active = Arc::new(AtomicUsize::new(0));
    let start = Instant::now();
    let mut calls = JoinSet::new();
    let mut samples = Vec::new();
    let mut success = 0;
    for i in 0..12 {
        let host = hosts[i % hosts.len()].clone();
        let tenant = if matches!(mode, "hot" | "lease") {
            first
        } else {
            first + i as u32
        };
        let request = reservation(tenant);
        let active = active.clone();
        let peak = peak.clone();
        calls.spawn(async move {
            peak.fetch_max(active.fetch_add(1, Ordering::SeqCst) + 1, Ordering::SeqCst);
            let began = Instant::now();
            let ok = if mode == "lease" {
                // Time waiting for the conditional write. No client retries.
                claim()
                    .acquire(&host, "jobs", &request.key.stream())
                    .await?
                    .is_some()
            } else {
                submit(&host, &request).await?.revision == 1
            };
            active.fetch_sub(1, Ordering::SeqCst);
            StoreResult::Ok((ok, began.elapsed().as_micros()))
        });
        if mode == "stable" {
            let (ok, us) = calls.join_next().await.unwrap()??;
            success += usize::from(ok);
            samples.push(us);
        }
    }
    while let Some(sample) = calls.join_next().await {
        let (ok, us) = sample??;
        success += usize::from(ok);
        samples.push(us);
    }
    let elapsed = start.elapsed();
    assert_eq!(success, if mode == "lease" { 1 } else { 12 });
    if mode != "lease" {
        for offset in 0..if mode == "hot" { 1 } else { 12 } {
            let stream = reservation(first + offset).key.stream();
            let (state, _) = Journal::mongo(db, &stream)?.restore::<Ledger>().await?;
            assert_eq!(state.revision, 1);
        }
    }
    eprintln!("sync round={round} hosts={} mode={mode} ok={success}/12 peak={} elapsed_us={} attempts_per_s={:.2} p_us={:?} raw_us={samples:?}",
        hosts.len(), peak.load(Ordering::SeqCst), elapsed.as_micros(), 12.0/elapsed.as_secs_f64(), percentiles(samples.clone()));
    Ok(())
}

async fn resources(conn: &mut MultiplexedConnection, label: &str) -> StoreResult<()> {
    let info: String = redis::cmd("INFO").query_async(conn).await?;
    let fields = info
        .lines()
        .filter(|line| {
            matches!(
                line.split_once(':').map(|(field, _)| field),
                Some(
                    "used_cpu_sys"
                        | "used_cpu_user"
                        | "used_memory"
                        | "connected_clients"
                        | "aof_current_size"
                        | "aof_rewrites"
                )
            )
        })
        .collect::<Vec<_>>()
        .join(" ");
    eprintln!("redis {label} {fields}");
    Ok(())
}

// Transport-only validation groups retain the same payload in distinct PELs.
// They have no business side effects. No capacity settings are changed.
async fn storage(
    conn: &mut MultiplexedConnection,
    url: &str,
    key: &str,
    round: u32,
) -> StoreResult<()> {
    let stream = RedisStream::<Command>::connect(url, key).await?;
    for group in ["validation", "audit"] {
        assert!(stream.receive(group, "init", TAKEOVER).await?.is_none());
    }
    let mut held = Vec::new();
    for phase in ["empty", "unread", "pending", "both_pending", "acked"] {
        match phase {
            "unread" => {
                for i in 0..32 {
                    Queue.enqueue(&stream, &reservation(8000 + i)).await?;
                }
            }
            "pending" | "both_pending" => {
                let group = if phase == "pending" {
                    "validation"
                } else {
                    "audit"
                };
                for _ in 0..32 {
                    held.push(
                        stream
                            .receive(group, "store", TAKEOVER)
                            .await?
                            .ok_or("no delivery")?,
                    );
                }
            }
            "acked" => {
                for delivery in held.drain(..) {
                    delivery.acknowledge().await?;
                }
            }
            _ => {}
        }
        let usage: u64 = redis::cmd("MEMORY")
            .arg("USAGE")
            .arg(key)
            .arg("SAMPLES")
            .arg(0)
            .query_async(conn)
            .await?;
        let len: u64 = redis::cmd("XLEN").arg(key).query_async(conn).await?;
        assert_eq!(len, if phase == "empty" { 0 } else { 32 });
        resources(
            conn,
            &format!("storage round={round} phase={phase} len={len} bytes={usage}"),
        )
        .await?;
    }
    redis::cmd("DEL").arg(key).query_async::<u64>(conn).await?;
    Ok(())
}

// Stop consumption for 32 requests, then continue publishing at 20/s until
// catch-up or the fixed 192-arrival window ends. Capture end-to-end latency
// separately from publication, commit, notification, and projection costs.
async fn backlog(
    db: &Database,
    url: &str,
    round: u32,
    conn: &mut MultiplexedConnection,
) -> StoreResult<()> {
    let key = format!("{}:{round}:commands", db.name());
    let out = format!("{}:{round}:notices", db.name());
    let commands = RedisStream::<Command>::connect(url, &key).await?;
    let notices = RedisStream::<Notice>::connect(url, &out).await?;
    let view = MongoProjection(db.collection("summary"));
    let (published, mut arrivals) = mpsc::unbounded_channel();
    let caught = Notify::new();
    let mut clock = interval(Duration::from_millis(50));
    let origin = Instant::now();
    let produce = async {
        let mut published_count = 0;
        for index in 0..224 {
            tokio::select! {
                biased;
                _ = caught.notified() => break,
                _ = clock.tick() => {}
            }
            let request = reservation(10_000 + (round * 1000) + index);
            let at = Instant::now();
            let accepted = Queue.enqueue(&commands, &request).await?;
            published
                .send((at, at.elapsed(), accepted.key))
                .map_err(|_| "consumer disconnected")?;
            published_count += 1;
        }
        drop(published);
        StoreResult::Ok(published_count)
    };
    let drain = async {
        let mut waiting = std::collections::VecDeque::new();
        for _ in 0..32 {
            waiting.push_back(arrivals.recv().await.ok_or("not enough arrivals")?);
        }
        let started = Instant::now();
        let mut caught_at = None;
        let mut sustained = None;
        let mut prediction = None;
        let mut samples = Vec::new();
        while let Some((sent, enqueue, expected)) = match waiting.pop_front() {
            Some(item) => Some(item),
            None => arrivals.recv().await,
        } {
            let step = Instant::now();
            let delivery = commands
                .receive(WRITERS, "worker", TAKEOVER)
                .await?
                .ok_or("lost command")?;
            assert_eq!(delivery.message.key, expected);
            let committed = submit(db, &delivery.message).await?;
            let commit = step.elapsed();
            assert_eq!(committed.revision, 1);
            let step = Instant::now();
            notices.publish(&committed).await?;
            let publish = step.elapsed();
            delivery.acknowledge().await?;
            let step = Instant::now();
            let notice = notices
                .receive(READERS, "project", TAKEOVER)
                .await?
                .ok_or("lost notification")?;
            assert_eq!(notice.message, committed);
            assert_eq!(rebuild(db, &view, &notice.message).await?, 1);
            assert_eq!(
                view.get::<Value>(&expected.stream(), 1).await?,
                QueryResult::Ready {
                    revision: 1,
                    value: json!({"active":true})
                }
            );
            let visible = step.elapsed();
            let total = sent.elapsed();
            notice.acknowledge().await?;
            samples.push([enqueue, commit, publish, visible, total].map(|d| d.as_micros()));
            if samples.len() == 16 {
                let rate = 16.0 / started.elapsed().as_secs_f64();
                if rate > 20.0 {
                    prediction = Some(32.0 / (rate - 20.0));
                }
            }
            if !arrivals.is_closed() && caught_at.is_none() {
                let accepted = samples.len() + waiting.len() + arrivals.len();
                sustained = Some((started.elapsed(), accepted - 32, samples.len()));
            }
            if waiting.is_empty()
                && arrivals.is_empty()
                && !arrivals.is_closed()
                && caught_at.is_none()
            {
                caught_at = Some((started.elapsed(), samples.len()));
                caught.notify_one();
            }
        }
        let quantiles =
            [0, 1, 2, 3, 4].map(|i| percentiles(samples.iter().map(|row| row[i]).collect()));
        let (window, arrived, processed) = sustained.ok_or("insufficient recovery window")?;
        let new_rate = arrived as f64 / window.as_secs_f64();
        let drain_rate = processed as f64 / window.as_secs_f64();
        eprintln!("recovery round={round} paused_s={:.4} predicted_s={prediction:?} caught={caught_at:?} window_s={:.4} arrived={arrived} processed={processed} arrival_s={new_rate:.2} drain_s={drain_rate:.2} net_s={:.2} committed={} peak=1 p_us={quantiles:?} raw_us={samples:?}", started.duration_since(origin).as_secs_f64(),window.as_secs_f64(), drain_rate-new_rate, samples.len());
        StoreResult::Ok(samples.len())
    };
    let (sent, committed) = tokio::try_join!(produce, drain)?;
    assert_eq!(sent, committed);
    for (stream, group) in [(&key, WRITERS), (&out, READERS)] {
        let remaining: redis::streams::StreamPendingCountReply = redis::cmd("XPENDING")
            .arg(stream)
            .arg(group)
            .arg("-")
            .arg("+")
            .arg(1)
            .query_async(conn)
            .await?;
        assert!(remaining.ids.is_empty());
        assert_eq!(
            redis::cmd("XLEN")
                .arg(stream)
                .query_async::<usize>(conn)
                .await?,
            sent
        );
    }
    redis::cmd("DEL")
        .arg(key)
        .arg(out)
        .query_async::<u64>(conn)
        .await?;
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "TEST_MONGODB_URI and an exclusive TEST_REDIS_URL with AOF always, noeviction"]
async fn release_samples() -> StoreResult<()> {
    let url = std::env::var("TEST_REDIS_URL")?;
    let mongo = std::env::var("TEST_MONGODB_URI")?;
    let name = format!("rt_load_{}", ObjectId::new());
    let start = Instant::now();
    let mut conn = redis::Client::open(url.as_str())?
        .get_multiplexed_async_connection()
        .await?;
    let hosts = [
        Client::with_uri_str(&mongo).await?.database(&name),
        Client::with_uri_str(&mongo).await?.database(&name),
    ];
    resources(&mut conn, "idle").await?;
    submit(&hosts[0], &reservation(999)).await?;
    eprintln!(
        "db={name} cold_first_commit_us={}",
        start.elapsed().as_micros()
    );
    for round in 0..4 {
        for host_count in [1, 2] {
            for (index, mode) in ["stable", "burst", "hot", "lease"].into_iter().enumerate() {
                let first = (round * 1000) + (host_count as u32 * 100) + (index as u32 * 20);
                tokio::time::timeout(
                    TAKEOVER,
                    contention(&hosts[..host_count], round, mode, first),
                )
                .await??;
            }
        }
        storage(&mut conn, &url, &format!("{name}:{round}:usage"), round).await?;
        tokio::time::timeout(TAKEOVER, backlog(&hosts[0], &url, round, &mut conn)).await??;
    }
    resources(&mut conn, "final").await?;
    hosts[0].drop().await?;
    Ok(())
}
