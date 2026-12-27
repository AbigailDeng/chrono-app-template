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
