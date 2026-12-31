# Architecture and data

**English** · [简体中文](architecture.zh.md)

Follow requests through the web app and API, then choose how your own app acknowledges writes, recovers state and serves queries.

<a id="business-design"></a>

## Designing for the default deployment

**New apps use Summer, MongoDB and Redis.** Compose runs both stores locally. Managed creation needs a Redis grant, capacity and a ready instance. Existing installations keep their bindings and can continue with MongoDB alone. [First-create spec](../infra/chrono-cd/src/release.rs) · [Local and deployment configuration](../infra/chrono-cd/README.md)

### How sign-in obtains a verification key

[Browser sign-in](../api/src/auth.rs) and [NyxID proxy requests](../api/src/identity.rs) each use a shared `nyxid-client` instance and key cache. Each cache allows one fetch at a time. Other requests can still use valid keys during a refresh. A caller leaving does not cancel the shared fetch.

An unknown key ID can trigger a refresh after five seconds. Known keys last at most 300 seconds. Sign-in refreshes them earlier. After a failed fetch the next attempt can start after one second. [Key tests](../api/tests/keys.rs) cover concurrent reads, rotation, expiry and retry. Without usable keys, the proxy receives 503 and the [callback](../api/src/auth.rs) redirects to a failed sign-in page.

The [WebSocket client](../web/src/connectionStream.ts) on this page connects to `/api/v1/live/connections`. [Presence](../api/src/presence.rs) counts connections on that replica. The site runs neither the board nor the shipping program.

### Trying other runtime features

Find the `chrono-app-runtime` revision in the [API manifest](../api/Cargo.toml) and compare it with the commit at the end of the package’s `source` in the [lockfile](../api/Cargo.lock). The links here use that revision. After upgrading your own app, open the commit in your lockfile.

