# Choosing and using chrono-app-runtime

[简体中文](README.zh.md) · [Application framework skill](../.agents/skills/app-frameworks/SKILL.md) · [API integration](../api/src/identity.rs) · [Example manifest](Cargo.toml) · [Example lockfile](Cargo.lock) · [Public library](https://github.com/ChronoAIProject/chrono-app-runtime/tree/2ca7e2af4e443c35006fb889f93207854c9d2a3e)

Start with one question. **When the caller sees success, what has already happened?** A booking page that receives committed revision 1 can show “Booking confirmed.” A page that receives a message ID can show “Request accepted” and look up the outcome later. The `handoff` function in the [booking example](https://github.com/ChronoAIProject/chrono-app-runtime/blob/2ca7e2af4e443c35006fb889f93207854c9d2a3e/tests/storage/commands.rs) exercises both paths with the same request.

## Where to start

Find the closest [business scenario](../docs/scenarios/README.md), compare the [patterns](../docs/patterns/README.md) and check the [failure sequence](../docs/anti-patterns/README.md) that could invalidate the guarantee. These references are in Chinese. Entries marked 设计 describe designs that still need implementation and verification.

Run the Rust exercises with dedicated test stores. [Booking receipts](booking.zh.md) separates admission, commit and visibility. [Latest checks](latest.zh.md) rejects late writes and measures per-user concurrency inside one executor. [Window standings](window.zh.md) separates local refresh from exclusive publication. The Chinese walkthroughs include commands, expected observations, recovery and cleanup. None of these exercises starts with the API.

| Question | Starting point |
|---|---|
| Which guarantee, enum or retry policy fits my operation? | [Six independent library examples](https://github.com/ChronoAIProject/chrono-app-runtime/blob/2ca7e2af4e443c35006fb889f93207854c9d2a3e/README.md) cover the contracts, faults and measurements. The six calls below link to the library. |
| How do I register components, handle HTTP requests and shut down? | Run this template’s [Summer board](examples/periodic.rs) and [shipping labels](examples/summer_jobs.rs). |
| How does the running API use the library? | [Signing keys](../api/src/identity.rs) share an on-demand refresher. [Summer](../api/src/main.rs) wires dependencies and routes. |

## How to choose

Consider one observable outcome at a time. Identify who may perform the operation, the business key, the point at which the caller needs confirmation, what may be lost, the deadline and how to handle a lost reply. In one sentence, state your choice, its guarantee, the cost you accept and the evidence for it. Explain why the closest alternative falls short. Give the failure action, the actual call and a counterexample to test. Pass the tradeoff directly at the call or registration site.

1. For a conditional document write, a direct read, a one-time claim, rate limiting or presence, check the [existing APIs](#existing-apis) first.
2. Choose a recoverable workflow for ordered steps, uncertain external effects, delays that must survive restarts or partial success. If a provider offers neither lookup nor deduplication, leave the outcome unknown when the caller permits it. Decline a guarantee of eventual success exactly once in that situation. Likewise, two disconnected sites cannot both commit the same key immediately and independently while guaranteeing a single global winner.
3. Choose an exclusive job when only the current owner may write the final result across replicas. A timer or incoming message can trigger the job. If each replica also needs its own view, specify the local publication and the global commit separately.
4. When only the latest value matters and you can rebuild it, refresh on demand for request-driven reads. Use periodic snapshots for updates even when idle. Choose `Audience::WhileSubscribed` for periodic updates only while someone is watching.
5. When every command matters, choose a durable command if success requires a committed revision. Choose a queued command if acknowledging receipt is enough. The consumer still commits the command durably. Verify the command, event, revision notice and query separately.

Ask only for missing information that changes the decision. Wait to generate a call until you have it. For “process bookings quickly,” ask whether the caller needs a committed booking or can accept a receipt and query later. “Run every night” leaves open whether each replica may build a view or the whole site must commit one result.

## Calls and receipts

Each link in the table opens a complete example. Copy the corresponding imports, types and business inputs along with the call. Rust imports start with `chrono_app_runtime`. The [default build](https://github.com/ChronoAIProject/chrono-app-runtime/blob/2ca7e2af4e443c35006fb889f93207854c9d2a3e/src/lib.rs) includes only on-demand refresh. Enable other modules with the Cargo features below. Importing the library starts no workers.

| Entry point and feature | Choice and required inputs | What success means and what can go wrong |
|---|---|---|
| [OnDemandRefresh](https://github.com/ChronoAIProject/chrono-app-runtime/blob/2ca7e2af4e443c35006fb889f93207854c9d2a3e/examples/refresh.rs) · default | Share one `OnDemandRefresh::new(RefreshTradeoff::RejectExpired)` per independent source. Pass a freshness predicate, a retry rule, a lazy fetch future and an error to `cache.get_or_refresh(fresh, retry_ready, fetch, cooldown_error).await` | A valid hit returns an `Arc<T>` immediately. Misses may wait and recheck. A failed fetch or cooldown leaves expired data unavailable. For updates without requests, choose periodic snapshots |
| [PeriodicSnapshot](https://github.com/ChronoAIProject/chrono-app-runtime/blob/2ca7e2af4e443c35006fb889f93207854c9d2a3e/examples/periodic.rs) · `periodic` | `PeriodicSnapshot::start(period, PeriodicTradeoff::SkipIntermediateWithin(max_age), Audience::Always, clock, load)?` requires a positive whole number of milliseconds for the period, a positive age limit, a UTC millisecond clock and a cancellation-safe loader | Intermediate revisions may be skipped. After local `Completion::Published(revision)`, check `board.read().await` for the `stale` flag or `Cold`, `Expired` or `Stopped`. Failure preserves the original timestamp. A ledger that needs every change cannot skip revisions |
| [DurableCommand](https://github.com/ChronoAIProject/chrono-app-runtime/blob/2ca7e2af4e443c35006fb889f93207854c9d2a3e/examples/durable_command.rs) · `commands` · `save` | Open a writer with `DurableCommand::WaitForCommitOrReportUnknown.open(journal)`, then call `writer.commit(&request, Ledger::history).await`. Partition by tenant and aggregate. Include the request ID, expected revision and input. Keep the history function pure | Wait for durable confirmation before returning `Committed { key, revision }`. Identical retries recover the original revision. Changed input conflicts. Wait for missing predecessors and reconcile lost replies. This path cannot acknowledge success before commit |
| [QueuedCommand](https://github.com/ChronoAIProject/chrono-app-runtime/blob/2ca7e2af4e443c35006fb889f93207854c9d2a3e/examples/queued_command.rs) · `commands` · `main` | `QueuedCommand::AcceptRedeliveryAndDelayedVisibility.enqueue(&commands, &request).await?`. Preserve the business key and record the message ID separately | `Accepted { key, message_id }` confirms admission after a local disk flush. Allow redelivery and delayed visibility. Reconcile a lost reply by the original key. Callers that require a committed result need the durable path |
| [ExclusiveJob](https://github.com/ChronoAIProject/chrono-app-runtime/blob/2ca7e2af4e443c35006fb889f93207854c9d2a3e/examples/exclusive_job.rs) · `commands` · `publish` | `ExclusiveJob::PauseWritesOnLostOwnership { lease_ms }.acquire(db, table, &key).await?` requires a dedicated collection, a scoped job key and a `NonZeroU32` lease in milliseconds | Only proceed with `Some(lease)`. Renew only if the business permits extending ownership. Publication to that document succeeds only when `lease.publish(result).await?` returns true. Takeover may take time. Stop writing on a missing lease or zero matches. Inspect the record after a lost reply. A lease cannot guarantee exactly one external effect |
| [RecoverableWorkflow](https://github.com/ChronoAIProject/chrono-app-runtime/blob/2ca7e2af4e443c35006fb889f93207854c9d2a3e/examples/recoverable_workflow.rs) · `workflow` · `recover` | `RecoverableWorkflow::new(db, scope, WorkflowTradeoff::PauseUntilReconciled { timeout_ms, max_retries }).await?` takes a `NonZeroU32` timeout and a `u16` retry budget shared across the operation. Bind an immutable input and plan reference and a `NonZeroU16` step count with `run.register(key, input_ref, steps).await?` | `run.drive(key, send, probe).await?` returns progress. Each step starts as `Unknown` before dispatch and advances only on a receipt. Accept pauses or `Exhausted`. Look for `Completed` for overall success. Use a conditional write when one atomic update suffices |

### Freshness, authorization and invalidation

- [On-demand refresh](https://github.com/ChronoAIProject/chrono-app-runtime/blob/2ca7e2af4e443c35006fb889f93207854c9d2a3e/src/refresh.rs) retains the attempt time after cancellation. Choose `RefreshTradeoff::ServeLastSuccessUpTo(limit)` only if old data is safe during cooldown or after a failed fetch. The limit is inclusive and runs from the last success. The `fresh` predicate still governs ordinary hits, so include any hard age limit there too. The API’s [signing key policy](../api/src/auth_policy.rs) refreshes a missing key once the cache is 5 seconds old, requires a new fetch at 300 seconds and imposes a 5-second retry cooldown. For immutable files, key the cache by authorization scope, user, resource and version. Check the original access deadline before reading and again before returning data. Hits never extend access.
- For [periodic snapshots](https://github.com/ChronoAIProject/chrono-app-runtime/blob/2ca7e2af4e443c35006fb889f93207854c9d2a3e/src/periodic.rs), hold a `board.subscribe()` receiver for each viewer. With `Audience::WhileSubscribed`, dropping the last receiver prevents new idle reads. A new subscriber waits for the next window or invalidation. Set I/O timeouts in the loader. Return `Some((revision, complete_view))` on success and `None` on failure. Age runs from successful local publication. Reading the same revision successfully resets that time. If acquisition age matters, preserve a trusted source timestamp and check expiry on reads and display.
- Use `board.invalidate(Change::Revision(revision)).await` when a revision covers the whole view. Use `board.invalidate(Change::Key(key)).await` when each changed object needs inspection. Success acknowledges that the actor recorded the change. During a load, repeated keys coalesce and distinct keys remain pending. More than 64 distinct pending keys trigger `Scope::All`. Even for `Scope::Keys`, return a complete replacement view. The [boundary tests](https://github.com/ChronoAIProject/chrono-app-runtime/blob/2ca7e2af4e443c35006fb889f93207854c9d2a3e/tests/periodic.rs) exercise both 64 and 65 keys.

## Run and stop the examples

Use Rust 1.97.0 at the template root. Each program listens on loopback, runs independently of clients and stops on Ctrl+C. Omit the port setting to use the random port printed on startup. A cold build needs access to the locked public dependencies. Both examples use inline configuration. Summer may warn about a missing `./config/app.toml`.

### Publish a board before the first visit

```sh
export BOARD_FILE="$(mktemp)"
printf '7\n' > "$BOARD_FILE"
printf 'Source file %s\n' "$BOARD_FILE"
BOARD_PORT=38101 cargo +1.97.0 run --locked --manifest-path app-runtime/Cargo.toml --features periodic --example periodic
```

The [board](examples/periodic.rs) prints the GET address after its first publication. In another terminal set `BOARD_FILE` to the absolute path printed above. Replace the source without visiting the page. Allow the next 250 ms window to publish before sending the first GET.

```sh
printf '9\n' > "$BOARD_FILE.next"
mv "$BOARD_FILE.next" "$BOARD_FILE"
curl -i http://127.0.0.1:38101/board
```

Expect 200 and the body `9`. Supply a nondecreasing unsigned revision. A failed load leaves the prior timestamp unchanged. After one second without a valid publication the handler returns 503. An initial load failure stops startup. Each replica can skip revisions. Use a separate exclusive job for a single shared publication. Remove your temporary source file after stopping.

### Accept a shipment and look up the print receipt

Set `MONGODB_URI` and `REDIS_URL` for isolated services. Redis 7.2+ needs Streams, AOF, `noeviction`, `CONFIG GET` and `WAITAOF`. Use `appendfsync always` locally. The example rejects a private `REDIS_CA_FILE`. Keep TLS verification on. Compose keeps storage ports internal. For a managed rehearsal, follow the [lab guide](../docs/reliability-lab.md) and run `mise run app-dev lab-contracts`.

```sh
export MONGODB_DATABASE="shipping_$(uuidgen | tr -d '-')"
export LABEL_TENANT=warehouse
printf 'Database %s\n' "$MONGODB_DATABASE"
LABEL_PORT=38102 cargo +1.97.0 run --locked --manifest-path app-runtime/Cargo.toml --features commands,workflow --example summer_jobs
```

Use a second terminal for the two requests. Tenant names allow 1–64 ASCII letters, digits or hyphens. This local example has no authentication. Derive the tenant from authorization in an actual service.

```sh
curl -i -X POST http://127.0.0.1:38102/labels/42
curl -i http://127.0.0.1:38102/labels/42
```

The [shipping app](examples/summer_jobs.rs) accepts positive shipment numbers. A zero returns 400. The 202 response carries `shipment` and `message_id` after local Redis persistence. A 503 response with `Rejected` means this submission did not enqueue. With `Unknown`, reconcile by the same key. Registration alone cannot print. A real delivery can proceed even after the HTTP client disconnects.

- A GET showing `Ready` proves registration only. For `Unknown`, check tenant, shipment, step and input. Verify `Completed` with the original print `receipt`. Resubmitting the shipment can yield another message ID with the same print receipt.
- The printer uses a separate `printer` collection. A confirmed rejection with no retries left records `Exhausted`. Acknowledge only durable completion or terminal rejection. Leave unverified effects pending.
- Keep the stream `<database>:<tenant>:labels` and group `label-workers` stable. The example allows one in-flight job per instance, a five-second takeover threshold, a one-second step timeout and zero automatic resends. Revisit these choices with measured processing time, pauses, network tail latency and provider lookup guarantees.

### Add a worker to an existing host

1. Register typed business components on your Summer builder. Wrap distinct instances of the same type in separate newtypes. Bind the operation's tradeoff in the business callback. Install it with `RuntimePlugin::new().task("name", callback).install(&mut builder)?`. The API needs no plugin to refresh issuer keys.
2. After `build().await?`, call `Running::start(&app, startup, grace).await?`. Call `worker.ready()` after the board publishes or after the shipping worker verifies persistence and the group. The latter establishes admission readiness. The dedicated blocking reader may still be connecting. Pass the stop notification to the native consumer.
3. The [shared host](examples/host.rs) waits for a signal or a worker failure, stops admission and claims, then drains HTTP and in-flight work. HTTP gets three seconds. The worker startup and shutdown budgets are three seconds each for the board and ten each for shipping. Check the exit status. Both applications preserve user data. Restart with the same database, tenant and group. Reconcile outstanding work before rolling back.

To extend the [existing API](../api/src/main.rs), return `Running` with the router from `mount` and `router` so `host` can handle the original signal and worker failures together. Keep the existing `serve` path, two-second WebSocket handshakes, original three-second group deadline and Presence shutdown and join. The current API uses on-demand refresh and needs no such change.

The [board driver](tests/board/acceptance.rs) and [shipping driver](tests/shipping/recovery.rs) own the loopback clients and fault injection. The isolated test account needs MongoDB `collMod`, Redis `RENAMENX` and permission to remove the disposable database and streams. Only tests use `TEST_MONGODB_URI`, `TEST_REDIS_URL` and disposable data. Optionally provide separate `TEST_REDIS_NO_AOF_URL` and `TEST_REDIS_DENIED_URL` instances to exercise persistence and capacity failures. The second command needs test stores.

```sh
cargo +1.97.0 test --locked --manifest-path app-runtime/Cargo.toml --all-features
cargo +1.97.0 test --locked --manifest-path app-runtime/Cargo.toml --all-features --example summer_jobs -- --ignored --exact application_job_recovery --show-output
```

## Existing APIs

| Business need | What to reuse and where its guarantee ends |
|---|---|
| Write one document | [Policy::save](../api/src/permissions.rs) uses a unique insert for revision 0, then replaces the document by organization and `expected_revision` while incrementing the revision. A duplicate insert or zero matches yields a conflict. The discussion handler’s [load_row](../api/src/discussions.rs) guards writes by observed visibility. Two edits with the same visibility can both succeed |
| Initialize once or claim a credential | [Store::threads](../api/src/store.rs) creates indexes with `OnceCell::get_or_try_init` and can retry a failed initialization. [ReplayGuard::claim](../api/src/replay.rs) shares durable storage across replicas and rejects reuse of a valid credential |
| Show the current connection count or serialize local callbacks | [Presence::start](../api/src/presence.rs) uses Kameo for local ordering. WebSocket and `watch` deliver current values. Fetch a new snapshot on reconnect. Across nodes, use Pub/Sub for hints that may be lost and check leases and connection generations separately |
| Rebuild a query view | [rebuild](https://github.com/ChronoAIProject/chrono-app-runtime/blob/2ca7e2af4e443c35006fb889f93207854c9d2a3e/tests/storage/commands.rs) calls `Journal::project_at_least` to update a `MongoProjection`. Distinguish `Missing`, `Behind`, `Ready` and storage errors. Record withdrawals at a higher revision. Recover missed notifications from the authoritative snapshot and subsequent events |
| Write back in order under one owner | [single_writer](https://github.com/ChronoAIProject/chrono-app-runtime/blob/2ca7e2af4e443c35006fb889f93207854c9d2a3e/tests/storage/commands.rs) uses a dedicated `RedisQueue` key and `Entity::write_behind_with_queue`. The `execute` call confirms queue admission only. Stop admission, call `writer.flush().await?` and wait for the old writer to exit before handoff |
| Coordinate browser tabs, limit transfers or export metrics | Let the browser handle visibility, cross-tab coordination and cancellation on unload. Use a separate semaphore and timeouts for transfers. Reject excess work with `try_acquire_owned`, release permits on cancellation and isolate blocking work in its own pool. For samples that may be lost, use tracing with a shutdown deadline. Keep business receipts independent of metric export |

## Design and recovery

The public [chrono-app-runtime](https://github.com/ChronoAIProject/chrono-app-runtime/tree/2ca7e2af4e443c35006fb889f93207854c9d2a3e) repository maintains the six strategies, library tests, compile-fail cases and five strict Verus checks. The template maintains the API, Summer applications and their storage tests. [Library examples](https://github.com/ChronoAIProject/chrono-app-runtime/blob/2ca7e2af4e443c35006fb889f93207854c9d2a3e/README.md) and both manifests point to the same revision. The application owns identity, business data and runtime configuration. Distinct receipt types keep callers from treating a message ID as a committed revision. Add a strategy only when the existing APIs and six strategies cannot meet a reproducible business requirement.

The [API manifest](../api/Cargo.toml) and [example manifest](Cargo.toml) pin `chrono-app-runtime` with `rev` to the same commit merged into the library’s `main` branch. They build independently with separate [API](../api/Cargo.lock) and [example](Cargo.lock) lockfiles. On upgrade, verify that both manifests and both lockfiles identify the same full commit, check the library’s results for that revision and rerun the consumer checks. Builds require neither a sibling checkout nor a shared Cargo workspace.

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

- [Summer](../api/src/main.rs) wires components into the existing Tokio runtime. The API uses on-demand refresh for [signing keys](../api/src/identity.rs). The host explicitly enables other paths as needed. A local actor cannot exclude another replica. [Exclusive publication](https://github.com/ChronoAIProject/chrono-app-runtime/blob/2ca7e2af4e443c35006fb889f93207854c9d2a3e/src/commands.rs) checks server time, owner, generation and the absence of a result in the same document. Keep loading separate from publication and external I/O out of replayable decisions.
- The [StorageScenario example](https://github.com/ChronoAIProject/chrono-kameo-es/blob/9102cd16f0f6a793662aabfd758453daec76dc47/examples/order.rs) in [chrono-kameo-es 0.7.0](https://github.com/ChronoAIProject/chrono-kameo-es/tree/9102cd16f0f6a793662aabfd758453daec76dc47) shows the storage combinations. [RedisStream](https://github.com/ChronoAIProject/chrono-kameo-es/blob/9102cd16f0f6a793662aabfd758453daec76dc47/src/messaging.rs) uses JSON. Partition streams by application, environment, tenant, protocol version and purpose. Keep writer and projection group names stable and consumer names unique. The [library booking example](https://github.com/ChronoAIProject/chrono-app-runtime/blob/2ca7e2af4e443c35006fb889f93207854c9d2a3e/tests/storage/commands.rs) isolates each run by database name. Its `booking-writers` and `booking-projection` consumers process one item at a time and use a 30-second takeover interval. Measure the longest processing time, pauses and network tail latency under your own workload. Give blocking reads a dedicated connection.
- Publish a notice after the durable commit, then acknowledge the command. Acknowledge the notice after the [projection](https://github.com/ChronoAIProject/chrono-kameo-es/blob/9102cd16f0f6a793662aabfd758453daec76dc47/src/projection.rs) succeeds. After three unsuccessful deliveries, keep the original ID and pending entry. Restore missing predecessors or repair the input, reconcile by business key and link old and new IDs. The example has only a booking and a withdrawal per stream. Keep history for the entire retry window. Preserve all events if full replay is required and split aggregates before they outgrow a document.
- [Retention and capacity](https://github.com/ChronoAIProject/chrono-kameo-es/blob/9102cd16f0f6a793662aabfd758453daec76dc47/docs/stream-retention.md) depend on the oldest unread and pending entries across all required groups. Acknowledgement alone does not free all space. Trim only a safely consumed prefix that meets recovery and retention requirements. Budget for measured bytes per item, arrival rate and the longest outage, allowing for existing data, groups and AOF overhead. Refuse new admissions when space runs short. Recovery throughput must exceed arrivals.
- Scope each [workflow](https://github.com/ChronoAIProject/chrono-app-runtime/blob/2ca7e2af4e443c35006fb889f93207854c9d2a3e/src/workflow.rs) by application, tenant and provider quota. Identify progress by scope and business key and update it conditionally by revision. Use the operation and step as the external idempotency key. Use attempt numbers for tracing only. Run `run.due().await?` at startup and on schedule independently of incoming work, with bounded concurrency across keys. The `run.defer_scope(deadline).await?` call can only extend a cooldown and pauses future admissions. Reconcile requests already sent. Resend only after proving the original request stopped without effect or that the provider’s deduplication window still covers a replay. Compensate only confirmed steps that the business permits you to reverse.

## New applications, upgrades and rollback

The [previous four examples](https://github.com/ChronoAIProject/chrono-app-template/tree/01c84b2e88f7ba27a6119171d5feb15997aa23a9/app-runtime/examples) remain available at their original commit. Existing applications can keep using those files. Compare paths and preserve local edits before adopting the new applications.

**Start a new application.** Summer, MongoDB and Redis are enabled by default. Follow the [local setup guide](../README.md). Run `mise run app-dev` from the repository root and stop with `mise run app-dev down`. [Managed creation](../infra/chrono-cd/src/release.rs) requests both add-ons. [Deployment checks](../infra/chrono-cd/src/deploy.rs) require platform support for `redis.enabled`, sufficient quota and a ready Redis instance. Service image updates preserve existing add-ons and bindings.

The [API connection](../api/src/store.rs) accepts `REDIS_URL` and `REDIS_CA_FILE`. The [messaging client](https://github.com/ChronoAIProject/chrono-kameo-es/blob/9102cd16f0f6a793662aabfd758453daec76dc47/src/messaging.rs) accepts a URL only and cannot take a private CA. If the deployment needs a private trust root or you have yet to verify disk flushes, retention and failover, keep the existing processing path. Do not promise durable admission or disable certificate checks. Adding a connection leaves the assertion provider unchanged.

**Update an existing application.** You can keep all your business code unchanged. Record the current version, manifests, lockfiles, configuration, data and receipts. Compare files against a pinned template commit in a clean worktree. Skip identical files and preserve any conflicting customizations. Repeat these checks if you apply the update again.

The [guide from template PR #297](https://github.com/ChronoAIProject/chrono-app-template/blob/fd531a85a1d93ba6f9c077868bc8f1b08a72577e/app-runtime/README.md#new-applications-upgrades-and-rollback) and [sample upgrade results](https://github.com/ChronoAIProject/chrono-app-template/issues/288#issuecomment-8120622077) document the version that shipped the library in the template. Apps using that version can retain their existing code, dependencies, build inputs and lockfiles. To try the new examples, use a separate template checkout so you can leave a directory still used by the old API intact.

1. **Keep the application unchanged.** No new dependency is required until you adopt a feature. Optionally bring in just the examples as described below and run the commands above at the host root. Keep the old API code, both API Cargo files, images, permissions, data, consumer groups and deployment bindings intact. Check existing MongoDB-only and Redis-enabled configurations separately.
2. **Switch one module.** Copy the `chrono-app-runtime` Git dependency from the [template API manifest](../api/Cargo.toml) into the host’s `api/Cargo.toml` and inspect the updated `api/Cargo.lock`. For example, switch only module A to `chrono_app_runtime::refresh` for signing keys. The default library build depends directly on Tokio alone. Retain module B’s implementation. Compare access, receipts and existing data for A and B using the same inputs. For messaging, enable `commands` and check the Kameo and ES dependency sources and protocols.
3. **Run both versions and roll back.** Keep old instances responsible for the old protocol. Verify capabilities, close admission and drain old handlers before routing writes for one scope to the new path. To roll back, stop new writes first. Keep consumers that decode the new format until both groups have no unread, in-flight, pending or unresolved work. Check the committed revision and query by the original key before restoring the previous entry point. Version 0.5.1 of `chrono-kameo-es` can take over only the original format. Follow the existing [assertion bridge procedure](../api/README.md#assertion-recovery). Restore the original calls, manifest, lockfile and build inputs for that module. Verify existing data and untouched modules. Keep all confirmed outcomes.

| Stage | Merge these entries at the same paths in the host |
|---|---|
| Optional examples | Copy the manifest, lockfile, `examples/`, `tests/`, both guides and the three tutorials (`booking.zh.md`, `latest.zh.md`, `window.zh.md`) under `app-runtime/`. Open links outside this directory in the full template at the same commit. Files with those names in the host may differ. Merge the example checks in [FILEMAP.json](../.chrono-harness/FILEMAP.json), [projects.json](../.chrono-harness/projects.json), [workflow.json](../.chrono-harness/workflow.json), [ci/check.json](../.chrono-harness/ci/check.json) and [ci/app-jobs.sh](../.chrono-harness/ci/app-jobs.sh), plus the build output directory in [.gitignore](../.gitignore) |
| Example CI | Example test selection, inputs, services and steps from [api.yml](../.github/workflows/api.yml) and [publish.yml](../.github/workflows/publish.yml). Preserve the host’s other jobs |
| One module | The [production](../api/Dockerfile) and [development](../infra/local/api.Dockerfile) images fetch the Git dependency using the API manifest and lockfile. Once all callers of the old library have migrated and passed their checks, remove its copy steps, [build context](../.dockerignore) exceptions and local registrations. Preserve unrelated host checks |
