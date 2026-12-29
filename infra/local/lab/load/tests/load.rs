use super::*;
use crate::policy::Route;

#[test]
fn websocket_recovery_requires_every_live_subscription_to_reconnect() {
    assert!(policy::socket_budget(2, 1));
    assert!(policy::socket_budget(512, 900));
    assert!(!policy::socket_budget(1, 60));
    assert!(!policy::socket_budget(513, 60));
    assert!(!policy::socket_budget(12, 0));
    assert!(!policy::socket_budget(12, 901));
    assert_eq!(policy::socket_exit(0, 0), 2);
    assert_eq!(policy::socket_exit(2, 2), 0);
    assert_eq!(policy::socket_exit(2, 1), 1);
    assert_eq!(policy::socket_exit(4, 4), 1);
    assert_eq!(policy::combine(2, 1), 1);
}

#[test]
fn reconnect_uses_current_count_even_if_the_new_replica_has_fewer_clients() {
    let first = websocket::Cursor::read(&json!({"connections":12})).unwrap();
    let next = websocket::Cursor::read(&json!({"connections":1})).unwrap();
    assert_eq!((first.count, next.count), (12, 1));
    for bad in [
        json!({"connections":0}),
        json!({"connections":-1}),
        json!({}),
    ] {
        assert!(websocket::Cursor::read(&bad).is_err());
        assert!(!Route::Connections.valid(&bad));
    }
}

#[test]
fn missed_arrivals_are_visible_in_both_the_window_and_stage() {
    let mut stage = Report::default();
    let mut window = Report::default();
    let late = Miss {
        slot: 202,
        pending: 1,
        prepare_ns: 100,
        wake_lag_ns: 0,
        queue_ns: 25_000_001,
        lag_ns: 25_000_002,
    };
    Report::finish(&mut stage, &mut window, Err(late));
    Report::finish(
        &mut stage,
        &mut window,
        Err(Miss {
            pending: 512,
            ..late
        }),
    );
    for report in [&stage, &window] {
        let summary = report.summary(Duration::from_secs(10));
        assert_eq!(summary["late"], 1);
        assert_eq!(summary["saturated"], 1);
        assert_eq!(summary["first_miss"]["pending"], 1);
        assert_eq!(summary["first_miss"], json!(late));
        assert_eq!(summary["counts"]["sent"], 0);
        assert_eq!(report.status(2), 2);
    }
}

#[test]
fn incomplete_offered_load_never_passes() {
    assert_eq!(policy::verdict(12, 12, 12, 12, false), 0);
    assert_eq!(policy::verdict(12, 11, 11, 11, false), 2);
    assert_eq!(policy::verdict(12, 12, 11, 11, false), 2);
    assert_eq!(policy::verdict(0, 0, 0, 0, false), 2);
    assert_eq!(policy::verdict(12, 12, 12, 11, false), 1);
    assert_eq!(policy::verdict(12, 11, 11, 11, true), 1);
}

#[test]
fn timing_plans_are_bounded() {
    assert_eq!(plan("steady", 7, 3).unwrap(), [7]);
    assert_eq!(plan("step", 7, 3).unwrap(), [7, 14, 28]);
    assert_eq!(plan("spike", 7, 3).unwrap(), [7, 28, 7]);
    assert_eq!(plan("soak", 7, 86400).unwrap(), [7]);
    assert!(plan("step", u64::MAX, 3).is_err());
    assert!(plan("steady", 1, 0).is_err());
    assert!(plan("steady", 0, 1).is_err());
    assert!(plan("soak", 1, 86401).is_err());
}

#[test]
fn overload_drops_and_evidence_have_distinct_outcomes() {
    assert!(policy::capacity(25_000_000, 511));
    assert!(!policy::capacity(25_000_001, 511));
    assert!(!policy::capacity(0, 512));
    assert_eq!(policy::combine(1, 2), 1);
    assert_eq!(policy::combine(2, 0), 2);
    assert_eq!(policy::combine(0, 1), 1);
    let mut report = Report::default();
    assert_eq!(report.percentile(99), None);
    for i in 1..=100 {
        report.record(Route::Config, Duration::from_millis(i), Ok((200, true)));
    }
    let measured = report.summary(Duration::from_secs(4));
    assert_eq!(measured["p50_ms"], 50);
    assert_eq!(measured["p95_ms"], 95);
    assert_eq!(measured["p99_ms"], 99);
    assert_eq!(measured["good_rps"], 25.0);
    assert_eq!(report.status(101), 2);
    report.record(Route::Create, Duration::from_secs(1), Err(Failure::Timeout));
    assert_eq!(report.status(101), 2);
    report.record(Route::Threads, Duration::from_millis(2), Ok((429, false)));
    assert_eq!(report.status(102), 1);
    assert_eq!(report.all.unknown, 1);
    assert_eq!(report.all.rejected, 1);
    assert_eq!(report.all.completed, 101);
    let details = report.summary(Duration::from_secs(4));
    assert_eq!(details["routes"]["threads"]["status"]["429"], 1);
    assert_eq!(
        details["first_error"],
        json!({"route":"create","status":null,"category":"timeout"})
    );
}

