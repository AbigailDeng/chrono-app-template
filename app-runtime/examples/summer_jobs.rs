//! A local label printer. The HTTP client may disconnect after submission.
//! Only a delivered command may print. An unknown result requires a lookup.
mod host;

use axum::{extract::Path, http::StatusCode, routing::post, Json, Router};
use chrono_app_runtime::{
    commands::{QueuedCommand, Request},
    summer::{Running, RuntimePlugin, WorkResult, Worker},
    workflow::{Effect, Evidence, Phase, Progress, RecoverableWorkflow, WorkflowTradeoff},
};
use chrono_kameo_es::{
    messaging::{Consumer, RedisStream},
    StoreResult,
};
use mongodb::{
    bson::{doc, oid::ObjectId, DateTime, Document},
    error::{ErrorKind, WriteFailure},
    Collection, Database,
};
use serde::Serialize;
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    num::{NonZeroU16, NonZeroU32, NonZeroUsize},
    sync::Arc,
    time::Duration,
};
use summer::plugin::MutableComponentRegistry;
use summer_web::{extractor::Component, WebConfigurator};

type Shipment = NonZeroU32;
type Job = Request<Shipment, ()>;
const GROUP: &str = "label-workers";
// One in-flight job per worker. Set this above processing and ACK latency
// on the target deployment. A late result can still be delivered again.
const IDLE: Duration = Duration::from_secs(5);

struct Labels {
    queue: RedisStream<Job>,
    workflow: RecoverableWorkflow,
    printer: Collection<Document>,
    broker: redis::Client,
    stream: String,
}

impl Labels {
    async fn connect(
        db: &Database,
        tenant: &str,
        url: &str,
        private_ca: bool,
    ) -> StoreResult<Self> {
        if tenant.is_empty()
            || tenant.len() > 64
            || !tenant
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        {
            return Err("LABEL_TENANT must be 1–64 ASCII letters, digits or hyphens".into());
        }
        let broker = redis::Client::open(url).map_err(|_| "invalid Redis URL")?;
        if private_ca
            || matches!(
                broker.get_connection_info().addr(),
                redis::ConnectionAddr::TcpTls { insecure: true, .. }
            )
        {
            return Err("RedisStream requires verified URL trust".into());
        }
        let stream = format!("{}:{tenant}:labels", db.name());
        let queue = RedisStream::connect(url, &stream).await?;
        let workflow = RecoverableWorkflow::new(
            db,
            &format!("shipping/{tenant}"),
            WorkflowTradeoff::PauseUntilReconciled {
                timeout_ms: NonZeroU32::new(1000).unwrap(),
                max_retries: 0,
            },
        )
        .await?;
        Ok(Self {
            queue,
            workflow,
            printer: db.collection("printer"),
            broker,
            stream,
        })
    }

    // Check the actual broker and group before admitting requests. RedisStream
    // owns the publisher and opens its own blocking reader in consume().
    async fn prepare(&self) -> WorkResult {
        let mut conn = self.broker.get_multiplexed_async_connection().await?;
        let options: HashMap<String, String> = redis::cmd("CONFIG")
            .arg("GET")
            .arg("appendonly")
            .arg("maxmemory-policy")
            .query_async(&mut conn)
            .await?;
        if options.get("appendonly").map(String::as_str) != Some("yes")
            || options.get("maxmemory-policy").map(String::as_str) != Some("noeviction")
        {
            return Err("Redis requires AOF and noeviction".into());
        }
        let created = redis::cmd("XGROUP")
            .arg("CREATE")
            .arg(&self.stream)
            .arg(GROUP)
            .arg("0")
            .arg("MKSTREAM")
            .query_async::<()>(&mut conn)
            .await;
        if let Err(error) = created {
            if error.code() != Some("BUSYGROUP") {
                return Err(error.into());
            }
        }
        redis::cmd("XPENDING")
            .arg(&self.stream)
            .arg(GROUP)
            .query_async::<redis::streams::StreamPendingReply>(&mut conn)
            .await?;
        let (local, _): (u64, u64) = redis::cmd("WAITAOF")
            .arg(1)
            .arg(0)
            .arg(3000)
            .query_async(&mut conn)
            .await?;
        if local != 1 {
            return Err("local Redis fsync not confirmed".into());
        }
        Ok(())
    }
}

#[derive(Serialize, Debug, PartialEq)]
#[serde(tag = "admission")]
enum AdmissionError {
    Rejected,
    Unknown,
}

impl axum::response::IntoResponse for AdmissionError {
    fn into_response(self) -> axum::response::Response {
        (StatusCode::SERVICE_UNAVAILABLE, Json(self)).into_response()
    }
}

