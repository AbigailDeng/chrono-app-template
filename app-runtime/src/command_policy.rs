//! Decisions for one durable stream. Revision zero denotes an empty journal.
#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decision {
    Append,
    Replay(i64),
    MissingPredecessor,
    Conflict,
}

/// `previous` is the original revision and payload equality for this scoped key.
/// A retry may recover that receipt even when newer events have been committed.
#[cfg_attr(verus_keep_ghost, verus_spec(result => ensures
    (result is Append) == (0 <= expected < i64::MAX && head == expected && previous.is_none()),
    (result is MissingPredecessor) == (0 <= head < expected < i64::MAX && previous.is_none()),
    (result is Replay) == (0 <= expected < head &&
        (previous matches Some((revision, true)) && revision == expected + 1)),
    result matches Decision::Replay(revision) ==> revision == expected + 1,
    (result is Conflict) == (expected < 0 || expected == i64::MAX || head < 0 ||
        (previous.is_none() && expected < head) ||
        (previous matches Some((revision, equal)) &&
            (!equal || revision != expected + 1 || revision > head))),
))]
pub fn decide(head: i64, expected: i64, previous: Option<(i64, bool)>) -> Decision {
    if !valid_expected(expected) || head < 0 {
        return Decision::Conflict;
    }
    match previous {
        Some((revision, true)) if revision == expected + 1 && revision <= head => {
            Decision::Replay(revision)
        }
        Some(_) => Decision::Conflict,
        None if head < expected => Decision::MissingPredecessor,
        None if head == expected => Decision::Append,
        None => Decision::Conflict,
    }
}

/// A claim succeeds only when the atomic operation returned our new token
/// and a positive persistent generation.
#[cfg_attr(verus_keep_ghost, verus_spec(ticket => ensures
    ticket.is_some() == (ours && (generation matches Some(n) && n > 0)),
    ticket.is_some() ==> ticket == generation,
))]
pub fn acquired(ours: bool, generation: Option<i64>) -> Option<i64> {
    match generation {
        Some(n) if ours && n > 0 => Some(n),
        _ => None,
    }
}

/// Redis admission rejects a version for which no successor can exist.
#[cfg_attr(verus_keep_ghost, verus_spec(valid => ensures
    valid == (0 <= expected < i64::MAX),
))]
pub fn valid_expected(expected: i64) -> bool {
    expected >= 0 && expected != i64::MAX
}

/// A matching filter is required for first publication as well as renewal.
#[cfg_attr(verus_keep_ghost, verus_spec(success => ensures
    success == (matched_count == 1),
))]
pub fn matched_one(matched_count: u64) -> bool {
    matched_count == 1
}

impl Decision {
    /// Only a new transition may enter Entity's append path.
    #[cfg_attr(verus_keep_ghost, verus_spec(action => ensures
        action.is_ok() == (self is Append),
        action.is_err() ==> action == Err(self),
    ))]
    pub fn append(self) -> Result<(), Decision> {
        match self {
            Self::Append => Ok(()),
            other => Err(other),
        }
    }

    /// Entity has confirmed that the rejection holds at the current head.
    #[cfg_attr(verus_keep_ghost, verus_spec(receipt => ensures
        receipt.is_ok() == (self is Replay),
        self matches Decision::Replay(revision) ==> receipt == Ok(revision),
        receipt.is_err() ==> receipt == Err(self),
    ))]
    pub fn replay(self) -> Result<i64, Decision> {
        match self {
            Self::Replay(revision) => Ok(revision),
            other => Err(other),
        }
    }
}
