//! Run with the explicit argument reject-expired or max-age-ms=5000.
//! Validate all options before allocating a cache or polling a fetch.
use chrono_app_runtime::refresh::{OnDemandRefresh, RefreshTradeoff};
use std::{num::NonZeroU64, time::Duration};

fn select(args: &[String]) -> Result<RefreshTradeoff, &'static str> {
    match args {
        [] => Err("missing expiration policy"),
        [policy] if policy == "reject-expired" => Ok(RefreshTradeoff::RejectExpired),
        [policy] => {
            let value = policy
                .strip_prefix("max-age-ms=")
                .ok_or("unknown expiration policy")?;
            let millis = value
                .parse::<NonZeroU64>()
                .map_err(|_| "expected positive max-age-ms")?;
            Ok(RefreshTradeoff::ServeLastSuccessUpTo(
                Duration::from_millis(millis.get()),
            ))
        }
        _ => Err("conflicting expiration policies"),
    }
}

async fn read(
    args: &[String],
    load: impl AsyncFnOnce() -> Result<u64, &'static str>,
) -> Result<u64, &'static str> {
    let strategy = select(args)?;
    let cache = OnDemandRefresh::new(strategy);
    let value = cache
        .get_or_refresh(
            |_, age| age < Duration::from_secs(30),
            |last| last.is_none_or(|age| age >= Duration::from_secs(2)),
            load(),
            "cooldown",
        )
        .await?;
    Ok(*value)
}

#[tokio::main]
async fn main() -> Result<(), &'static str> {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    let value = read(&args, async || Ok(42)).await?;
    println!("fresh value = {value}");
    Ok(())
}

#[tokio::test]
async fn reject_ambiguity_before_io() {
    let mut calls = 0;
    for (args, reason) in [
        (vec![], "missing expiration policy"),
        (vec!["unknown"], "unknown expiration policy"),
        (vec!["max-age-ms=0"], "expected positive max-age-ms"),
        (
            vec!["reject-expired", "max-age-ms=5000"],
            "conflicting expiration policies",
        ),
    ] {
        let args = args.into_iter().map(String::from).collect::<Vec<_>>();
        assert_eq!(
            read(&args, async || {
                calls += 1;
                Ok(42)
            })
            .await,
            Err(reason)
        );
    }
    assert_eq!(calls, 0);
    assert_eq!(
        read(&["reject-expired".into()], async || {
            calls += 1;
            Ok(42)
        })
        .await,
        Ok(42)
    );
    assert_eq!(calls, 1);
    assert!(
        matches!(select(&["max-age-ms=5000".into()]), Ok(RefreshTradeoff::ServeLastSuccessUpTo(age)) if age == Duration::from_secs(5))
    );
}
