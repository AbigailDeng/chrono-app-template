mod client;
mod policy;
mod report;
mod websocket;

use anyhow::{bail, ensure, Result};
use client::{Lab, TIMEOUT};
use report::{Failure, Miss, Report};
use serde_json::json;
use std::{
    env,
    process::ExitCode,
    sync::Arc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tokio::{
    task::JoinSet,
    time::{sleep_until, timeout, Instant},
};

// verus-boundary 0f5f14c53ef844f20de46e87d5fe65ca2f55ed8aa2534832e801d2bbbf807f61 Parse the CLI profile and expand its fixed sequence after checking within_budget.
fn plan(profile: &str, base: u64, seconds: u64) -> Result<Vec<u64>> {
    ensure!(
        policy::within_budget(base, seconds),
        "base rate must be 1..5000 and stage seconds 1..86400"
    );
    Ok(match profile {
        "steady" | "soak" => vec![base],
        "step" => vec![base, base * 2, base * 4],
        "spike" => vec![base, base * 4, base],
        _ => bail!("unknown profile"),
    })
}

// verus-boundary 88cffbdfc5a4be479c0e66a67c476bb8057bb8ae30990e84de04519aedc634f2 Sample monotonic clocks before enqueue and send, apply capacity and collect Tokio and reqwest results.
async fn stage(
    lab: &mut Arc<Lab>,
    authenticated: bool,
    rate: u64,
    seconds: u64,
    renew: Option<&str>,
) -> Result<Report> {
    let mut stats = Report::default();
    let mut window = Report::default();
    let mut last_window = Instant::now();
    let mut pending = JoinSet::new();
    let start = Instant::now();
    let mut scheduled = 0;
    let total = rate * seconds;
    // Leave time for accounting and credential I/O before the arrival deadline.
    let lead = Duration::from_nanos((250_000_000 / rate).min(5_000_000));
    while scheduled < total {
        let next = start + Duration::from_nanos(scheduled * 1_000_000_000 / rate);
        std::thread::sleep(
            next.saturating_duration_since(Instant::now())
                .saturating_sub(lead),
        );
        let preparing = Instant::now();
        while let Some(result) = pending.try_join_next() {
            Report::finish(&mut stats, &mut window, result?);
        }
        if scheduled > 0 && scheduled.is_multiple_of(rate * 10) {
            println!(
                "{}",
                json!({"event":"window","elapsed_seconds":scheduled/rate,
                "completed_window":window.summary(last_window.elapsed())})
            );
            window = Report::default();
            last_window = Instant::now();
        }
        if let Some(path) = renew.filter(|_| scheduled > 0 && scheduled.is_multiple_of(rate * 60)) {
            if let Err(error) = Arc::make_mut(lab).renew(path) {
                eprintln!("stopping arrivals: {error}");
                break;
            }
        }
        let route = policy::sample(scheduled, authenticated);
        let slot = scheduled;
        scheduled += 1;
        let prepared = Instant::now();
        std::thread::sleep(next.saturating_duration_since(prepared));
        // Tasks may have completed during the final sleep.
        if !policy::capacity(0, pending.len()) {
            while let Some(result) = pending.try_join_next() {
                Report::finish(&mut stats, &mut window, result?);
            }
        }
        let queued = Instant::now();
        let mut timing = Miss {
            slot,
            pending: pending.len(),
            prepare_ns: (prepared - preparing).as_nanos(),
            wake_lag_ns: preparing.saturating_duration_since(next).as_nanos(),
            queue_ns: 0,
            lag_ns: queued.saturating_duration_since(next).as_nanos(),
        };
        if !policy::capacity(timing.lag_ns, timing.pending) {
            Report::finish(&mut stats, &mut window, Err(timing));
            continue;
        }
        let client = lab.clone();
        pending.spawn(async move {
            let begin = Instant::now();
            timing.lag_ns = begin.saturating_duration_since(next).as_nanos();
            if !policy::capacity(timing.lag_ns, timing.pending) {
                timing.queue_ns = (begin - queued).as_nanos();
                return Err(timing);
            }
            let response = match timeout(TIMEOUT, client.send(route)).await {
                Ok(Ok(receipt)) => Ok(receipt),
                Err(_) => Err(Failure::Timeout),
                Ok(Err(err)) => match err.downcast_ref::<reqwest::Error>() {
                    Some(e) if e.is_timeout() => Err(Failure::Timeout),
                    Some(e) if e.is_connect() => Err(Failure::Connect),
                    _ => Err(Failure::Transport),
                },
            };
            Ok((route, begin.elapsed(), response))
        });
    }
    while let Some(result) = pending.join_next().await {
        Report::finish(&mut stats, &mut window, result?);
    }
    if scheduled == total {
        sleep_until(start + Duration::from_secs(seconds)).await;
    }
    Ok(stats)
}

// verus-boundary 8e9681c5d74396bb9a5c442d655013517c550728e2fd3f63591816f433fbc367 Read CLI inputs, dispatch WebSocket or mixed traffic, emit phase reports and combine the results.
async fn run() -> Result<u8> {
    let args: Vec<_> = env::args().skip(1).collect();
    if args.first().is_some_and(|arg| arg == "websocket") {
        ensure!(
            args.len() == 4,
            "expected websocket, CA, connection count, duration in seconds"
        );
        return websocket::exercise(
            Lab::open(&args[1], None)?,
            args[2].parse()?,
            args[3].parse()?,
        )
        .await;
    }
    ensure!(
        args.len() == 5,
        "expected profile, CA, base RPS, stage seconds and session JSON"
    );
    let seconds = args[3].parse()?;
    let rates = plan(&args[0], args[2].parse()?, seconds)?;
    let session = args[4].as_str();
    let mut lab = Arc::new(Lab::open(&args[1], Some(session))?);
    let run = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
    let mut exit = 0;
    for (index, rate) in rates.into_iter().enumerate() {
        let planned = rate * seconds;
        Arc::make_mut(&mut lab).begin(format!("lab-{run}-{}-{index}", std::process::id()));
        let epoch = SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis();
        println!(
            "{}",
            json!({"event":"start","at_ms":epoch,"profile":args[0],"stage":index,"planned":planned,"rps":rate,"seconds":seconds,"title":lab.title,"capacity":512,"late_budget_ms":25})
        );
        let start = Instant::now();
        let stats = stage(&mut lab, true, rate, seconds, Some(session)).await?;
        let summary = stats.summary(start.elapsed());
        let mut status = stats.status(planned);
        println!(
            "{}",
            json!({"event":"stage","stage":index,"planned":planned,"unsent":planned.saturating_sub(stats.all.sent),"summary":summary,"exit":status})
        );
        let audit = match timeout(TIMEOUT, lab.read_back()).await {
            Ok(Ok((count, same))) => stats.audit(count, same),
            _ => (
                2,
                json!({"consistent":false,"error":"readback_unavailable","exit":2}),
            ),
        };
        println!(
            "{}",
            json!({"event":"discussion","stage":index,"title":lab.title,"audit":audit.1})
        );
        status = policy::combine(status, audit.0);
        exit = policy::combine(exit, status);
        if audit.0 != 0 {
            break;
        }
    }
    println!("{}", json!({"event":"result","exit":exit}));
    Ok(exit)
}

// verus-boundary 296ab0da0fad2f3e580e6eede5bf202b39d46ff2d092e68e8e8ee72a1ab67320 Start Tokio and expose the run status or setup error on the process boundary.
#[tokio::main]
async fn main() -> ExitCode {
    match run().await {
        Ok(code) => ExitCode::from(code),
        Err(err) => {
            eprintln!("unverified: {err}");
            println!(
                "{}",
                json!({"event":"result","exit":2,"error":"setup_or_execution_failed"})
            );
            ExitCode::from(2)
        }
    }
}

#[cfg(test)]
#[path = "../tests/load.rs"]
mod tests;
