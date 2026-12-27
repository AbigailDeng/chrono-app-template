# Choosing and using app-runtime

[简体中文](README.zh.md) · [Application framework skill](../.agents/skills/app-frameworks/SKILL.md) · [API integration](../api/src/identity.rs) · [Cargo features](Cargo.toml) · [Dependency lockfile](Cargo.lock)

Start with one question. **When the caller sees success, what has already happened?** A booking page that receives committed revision 1 can show “Booking confirmed.” A page that receives a message ID can show “Request accepted” and look up the outcome later. The `handoff` function in the [booking example](examples/commands.rs) exercises both paths with the same request.

## How to choose

Consider one observable outcome at a time. Identify who may perform the operation, the business key, the point at which the caller needs confirmation, what may be lost, the deadline and how to handle a lost reply. In one sentence, state your choice, its guarantee, the cost you accept and the evidence for it. Explain why the closest alternative falls short. Give the failure action, the actual call and a counterexample to test. Pass the tradeoff directly at the call or registration site.

1. For a conditional document write, a direct read, a one-time claim, rate limiting or presence, check the [existing APIs](#existing-apis) first.
2. Choose a recoverable workflow for ordered steps, uncertain external effects, delays that must survive restarts or partial success. If a provider offers neither lookup nor deduplication, leave the outcome unknown when the caller permits it. Decline a guarantee of eventual success exactly once in that situation. Likewise, two disconnected sites cannot both commit the same key immediately and independently while guaranteeing a single global winner.
3. Choose an exclusive job when only the current owner may write the final result across replicas. A timer or incoming message can trigger the job. If each replica also needs its own view, specify the local publication and the global commit separately.
4. When only the latest value matters and you can rebuild it, refresh on demand for request-driven reads. Use periodic snapshots for updates even when idle. Choose `Audience::WhileSubscribed` for periodic updates only while someone is watching.
5. When every command matters, choose a durable command if success requires a committed revision. Choose a queued command if acknowledging receipt is enough. The consumer still commits the command durably. Verify the command, event, revision notice and query separately.

Ask only for missing information that changes the decision. Wait to generate a call until you have it. “Use Redis and make it fast” leaves open when to acknowledge success and whether changes may be coalesced. “Run every night” leaves open whether each replica may build a view or the whole site must commit one result.

## Calls and receipts

Each link in the table opens a complete example. Copy the corresponding imports, types and business inputs along with the call. Rust paths start with `app_runtime`. The [default build](src/lib.rs) includes only on-demand refresh. Enable other modules with the Cargo features below. Importing the library starts no workers.

| Entry point and feature | Choice and required inputs | What success means and what can go wrong |
|---|---|---|
| [OnDemandRefresh](examples/refresh.rs) · default | Share one `OnDemandRefresh::new(RefreshTradeoff::RejectExpired)` per independent source. Pass a freshness predicate, a retry rule, a lazy fetch future and an error to `cache.get_or_refresh(fresh, retry_ready, fetch, cooldown_error).await` | A valid hit returns an `Arc<T>` immediately. Misses may wait and recheck. A failed fetch or cooldown leaves expired data unavailable. For updates without requests, choose periodic snapshots |
| [PeriodicSnapshot](examples/periodic.rs) · `periodic` | `PeriodicSnapshot::start(period, PeriodicTradeoff::SkipIntermediateWithin(max_age), Audience::Always, clock, load)?` requires a positive whole number of milliseconds for the period, a positive age limit, a UTC millisecond clock and a cancellation-safe loader | Intermediate revisions may be skipped. After local `Completion::Published(revision)`, check `board.read().await` for the `stale` flag or `Cold`, `Expired` or `Stopped`. Failure preserves the original timestamp. A ledger that needs every change cannot skip revisions |
| [DurableCommand](examples/commands.rs) · `commands` · `submit` | Open a writer with `DurableCommand::WaitForCommitOrReportUnknown.open(journal)`, then call `writer.commit(&request, Ledger::history).await`. Partition by tenant and aggregate. Include the request ID, expected revision and input. Keep the history function pure | Wait for durable confirmation before returning `Committed { key, revision }`. Identical retries recover the original revision. Changed input conflicts. Wait for missing predecessors and reconcile lost replies. This path cannot acknowledge success before commit |
| [QueuedCommand](examples/commands.rs) · `commands` · `handoff` | `QueuedCommand::AcceptRedeliveryAndDelayedVisibility.enqueue(&commands, &request).await?`. Preserve the business key and record the message ID separately | `Accepted { key, message_id }` confirms admission after a local disk flush. Allow redelivery and delayed visibility. Reconcile a lost reply by the original key. Callers that require a committed result need the durable path |
| [ExclusiveJob](examples/commands.rs) · `commands` · `exclusive` | `ExclusiveJob::PauseWritesOnLostOwnership { lease_ms }.acquire(db, table, &key).await?` requires a dedicated collection, a scoped job key and a `NonZeroU32` lease in milliseconds | Renew after receiving `Some(lease)`. Publication to that document succeeds only when `lease.publish(result).await?` returns true. Takeover may take time. Stop writing on a missing lease or zero matches. Inspect the record after a lost reply. A lease cannot guarantee exactly one external effect |
| [RecoverableWorkflow](examples/workflow.rs) · `workflow` · `worker` | `RecoverableWorkflow::new(db, scope, WorkflowTradeoff::PauseUntilReconciled { timeout_ms, max_retries }).await?` takes a `NonZeroU32` timeout and a `u16` retry budget shared across the operation. Bind an immutable input and plan reference and a `NonZeroU16` step count with `run.register(key, input_ref, steps).await?` | `run.drive(key, send, probe).await?` returns progress. Each step starts as `Unknown` before dispatch and advances only on a receipt. Accept pauses or `Exhausted`. Look for `Completed` for overall success. Use a conditional write when one atomic update suffices |

### Freshness, authorization and invalidation

- [On-demand refresh](src/refresh.rs) retains the attempt time after cancellation. Choose `RefreshTradeoff::ServeLastSuccessUpTo(limit)` only if old data is safe during cooldown or after a failed fetch. The limit is inclusive and runs from the last success. The `fresh` predicate still governs ordinary hits, so include any hard age limit there too. The API’s [signing key policy](../api/src/auth_policy.rs) refreshes a missing key once the cache is 5 seconds old, requires a new fetch at 300 seconds and imposes a 5-second retry cooldown. For immutable files, key the cache by authorization scope, user, resource and version. Check the original access deadline before reading and again before returning data. Hits never extend access.
- For [periodic snapshots](src/periodic.rs), hold a `board.subscribe()` receiver for each viewer. With `Audience::WhileSubscribed`, dropping the last receiver prevents new idle reads. A new subscriber waits for the next window or invalidation. Set I/O timeouts in the loader. Return `Some((revision, complete_view))` on success and `None` on failure. Age runs from successful local publication.
- Use `board.invalidate(Change::Revision(revision)).await` when a revision covers the whole view. Use `board.invalidate(Change::Key(key)).await` when each changed object needs inspection. Success acknowledges that the actor recorded the change. During a load, repeated keys coalesce and distinct keys remain pending. More than 64 distinct pending keys trigger `Scope::All`. Even for `Scope::Keys`, return a complete replacement view. The [boundary tests](tests/periodic.rs) exercise both 64 and 65 keys.

## Run and stop the examples

Start at the repository root with Rust 1.97.0 installed through rustup. The regular tests, `refresh` and `periodic` require no running services. For the last two examples, use **disposable instances reachable from your host**. The [local application cluster](../infra/local/compose.yaml) keeps its MongoDB and Redis ports inside the container network.

- For `commands`, set `TEST_MONGODB_URI` and `TEST_REDIS_URL`. Use Redis 7.2+ with Streams, `CONFIG GET`, AOF, `WAITAOF` and `noeviction`. The example rejects `TEST_REDIS_CA_FILE` and URLs that disable certificate verification.
- For `workflow`, set only `TEST_MONGODB_URI` and allow index creation and `collMod` in the test database. Each example cleans up the temporary databases or keys it creates. Service accounts do not need the examples’ cleanup privileges.

```sh
cd app-runtime
cargo +1.97.0 test --locked --all-features
cargo +1.97.0 run --locked --example refresh -- reject-expired
cargo +1.97.0 run --locked --features periodic --example periodic
cargo +1.97.0 run --locked --features commands --example commands
cargo +1.97.0 run --locked --features workflow --example workflow
```

Check for exit code 0 and compare the output with the table. All four examples exit on their own. Normal API startup skips the examples.

| Example | Expected result |
|---|---|
| `refresh` | `fresh value = 42`. You can replace the argument with `max-age-ms=5000`. Missing, unknown or conflicting arguments and zero age limits fail before the fetch |
| `periodic` | `background=9 requests=0` followed by `first_get=9`. The actor and HTTP server then stop |
| `commands` | `handoff accepted=<message ID> committed=1 rollback=1 pending=0`. The exclusive job also asserts that expired leases and duplicate publications fail |
| `workflow` | `key=batch phase=Completed attempts=3 receipts=2`. Recovery after a failed local write and recovery of a slow operation both report `effects=1` |

When shutting down a service, stop admission and scheduling first. On-demand refresh has no background task. Call `board.shutdown().await` for periodic snapshots. Stop consumers from claiming new work, drain in-flight commands, stop the actors and wait for them to exit. An exclusive job can release an unfinished claim with `lease.release().await` once it stops writing. Preserve unresolved workflow records for reconciliation after restart. Release connections last.

## Existing APIs

| Business need | What to reuse and where its guarantee ends |
|---|---|
| Write one document | [Policy::save](../api/src/permissions.rs) uses a unique insert for revision 0, then replaces the document by organization and `expected_revision` while incrementing the revision. A duplicate insert or zero matches yields a conflict. The discussion handler’s [load_row](../api/src/discussions.rs) guards writes by observed visibility. Two edits with the same visibility can both succeed |
| Initialize once or claim a credential | [Store::threads](../api/src/store.rs) creates indexes with `OnceCell::get_or_try_init` and can retry a failed initialization. [ReplayGuard::claim](../api/src/replay.rs) shares durable storage across replicas and rejects reuse of a valid credential |
| Show the current connection count or serialize local callbacks | [Presence::start](../api/src/presence.rs) uses Kameo for local ordering. WebSocket and `watch` deliver current values. Fetch a new snapshot on reconnect. Across nodes, use Pub/Sub for hints that may be lost and check leases and connection generations separately |
| Rebuild a query view | [rebuild](examples/commands.rs) calls `Journal::project_at_least` to update a `MongoProjection`. Distinguish `Missing`, `Behind`, `Ready` and storage errors. Record withdrawals at a higher revision. Recover missed notifications from the authoritative snapshot and subsequent events |
| Write back in order under one owner | [single_writer](examples/commands.rs) uses a dedicated `RedisQueue` key and `Entity::write_behind_with_queue`. The `execute` call confirms queue admission only. Stop admission, call `writer.flush().await?` and wait for the old writer to exit before handoff |
| Coordinate browser tabs, limit transfers or export metrics | Let the browser handle visibility, cross-tab coordination and cancellation on unload. Use a separate semaphore and timeouts for transfers. Reject excess work with `try_acquire_owned`, release permits on cancellation and isolate blocking work in its own pool. For samples that may be lost, use tracing with a shutdown deadline. Keep business receipts independent of metric export |

## Design and recovery

The library ships as a path dependency with its examples at the same commit. This avoids duplicating refresh locks and cooldown logic across modules and coordinating a separate library release. Distinct receipt types keep a message ID from being mistaken for a committed revision. Add a strategy only for a reproducible business requirement that neither the six options nor the existing APIs can meet. The application owns identity, business data and runtime configuration.

```text
Summer registers Application, MongoDB Database and the configured Redis ConnectionManager
  +-> Axum -> Keys -> on-demand refresh -> valid snapshot or identity error
  +-> host starts a Kameo timer -> periodic snapshot -> subscription or GET
  +-> authorized request -> durable command -> Entity -> MongoDB journal and snapshot -> revision
  +-> enqueue -> Redis writer group -> same durable commit -> notice -> acknowledge command
  |                                                     +-> MongoProjection -> acknowledge notice
  +-> timer or message -> acquire lease -> conditional publication to the same document or lost lease
  +-> due record -> workflow attempt -> reconcile with provider -> advance, pause or finish
```

- [Summer](../api/src/main.rs) wires components into the existing Tokio runtime. The API uses on-demand refresh for [signing keys](../api/src/identity.rs). The host explicitly enables other paths as needed. A local actor cannot exclude another replica. [Exclusive publication](src/commands.rs) checks server time, owner, generation and the absence of a result in the same document. Keep loading separate from publication and external I/O out of replayable decisions.
- The [StorageScenario example](https://github.com/ChronoAIProject/chrono-kameo-es/blob/9102cd16f0f6a793662aabfd758453daec76dc47/examples/order.rs) in [pinned version 0.7.0](https://github.com/ChronoAIProject/chrono-kameo-es/tree/9102cd16f0f6a793662aabfd758453daec76dc47) shows the storage combinations. [RedisStream](https://github.com/ChronoAIProject/chrono-kameo-es/blob/9102cd16f0f6a793662aabfd758453daec76dc47/src/messaging.rs) uses JSON. Partition streams by application, environment, tenant, protocol version and purpose. Keep writer and projection group names stable and consumer names unique. The example isolates each run by database name. Its `booking-writers` and `booking-projection` consumers process one item at a time and use a 30-second takeover interval. Measure the longest processing time, pauses and network tail latency under your own workload. Give blocking reads a dedicated connection.
- Publish a notice after the durable commit, then acknowledge the command. Acknowledge the notice after the [projection](https://github.com/ChronoAIProject/chrono-kameo-es/blob/9102cd16f0f6a793662aabfd758453daec76dc47/src/projection.rs) succeeds. After three unsuccessful deliveries, keep the original ID and pending entry. Restore missing predecessors or repair the input, reconcile by business key and link old and new IDs. The example has only a booking and a withdrawal per stream. Keep history for the entire retry window. Preserve all events if full replay is required and split aggregates before they outgrow a document.
- [Retention and capacity](https://github.com/ChronoAIProject/chrono-kameo-es/blob/9102cd16f0f6a793662aabfd758453daec76dc47/docs/stream-retention.md) depend on the oldest unread and pending entries across all required groups. Acknowledgement alone does not free all space. Trim only a safely consumed prefix that meets recovery and retention requirements. Budget for measured bytes per item, arrival rate and the longest outage, allowing for existing data, groups and AOF overhead. Refuse new admissions when space runs short. Recovery throughput must exceed arrivals.
- Scope each [workflow](src/workflow.rs) by application, tenant and provider quota. Identify progress by scope and business key and update it conditionally by revision. Use the operation and step as the external idempotency key. Use attempt numbers for tracing only. Run `run.due().await?` at startup and on schedule independently of incoming work, with bounded concurrency across keys. The `run.defer_scope(deadline).await?` call can only extend a cooldown and pauses future admissions. Reconcile requests already sent. Resend only after proving the original request stopped without effect or that the provider’s deduplication window still covers a replay. Compensate only confirmed steps that the business permits you to reverse.

## New applications, upgrades and rollback

**Start a new application.** Summer, MongoDB and Redis are enabled by default. Follow the [local setup guide](../README.md). Run `mise run app-dev` from the repository root and stop with `mise run app-dev down`. [Managed creation](../infra/chrono-cd/src/release.rs) requests both add-ons. [Deployment checks](../infra/chrono-cd/src/deploy.rs) require platform support for `redis.enabled`, sufficient quota and a ready Redis instance. Service image updates preserve existing add-ons and bindings.

The [API connection](../api/src/store.rs) accepts `REDIS_URL` and `REDIS_CA_FILE`. The [messaging client](https://github.com/ChronoAIProject/chrono-kameo-es/blob/9102cd16f0f6a793662aabfd758453daec76dc47/src/messaging.rs) accepts a URL only and cannot take a private CA. If the deployment needs a private trust root or you have yet to verify disk flushes, retention and failover, keep the existing processing path. Do not promise durable admission or disable certificate checks. Adding a connection leaves the assertion provider unchanged.

**Update an existing application.** Start from a pinned template commit and a clean worktree. Resolve paths below from the repository root. Compare same-name files first, skip identical content and stop on conflicts with originals intact. Repeat the same checks on a second application of the update.

1. **Bring in the library without adopting it.** Copy the tracked `app-runtime/` tree to the same path in the host, including its manifest, lockfile, sources, examples, tests and guides. Merge the library’s own registrations. Leave the old API’s build and test dependencies unchanged. Preserve application sources, both API Cargo files, images, configuration, environment, identity and permissions, data, consumer groups and deployment bindings. Verify the standalone library as above and check that the original application still works.
2. **Switch one module.** Add `app-runtime = { path = "../app-runtime" }` to the host’s `api/Cargo.toml` and inspect the `api/Cargo.lock` diff. The default feature set depends only on Tokio. Update the build inputs below and change one caller, for example signing key retrieval. Check behavior with the original configuration before and after the switch, including an untouched module. Enable `commands` separately for messaging. Check Git sources before passing Kameo or ES types across crates, since types from different package sources are distinct.
3. **Run both versions and roll back.** Keep old instances responsible for the old protocol. Verify capabilities, close admission and drain old handlers before routing writes for one scope to the new path. To roll back, stop new writes first. Keep consumers that decode the new format until both groups have no unread, in-flight, pending or unresolved work. Check the committed revision and query by the original key before restoring the previous entry point. Version 0.5.1 can take over only the original format. Follow the existing [assertion bridge procedure](../api/README.md#assertion-recovery). After reverting the module, verify existing data and untouched modules. Keep all confirmed outcomes.

| Stage | Merge these entries at the same paths in the host |
|---|---|
| Library registration | Library and test entries in [FILEMAP.json](../.chrono-harness/FILEMAP.json), [projects.json](../.chrono-harness/projects.json), [workflow.json](../.chrono-harness/workflow.json), [ci/check.json](../.chrono-harness/ci/check.json) and [ci/app-jobs.sh](../.chrono-harness/ci/app-jobs.sh), plus the build output directory in [.gitignore](../.gitignore) |
| Library CI | Runtime test selection, inputs, services and steps from [api.yml](../.github/workflows/api.yml) and [publish.yml](../.github/workflows/publish.yml). Preserve the host’s other jobs |
| One module | Include `app-runtime/Cargo.toml` and `app-runtime/src/` from the repository root in the [production image](../api/Dockerfile), [development image](../infra/local/api.Dockerfile) and [build context](../.dockerignore). Register the API’s build and test dependencies on the modules it actually uses |
