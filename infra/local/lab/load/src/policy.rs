#![cfg_attr(verus_keep_ghost, feature(proc_macro_hygiene))]
#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

/// A confirmed business error outranks gaps in the workload generator.
#[cfg_attr(verus_keep_ghost, verus_spec(r => ensures
    (r == 1) == (failed || good < completed),
    (r == 0) == (!failed && planned > 0 && planned == sent && sent == completed && completed == good),
    r <= 2,
))]
pub fn verdict(planned: u64, sent: u64, completed: u64, good: u64, failed: bool) -> u8 {
    if failed || good < completed {
        1
    } else if planned == 0 || planned != sent || sent != completed || completed != good {
        2
    } else {
        0
    }
}

#[cfg_attr(verus_keep_ghost, verus_spec(r => ensures
    (r == 1) == (a == 1 || b == 1),
    (r == 0) == (a == 0 && b == 0),
    r <= 2,
))]
pub fn combine(a: u8, b: u8) -> u8 {
    if a == 1 || b == 1 {
        1
    } else if a == 0 && b == 0 {
        0
    } else {
        2
    }
}

/// A single attempt can produce one creation receipt. Missing replies remain
/// unverified even if the independent read finds exactly one matching document.
#[cfg_attr(verus_keep_ghost, verus_spec(r => ensures
    (r == 0) == (acknowledged == 1 && observed == 1 && same_record),
    (r == 1) == (observed > 1 || acknowledged > 1 || (observed == 1 && !same_record) || (acknowledged == 1 && observed == 0)),
    r <= 2,
))]
pub fn audit_status(acknowledged: u64, observed: u64, same_record: bool) -> u8 {
    if observed > 1
        || acknowledged > 1
        || (observed == 1 && !same_record)
        || (acknowledged == 1 && observed == 0)
    {
        1
    } else if acknowledged == 1 {
        0
    } else {
        2
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[cfg_attr(
    not(verus_keep_ghost),
    derive(serde::Serialize, PartialOrd, Ord),
    serde(rename_all = "snake_case")
)]
pub enum Route {
    Config,
    Threads,
    Seed,
    Health,
    Create,
    Personal,
    Connections,
    Denied,
}

/// The only permitted POST is slot zero of a new stage. All subsequent
/// authenticated slots are reads, including after an ambiguous result.
#[cfg_attr(verus_keep_ghost, verus_spec(r => ensures
        (r is Create) == (n == 0 && authenticated),
        (r is Health) == (n % 16 == 1 || n % 16 == 8),
        (r is Threads) == (n % 16 == 2 || n % 16 == 9 || n % 16 == 14),
        (r is Connections) == (n % 16 == 3 || n % 16 == 11),
        (r is Denied) == (n % 16 == 4 || n % 16 == 13),
        (r is Seed) == (n % 16 == 5 || n % 16 == 10),
        (r is Personal) == ((n % 16 == 6 || n % 16 == 12) && authenticated),
    ))]
pub fn sample(n: u64, authenticated: bool) -> Route {
    if n == 0 && authenticated {
        return Route::Create;
    }
    match n % 16 {
        1 | 8 => Route::Health,
        2 | 9 | 14 => Route::Threads,
        3 | 11 => Route::Connections,
        4 | 13 => Route::Denied,
        5 | 10 => Route::Seed,
        6 | 12 => {
            if authenticated {
                Route::Personal
            } else {
                Route::Config
            }
        }
        _ => Route::Config,
    }
}

#[cfg_attr(verus_keep_ghost, verus_spec(r => ensures
    r == (same_subject && has_cookie),
))]
pub fn renewal(same_subject: bool, has_cookie: bool) -> bool {
    same_subject && has_cookie
}

#[cfg_attr(verus_keep_ghost, verus_spec(r => ensures
    r == (lag_ns <= 25000000 && pending < 512),
))]
pub fn capacity(lag_ns: u128, pending: usize) -> bool {
    lag_ns <= 25_000_000 && pending < 512
}

#[cfg_attr(verus_keep_ghost, verus_spec(r => ensures
    r == (0 < base <= 5000 && 0 < seconds <= 86400),
))]
pub fn within_budget(base: u64, seconds: u64) -> bool {
    base > 0 && base <= 5000 && seconds > 0 && seconds <= 86_400
}

#[cfg_attr(verus_keep_ghost, verus_spec(r => ensures
    r == (status == 429 || status == 503 || status == 504),
))]
pub fn rejected(status: u16) -> bool {
    matches!(status, 429 | 503 | 504)
}

#[cfg_attr(verus_keep_ghost, verus_spec(r => ensures
    r == (status == if denial {401u16} else if create {201u16} else if socket {101u16} else {200u16}),
))]
pub fn expected_body_status(status: u16, create: bool, socket: bool, denial: bool) -> bool {
    status
        == if denial {
            401
        } else if create {
            201
        } else if socket {
            101
        } else {
            200
        }
}

#[cfg_attr(verus_keep_ghost, verus_spec(r => ensures
    r == (2 <= connections <= 512 && 1 <= seconds <= 900),
))]
pub fn socket_budget(connections: usize, seconds: u64) -> bool {
    (2..=512).contains(&connections) && (1..=900).contains(&seconds)
}

#[cfg_attr(verus_keep_ghost, verus_spec(r => ensures r == (count > 0),))]
pub fn live_count(count: u64) -> bool {
    count > 0
}

#[cfg_attr(verus_keep_ghost, verus_spec(r => ensures
    (r == 2) == (lost == 0 && recovered == 0),
    (r == 0) == (1 <= lost <= 3 && lost == recovered),
    r <= 2,
))]
pub fn socket_exit(lost: u32, recovered: u32) -> u8 {
    if lost == 0 && recovered == 0 {
        2
    } else if (1..=3).contains(&lost) && lost == recovered {
        0
    } else {
        1
    }
}
