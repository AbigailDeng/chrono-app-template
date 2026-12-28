---
title: "ADR-0001: Keep the application in control of Summer workers"
status: "Accepted"
date: "2026-12-28"
authors: "Template and runtime maintainers"
tags: ["architecture", "decision", "summer"]
supersedes: ""
superseded_by: ""
---

# ADR-0001 · Keep the application in control of Summer workers

## Status

Accepted for the host. [#307](https://github.com/ChronoAIProject/chrono-app-template/issues/307) tracks the optional library implementation and its failure tests. [#308](https://github.com/ChronoAIProject/chrono-app-template/issues/308) tracks adoption. Existing callers can keep their direct calls.

## Context

An application author can retrieve a component after Summer's `build()` even when its scheduler has never run. The [first experiment](https://github.com/ChronoAIProject/chrono-app-template/issues/305#issuecomment-8129648964) expected one start and observed zero. The [controlled test](../../app-runtime/tests/summer_host.rs) records dispatch, entry, completion and shutdown separately. It uses a private test executable and the supplied app instance because Summer also sets a global app.

| Entry point | Observation with the same worker |
| --- | --- |
| No plugin | Component lookup reports a missing dependency |
| Plugin and `build()` | Lookup succeeds. No scheduler dispatch or hook |
| Explicit invocation after `build()` | One start and finish, released by the caller |
| Plugin and `run()` | Scheduler dispatch, one start and finish, then the hook |

Both [API](https://github.com/ChronoAIProject/chrono-app-template/blob/bd8f27bdfef38fc81baa678c20f1c5efb10115e0/api/Cargo.lock) and [example](https://github.com/ChronoAIProject/chrono-app-template/blob/bd8f27bdfef38fc81baa678c20f1c5efb10115e0/app-runtime/Cargo.lock) locks at [the decision baseline](https://github.com/ChronoAIProject/chrono-app-template/tree/bd8f27bdfef38fc81baa678c20f1c5efb10115e0) resolve Summer 0.7.2, summer-web 0.7.3, Axum 0.8.9, Tokio 1.54.1, Kameo 0.22.2, MongoDB 3.10.2, Redis 1.8.3 and chrono-kameo-es 0.7.0. The baseline used chrono-app-runtime 0.1.0. Consult the [current API lock](../../api/Cargo.lock) for the active revision and use the examples from that library commit. Plugin behavior below refers to published crates.

## Decision

Keep one listener and one shutdown signal in the [application](../../api/src/main.rs). The host owns authentication, business keys, time limits, failure handling and the process result. Summer supplies configuration, typed components and router assembly.

```text
process -> bind PORT -> Store and Application -> Summer build -> finalize_router
             |                                      |               |
             +-- failed -> error, no stores          |               v
                                      enabled workers ready? -> serve HTTP
                                          | failure                 |
                                          v                         v
                              stop and join started work      stop admission
                                          |               /       |         \
                                          |        drain HTTP    WS 1012   workers
                                          |              |        |          |
                                          |              +-> original 3s    join
                                          v                       v          |
                                        error <- failure <- stop and join Presence
```

- **DEC-001** Bind before initializing resources. When shutting down, notify upgraded sockets immediately. Each close handshake gets two seconds. Late upgrades share the original three-second group deadline. HTTP draining never resets that deadline. Wait for Presence even if router construction or serving fails.
- **DEC-002** Use a native call for a single dependency. The optional integration shares only declaration, dependency validation, startup supervision and termination across the board and shipping applications. No declarations means no extra listener, signal, store connection or consumer group.
- **DEC-003** Keep dependency direction explicit. The [API](../../api/Cargo.toml) and [library examples](https://github.com/ChronoAIProject/chrono-app-runtime/blob/e20e5fb82810cab7970ae66d48b8de113fab90a6/Cargo.toml) depend on Summer, summer-web and the runtime. Only the runtime's optional Summer integration needs Summer. The default runtime needs Tokio. The snapshot feature uses Kameo. Commands use chrono-kameo-es and MongoDB. Workflow state uses MongoDB. The application also uses Kameo for [Presence](../../api/src/presence.rs) and chrono-kameo-es for the [assertion migration bridge](../../api/src/replay_bridge.rs). Neither path needs another worker.

| Application choice | Direct ownership and evidence | With optional integration |
| --- | --- | --- |
| [Signing keys](../../api/src/identity.rs) | The verifier requests a valid value and rejects expired keys when refresh fails | Keep request-driven refresh. No timer or queue |
| [Per-replica board](https://github.com/ChronoAIProject/chrono-app-runtime/blob/e20e5fb82810cab7970ae66d48b8de113fab90a6/examples/summer_board.rs) | The app creates and closes the snapshot actor. Its own timer publishes without traffic. First publication proves a readable snapshot | Supply the loader and staleness policy. Report readiness and actor failure to the host. Stop and join that actor |
| [Shipping](https://github.com/ChronoAIProject/chrono-app-runtime/blob/e20e5fb82810cab7970ae66d48b8de113fab90a6/examples/summer_jobs.rs) | The app supplies the immutable shipment key and printer lookup. A stream ID confirms admission. Only the stored print receipt confirms completion | Supervise the native consumer. Verify the broker and group before accepting work. Stop receiving and await in-flight processing. Leave unknown results pending for reconciliation |
| Calendar trigger | The scheduler owner checks each due firing and joins scheduled work | Use a calendar scheduler only when the date or time matters |
| Global publication | The destination must reject stale ownership at commit time | A per-replica trigger cannot enforce global ownership |

## Consequences

### Positive

- **POS-001** A busy port reaches the process as an error. Operators keep the existing WebSocket restart behavior.
- **POS-002** Applications can share supervision without adding a second scheduler, queue protocol or signal handler.

### Negative

- **NEG-001** The host must keep the running handle and react to both failure and shutdown. A readiness check can delay serving.
- **NEG-002** A timeout can leave an external outcome unknown. Preserve the original key and evidence for recovery.

## Alternatives considered

- **ALT-001** [Summer run](https://docs.rs/crate/summer/0.7.2/source/src/app.rs#251) runs schedulers and hooks but logs internal errors and returns unit. [WebPlugin](https://docs.rs/crate/summer-web/0.7.3/source/src/lib.rs#335) would bind and install signal handling. Reconsider if the framework can preserve the host's listener, exit status and original drain deadline.
- **ALT-002** [summer-job 0.7.1](https://docs.rs/crate/summer-job/0.7.1/source/src/lib.rs#111) creates a scheduler at build time. Its scheduled callback installs a signal handler and starts jobs. The board already owns its timer. Reconsider for an independent calendar with explicit host start and shutdown.
- **ALT-003** [summer-stream 0.7.1](https://docs.rs/crate/summer-stream/0.7.1/source/src/lib.rs#66) constructs SeaStreamer clients during build and registers scheduled consumers. Replacing RedisStream would require validating persistence, reclaim and acknowledgements again.
- **ALT-004** [summer-redis 0.7.1](https://docs.rs/crate/summer-redis/0.7.1/source/src/lib.rs#25) creates another manager. [Store](../../api/src/store.rs) already sets private trust, timeout and retry policy. The [Summer source tree](https://github.com/summer-rs/summer-rs/tree/8b521bf11bbf0999219d15d954fb0ba894f19fa7) and the baseline locks show no MongoDB plugin to adopt. Keep the shared database handle. The stream publisher opens its own URL-based connection and blocking reads need a dedicated connection. Reject an unsupported private CA or unconfirmed durability.

## Implementation notes

- **IMP-001** The [optional interface](https://github.com/ChronoAIProject/chrono-app-runtime/blob/e20e5fb82810cab7970ae66d48b8de113fab90a6/examples/support/host.rs) declares jobs through `RuntimePlugin::new().task(...).install(&mut builder)?`. After `builder.build().await?`, the host calls `Running::start(&app, startup_timeout, shutdown_timeout).await?`. Use distinct business types for two instances with the same value type. Reject duplicate names and missing dependencies before work starts. Summer keys components by type and its plugin build method returns unit.
- **IMP-002** Only a worker acknowledgement proves readiness. If startup fails, return the failing job and reclaim earlier starts. Observe `running.failed()` alongside the host signal. Request cancellation through `running.shutdown()` and await completion or an explicit unresolved result. A cancelled request never proves a provider operation failed.
- **IMP-003** To withdraw the integration, stop admission, drain active work and reconcile outstanding receipts. Restore direct calls with the same operation keys, storage and consumer group. Never run two owners during a handoff.

## References

- **REF-001** [Requirements](../../spec/catalog.json) · [Host experiment](https://github.com/ChronoAIProject/chrono-app-template/issues/305)
- **REF-002** [Plugin contract](https://docs.rs/crate/summer/0.7.2/source/src/plugin/mod.rs#49) · [Component registration](https://docs.rs/crate/summer/0.7.2/source/src/app.rs#458)
- **REF-003** [RedisStream delivery and ACK](https://github.com/ChronoAIProject/chrono-kameo-es/blob/9102cd16f0f6a793662aabfd758453daec76dc47/src/messaging.rs#L327-L448) · [Shutdown tests](../../api/src/presence.rs)