async fn submit(
    Component(labels): Component<Arc<Labels>>,
    Path(shipment): Path<Shipment>,
) -> Result<(StatusCode, Json<Value>), AdmissionError> {
    // Registration alone never wakes a worker. A failed attempt does not
    // cancel an earlier submission of the same immutable label.
    labels
        .workflow
        .register(
            &shipment.to_string(),
            &format!("label/v1/{shipment}"),
            NonZeroU16::MIN,
        )
        .await
        .map_err(|_| AdmissionError::Rejected)?;
    let job = Request {
        key: shipment,
        expected_revision: 0,
        input: (),
    };
    let receipt = QueuedCommand::AcceptRedeliveryAndDelayedVisibility
        .enqueue(&labels.queue, &job)
        .await
        .map_err(|error| {
            // In the v0.7.0 publish pipeline index 0 is XADD, 1 is WAITAOF.
            // A failed durability barrier can leave a real message behind.
            let refused = error
                .downcast::<redis::RedisError>()
                .ok()
                .and_then(|err| err.into_server_errors())
                .is_some_and(|errors| {
                    errors.iter().any(|(index, e)| {
                        *index == 0
                            && matches!(e.code(), "OOM" | "WRONGTYPE" | "NOPERM" | "READONLY")
                    })
                });
            if refused {
                AdmissionError::Rejected
            } else {
                AdmissionError::Unknown
            }
        })?;
    Ok((
        StatusCode::ACCEPTED,
        Json(json!({
            "shipment": receipt.key, "message_id": receipt.message_id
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
    Path(shipment): Path<Shipment>,
) -> Result<Json<LabelStatus>, StatusCode> {
    let p = labels
        .workflow
        .progress(&shipment.to_string())
        .await
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    Ok(Json(match p.phase {
        Phase::Ready => LabelStatus::Ready,
        Phase::Unknown => LabelStatus::Unknown,
        Phase::Completed => LabelStatus::Completed {
            receipt: p
                .receipts
                .into_iter()
                .next()
                .ok_or(StatusCode::INTERNAL_SERVER_ERROR)?
                .reference,
        },
        Phase::Exhausted => LabelStatus::Exhausted,
    }))
}

// A printer's independent log. Each print creates a new row and receipt.
// The lookup is read-only and covers the exact scope, input and workflow step.
fn label(p: &Progress) -> Document {
    doc! {
        "scope": &p.operation.scope, "shipment": &p.operation.key,
        "step": p.receipts.len() as i64, "input": &p.input_ref,
    }
}

async fn print(printer: &Collection<Document>, p: &Progress) -> Effect {
    match printer.insert_one(label(p)).await {
        Ok(row) => row
            .inserted_id
            .as_object_id()
            .map(|id| Effect::Applied(id.to_hex()))
            .unwrap_or(Effect::Unknown),
        Err(error) => match &*error.kind {
            // A validation failure proves the printer rejected this row.
            ErrorKind::Write(WriteFailure::WriteError(e)) if e.code == 121 => {
                Effect::StoppedWithoutEffect {
                    retry_at: DateTime::from_millis(0),
                }
            }
            _ => Effect::Unknown,
        },
    }
}

async fn lookup(printer: &Collection<Document>, p: &Progress) -> Evidence {
    let receipt = printer
        .find_one(label(p))
        .await
        .ok()
        .flatten()
        .and_then(|row| row.get_object_id("_id").ok());
    Evidence::Observed(match receipt {
        Some(id) => Effect::Applied(id.to_hex()),
        None => Effect::Unknown,
    })
}

async fn deliver(labels: Arc<Labels>, job: Job) -> WorkResult {
    let progress = labels
        .workflow
        .drive(
            &job.key.to_string(),
            async |p| print(&labels.printer, p).await,
            async |p| lookup(&labels.printer, p).await,
        )
        .await?;
    match progress.phase {
        // Only a durable terminal decision permits a stream ACK.
        Phase::Completed | Phase::Exhausted => Ok(()),
        Phase::Ready | Phase::Unknown => Err("label unresolved".into()),
    }
}

async fn consume(labels: Arc<Labels>, worker: Worker) -> WorkResult {
    labels.prepare().await?;
    let instance = ObjectId::new().to_hex();
    let consumer = Consumer {
        group: GROUP,
        consumer: &instance,
        min_idle: IDLE,
        max_in_flight: NonZeroUsize::MIN,
    };
    labels
        .queue
        .consume(
            consumer,
            worker.ready().cancelled(),
            |job| deliver(labels.clone(), job),
            |failure| eprintln!("label delivery: {failure}"),
        )
        .await
}

async fn start(labels: Labels) -> StoreResult<(Router, Running)> {
    let mut builder = summer::App::new();
    builder
        .use_config_str("[logger]\nformat = \"json\"\ntime_style = \"system\"")
        .add_component(Arc::new(labels))
        .add_router(Router::new().route("/labels/{shipment}", post(submit).get(status)))
        .add_plugin(summer_web::WebPlugin);
    RuntimePlugin::new()
        .task("labels", consume)
        .install(&mut builder)?;
    let app = builder.build().await?;
    let routes = summer_web::finalize_router(&app, "");
    let running = Running::start(&app, Duration::from_secs(10), Duration::from_secs(10)).await?;
    Ok((routes, running))
}

#[cfg(not(test))]
#[tokio::main(flavor = "current_thread")]
async fn main() -> WorkResult {
    use std::env::{var, var_os};
    let port = var("LABEL_PORT").map_or(Ok(0), |s| s.parse::<u16>())?;
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", port)).await?;
    let addr = listener.local_addr()?;
    let db = mongodb::Client::with_uri_str(var("MONGODB_URI")?)
        .await?
        .database(&var("MONGODB_DATABASE")?);
    let labels = Labels::connect(
        &db,
        &var("LABEL_TENANT")?,
        &var("REDIS_URL")?,
        var_os("REDIS_CA_FILE").is_some(),
    )
    .await?;
    let (routes, running) = start(labels).await?;
    println!("MongoDB and Redis group ready. Stop with Ctrl+C.");
    println!("curl -i -X POST http://{addr}/labels/42  # 202 + message_id");
    println!("curl -i http://{addr}/labels/42  # phase, then Completed + receipt");
    host::serve(listener, routes, running, tokio::signal::ctrl_c()).await
}

#[cfg(test)]
include!("../tests/shipping/recovery.rs");
