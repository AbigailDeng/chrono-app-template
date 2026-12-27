//! One immutable shipping label per shipment in a single demo tenant.
//! Use disposable TEST_MONGODB_URI and TEST_REDIS_URL (Redis 7.2+, AOF, no eviction).
//! In a service, derive the tenant from authentication and retain unresolved work.
use axum::{extract::Path, http::StatusCode, routing::post, Json, Router};
use chrono_app_runtime::{
    commands::{QueuedCommand, Request},
    workflow::{Effect, Evidence, Phase, Progress, RecoverableWorkflow, WorkflowTradeoff},
};
use chrono_kameo_es::{messaging::RedisStream, StoreResult};
use mongodb::{
    bson::{doc, oid::ObjectId, Document},
    Client, Collection, Database,
};
use serde::Serialize;
use serde_json::{json, Value};
use std::{
    net::SocketAddr,
    num::{NonZeroU16, NonZeroU32},
    sync::Arc,
    time::Duration,
};
use summer::plugin::MutableComponentRegistry;
use summer_web::{extractor::Component, WebConfigurator};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    sync::oneshot,
};

struct Labels {
    queue: RedisStream<Request<NonZeroU32, ()>>,
    workflow: RecoverableWorkflow,
}

async fn submit(
    Component(labels): Component<Arc<Labels>>,
    Path(shipment): Path<NonZeroU32>,
) -> Result<(StatusCode, Json<Value>), StatusCode> {
    // Register the immutable plan first. If enqueue loses its reply, resubmit
    // the same shipment. Only a delivery can start printing in this app.
    labels
        .workflow
        .register(
            &shipment.to_string(),
            &format!("label/v1/{shipment}"),
            NonZeroU16::MIN,
        )
        .await
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    let job = Request {
        key: shipment,
        expected_revision: 0,
        input: (),
    };
    let accepted = QueuedCommand::AcceptRedeliveryAndDelayedVisibility
        .enqueue(&labels.queue, &job)
        .await
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    Ok((
        StatusCode::ACCEPTED,
        Json(json!({
            "shipment": accepted.key, "message_id": accepted.message_id
        })),
    ))
}

#[derive(Serialize)]
#[serde(tag = "phase")]
enum LabelStatus {
    Ready,
    Unknown,
    Completed { receipt: String },
    Exhausted,
}

async fn status(
    Component(labels): Component<Arc<Labels>>,
    Path(shipment): Path<NonZeroU32>,
) -> Result<Json<LabelStatus>, StatusCode> {
    let progress = labels
        .workflow
        .progress(&shipment.to_string())
        .await
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    Ok(Json(match progress.phase {
        Phase::Ready => LabelStatus::Ready,
        Phase::Unknown => LabelStatus::Unknown,
        Phase::Completed => LabelStatus::Completed {
            receipt: progress
                .receipts
                .into_iter()
                .next()
                .ok_or(StatusCode::INTERNAL_SERVER_ERROR)?
                .reference,
        },
        Phase::Exhausted => LabelStatus::Exhausted,
    }))
}

// An independent collection stands in for a printer's log. Each send adds
// another row, so accidental reprints remain visible even after recovery.
fn label(p: &Progress) -> Document {
    doc! {
        "scope": &p.operation.scope, "shipment": &p.operation.key,
        "step": p.receipts.len() as i64, "input": &p.input_ref,
    }
}

const GROUP: &str = "label-workers";
const TIMEOUT_MS: u32 = 1000;

async fn work_once(
    labels: &Labels,
    printer: &Collection<Document>,
    worker: &str,
) -> StoreResult<()> {
    // In this isolated demo the previous worker has already stopped. Use a
    // measured nonzero idle threshold when consumers can overlap.
    let delivery = labels
        .queue
        .receive(GROUP, worker, Duration::ZERO)
        .await?
        .ok_or("expected a queued shipment")?;
    let progress = labels
        .workflow
        .drive(
            &delivery.message.key.to_string(),
            async |p| {
                if let Err(error) = printer.insert_one(label(p)).await {
                    eprintln!("printer write unconfirmed: {error}");
                }
                Effect::Unknown // Simulate losing the reply after printing.
            },
            async |p| {
                let result = match printer.find_one(label(p)).await {
                    Ok(Some(row)) => row
                        .get_object_id("_id")
                        .map(|id| Effect::Applied(id.to_hex()))
                        .unwrap_or(Effect::Unknown),
                    _ => Effect::Unknown,
                };
                Evidence::Observed(result)
            },
        )
        .await?;
    if progress.phase == Phase::Completed {
        delivery.acknowledge().await?;
    }
    Ok(())
}

async fn request(addr: SocketAddr, route: &str, expected: u16) -> StoreResult<Value> {
    let mut conn = TcpStream::connect(addr).await?;
    let line = format!("{route} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n");
    conn.write_all(line.as_bytes()).await?;
    let mut response = String::new();
    conn.read_to_string(&mut response).await?;
    let (headers, body) = response
        .split_once("\r\n\r\n")
        .ok_or("invalid HTTP response")?;
    if !headers.starts_with(&format!("HTTP/1.1 {expected} ")) {
        return Err(format!("{route} expected {expected}, got {response}").into());
    }
    println!("{route} -> {expected} {body}");
    if expected == 400 {
        return Ok(Value::Null);
    }
    Ok(serde_json::from_str(body)?)
}

