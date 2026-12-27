//! Decisions shared by the timer, change handlers and readers.
#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

/// Timer windows have millisecond resolution. The age budget is independent.
#[cfg_attr(verus_keep_ghost, verus_spec(result => ensures
    result.is_some() == (
        width_ns > 0 && width_ns % 1_000_000 == 0 &&
        width_ns / 1_000_000 <= u64::MAX && age_ns > 0
    ),
    result.is_some() ==> result.unwrap() > 0 && result.unwrap() == width_ns / 1_000_000,
))]
pub fn width(width_ns: u128, age_ns: u128) -> Option<u64> {
    let millis = width_ns / 1_000_000;
    if millis == 0
        || millis > u64::MAX as u128
        || !width_ns.is_multiple_of(1_000_000)
        || age_ns == 0
    {
        None
    } else {
        Some(millis as u64)
    }
}

/// Anchor to the source clock. A backwards jump never reopens a visited window.
#[cfg_attr(verus_keep_ghost, verus_spec(result => ensures
    width == 0 ==> result == (None::<u64>, 0u64),
    width > 0 ==> result.1 > 0 && result.1 <= width,
    width > 0 ==> result.1 as int == width - now % width,
    width > 0 ==> (result.0.is_some() == (previous.is_none() || previous.unwrap() < now / width)),
    width > 0 && result.0.is_some() ==> result.0.unwrap() == now / width,
))]
pub fn window(now: u64, width: u64, previous: Option<u64>) -> (Option<u64>, u64) {
    if width == 0 {
        return (None, 0);
    }
    let index = now / width;
    let next = match previous {
        Some(last) if last >= index => None,
        _ => Some(index),
    };
    (next, width - now % width)
}

pub enum Dispatch {
    Wait,
    Pending,
    Full,
}

/// A newer revision needs a full view. So does recovery of a lost partial batch.
#[cfg_attr(verus_keep_ghost, verus_spec(action => ensures
    (action is Wait) == ((!pending && !newer) || loading || (subscribed_only && readers == 0)),
    (action is Full) == ((pending || newer) && !loading && (!subscribed_only || readers > 0) && (failed || newer)),
    (action is Pending) == (pending && !newer && !loading && (!subscribed_only || readers > 0) && !failed),
))]
pub fn dispatch(
    pending: bool,
    newer: bool,
    loading: bool,
    subscribed_only: bool,
    readers: usize,
    failed: bool,
) -> Dispatch {
    if (!pending && !newer) || loading || (subscribed_only && readers == 0) {
        Dispatch::Wait
    } else if failed || newer {
        Dispatch::Full
    } else {
        Dispatch::Pending
    }
}

/// A larger invalidation must survive the completion of the current load.
#[cfg_attr(verus_keep_ghost, verus_spec(next => ensures
    next >= minimum, next >= observed, next == minimum || next == observed,
))]
pub fn newest(minimum: u64, observed: u64) -> u64 {
    if observed > minimum {
        observed
    } else {
        minimum
    }
}

#[cfg_attr(verus_keep_ghost, verus_spec(rebuild => ensures
    rebuild == (unique_keys > 64),
))]
pub fn full_scan(unique_keys: usize) -> bool {
    unique_keys > 64
}

#[cfg_attr(verus_keep_ghost, verus_spec(ok => ensures
    ok == (observed >= requested),
))]
pub fn covers(observed: u64, requested: u64) -> bool {
    observed >= requested
}

pub enum Freshness {
    Fresh,
    Stale,
    Expired,
}

/// Compare the original monotonic publication time even across wall-clock corrections.
#[cfg_attr(verus_keep_ghost, verus_spec(state => ensures
    (state is Expired) == (age > max_age),
    (state is Stale) == (age <= max_age && (age >= period || pending || newer || loading || failed)),
    (state is Fresh) == (age <= max_age && age < period && !pending && !newer && !loading && !failed),
))]
pub fn freshness(
    age: u128,
    max_age: u128,
    period: u128,
    pending: bool,
    newer: bool,
    loading: bool,
    failed: bool,
) -> Freshness {
    if age > max_age {
        Freshness::Expired
    } else if age >= period || pending || newer || loading || failed {
        Freshness::Stale
    } else {
        Freshness::Fresh
    }
}
