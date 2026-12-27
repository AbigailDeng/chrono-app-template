// The test client observes the public HTTP and database boundaries.
// Neither the listener nor the worker contains a fault switch.
use mongodb::{
    event::{command::CommandEvent, EventHandler},
    options::ClientOptions,
};
use redis::{aio::MultiplexedConnection, streams::StreamPendingCountReply};
use std::{env, net::SocketAddr};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    sync::{oneshot, watch},
};

async fn request(addr: SocketAddr, route: &str, expected: u16) -> StoreResult<Value> {
    let mut conn = TcpStream::connect(addr).await?;
    let line = format!("{route} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n");
    conn.write_all(line.as_bytes()).await?;
    let mut response = String::new();
    conn.read_to_string(&mut response).await?;
    let (headers, body) = response
        .split_once("\r\n\r\n")
        .ok_or("invalid HTTP response")?;
    assert!(
        headers.starts_with(&format!("HTTP/1.1 {expected} ")),
        "{response}"
    );
    println!("{route} -> {expected} {body}");
    if expected == 400 {
        return Ok(Value::Null);
    }
    Ok(serde_json::from_str(body)?)
}

async fn session(labels: Labels, client: impl AsyncFnOnce(SocketAddr) -> WorkResult) -> WorkResult {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let addr = listener.local_addr()?;
    let (routes, running) = start(labels).await?;
    let (stop, shutdown) = oneshot::channel::<()>();
    let server = host::serve(listener, routes, running, async move {
        let _ = shutdown.await;
        Ok(())
    });
    let driver = async move {
        let result = client(addr).await;
        drop(stop);
        result
    };
    let (served, checked) = tokio::join!(server, driver);
    served?;
    checked?;
    assert!(TcpStream::connect(addr).await.is_err());
    Ok(())
}

async fn pending(
    connection: &mut MultiplexedConnection,
    key: &str,
) -> StoreResult<StreamPendingCountReply> {
    Ok(redis::cmd("XPENDING")
        .arg(key)
        .arg(GROUP)
        .arg("-")
        .arg("+")
        .arg(8)
        .query_async(connection)
        .await?)
}

// Observe command completions from the client under test, without status polling.
// Only the verifier's own workflow writes can change this private test database.
fn observe(options: &mut ClientOptions) -> watch::Receiver<String> {
    let (tx, rx) = watch::channel(String::new());
    options.command_event_handler = Some(EventHandler::callback(move |event| {
        let CommandEvent::Succeeded(event) = event else {
            return;
        };
        if event.command_name == "insert" && matches!(event.reply.get_i32("n"), Ok(1)) {
            tx.send_replace("printed".into());
        }
        if let Ok(row) = event.reply.get_document("value") {
            if let (Ok(id), Ok(phase)) = (row.get_document("_id"), row.get_str("phase")) {
                if let Ok(key) = id.get_str("key") {
                    tx.send_replace(format!("{key}/{phase}"));
                }
            }
        }
    }));
    rx
}

