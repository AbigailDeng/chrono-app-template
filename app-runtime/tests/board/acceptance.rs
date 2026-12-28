use chrono_app_runtime::summer::WorkError;
use std::sync::atomic::{AtomicU64, Ordering};
use summer::plugin::ComponentRegistry;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
    sync::{oneshot, Notify},
    time::timeout,
};

#[tokio::test]
async fn publishes_before_the_first_http_request() -> WorkResult {
    timeout(Duration::from_secs(6), async {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let address = listener.local_addr()?;
        let input = Arc::new(AtomicU64::new(7));
        let observed = Arc::new(Notify::new());
        let source = input.clone();
        let loaded = observed.clone();
        let app = mount(move || {
            let revision = source.load(Ordering::SeqCst);
            if revision == 9 {
                loaded.notify_one();
            }
            async move { Some(revision) }
        })
        .await?;
        let view = app.try_get_component::<View>()?;
        assert!(view.get().is_none());
        let running = Running::start(&app, LIMIT, LIMIT).await?;
        let board = view.get().unwrap().upgrade().unwrap();
        assert_eq!(board.read().await.unwrap().snapshot.value, 7);
        let (stop, closing) = oneshot::channel();
        let routes = summer_web::finalize_router(&app, "");
        let server = host::serve(listener, routes, running, async {
            closing.await.map_err(std::io::Error::other)
        });
        let client = async {
            input.store(9, Ordering::SeqCst);
            observed.notified().await;
            // Subscribe only after the actor has loaded 9 without any subscribers.
            let mut events = board.subscribe().unwrap();
            events.wait_for(|c| *c == Completion::Published(9)).await?;
            drop(events);
            println!("background=9 requests=0");
            let mut stream = TcpStream::connect(address).await?;
            stream
                .write_all(b"GET /board HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")
                .await?;
            let mut response = String::new();
            stream.read_to_string(&mut response).await?;
            assert!(
                response.starts_with("HTTP/1.1 200 ") && response.ends_with("\r\n\r\n9"),
                "{response}"
            );
            println!("first_get=9");
            stop.send(()).unwrap();
            Ok::<_, WorkError>(())
        };
        let (served, checked) = tokio::join!(server, client);
        checked?;
        served?;
        assert!(TcpStream::connect(address).await.is_err());
        assert!(board.subscribe().is_none());
        assert!(matches!(
            board.read().await,
            Err(chrono_app_runtime::periodic::ReadError::Stopped)
        ));
        Ok(())
    })
    .await?
}

#[tokio::test]
async fn failed_initial_load_never_serves_a_cold_view() -> WorkResult {
    let app = mount(|| async { None }).await?;
    let failure = Running::start(&app, LIMIT, LIMIT).await.err().unwrap();
    assert!(failure.to_string().contains("initial load"), "{failure}");
    assert!(app.try_get_component::<View>()?.get().is_none());
    Ok(())
}

#[tokio::test]
async fn in_flight_request_finishes_after_worker_failure_stops_admission() -> WorkResult {
    timeout(Duration::from_secs(6), async {
        let app = mount(|| async { Some(7) }).await?;
        let running = Running::start(&app, LIMIT, LIMIT).await?;
        let board = app
            .try_get_component::<View>()?
            .get()
            .unwrap()
            .upgrade()
            .unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let addr = listener.local_addr()?;
        let entered = Arc::new(Notify::new());
        let release = Arc::new(Notify::new());
        let start = entered.clone();
        let end = release.clone();
        let routes = Router::new().route(
            "/",
            get(move || async move {
                start.notify_one();
                end.notified().await;
                "finished"
            }),
        );
        let (wait_for_signal, stopped_waiting) = oneshot::channel::<()>();
        let server = host::serve(listener, routes, running, async move {
            let _owner = wait_for_signal;
            std::future::pending().await
        });
        let client = async {
            let mut conn = TcpStream::connect(addr).await?;
            conn.write_all(b"GET / HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")
                .await?;
            entered.notified().await;
            board.shutdown().await;
            // A connection that raced with shutdown may finish the TCP handshake.
            // It must never run an additional handler after the listener closes.
            assert!(stopped_waiting.await.is_err());
            if let Ok(mut late) = TcpStream::connect(addr).await {
                let mut reply = Vec::new();
                if late
                    .write_all(b"GET / HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")
                    .await
                    .is_ok()
                {
                    let result =
                        timeout(Duration::from_secs(1), late.read_to_end(&mut reply)).await?;
                    assert!(result.is_err() || reply.is_empty(), "{reply:?}");
                }
            }
            release.notify_one();
            let mut body = String::new();
            conn.read_to_string(&mut body).await?;
            assert!(body.starts_with("HTTP/1.1 200 ") && body.ends_with("finished"));
            Ok::<_, WorkError>(())
        };
        let (stopped, response) = tokio::join!(server, client);
        response?;
        let err = stopped.unwrap_err().to_string();
        assert!(err.contains("board exited"), "{err}");
        assert!(TcpStream::connect(addr).await.is_err());
        Ok(())
    })
    .await?
}
