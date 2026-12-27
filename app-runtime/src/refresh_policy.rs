//! A failed fetch never extends the age of the previous success.
#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

#[cfg_attr(verus_keep_ghost, verus_spec(allowed => ensures
    allowed == (limit_ns.is_some() && age_ns <= limit_ns.unwrap()),
))]
pub fn fallback(age_ns: u128, limit_ns: Option<u128>) -> bool {
    match limit_ns {
        Some(limit) => age_ns <= limit,
        None => false,
    }
}

pub enum Action {
    Reuse,
    Fetch,
    Cooldown,
}

#[cfg_attr(verus_keep_ghost, verus_spec(a => ensures
    (a is Reuse) == fresh,
    (a is Fetch) == (!fresh && ready),
    (a is Cooldown) == (!fresh && !ready),
))]
pub fn after_wait(fresh: bool, ready: bool) -> Action {
    match (fresh, ready) {
        (true, _) => Action::Reuse,
        (false, true) => Action::Fetch,
        (false, false) => Action::Cooldown,
    }
}