async fn recovery(
    db: Database,
    url: String,
    mut conn: MultiplexedConnection,
    mut events: watch::Receiver<String>,
) -> WorkResult {
    let labels = Labels::connect(&db, "warehouse", &url, false).await?;
    let stream = labels.stream.clone();
    let printer = labels.printer.clone();

    // Printing succeeds but its result cannot be committed. Reject the write
    // only in the isolated database, then restore acceptance on restart.
    db.run_command(doc! {"collMod":"workflow_v1","validator":{"$nor":[
        {"_id.key":"41"}, {"_id.key":"42","phase":"Completed"}
    ]}})
    .await?;
    let mut first = Value::Null;
    session(labels, async |addr| {
        request(addr, "POST /labels/0", 400).await?;
        let failed = request(addr, "POST /labels/41", 503).await?;
        assert_eq!(failed, json!({"admission":"Rejected"}));
        let empty: u64 = redis::cmd("XLEN")
            .arg(&stream)
            .query_async(&mut conn)
            .await?;
        assert_eq!(empty, 0);
        first = request(addr, "POST /labels/42", 202).await?;
        assert_eq!(first["shipment"], 42);
        assert!(!first["message_id"].as_str().unwrap().is_empty());
        events.wait_for(|e| e == "printed").await?;
        assert_eq!(
            request(addr, "GET /labels/42", 200).await?,
            json!({"phase":"Unknown"})
        );
        Ok(())
    })
    .await?;
    let interrupted = pending(&mut conn, &stream).await?;
    assert_eq!(interrupted.ids.len(), 1);
    assert_eq!(interrupted.ids[0].id, first["message_id"]);
    println!("interrupted pending={}", interrupted.ids.len());
    let printed = printer.find_one(doc! {"shipment":"42"}).await?.unwrap();
    let receipt = printed.get_object_id("_id")?.to_hex();
    db.run_command(doc! {"collMod":"workflow_v1","validator":{}})
        .await?;
    db.run_command(doc! {"collMod":"printer","validator":{"shipment":{"$ne":"44"}}})
        .await?;

    let replacement = Labels::connect(&db, "warehouse", &url, false).await?;
    let mut progress = replacement.workflow.progress("42").await?;
    assert_eq!(progress.phase, Phase::Unknown);
    progress.input_ref = "different-plan".into();
    assert!(matches!(
        lookup(&printer, &progress).await,
        Evidence::Observed(Effect::Unknown)
    ));
    session(replacement, async |addr| {
        // No new request or wake-up until the idle group has reclaimed the job.
        events.wait_for(|e| e == "42/Completed").await?;
        let done = json!({"phase":"Completed", "receipt":receipt});
        assert_eq!(request(addr, "GET /labels/42", 200).await?, done);
        let retry = request(addr, "POST /labels/42", 202).await?;
        assert_ne!(retry["message_id"], first["message_id"]);
        assert!(!retry["message_id"].as_str().unwrap().is_empty());

        // Disconnect before receiving the admission receipt. A genuine queue
        // delivery must still complete, without a second HTTP submission.
        let mut client = TcpStream::connect(addr).await?;
        client
            .write_all(b"POST /labels/43 HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")
            .await?;
        let mut prefix = [0; 1];
        client.read_exact(&mut prefix).await?;
        drop(client);
        events.wait_for(|e| e == "43/Completed").await?;
        let lost = request(addr, "GET /labels/43", 200).await?;
        let printed = printer.find_one(doc! {"shipment":"43"}).await?.unwrap();
        assert_eq!(
            lost,
            json!({"phase":"Completed","receipt":printed.get_object_id("_id")?.to_hex()})
        );
        assert_eq!(request(addr, "GET /labels/42", 200).await?, done);

        request(addr, "POST /labels/44", 202).await?;
        events.wait_for(|e| e == "44/Exhausted").await?;
        assert_eq!(
            request(addr, "GET /labels/44", 200).await?,
            json!({"phase":"Exhausted"})
        );
        Ok(())
    })
    .await?;
    let unacked = pending(&mut conn, &stream).await?.ids.len();
    let prints = printer.count_documents(doc! {"shipment":"42"}).await?;
    assert_eq!(unacked, 0);
    assert_eq!(prints, 1);
    assert_eq!(printer.count_documents(doc! {"shipment":"43"}).await?, 1);
    assert_eq!(printer.count_documents(doc! {}).await?, 2);
    println!("shipment=42 labels={prints} pending={unacked}");
    Ok(())
}

// Inject broker failures at the handler boundary after registration. The normal
// startup path must decline an unsuitable broker before accepting HTTP traffic.
async fn admission(
    db: &Database,
    url: &str,
    test: &'static str,
    expected: AdmissionError,
) -> WorkResult {
    let labels = Arc::new(Labels::connect(db, test, url, false).await?);
    let mut conn = labels.broker.get_multiplexed_async_connection().await?;
    if test == "wrongtype" {
        redis::cmd("SET")
            .arg(&labels.stream)
            .arg("occupied")
            .query_async::<()>(&mut conn)
            .await?;
    }
    let stream = labels.stream.clone();
    let mut cleanup = conn.clone();
    let check = tokio::spawn(async move {
        assert!(labels.prepare().await.is_err());
        let kind = submit(Component(labels.clone()), Path(Shipment::MIN))
            .await
            .unwrap_err();
        assert_eq!(kind, expected);
        assert_eq!(labels.workflow.progress("1").await?.phase, Phase::Ready);
        if test == "wrongtype" {
            let original: String = redis::cmd("GET")
                .arg(&labels.stream)
                .query_async(&mut conn)
                .await?;
            assert_eq!(original, "occupied");
        } else {
            let count: u64 = redis::cmd("XLEN")
                .arg(&labels.stream)
                .query_async(&mut conn)
                .await?;
            assert_eq!(count, u64::from(kind == AdmissionError::Unknown));
            if count == 1 {
                let rows: redis::streams::StreamRangeReply = redis::cmd("XRANGE")
                    .arg(&labels.stream)
                    .arg("-")
                    .arg("+")
                    .arg("COUNT")
                    .arg(1)
                    .query_async(&mut conn)
                    .await?;
                let bytes: Vec<u8> = rows.ids[0].get("message").unwrap();
                assert_eq!(serde_json::from_slice::<Job>(&bytes)?.key, Shipment::MIN);
            }
            println!("broker={test} xlen={count}");
        }
        println!("broker={test} registration=Ready admission={kind:?}");
        WorkResult::Ok(())
    })
    .await;
    redis::cmd("DEL")
        .arg(&stream)
        .query_async::<u64>(&mut cleanup)
        .await?;
    check?
}

