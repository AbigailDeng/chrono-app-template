use super::{App, Response, State};
use crate::runtime_policy::{socket_step, SocketEvent, SocketStep};
use axum::extract::ws::{close_code, CloseFrame, Message as Frame, WebSocket, WebSocketUpgrade};
use futures_util::SinkExt;
use kameo::{
    actor::{ActorRef, Spawn},
    message::{Context, Message},
    Actor, Reply,
};
use std::time::Duration;
use tokio::{sync::watch, time};

#[derive(Actor)]
pub(super) struct Presence {
    connections: watch::Sender<usize>,
}

impl Presence {
    // verus-boundary fe092e8efac1e177b2adad11447c6f2110628945330d59d204299ff45fde4c31 Creates the watch channel with zero clients and spawns the Kameo actor.
    pub(super) fn start() -> ActorRef<Self> {
        Self::spawn(Self {
            connections: watch::Sender::new(0),
        })
    }

    // verus-boundary 4d1a55771e5ed9de23de3374df77c939a1d0c32e840d4201cf30f35dff497a4a Reads Tokio watch receiver_count and sends that observed value through send_replace.
    fn publish(&self) {
        self.connections
            .send_replace(self.connections.receiver_count());
    }
}

struct Join;
#[derive(Reply)]
struct Subscription(watch::Receiver<usize>);
struct Leave(Subscription);

impl Message<Join> for Presence {
    type Reply = Subscription;
    // verus-boundary 978a42bf730557e9d4c0286250b7e68925b35436c38f07b7a3142ce371f30f12 Subscribes the client to Tokio watch and publishes the channel's observed receiver count.
    async fn handle(&mut self, _: Join, _: &mut Context<Self, Self::Reply>) -> Self::Reply {
        let subscription = Subscription(self.connections.subscribe());
        self.publish();
        subscription
    }
}

impl Message<Leave> for Presence {
    type Reply = ();
    // verus-boundary 1767542a3c33e3b48973f78a28114302fa1a7f0926e2d5a50c64170a50303139 Drops the disconnected client's watch subscription before publishing the channel's actual receiver count.
    async fn handle(&mut self, leave: Leave, _: &mut Context<Self, Self::Reply>) {
        drop(leave.0);
        self.publish();
    }
}

const RESTART_HANDSHAKE: Duration = Duration::from_secs(2);

/// As Axum starts shutting down, notify registered sockets and wait for
/// their subscriptions to drop, allowing one extra second for actor cleanup.
// verus-boundary 559fc4f58c53173f6ef57f681a91135501ed7cb21040cbd63450dba7c73eaeb6 Notifies registered WebSocket upgrades and awaits receiver release with a Tokio timeout.
pub(super) async fn drain(shutdown: &watch::Sender<bool>) {
    shutdown.send_replace(true);
    if time::timeout(
        RESTART_HANDSHAKE + Duration::from_secs(1),
        shutdown.closed(),
    )
    .await
    .is_err()
    {
        summer::tracing::warn!(
            event = "presence_drain_timeout",
            remaining = shutdown.receiver_count(),
        );
    }
}

/// Send 1012 and read until the peer closes. The caller bounds both operations together.
// verus-boundary 4d7ad6317682427a71f0da69a56739a16578697f347ad483eb821179342ce491 Sends Axum's WebSocket restart close frame and consumes the peer's closing handshake.
async fn restart(socket: &mut WebSocket) -> Result<(), axum::Error> {
    let close = CloseFrame {
        code: close_code::RESTART,
        reason: "service restart".into(),
    };
    socket.send(Frame::Close(Some(close))).await?;
    while let Some(frame) = socket.recv().await {
        if matches!(frame?, Frame::Close(_)) {
            break;
        }
    }
    Ok(())
}