async fn check(
    addr: SocketAddr,
    labels: &Labels,
    printer: Collection<Document>,
) -> StoreResult<()> {
    let post = "POST /labels/42";
    let get = "GET /labels/42";
    request(addr, "POST /labels/0", 400).await?;
    let accepted = request(addr, post, 202).await?;
    if request(addr, get, 200).await? != json!({"phase":"Ready"}) {
        return Err("expected a queue receipt and an unstarted job".into());
    }
    work_once(labels, &printer, "first").await?;
    if request(addr, get, 200).await? != json!({"phase":"Unknown"}) {
        return Err("lost printer reply must leave the outcome unknown".into());
    }

    let receipt = printer
        .find_one(doc! {"shipment":"42"})
        .await?
        .ok_or("missing printed label")?
        .get_object_id("_id")?
        .to_hex();
    // Allow the reserved attempt to expire once, then reclaim the pending job.
    tokio::time::sleep(Duration::from_millis(TIMEOUT_MS.into())).await;
    work_once(labels, &printer, "replacement").await?;
    let completed = json!({"phase":"Completed", "receipt":receipt});
    if request(addr, get, 200).await? != completed {
        return Err("recovery did not confirm the original label".into());
    }

    let duplicate = request(addr, post, 202).await?;
    for response in [&accepted, &duplicate] {
        if response["shipment"] != 42 || response["message_id"].as_str().is_none_or(str::is_empty) {
            return Err("expected the shipment and Redis message ID".into());
        }
    }
    work_once(labels, &printer, "replacement").await?;
    let printed = printer.count_documents(doc! {}).await?;
    if duplicate["message_id"] == accepted["message_id"]
        || request(addr, get, 200).await? != completed
        || printed != 1
        || labels
            .queue
            .receive(GROUP, "drain", Duration::ZERO)
            .await?
            .is_some()
    {
        return Err("duplicate request changed the result or left work outstanding".into());
    }
    println!("labels={printed} pending=0");
    Ok(())
}

async fn serve(db: &Database, url: &str, stream: &str) -> StoreResult<()> {
    let labels = Arc::new(Labels {
        queue: RedisStream::connect(url, stream).await?,
        workflow: RecoverableWorkflow::new(
            db,
            "shipping/demo",
            WorkflowTradeoff::PauseUntilReconciled {
                timeout_ms: NonZeroU32::new(TIMEOUT_MS).unwrap(),
                max_retries: 0,
            },
        )
        .await?,
    });
    let app = summer::App::new()
        .use_config_str("[logger]\nformat = \"json\"\ntime_style = \"system\"")
        .add_component(labels.clone())
        .add_router(Router::new().route("/labels/{shipment}", post(submit).get(status)))
        .add_plugin(summer_web::WebPlugin)
        .build()
        .await?;
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let addr = listener.local_addr()?;
    let (stop, shutdown) = oneshot::channel::<()>();
    let server = axum::serve(listener, summer_web::finalize_router(&app, ""))
        .with_graceful_shutdown(async move {
            let _ = shutdown.await;
        });
    let run = async move {
        let result = check(addr, &labels, db.collection("printer")).await;
        drop(stop);
        result
    };
    let (served, checked) = tokio::join!(server, run);
    served?;
    checked
}

async fn exercise() -> StoreResult<()> {
    let url = std::env::var("TEST_REDIS_URL")?;
    let redis = redis::Client::open(url.as_str()).map_err(|_| "invalid Redis URL")?;
    if std::env::var_os("TEST_REDIS_CA_FILE").is_some()
        || matches!(
            redis.get_connection_info().addr(),
            redis::ConnectionAddr::TcpTls { insecure: true, .. }
        )
    {
        return Err("RedisStream requires verified URL trust".into());
    }
    let mut cleanup = redis.get_multiplexed_async_connection().await?;
    let db = Client::with_uri_str(std::env::var("TEST_MONGODB_URI")?)
        .await?
        .database(&format!("shipping_{}", ObjectId::new().to_hex()));
    let stream = format!("{}:demo:labels", db.name());
    let result = tokio::time::timeout(Duration::from_secs(30), serve(&db, &url, &stream)).await;
    let removed = redis::cmd("DEL")
        .arg(&stream)
        .query_async::<u64>(&mut cleanup)
        .await;
    let dropped = db.drop().await;
    dropped?;
    let removed = removed?;
    result??;
    if removed != 1 {
        return Err("expected to remove one demo stream".into());
    }
    println!("HTTP stopped, demo stream and database removed");
    Ok(())
}

#[cfg(not(test))]
#[tokio::main(flavor = "current_thread")]
async fn main() -> StoreResult<()> {
    exercise().await
}

#[tokio::test]
#[ignore = "needs isolated TEST_MONGODB_URI and Redis 7.2+ with AOF at TEST_REDIS_URL"]
async fn application_job_recovery() -> StoreResult<()> {
    exercise().await
}