#[tokio::test]
#[ignore = "requires isolated TEST_MONGODB_URI and Redis 7.2+ with AOF at TEST_REDIS_URL"]
async fn application_job_recovery() -> WorkResult {
    let url = env::var("TEST_REDIS_URL")?;
    let mut opts = ClientOptions::parse(env::var("TEST_MONGODB_URI")?).await?;
    let events = observe(&mut opts);
    let db = mongodb::Client::with_options(opts)?
        .database(&format!("shipping_{}", ObjectId::new().to_hex()));
    let mut cleanup = redis::Client::open(url.as_str())?
        .get_multiplexed_async_connection()
        .await?;
    let test_db = db.clone();
    let test_conn = cleanup.clone();
    let run = async move {
        let db = test_db;
        assert!(Labels::connect(&db, "warehouse", &url, true).await.is_err());
        assert!(
            Labels::connect(&db, "warehouse", "rediss://localhost/#insecure", false)
                .await
                .is_err()
        );
        admission(&db, &url, "wrongtype", AdmissionError::Rejected).await?;
        for (variable, test, kind) in [
            ("TEST_REDIS_NO_AOF_URL", "no-aof", AdmissionError::Unknown),
            ("TEST_REDIS_DENIED_URL", "denied", AdmissionError::Rejected),
        ] {
            if let Ok(broker) = env::var(variable) {
                admission(&db, &broker, test, kind).await?;
            }
        }
        recovery(db, url, test_conn, events).await
    };
    // Join even a panicking driver before deleting its private resources.
    let result = tokio::spawn(tokio::time::timeout(Duration::from_secs(40), run)).await;
    let deleted = redis::cmd("DEL")
        .arg(format!("{}:warehouse:labels", db.name()))
        .query_async::<u64>(&mut cleanup)
        .await;
    let dropped = db.drop().await;
    deleted?;
    dropped?;
    let completed = result?.map_err(|_| "shipping recovery timeout")?;
    completed?;
    drain_and_reconcile_unconfirmed_acknowledgements().await
}