// verus-boundary 0b19a67bba1e94bed257a9dd825b08fd66a54cefde16bf253c782acbf507f54b Registers the Axum upgrade for shutdown and waits for Presence to release the subscription after streaming or restart.
pub(super) async fn upgrade(State(app): State<App>, upgrade: WebSocketUpgrade) -> Response {
    let actor = app.presence.clone();
    // Register before Axum detaches the upgraded connection from HTTP shutdown.
    let mut stopping = app.stream_shutdown.subscribe();
    upgrade
        .max_message_size(1024)
        .max_frame_size(1024)
        .on_upgrade(move |mut socket| async move {
            let mut subscription = None;
            tokio::select! {
                biased;
                _ = async { let _ = stopping.wait_for(|stop| *stop).await; } => {
                    let _ = time::timeout(RESTART_HANDSHAKE, restart(&mut socket)).await;
                }
                _ = async {
                    if let Ok(joined) = actor.ask(Join).await {
                        let count = &mut subscription.insert(joined).0;
                        stream(&mut socket, count).await;
                    }
                } => {}
            }
            if let Some(subscription) = subscription {
                let _ = actor.ask(Leave(subscription)).await;
            }
        })
}

// verus-boundary 3da078b11c41b7873f35834919e05f43217ccf60a3fc732259701f96faa37f43 Drives socket_step with Axum frames and timers, sends snapshots and heartbeats, and flushes peer close replies with a Tokio timeout.
async fn stream(socket: &mut WebSocket, count: &mut watch::Receiver<usize>) {
    let heartbeat = Duration::from_secs(25);
    let mut ticks = time::interval_at(time::Instant::now() + heartbeat, heartbeat);
    ticks.set_missed_tick_behavior(time::MissedTickBehavior::Delay);
    enum Input {
        Count(usize),
        Socket(SocketEvent),
    }
    let mut awaiting_pong = false;
    loop {
        let input = tokio::select! {
            changed = count.changed() => {
                if changed.is_err() { break; }
                Input::Count(*count.borrow_and_update())
            }
            frame = socket.recv() => Input::Socket(match frame {
                Some(Ok(Frame::Close(_))) => {
                    // Tungstenite queued the close reply while reading the frame.
                    let _ = time::timeout(heartbeat, socket.flush()).await;
                    break;
                }
                Some(Ok(Frame::Pong(_))) => SocketEvent::Pong,
                Some(Ok(Frame::Ping(_))) => SocketEvent::Ping,
                _ => SocketEvent::Other,
            }),
            _ = ticks.tick() => Input::Socket(SocketEvent::Tick),
        };
        let outgoing = match input {
            Input::Count(n) => {
                Frame::Text(serde_json::json!({ "connections": n }).to_string().into())
            }
            Input::Socket(event) => match socket_step(awaiting_pong, event) {
                SocketStep::Wait(pending) => {
                    awaiting_pong = pending;
                    continue;
                }
                SocketStep::Close => break,
                SocketStep::SendPing => {
                    awaiting_pong = true;
                    Frame::Ping(Default::default())
                }
            },
        };
        if !matches!(
            time::timeout(heartbeat, socket.send(outgoing)).await,
            Ok(Ok(()))
        ) {
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures_util::StreamExt;
    use serde_json::{json, Value};
    use tokio::{net::TcpListener, sync::oneshot, task::JoinHandle};
    use tokio_tungstenite::{
        connect_async,
        tungstenite::{protocol::frame::coding::CloseCode, Message},
        MaybeTlsStream, WebSocketStream,
    };

    type Client = WebSocketStream<MaybeTlsStream<tokio::net::TcpStream>>;

    async fn shutdown(app: &App) {
        drain(&app.stream_shutdown).await;
        app.presence.stop_gracefully().await.unwrap();
        app.presence.wait_for_shutdown().await;
    }

    async fn instance(stall_upgrade: bool) -> (String, oneshot::Sender<()>, JoinHandle<()>) {
        let config = json!({
            "name": "Studio", "permissionNamespace": "fixture", "layout": "focus", "theme": "nyx"
        });
        let app = crate::Application::new(config, &crate::Settings::new())
            .await
            .unwrap();
        let mut routes = crate::router(app.clone()).await.unwrap().route(
            "/slow",
            axum::routing::get(|| async {
                axum::body::Body::from_stream(futures_util::stream::pending::<
                    std::io::Result<String>,
                >())
            }),
        );
        if stall_upgrade {
            // Delay on_upgrade until drain reaches its deadline and Presence has stopped.
            let delayed = app.clone();
            routes = routes.layer(axum::middleware::map_response(move |response: Response| {
                let app = delayed.clone();
                async move {
                    shutdown(&app).await;
                    response
                }
            }));
        }
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!(
            "ws://{}/api/v1/live/connections",
            listener.local_addr().unwrap()
        );
        let (stop, stopped) = oneshot::channel();
        let server = tokio::spawn(async move {
            crate::serve(listener, routes, &app, async { stopped.await.unwrap() })
                .await
                .unwrap();
            if !stall_upgrade {
                app.presence.stop_gracefully().await.unwrap();
                app.presence.wait_for_shutdown().await;
            }
            assert_eq!(app.stream_shutdown.receiver_count(), 0);
        });
        (url, stop, server)
    }

    async fn snapshot(client: &mut Client, expected: usize) {
        let frame = client.next().await.unwrap().unwrap();
        let value: Value = serde_json::from_str(frame.to_text().unwrap()).unwrap();
        assert_eq!(value, json!({"connections": expected}));
    }

    async fn expect_restart(client: &mut Client) {
        assert!(matches!(
            client.next().await,
            Some(Ok(Message::Close(Some(frame)))) if frame.code == CloseCode::Restart
        ));
    }

    #[tokio::test]
    async fn restart_waits_for_the_client_reply_and_reconnect_uses_the_new_snapshot() {
        let (url, stop, server) = instance(false).await;
        time::timeout(Duration::from_secs(4), async {
            let (mut client, _) = connect_async(&url).await.unwrap();
            snapshot(&mut client, 1).await;
            stop.send(()).unwrap();
            expect_restart(&mut client).await;
            assert!(!server.is_finished());
            client.flush().await.unwrap();
            time::timeout(Duration::from_secs(1), server)
                .await
                .unwrap()
                .unwrap();

            let (url, stop, server) = instance(false).await;
            let (mut resident, _) = connect_async(&url).await.unwrap();
            snapshot(&mut resident, 1).await;
            let (mut reconnected, _) = connect_async(&url).await.unwrap();
            snapshot(&mut reconnected, 2).await;
            snapshot(&mut resident, 2).await;
            reconnected.close(None).await.unwrap();
            assert_eq!(
                reconnected.next().await.unwrap().unwrap(),
                Message::Close(None)
            );
            snapshot(&mut resident, 1).await;
            stop.send(()).unwrap();
            expect_restart(&mut resident).await;
            resident.flush().await.unwrap();
            server.await.unwrap();
        })
        .await
        .expect("restart or reconnect stalled");
    }

    #[tokio::test]
    async fn unfinished_http_does_not_delay_restart() {
        time::timeout(Duration::from_secs(3), async {
            let (url, stop, server) = instance(false).await;
            let (mut client, _) = connect_async(&url).await.unwrap();
            snapshot(&mut client, 1).await;
            let slow = url
                .replace("ws://", "http://")
                .replace("/api/v1/live/connections", "/slow");
            let response = reqwest::get(slow).await.unwrap();
            assert_eq!(response.status(), 200);
            stop.send(()).unwrap();
            expect_restart(&mut client).await;
            client.flush().await.unwrap();
            drop(response);
            server.await.unwrap();
        })
        .await
        .expect("HTTP drain blocked the WebSocket close");
    }

    #[tokio::test]
    async fn silent_client_releases_its_subscription_at_the_handshake_deadline() {
        let (url, stop, server) = instance(false).await;
        time::timeout(Duration::from_secs(4), async {
            let (mut client, _) = connect_async(&url).await.unwrap();
            snapshot(&mut client, 1).await;
            let started = time::Instant::now();
            stop.send(()).unwrap();
            expect_restart(&mut client).await;
            // Reading the close queues a reply. Leave it unflushed until the server exits.
            server.await.unwrap();
            assert!(started.elapsed() >= Duration::from_secs(2));
            drop(client);
        })
        .await
        .expect("silent client blocked shutdown");
    }

    #[tokio::test]
    async fn stalled_upgrade_receives_the_restart_even_after_drain_times_out() {
        let (url, stop, server) = instance(true).await;
        time::timeout(Duration::from_secs(5), async {
            let started = time::Instant::now();
            let (mut client, _) = connect_async(&url).await.unwrap();
            assert!(started.elapsed() >= Duration::from_secs(3));
            expect_restart(&mut client).await;
            client.flush().await.unwrap();
            assert!(client.next().await.is_none());
            stop.send(()).unwrap();
            server.await.unwrap();
        })
        .await
        .expect("pending upgrade blocked shutdown");
    }
}
