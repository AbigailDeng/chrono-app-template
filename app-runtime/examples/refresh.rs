use app_runtime::refresh::{OnDemandRefresh, RefreshTradeoff};
use std::time::Duration;

#[tokio::main]
async fn main() -> Result<(), &'static str> {
    let cache = OnDemandRefresh::new(RefreshTradeoff::RejectExpired);
    let value = cache
        .get_or_refresh(
            |_, age| age < Duration::from_secs(30),
            |last| last.is_none_or(|age| age >= Duration::from_secs(2)),
            async { Ok(42_u64) },
            "cooldown",
        )
        .await?;
    println!("fresh value = {value}");
    Ok(())
}