- [Six runtime contracts](https://github.com/ChronoAIProject/chrono-app-runtime/blob/52d947849e89f43cd702556e1184dd4afe92a28c/README.md) explain what each successful call guarantees, when to retry and which features to enable.
- The library’s [standalone board](https://github.com/ChronoAIProject/chrono-app-runtime/blob/52d947849e89f43cd702556e1184dd4afe92a28c/examples/summer_board.rs) updates before the first read of `/board`. The [shipping program](https://github.com/ChronoAIProject/chrono-app-runtime/blob/52d947849e89f43cd702556e1184dd4afe92a28c/examples/summer_jobs.rs) accepts work at `/labels/{shipment}` and lets you retrieve the original print receipt later. Only those programs expose these routes.
- With isolated stores, exercise a [missing reservation notice](https://github.com/ChronoAIProject/chrono-app-runtime/blob/52d947849e89f43cd702556e1184dd4afe92a28c/booking.zh.md), a [late version check](https://github.com/ChronoAIProject/chrono-app-runtime/blob/52d947849e89f43cd702556e1184dd4afe92a28c/latest.zh.md) or a [ranking publisher whose lease expires](https://github.com/ChronoAIProject/chrono-app-runtime/blob/52d947849e89f43cd702556e1184dd4afe92a28c/window.zh.md). The walkthroughs are in Chinese.

### Upgrades and rollback

1. **Keep existing behavior.** Record the original manifest, lockfile, settings, store bindings and pending work. Reading new guides requires no code changes. Compare files against a fixed revision on each update. Skip identical content and keep local edits. Apps still using the [local library from #297](https://github.com/ChronoAIProject/chrono-app-template/tree/fd531a85a1d93ba6f9c077868bc8f1b08a72577e/app-runtime) must keep that directory, build inputs and tests.
2. **Switch one module.** For example, adopt on-demand refresh for signing keys. Change just the call, Git dependency and lockfile. Verify permissions, results and data in untouched modules. MongoDB-only installations can stay that way. Keep existing Redis bindings. Confirm disk persistence, retention, failover and certificate requirements before using a queue. Keep TLS verification enabled.
3. **Roll back.** Stop new writes. Keep workers that can read each protocol until you reconcile unknown outcomes by their original keys. Drain unread, in-flight and pending entries in both the command and projection groups. Restore the old call, manifest, lockfile and image, then verify them again. Preserve committed results and investigate lost responses before retrying. [Assertion recovery](../api/README.md#assertion-recovery) has its own handover deadlines.

### When the site confirms a write

For example, the discussion API authorizes a reply, conditionally updates the topic in MongoDB and returns 201 after the write matches and succeeds. Another replica can read the reply after a restart. A single-use proxy assertion needs cross-replica deduplication. ReplayGuard claims a unique record keyed by issuer, audience, service and assertion ID in MongoDB and waits for majority journal acknowledgement. Both operations work with the default resources. [Discussion writes](../api/src/discussions.rs) · [ReplayGuard](../api/src/replay.rs)

For online fan-out, leased state or a hot cache, record the permitted message loss, expiry semantics or measured origin cost in the feature issue. Check Redis availability for that deployment. A recoverable write queue also requires an explicit Redis Streams durability and takeover policy. [Business design workflow and demos](../.agents/skills/app-frameworks/SKILL.md)

## Runtime architecture

```text
Browser
|
+-- React / TypeScript
|   +-- HTTPS --> chrono-cd ingress (one origin)
|                 |
|                 +-- /     --> Web (Nginx) --> HTML / JS / CSS
|                 |
|                 +-- /api  --> Rust API (summer-web + Axum + Tokio)
|                               +-- Login and roles --> NyxID
|                               +-- Grants and discussions --> MongoDB
|                               +-- Signed proxy assertions
|                                   +-- Cached issuer public keys (per process)
|                                   +-- One key per assertion --> Redis or MongoDB
|
+-- Nyx Assistant SDK
    +-- Authorization --> NyxID
    +-- Voice call (microphone + playback) <-- WebRTC --> Voice provider
```

Browser requests to `/` load the web interface. Requests to `/api` reach the Rust service on the same HTTPS origin. The API uses NyxID for sign-in and organization roles and MongoDB for OAuth grants and discussions. Each voice call has its own microphone track and WebRTC connection. Hanging up releases both in the browser. [Deployment routing](../infra/chrono-cd/README.md#services) · [Identity and Assistant guide](identity.md)

### Watch one actor from two tabs

Run `mise run app-dev` and open `/en/developers/architecture` in multiple tabs. Each WebSocket handshake rotates to another replica. Counts are per replica, so two tabs on separate replicas may each see 1. Reconnection shows the newly selected replica’s snapshot.

The browser upgrades a same-origin request to `/api/v1/live/connections` (WSS over HTTPS). The template enables the `ws` feature of `summer-web` on its existing Axum router. After each upgrade, a Kameo actor creates a Tokio `watch` subscription, counts active subscriptions and publishes a complete snapshot such as `{"connections":2}`. Each socket sends its own frames, handles heartbeats and releases its subscription on exit. Reconnection gets the current snapshot and a slow reader can skip intermediate counts. Vite forwards upgrades locally and the deployed ingress routes `/api` directly to the API. [Server](../api/src/presence.rs) · [Browser example](../web/src/LiveConnections.tsx)

This pattern also fits public rankings or progress totals when an open page needs each new calculation. Send the latest successful result on connection and notify readers when the actor publishes a replacement. Events that require individual delivery or audit need durable storage and a resume cursor. Authorize and filter personalized results for each subscriber. Label the scope of any per-replica state.

Derived sites compose their own navigation and product pages in `web/src/main.tsx`. Call `useAccountShell(page, locale, config)` once at the application root. Place its `menu` in the header and render `content ?? hostPage` in the page outlet. The shell provides the browser account session, title and content for `account`, `admin` and `permission-guide`. A host may add account subpages like `account/agent-activity` and render them with the same session.

### Extending the API

Mount business routes in `operations` and authorize access to each resource. If an application restores sessions, restore them in this group before checks that need the identity. Keep login, callback and logout in `browser`. Public configuration works without a valid cookie. The catalog's `/api/v1/me` still verifies the proxy identity. Apply response headers and request logging after merging the groups.

Look up the response's `X-Request-Id` as `request_id` in the logs. The server generates a fresh ID for each request. Key and organization GETs may retry once after four seconds without headers. Both attempts and the body share the original eight seconds. At shutdown the listener stops and live counters receive close code 1012 without waiting for pending HTTP requests. Each handshake has two seconds and the group has three seconds to drain before the process stops and waits for Presence.

The API reads `APP_CONFIG_PATH` (default `../app.config.json`) and the deployment environment into one shared `Application`. The Rust entry point registers that instance with summer-rs and mounts its Axum routes with `WebPlugin`. The public `GET /api/app` handler reads the shared settings through `Component<App>`. Add a business route to the existing router to use the same database and identity verifier. Register its organization action in `permissions::ACTIONS` when the application needs an administrator-managed grant. [Service assembly](../api/src/main.rs) · [Public configuration handler](../api/src/catalog.rs) · [Organization actions](../api/src/permissions.rs)

Each protected operation verifies the caller with NyxID and reads the current MongoDB policy. Casbin reuses its compiled enforcer while the policy matches, so an administrator’s edit takes effect on the next request.

### Who starts a background task?

**The API owns startup and shutdown.** It binds `PORT` (default 3001) before opening the stores. A busy port returns an error to the process. Summer's `build()` makes components available. A plugin that only calls `add_scheduler` leaves its task idle here. Switching to `run()` would also hand the listener and signal handling to `WebPlugin`. See the [controlled experiment](../api/tests/summer_host.rs) and [decision record](adr/adr-0001-summer-host.md).

For a single job, start the native component explicitly and keep its handle. For a set of workers, require each one to report readiness or an error before serving the finalized Axum router. On failure, stop and join those already started. During shutdown, stop taking work and wait for accepted operations. A late HTTP upgrade shares the original three-second WebSocket deadline. The API then stops Presence and waits for it to exit.

Choose the trigger and the evidence of success separately. A calendar job needs a scheduled firing. The [board](https://github.com/ChronoAIProject/chrono-app-runtime/blob/52d947849e89f43cd702556e1184dd4afe92a28c/examples/summer_board.rs) needs a published snapshot on each replica before the first read. A globally visible write needs ownership checked at the destination. The [shipping example](https://github.com/ChronoAIProject/chrono-app-runtime/blob/52d947849e89f43cd702556e1184dd4afe92a28c/examples/summer_jobs.rs) returns a queue ID at admission and verifies a separate print receipt. A disconnected browser cannot establish the outcome.

### ReplayGuard

Each API process verifies the signature against a snapshot of the issuer’s public keys. Requests with a valid cached key can proceed during another request’s key refresh. All API replicas use the same claim store. Each issuer, audience, service and assertion ID identifies a separate key. A replica accepts an assertion after its configured Redis or MongoDB store acknowledges the claim. Restarted replicas use the same keys immediately. [Claim storage and upgrades](../api/README.md#assertion-recovery) · [Identity guide](identity.md)

### Find the matching chrono-kameo-es recovery example

In your local [`api/Cargo.lock`](../api/Cargo.lock), find the package named `chrono-kameo-es`. Read `version` and the commit after `#` in `source`. This example uses 0.7.0 (`9102cd1`). If your lockfile differs, use its full commit in place of the hash after `/blob/` in the two links below.

[`api/src/replay_bridge.rs`](../api/src/replay_bridge.rs) imports `chrono_kameo_es`. The API uses the keyed claim described above by default. Enabling the upgrade bridge (`NYXID_REPLAY_BRIDGE=true`) adds a claim in the original event stream.

To check event recovery, follow the [three-node order example](https://github.com/ChronoAIProject/chrono-kameo-es/blob/9102cd16f0f6a793662aabfd758453daec76dc47/README.md#三节点订单集群) with a dedicated MongoDB database. After the owner stops and membership updates, the surviving nodes should still see one shipment at `revision=1`. In the template, `mise run app-dev check` verifies API availability during a replica outage. It does not replay order events. [Recovery steps and guarantees](https://github.com/ChronoAIProject/chrono-kameo-es/blob/9102cd16f0f6a793662aabfd758453daec76dc47/docs/storage-contracts.md#三节点订单示例)

## Choosing storage and scaling the service

Choose the point at which a command may return success, then select event storage and a query index.

| Workload | Write path | Success means | Recovery and consistency | Query path | Scale by |
| --- | --- | --- | --- | --- | --- |
| Comments, settings, forms | Conditional MongoDB update | Database acknowledged the write | Atomic document update under the chosen write concern | MongoDB compound index | Stateless API replicas |
| Temporary room or game state | `Entity::memory()` | Local state applied | Reopening starts empty, one owner per entity | Actor memory | Assign rooms or sessions to owners |
| Ordered, single-owner updates | `Entity::write_behind` or `Entity::write_behind_with_queue` + MongoDB or Redis EventStore | Local state applied and queue admission confirmed | See the queue choices below. `flush()` waits for journal and consumption confirmation | Owner memory or persisted projection | Independent streams |
| Order transitions | `Entity::open` + MongoDB | Expected revision persisted, then state applied | Competing replicas re-evaluate commands. Recover from snapshot and tail | Authoritative state or MongoDB index | Independent order, tenant or service streams |
| Ordered commands with a Redis journal | `Entity::open` + Redis Streams | Expected revision appended with configured disk acknowledgements, then state applied | MongoDB snapshot and event tail. Failover must preserve confirmed writes | Authoritative state or a read model | Independent streams |
| Filtered lists, sorting, cursor pagination | Either persistent event store + `MongoProjection` | Writer acknowledges per its mode. Projection follows | Retry and rebuild versioned documents | MongoDB compound index | Read services and projection consumers |
| Full text, relevance, search aggregations | Either persistent event store + `ElasticsearchProjection` | Writer acknowledges per its mode. Search follows index refresh | External versions protect documents from late workers | Elasticsearch index | Search nodes, index shards and consumers |

### Write-behind queues

Each write-behind stream has one writer. Choose the queue independently of the EventStore. For example, Redis Streams can feed a MongoDB journal with MongoDB snapshots. Memory-only and durable-first actors use their existing constructors.

```text
Entity.execute
  |
  +--> WriteQueue [memory (default) | Redis Streams | Kafka]
         | local state applied + admission confirmed --> command returns success
         v
       FIFO worker --> EventStore [MongoDB | Redis Streams]
         |                |
         | durable append | idle snapshot --> StateStore [MongoDB]
         v
       acknowledge delivery (pop | XDEL | commit offset)
```

| Write queue | When the command succeeds | Recovery after process exit |
| --- | --- | --- |
| Bounded memory (default) | Local state was applied and the FIFO accepted the event | Recover the persisted prefix. Pending events in memory are lost. Suitable for rebuildable counters. |
| Redis Streams | Local state was applied and XADD received AOF confirmation from the primary and configured replicas | Reopen the same dedicated stream. XDEL follows a confirmed journal append. Failover must promote a replica that contains confirmed writes. |
| Kafka (optional feature) | Local state was applied and the idempotent producer received `acks=all` | Reuse the dedicated ordered partition and stable group. Commit the offset after journal confirmation. Set replication and minimum in-sync replicas for the required durability, disable compaction and retain enough time and bytes for the longest outage and backlog. |

All three actor modes share `execute`. Write-behind rejects new commands at capacity and allows one additional in-flight write. A new owner restores the snapshot and journal, then verifies and drains outstanding deliveries before accepting commands. To change queues, stop admission, successfully `flush()` and retire the old writer before transferring ownership. Recover an uncertain enqueue or append using the original queue.

In the order example, set `ORDER_WRITE_MODE=write_behind`. Set `WRITE_QUEUE_PROVIDER` to `memory`, `redis` or `kafka`. The default is `memory`. Redis and Kafka have their own connection settings. For Kafka, enable the Cargo feature `kafka`. [Provider settings and runnable example](https://github.com/ChronoAIProject/chrono-kameo-es/tree/9102cd16f0f6a793662aabfd758453daec76dc47#执行一条命令)

### Discussion writes and assertion claims

Discussion writes decode authorized JSON into a Serde request type and run its `validator::Validate` field rules through `validated`. Title, thread body and comment body rules call the production Verus contract in `access_policy::discussion_text`. A partial edit validates each supplied field. An explicit null returns HTTP 400. Derived applications can declare their own custom rules on their request types. [Discussion handlers](../api/src/discussions.rs) · [Validation entry point](../api/src/main.rs)

Use ordinary MongoDB documents for discussions, comments and OAuth grants. The template already checks permissions against current documents. Posting a reply returns HTTP 201 after MongoDB acknowledges a conditional update that matches the thread. After an API restart, the next request reads the thread and its replies from the same MongoDB collection. Add API replicas behind the load balancer as traffic grows. Check query plans, connection counts and database capacity alongside API CPU. [Discussion spaces and storage](../api/README.md#discussion-spaces)

Use an event-sourced Kameo actor when commands for the same business entity must agree on their order, or when the business needs to reconstruct past decisions. An order service can put each order in its own stream. Independent streams can run on different workers. A single hot stream still serializes writes. [Order example](https://github.com/ChronoAIProject/chrono-kameo-es/blob/9102cd16f0f6a793662aabfd758453daec76dc47/examples/order.rs)

### Cursor pagination and indexes

The template uses summer 0.7.2 and summer-web 0.7.3 to wire the Axum API. The MongoDB Rust driver 3.11.0 runs the discussion queries and creates their indexes. For SQL applications using MySQL, PostgreSQL or SQLite, Summer's SeaORM plugin provides `PaginationExt::page`. It accepts a page number and size, counts the matching rows, then fetches that page with SQL `LIMIT` and `OFFSET`. The MongoDB feed serves the browser's “load more” action with the last visible thread ID as its continuation. [Template dependencies](../api/Cargo.lock) · [Summer WebPlugin](https://docs.rs/summer-web/0.7.3/summer_web/struct.WebPlugin.html) · [Summer SQL pagination](https://github.com/summer-rs/summer-rs/blob/018aeee8c9b483a0f4851f14e9761c876cb544cc/summer-sea-orm/src/pagination.rs#L254) · [SeaORM query](https://github.com/SeaQL/sea-orm/blob/2.0.0-rc.38/src/executor/paginator.rs#L45)

The public feed filters on `visibility: "public"`, sorts by the immutable, unique `_id` descending and reads up to 21 documents. For a page size of 20, the 21st document tells the API to return the 20th ID as `nextCursor`. The next request sends it as `before`, keeps the same space and filters, and adds `_id < ObjectId(before)`. A page with at most 20 matches returns a null cursor. When adapting this to a non-unique sort field, add a stable unique tie-breaker and carry both fields in the cursor, range condition and index. [Thread query](../api/src/discussions.rs) · [Page boundary](../api/src/pagination.rs) · [MongoDB range pagination](https://github.com/mongodb/docs/blob/8240438911cf7b2a75f7609fb9a9f21c0034b05d/source/reference/method/cursor.skip.txt#L113)

The `public_feed` index orders keys by `{visibility: 1, _id: -1}`. The personal and organization feeds use `owner_feed` on `{ownerType: 1, ownerId: 1, _id: -1}`. In both cases equality on the leading fields lets MongoDB seek to the cursor and read the next matching keys in order. [Index definitions](../api/src/store.rs) · [MongoDB compound index ordering](https://github.com/mongodb/docs/blob/8240438911cf7b2a75f7609fb9a9f21c0034b05d/source/tutorial/equality-sort-range-guideline.txt)

To measure a deep page, set `before` in mongosh to the cursor string returned by a preceding page late in a representative public feed. For the first-page measurement, omit the `_id` condition. Keep the data, filters, projection and limit the same for both runs.

```javascript
db.discussionThreads.find(
  { visibility: "public", _id: { $lt: ObjectId(before) } },
  { comments: 0, body: 0 }
).sort({ _id: -1 }).limit(21).explain("executionStats")
```

Check the winning plan to see which index the `IXSCAN` uses and whether a separate `SORT` appears. Expect `public_feed` for this query. The index can supply this order directly. For a full page with more results, compare `totalKeysExamined` and `totalDocsExamined` with the 21 documents returned by the query. Counts close to 21 at both depths show that the server reached the page without scanning through earlier pages. Additional filters may require more candidates. For lists that compute eligibility in an aggregation, measure the complete pipeline, including lookups and filters before the limit. [MongoDB execution statistics](https://github.com/mongodb/docs/blob/8240438911cf7b2a75f7609fb9a9f21c0034b05d/source/reference/explain-results.txt)

### Query projections and autoscaling

For a separate read model, a projection worker reads a snapshot and later events and writes a versioned query document. **MongoDB** supports indexed filtering, sorting and cursor pagination. **Elasticsearch** supports tokenized text, relevance ranking and search aggregations. Both accept retryable updates and preserve newer versions when workers finish out of order. Queue jobs by stream ID, retry failed jobs and reconcile missed streams. Use authoritative state for authorization and decisions that must see a just-committed write. [Projection implementations and examples](https://github.com/ChronoAIProject/chrono-kameo-es/tree/9102cd16f0f6a793662aabfd758453daec76dc47#构建查询投影)

The deployment platform controls automatic scaling. On Kubernetes with resource requests and the metrics API, an HPA can scale the API Deployment by CPU. A queue-based autoscaler can scale workers by backlog or the age of their oldest pending job. Pick limits against the database connection budget. The chrono-cd tenant deployment used by this template has a fixed replica count. The platform’s internal scope supports `autoscaling: {min_replicas, max_replicas, cpu_utilization}`. Production throughput and autoscaling thresholds for this app have not been measured. [Kubernetes Horizontal Pod Autoscaling](https://kubernetes.io/docs/concepts/workloads/autoscaling/horizontal-pod-autoscale/)

The `chrono-kameo-es` library owns the event and snapshot providers and both projection implementations. The `commands` feature of `chrono-app-runtime` uses its journal and streams to distinguish a committed revision from a queue receipt. [Library and runnable Kameo order example](https://github.com/ChronoAIProject/chrono-kameo-es/tree/9102cd16f0f6a793662aabfd758453daec76dc47)
