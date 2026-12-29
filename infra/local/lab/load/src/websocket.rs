use crate::{
    client::{Lab, Route, Socket, LIVE},
    policy,
};
use anyhow::{ensure, Result};
use futures_util::{future::try_join_all, SinkExt, StreamExt};
use serde::Serialize;
use serde_json::{json, Value};
use std::{
    io::{self, Write},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tokio::time::{sleep, timeout, timeout_at, Instant};
use tokio_tungstenite::tungstenite::Message;

#[derive(Serialize)]
pub struct Cursor {
    pub count: u64,
}
impl Cursor {
    // verus-boundary eda5a82ca25a8fc35fc30e6c0d199592f0357d384e8efe226dc129d5d91901e9 Decodes the local connection count and requires live_count for the active subscription.
    pub fn read(frame: &Value) -> Result<Self> {
        let count = frame["connections"]
            .as_u64()
            .ok_or_else(|| anyhow::anyhow!("missing connection count"))?;
        ensure!(
            policy::live_count(count),
            "connection must include its own subscription"
        );
        Ok(Self { count })
    }
}

// Do not retry a contradictory snapshot as a transient transport error.
enum Frame {
    Snapshot(Value),
    Disconnected(Option<u16>),
    Invalid,
}

// verus-boundary 8c89e8f197fedb0fd36d932996d7b83ea1d3e770229efeddbceb22486ba264eb Consume tungstenite frames, flush automatic pong replies and decode one application message.
async fn frame(socket: &mut Socket) -> Frame {
    loop {
        match socket.next().await {
            Some(Ok(Message::Text(text))) => {
                return serde_json::from_str(&text)
                    .map(Frame::Snapshot)
                    .unwrap_or(Frame::Invalid)
            }
            Some(Ok(Message::Ping(_))) => {
                if socket.flush().await.is_err() {
                    return Frame::Disconnected(None);
                }
            }
            Some(Ok(Message::Pong(_))) => (),
            Some(Ok(Message::Close(close))) => {
                let code = close.map(|c| u16::from(c.code));
                let _ = timeout(Duration::from_secs(1), socket.flush()).await;
                return Frame::Disconnected(code);
            }
            Some(Err(_)) | None => return Frame::Disconnected(None),
            _ => return Frame::Invalid,
        }
    }
}

// verus-boundary 029300eb74017859daf00195b8881f111425d106289812630dbca2b4bf728420 Open one lab TLS connection and read its first data frame.
async fn open(lab: &Lab) -> Option<(Socket, Frame)> {
    let path = LIVE;
    let mut socket = lab.connect(path).await.ok()?;
    let first = frame(&mut socket).await;
    Some((socket, first))
}

struct Subscription {
    id: usize,
    route: Route,
    socket: Socket,
    cursor: Cursor,
    lost: u32,
    attempts: u32,
    recovered: u32,
}

impl Subscription {
    // verus-boundary db120a300133612c061a904b0b19516937418b5c620c895de8cd15ea9fef57e0 Open the presence stream and validate the initial connection count.
    async fn start(lab: &Lab, id: usize) -> Result<Self> {
        let route = Route::Connections;
        let Some((socket, Frame::Snapshot(value))) = open(lab).await else {
            anyhow::bail!("initial snapshot unavailable for connection {id}");
        };
        Ok(Self {
            id,
            route,
            socket,
            cursor: Cursor::read(&value)?,
            lost: 0,
            attempts: 0,
            recovered: 0,
        })
    }

    // verus-boundary cfdfb6f356b9d062331fb0fb0434400671e3b8262b6dd651263f6634e73d2187 Read connection counts until the deadline, acknowledging restart closes and reporting reconnection times.
    async fn monitor(&mut self, lab: &Lab, start: Instant, end: Instant) -> Result<()> {
        loop {
            let close_code = match timeout_at(end, frame(&mut self.socket)).await {
                Err(_) => {
                    timeout(Duration::from_secs(1), self.socket.close(None)).await??;
                    println!(
                        "{}",
                        json!({"event":"closed","id":self.id,"elapsed_ms":start.elapsed().as_millis()})
                    );
                    return Ok(());
                }
                Ok(Frame::Invalid) => anyhow::bail!("malformed snapshot"),
                Ok(Frame::Snapshot(value)) => {
                    self.cursor = Cursor::read(&value)?;
                    continue;
                }
                Ok(Frame::Disconnected(code)) => code,
            };
            let lost_at = Instant::now();
            self.lost += 1;
            println!(
                "{}",
                json!({"event":"disconnect","close_code":close_code,"id":self.id,"route":self.route,
                "elapsed_ms":start.elapsed().as_millis(),"cursor":self.cursor})
            );
            ensure!(
                close_code == Some(1012),
                "expected explicit restart close 1012"
            );
            loop {
                ensure!(self.attempts < 3, "reconnect budget exhausted");
                self.attempts += 1;
                sleep(Duration::from_millis(100 * u64::from(self.attempts))).await;
                let Ok(Some((socket, result))) =
                    timeout_at(end.min(Instant::now() + Duration::from_secs(5)), open(lab)).await
                else {
                    continue;
                };
                let value = match result {
                    Frame::Snapshot(value) => value,
                    Frame::Disconnected(_) => continue,
                    Frame::Invalid => anyhow::bail!("malformed recovery frame"),
                };
                self.cursor = Cursor::read(&value)?;
                self.socket = socket;
                self.recovered += 1;
                println!(
                    "{}",
                    json!({"event":"recovered","id":self.id,"route":self.route,
                    "elapsed_ms":start.elapsed().as_millis(),"recovery_ms":lost_at.elapsed().as_millis(),
                    "attempts":self.attempts,"cursor":self.cursor})
                );
                break;
            }
        }
    }
}

// verus-boundary 9f814d56878eab0e53b6e31b6539acfdfcbf76c355c1290227998c5d57ba8c76 Apply socket_budget, publish readiness after all subscriptions open and aggregate socket_exit across joined tasks.
pub async fn exercise(lab: Lab, connections: usize, seconds: u64) -> Result<u8> {
    ensure!(
        policy::socket_budget(connections, seconds),
        "expected 2..512 sockets and 1..900 seconds"
    );
    let all = timeout(
        Duration::from_secs(20),
        try_join_all((0..connections).map(|id| Subscription::start(&lab, id))),
    )
    .await??;
    let start = Instant::now();
    let end = start + Duration::from_secs(seconds);
    let at_ms = SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis();
    println!(
        "{}",
        json!({"event":"ready","connections":connections,"seconds":seconds,"at_ms":at_ms})
    );
    io::stdout().flush()?;
    let mut tasks = tokio::task::JoinSet::new();
    for mut subscriber in all {
        println!(
            "{}",
            json!({"event":"initial","id":subscriber.id,"route":subscriber.route,"cursor":subscriber.cursor})
        );
        let lab = lab.clone();
        tasks.spawn(async move {
            let status = match subscriber.monitor(&lab, start, end).await {
                Ok(()) => policy::socket_exit(subscriber.lost, subscriber.recovered),
                Err(err) => {
                    println!(
                        "{}",
                        json!({"event":"failed","id":subscriber.id,"route":subscriber.route,
                        "elapsed_ms":start.elapsed().as_millis(),"reason":err.to_string()})
                    );
                    1
                }
            };
            (subscriber.lost, subscriber.recovered, status)
        });
    }
    let (mut lost, mut recovered, mut exit) = (0, 0, 0);
    while let Some(result) = tasks.join_next().await {
        match result {
            Ok((l, r, status)) => {
                lost += l;
                recovered += r;
                exit = policy::combine(exit, status);
            }
            Err(_) => exit = 1,
        }
    }
    println!(
        "{}",
        json!({"event":"result","connections":connections,"disconnects":lost,"recovered":recovered,
        "elapsed_ms":start.elapsed().as_millis(),"exit":exit})
    );
    Ok(exit)
}