#[test]
fn all_profiles_require_receipt_and_exactly_one_matching_document() {
    for mode in ["steady", "step", "spike", "soak"] {
        assert!(plan(mode, 0, 1).is_err());
        assert!(plan(mode, 1, 0).is_err());
        for rate in plan(mode, 8, 1).unwrap() {
            let slots = (0..rate)
                .map(|i| policy::sample(i, true))
                .collect::<Vec<_>>();
            assert_eq!(slots.iter().filter(|&&r| r == Route::Create).count(), 1);
            assert!(slots.contains(&Route::Connections));
            assert!(slots.contains(&Route::Health));
            assert!(slots.contains(&Route::Denied));
            assert!(slots.contains(&Route::Seed));
            assert!(slots.contains(&Route::Threads));
            assert!(slots.contains(&Route::Personal));
            assert!(slots.contains(&Route::Config));
            let mut report = Report::default();
            assert_eq!(report.audit(0, false).0, 2);
            report.record(Route::Create, Duration::ZERO, Ok((201, true)));
            assert_eq!(report.audit(1, true).0, 0);
            assert_eq!(report.audit(0, false).0, 1);
            assert_eq!(report.audit(2, true).0, 1);
            assert_eq!(report.audit(1, false).0, 1);
            report.record(Route::Create, Duration::ZERO, Ok((201, true)));
            assert_eq!(report.audit(1, true).0, 1);
            let mut lost = Report::default();
            lost.record(Route::Create, Duration::ZERO, Err(Failure::Timeout));
            let (status, evidence) = lost.audit(1, true);
            assert_eq!(status, 2);
            assert_eq!(evidence["observed"], 1);
            assert_eq!(evidence["unknown"], 1);
            assert_eq!(lost.audit(0, false).0, 2);
        }
    }
}
#[test]
fn read_and_denial_contracts() {
    assert!(Route::Seed.valid(&json!({"thread":{"id":"000000000000000000002710","title":"Lab thread 10000","visibility":"public"}})));
    assert!(!Route::Seed.valid(&json!({"thread":{"title":"Lab thread 10000"}})));
    assert!(Route::Denied.valid(&json!({"error":"sign_in_required"})));
    assert!(!Route::Denied.valid(&json!({"error":"unauthorized"})));
    assert!(Route::Config.valid(
        &json!({"name":"lab","permissionNamespace":"app","layout":"workspace","theme":"nyx"})
    ));
    assert!(Route::Health.valid(&json!({"status":"ok"})));
    assert!(Route::Threads.valid(&json!({"threads":[]})));
    assert!(!Route::Threads.valid(&json!({"error":"internal"})));
    assert!(!(0..128).any(|i| policy::sample(i, false) == Route::Create));
}

#[test]
fn renewal_preserves_the_initial_account() {
    assert!(policy::renewal(true, true));
    assert!(!policy::renewal(false, true));
    assert!(!policy::renewal(true, false));
}

#[test]
fn first_failure_reports_only_route_status_and_category() {
    for (route, status, kind) in [
        (Route::Config, 200, "invalid_payload"),
        (Route::Denied, 101, "unexpected_status"),
        (Route::Create, 429, "rejected"),
        (Route::Create, 200, "unexpected_status"),
        (Route::Connections, 101, "invalid_payload"),
    ] {
        let mut report = Report::default();
        report.record(route, Duration::from_millis(1), Ok((status, false)));
        report.record(
            Route::Personal,
            Duration::from_millis(2),
            Err(Failure::Connect),
        );
        let info = report.summary(Duration::from_secs(1));
        assert_eq!(
            info["first_error"],
            json!({"route":route,"status":status,"category":kind})
        );
    }
}