// Lose access to the original stream between a durable print and XACK.
// RENAME keeps the exact pending entry and consumer group for recovery.
async fn interrupt_ack(
    labels: Arc<Labels>,
    mut conn: MultiplexedConnection,
    held: &str,
    during_stop: bool,
) -> WorkResult {
    use chrono_kameo_es::messaging::FailureKind;
    use tokio::sync::Notify;
    let gate = Arc::new(Notify::new());
    let stopping = Notify::new();
    let stop = Notify::new();
    let mut failures = vec![];
    let stream = labels.stream.clone();
    let worker = Consumer {
        group: GROUP,
        consumer: "interrupted",
        min_idle: IDLE,
        max_in_flight: NonZeroUsize::MIN,
    };
    let callback_done = Arc::new(Notify::new());
    let done = callback_done.clone();
    let before = pending(&mut conn, &stream).await?.ids.len();
    let losing = labels.queue.consume(
        worker,
        async {
            stop.notified().await;
            stopping.notify_one();
        },
        |job| {
            let labels = labels.clone();
            let gate = gate.clone();
            let done = done.clone();
            async move {
                deliver(labels, job).await?;
                done.notify_one();
                gate.notified().await;
                Ok(())
            }
        },
        |failure| failures.push(failure),
    );
    let interrupt = async {
        callback_done.notified().await;
        if during_stop {
            stop.notify_one();
            stopping.notified().await;
        }
        redis::cmd("RENAMENX")
            .arg(&stream)
            .arg(held)
            .query_async::<bool>(&mut conn)
            .await
            .map(|renamed| assert!(renamed))?;
        gate.notify_one();
        Ok::<_, chrono_app_runtime::summer::WorkError>(())
    };
    let (result, interrupted) = tokio::join!(losing, interrupt);
    interrupted?;
    assert_eq!(result.is_ok(), during_stop);
    assert_eq!(failures.len(), 1);
    assert!(matches!(failures[0].reason, FailureKind::Acknowledge));
    let retained = pending(&mut conn, held).await?;
    assert_eq!(retained.ids.len(), before + 1);
    assert!(retained.ids.iter().any(|row| row.id == failures[0].id));
    assert!(
        redis::cmd("RENAMENX")
            .arg(held)
            .arg(&stream)
            .query_async::<bool>(&mut conn)
            .await?
    );
    println!(
        "stopping={during_stop} ack=failed retained={} read_failure={}",
        retained.ids.len(),
        result.is_err()
    );
    Ok(())
}

async fn drain_and_reconcile_unconfirmed_acknowledgements() -> WorkResult {
    let url = env::var("TEST_REDIS_URL")?;
    let mut opts = ClientOptions::parse(env::var("TEST_MONGODB_URI")?).await?;
    let mut events = observe(&mut opts);
    let db = mongodb::Client::with_options(opts)?
        .database(&format!("drain_{}", ObjectId::new().to_hex()));
    let tenant = "batch";
    let mut conn = redis::Client::open(url.as_str())?
        .get_multiplexed_async_connection()
        .await?;
    let labels = Arc::new(Labels::connect(&db, tenant, &url, false).await?);
    let stream = labels.stream.clone();
    let held = format!("{stream}:retained");
    let keys = [stream.clone(), held.clone()];
    let mut cleanup = conn.clone();
    let test_db = db.clone();
    let run = async move {
        labels.prepare().await?;
        for key in 1..=32 {
            let (_, Json(receipt)) =
                submit(Component(labels.clone()), Path(Shipment::new(key).unwrap()))
                    .await
                    .map_err(|_| "admission failed")?;
            assert_eq!(receipt["shipment"], key);
        }
        for during_stop in [true, false] {
            interrupt_ack(labels.clone(), conn.clone(), &held, during_stop).await?;
        }
        // The replacement must respect the original nonzero idle threshold.
        tokio::time::sleep(IDLE).await;
        let start_at = std::time::Instant::now();
        let replacement = Labels::connect(&test_db, tenant, &url, false).await?;
        let (_, mut running) = start(replacement).await?;
        let ready = start_at.elapsed();
        events.wait_for(|e| e == "32/Completed").await?;
        let elapsed = start_at.elapsed();
        let stopping = std::time::Instant::now();
        running.shutdown().await?;
        let stopped = stopping.elapsed();
        assert_eq!(pending(&mut conn, &stream).await?.ids.len(), 0);
        assert_eq!(labels.printer.count_documents(doc! {}).await?, 32);
        assert_eq!(
            labels
                .printer
                .count_documents(doc! {"shipment":"1"})
                .await?,
            1
        );
        assert_eq!(
            labels
                .printer
                .count_documents(doc! {"shipment":"2"})
                .await?,
            1
        );
        for key in 1..=32 {
            assert_eq!(
                labels.workflow.progress(&key.to_string()).await?.phase,
                Phase::Completed
            );
        }
        println!(
            "backlog=32 effects=32 pending=0 ready_us={} completed_us={} stop_us={}",
            ready.as_micros(),
            elapsed.as_micros(),
            stopped.as_micros()
        );
        WorkResult::Ok(())
    };
    let result = tokio::spawn(tokio::time::timeout(Duration::from_secs(40), run)).await;
    let deleted = redis::cmd("DEL")
        .arg(&keys)
        .query_async::<u64>(&mut cleanup)
        .await;
    db.drop().await?;
    deleted?;
    result?.map_err(|_| "reclaim timeout")?
}
