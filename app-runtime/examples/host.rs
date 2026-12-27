//! One listener and one signal per process. Both applications share this shutdown path.
use chrono_app_runtime::summer::{Running, WorkResult};
use std::future::{Future, IntoFuture};
use tokio::{
    net::TcpListener,
    sync::oneshot,
    time::{timeout, Duration},
};

pub async fn serve(
    listener: TcpListener,
    routes: axum::Router,
    mut running: Running,
    shutdown: impl Future<Output = std::io::Result<()>>,
) -> WorkResult {
    let (close, signal) = oneshot::channel::<()>();
    let server = axum::serve(listener, routes)
        .with_graceful_shutdown(async move {
            let _ = signal.await;
        })
        .into_future();
    tokio::pin!(server);
    let cause: WorkResult = tokio::select! {
        result = shutdown => result.map_err(Into::into),
        failure = running.failed() => Err(failure),
        result = &mut server => {
            running.shutdown().await?;
            result?;
            return Err("HTTP listener exited unexpectedly".into());
        }
    };
    drop(close);
    // Stop claiming new work while accepted requests and callbacks finish.
    let (drained, workers) = tokio::join!(
        timeout(Duration::from_secs(3), &mut server),
        running.shutdown()
    );
    let http: WorkResult = match drained {
        Ok(result) => result.map_err(Into::into),
        Err(_) => Err("HTTP drain timeout".into()),
    };
    let errors: Vec<_> = [cause, http, workers]
        .into_iter()
        .filter_map(Result::err)
        .map(|e| e.to_string())
        .collect();
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join(", ").into())
    }
}
