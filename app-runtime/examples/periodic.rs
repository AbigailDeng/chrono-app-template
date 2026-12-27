//! Per-replica board. Replace a file containing a nondecreasing u64 revision.
//! Only the latest complete view matters. Stop with Ctrl-C.
mod host;

use axum::{http::StatusCode, routing::get, Router};
use chrono_app_runtime::{
    periodic::{Audience, Completion, PeriodicSnapshot, PeriodicTradeoff},
    summer::{Running, RuntimePlugin, WorkResult},
};
use std::{
    future::Future,
    sync::{Arc, OnceLock, Weak},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use summer::{plugin::MutableComponentRegistry, App};
use summer_web::{extractor::Component, WebConfigurator};
use tokio::net::TcpListener;

const LIMIT: Duration = Duration::from_secs(3);
// The worker owns the actor. Keeping a Summer component alive must not keep
// the actor running after the supervisor has gone away.
type View = Arc<OnceLock<Weak<PeriodicSnapshot<u64>>>>;

async fn current(Component(view): Component<View>) -> Result<String, StatusCode> {
    let board = view
        .get()
        .and_then(Weak::upgrade)
        .ok_or(StatusCode::SERVICE_UNAVAILABLE)?;
    let reading = board
        .read()
        .await
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    Ok(reading.snapshot.value.to_string())
}

async fn mount<F>(
    load: impl Fn() -> F + Send + Sync + 'static,
) -> Result<Arc<App>, chrono_app_runtime::summer::WorkError>
where
    F: Future<Output = Option<u64>> + Send + 'static,
{
    let mut builder = App::new();
    builder
        .use_config_str("[logger]\nlevel = \"warn\"")
        .add_component(View::default())
        .add_router(Router::new().route("/board", get(current)))
        .add_plugin(summer_web::WebPlugin);
    RuntimePlugin::new()
        .task("board", move |view: View, worker| async move {
            let board = Arc::new(PeriodicSnapshot::start(
                Duration::from_millis(250),
                PeriodicTradeoff::SkipIntermediateWithin(Duration::from_secs(1)),
                Audience::Always,
                || {
                    SystemTime::now()
                        .duration_since(UNIX_EPOCH)
                        .unwrap_or_default()
                        .as_millis() as u64
                },
                move |_| {
                    let read = load();
                    async move { read.await.map(|revision| (revision, revision)) }
                },
            )?);
            let result: WorkResult = async {
                let mut events = board.subscribe().ok_or("board stopped during startup")?;
                let first = *events.wait_for(|c| *c != Completion::Waiting).await?;
                drop(events);
                let Completion::Published(_) = first else {
                    return Err("initial load failed: expected an unsigned revision".into());
                };
                view.set(Arc::downgrade(&board))
                    .map_err(|_| "board already running")?;
                tokio::select! {
                    _ = board.wait_for_shutdown() => Err("board exited".into()),
                    _ = worker.ready().cancelled() => Ok(()),
                }
            }
            .await;
            board.shutdown().await;
            result
        })
        .install(&mut builder)?;
    Ok(builder.build().await?)
}

#[cfg(not(test))]
#[tokio::main(flavor = "current_thread")]
async fn main() -> WorkResult {
    let file = std::env::var("BOARD_FILE")?;
    let port = std::env::var("BOARD_PORT")
        .unwrap_or_else(|_| "0".into())
        .parse::<u16>()?;
    let listener = TcpListener::bind(("127.0.0.1", port)).await?;
    let address = listener.local_addr()?;
    let app = mount(move || {
        let path = file.clone();
        async move {
            tokio::fs::read_to_string(path)
                .await
                .ok()?
                .trim()
                .parse()
                .ok()
        }
    })
    .await?;
    let running = Running::start(&app, LIMIT, LIMIT).await?;
    println!("GET http://{address}/board (BOARD_FILE, Ctrl-C to stop)");
    host::serve(
        listener,
        summer_web::finalize_router(&app, ""),
        running,
        tokio::signal::ctrl_c(),
    )
    .await
}

#[cfg(test)]
include!("../tests/board/acceptance.rs");
