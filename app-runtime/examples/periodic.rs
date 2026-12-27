//! Run explicitly with --features periodic --example periodic.
//! One actor per API replica. Shared publication also needs a durable ownership
//! check at the destination. This board serves one replica's latest view.
use axum::{http::StatusCode, routing::get, Router};
use chrono_app_runtime::periodic::{Audience, Completion, PeriodicSnapshot, PeriodicTradeoff};
use std::{
    error::Error,
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc,
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use summer::plugin::MutableComponentRegistry;
use summer_web::{extractor::Component, WebConfigurator};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    sync::{oneshot, Notify},
};

type Board = Arc<PeriodicSnapshot<u64>>;

async fn current(Component(board): Component<Board>) -> Result<String, StatusCode> {
    let view = board
        .read()
        .await
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    Ok(view.snapshot.value.to_string())
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn Error>> {
    let input = Arc::new(AtomicU64::new(7));
    let source = input.clone();
    let refreshing = Arc::new(Notify::new());
    let observed = refreshing.clone();
    let start = Instant::now();
    let board = Arc::new(PeriodicSnapshot::start(
        Duration::from_millis(250),
        PeriodicTradeoff::SkipIntermediateWithin(Duration::from_secs(1)),
        Audience::Always,
        || {
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_millis() as u64
        },
        move |_| {
            let revision = source.load(Ordering::SeqCst);
            if revision == 9 {
                observed.notify_one();
            }
            async move { Some((revision, revision)) }
        },
    )?);
    let result = tokio::time::timeout(
        Duration::from_secs(5),
        exercise(board.clone(), input, refreshing, start),
    )
    .await;
    board.shutdown().await;
    result??;
    println!("actor and HTTP server stopped");
    Ok(())
}

async fn exercise(
    board: Board,
    source: Arc<AtomicU64>,
    refreshing: Arc<Notify>,
    start: Instant,
) -> Result<(), Box<dyn Error>> {
    let app = summer::App::new()
        .use_config_str("[logger]\nformat = \"json\"\ntime_style = \"system\"")
        .add_component(board.clone())
        .add_router(Router::new().route("/board", get(current)))
        .add_plugin(summer_web::WebPlugin)
        .build()
        .await?;
    let routes = summer_web::finalize_router(&app, "");
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let address = listener.local_addr()?;
    let (stop, shutdown) = oneshot::channel::<()>();
    let server = async move {
        axum::serve(listener, routes)
            .with_graceful_shutdown(async move {
                let _ = shutdown.await;
            })
            .await
    };
    let run = async move {
        let mut events = board.subscribe().ok_or("actor unavailable")?;
        events
            .wait_for(|value| *value == Completion::Published(7))
            .await?;
        println!("initial=7 elapsed_ms={}", start.elapsed().as_millis());
        drop(events);
        source.store(9, Ordering::SeqCst);
        // Only observe completion after the unsubscribed actor has read version 9.
        refreshing.notified().await;
        let mut events = board.subscribe().ok_or("actor unavailable")?;
        events
            .wait_for(|value| *value == Completion::Published(9))
            .await?;
        println!(
            "background=9 requests=0 elapsed_ms={}",
            start.elapsed().as_millis()
        );
        let mut stream = TcpStream::connect(address).await?;
        stream
            .write_all(b"GET /board HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")
            .await?;
        let mut response = String::new();
        stream.read_to_string(&mut response).await?;
        drop(stop);
        if !response.starts_with("HTTP/1.1 200 ") || !response.ends_with("\r\n\r\n9") {
            return Err("first GET did not return the background publication".into());
        }
        println!("first_get=9 elapsed_ms={}", start.elapsed().as_millis());
        Ok::<_, Box<dyn Error>>(())
    };
    let (served, checked) = tokio::join!(server, run);
    served?;
    checked
}

#[test]
fn publishes_before_the_first_http_request() -> Result<(), Box<dyn Error>> {
    main()
}
