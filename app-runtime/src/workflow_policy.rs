#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

#[cfg_attr(
    all(feature = "workflow", not(verus_keep_ghost)),
    derive(serde::Deserialize)
)]
#[derive(Debug, PartialEq, Eq)]
pub enum Phase {
    Ready,
    Unknown,
    Completed,
    Exhausted,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Admission {
    Pause,
    Send,
    Probe,
}

/// A due wake-up, a crashed peer and a fresh registration all use the same rule.
#[cfg_attr(verus_keep_ghost, verus_spec(action => ensures
    (action is Send) == (!blocked && *phase is Ready),
    (action is Probe) == (!blocked && *phase is Unknown),
    (action is Pause) == (blocked || *phase is Completed || *phase is Exhausted),
))]
pub fn admit(phase: &Phase, blocked: bool) -> Admission {
    match phase {
        Phase::Ready if !blocked => Admission::Send,
        Phase::Unknown if !blocked => Admission::Probe,
        _ => Admission::Pause,
    }
}

#[derive(Debug, Eq, PartialEq)]
pub enum Resolution {
    Advance,
    Finish,
    Pause,
    Retry,
    Replay,
    Exhausted,
}

pub enum Proof {
    Receipt,
    Stopped,
    Unknown,
    Protected,
}

/// One initial attempt per step, plus one retry budget for the whole operation.
/// Exhaustion after a lost reply still permits confirmation of the original effect.
#[cfg_attr(verus_keep_ghost, verus_spec(next => ensures
    (next is Advance) == (fact is Receipt && step as int + 1 < total),
    (next is Finish) == (fact is Receipt && step as int + 1 >= total),
    (next is Pause) == (fact is Unknown || (fact is Protected && attempt as int > step as int + budget as int)),
    (next is Retry) == (fact is Stopped && attempt as int <= step as int + budget as int),
    (next is Replay) == (fact is Protected && attempt as int <= step as int + budget as int),
    (next is Exhausted) == (fact is Stopped && attempt as int > step as int + budget as int),
))]
pub fn resolve(fact: Proof, step: usize, total: u16, attempt: u32, budget: u16) -> Resolution {
    let available = attempt.saturating_sub(u32::from(budget)) as usize <= step;
    match fact {
        Proof::Receipt if step.saturating_add(1) < total as usize => Resolution::Advance,
        Proof::Receipt => Resolution::Finish,
        Proof::Stopped if available => Resolution::Retry,
        Proof::Stopped => Resolution::Exhausted,
        Proof::Protected if available => Resolution::Replay,
        Proof::Unknown | Proof::Protected => Resolution::Pause,
    }
}

/// An idempotent replay needs the original input and protection for the whole timeout.
#[cfg_attr(verus_keep_ghost, verus_spec(valid => ensures
    valid == (same_input && now >= 0 && deadline as int > now as int + timeout_ms as int),
))]
pub fn replay_window(same_input: bool, now: i64, deadline: i64, timeout_ms: u32) -> bool {
    same_input && now >= 0 && deadline > now && deadline - now > i64::from(timeout_ms)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_ready_may_send_without_reconciliation() {
        assert_eq!(admit(&Phase::Ready, false), Admission::Send);
        assert_eq!(admit(&Phase::Unknown, false), Admission::Probe);
        assert_eq!(admit(&Phase::Completed, false), Admission::Pause);
        assert_eq!(admit(&Phase::Exhausted, false), Admission::Pause);
        assert_eq!(admit(&Phase::Ready, true), Admission::Pause);
        assert_eq!(admit(&Phase::Unknown, true), Admission::Pause);
    }

    #[test]
    fn dispatch_after_timeout_needs_evidence_and_budget() {
        assert_eq!(resolve(Proof::Unknown, 0, 2, 1, 5), Resolution::Pause);
        assert_eq!(resolve(Proof::Stopped, 0, 2, 1, 1), Resolution::Retry);
        assert_eq!(resolve(Proof::Protected, 0, 2, 1, 1), Resolution::Replay);
        assert_eq!(resolve(Proof::Protected, 0, 2, 1, 0), Resolution::Pause);
        assert_eq!(resolve(Proof::Receipt, 0, 2, 2, 1), Resolution::Advance);
        assert_eq!(resolve(Proof::Stopped, 1, 2, 3, 1), Resolution::Exhausted);
        assert_eq!(resolve(Proof::Receipt, 1, 2, 3, 1), Resolution::Finish);
    }

    #[test]
    fn replay_window_excludes_expiry_and_different_input() {
        assert!(!replay_window(true, 200, 210, 10));
        assert!(!replay_window(false, 200, 211, 10));
        assert!(replay_window(true, 200, 211, 10));
        assert!(!replay_window(true, 200, -1, 10));
    }
}
