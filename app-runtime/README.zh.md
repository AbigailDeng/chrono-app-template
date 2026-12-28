# chrono-app-runtime 选型和接入

[English](README.md) · [应用框架技能](../.agents/skills/app-frameworks/SKILL.md) · [API 实际调用](../api/src/identity.rs) · [示例清单](Cargo.toml) · [示例锁文件](Cargo.lock) · [公共库](https://github.com/ChronoAIProject/chrono-app-runtime/tree/2ca7e2af4e443c35006fb889f93207854c9d2a3e)

先确定**调用方拿到成功时，哪件事已经发生**。同一笔预订，拿到提交版本 1，页面可以显示“预订已提交”。只拿到消息 ID，页面只能显示“已受理”，还要另查结果。[预订示例](https://github.com/ChronoAIProject/chrono-app-runtime/blob/2ca7e2af4e443c35006fb889f93207854c9d2a3e/tests/storage/commands.rs) 的 `handoff` 用同一份输入演练这两条路径。

## 从哪里开始

先按[业务问题](../docs/scenarios/README.md)找到候选，再用[模式目录](../docs/patterns/README.md)比较代价，拿[反例](../docs/anti-patterns/README.md)检查最容易失效的一步。标为“设计”的条目需要调用方另行实现和验证。

想看多项承诺怎样组合，可用专用测试存储运行[同一笔预订](booking.zh.md)、[最新版本检查](latest.zh.md)和[每窗一份榜单](window.zh.md)。三项 Rust 演练都有故障断点、恢复观察、清理与测量范围，不随 API 启动。

| 想解决的问题 | 先读什么 |
|---|---|
| 选哪种保证、传哪个枚举、失败后怎样重试 | [独立库的六个独立示例](https://github.com/ChronoAIProject/chrono-app-runtime/blob/2ca7e2af4e443c35006fb889f93207854c9d2a3e/README.zh-CN.md)，包括命令、故障和测量。下方六种方案的链接也指向库仓。 |
| 怎样在应用中注册组件、响应 HTTP、处理重投和退出 | 模板中的 [Summer 看板](examples/periodic.rs)和[发货标签](examples/summer_jobs.rs)。两个程序都能单独运行。 |
| 正常运行的 API 在哪里使用公共库 | [验签密钥缓存](../api/src/identity.rs)共享按需刷新实例。[Summer 装配](../api/src/main.rs)负责依赖和路由。 |

## AI 如何选择

每次处理一个可观察结果。先核对授权范围、业务键、成功时点、可丢失的内容、时限和失联后的处理。用一句话说明方案、必保结果、接受的代价和依据，再给出排除最接近方案的理由、故障动作、具体调用和验收反例。在调用或注册处直接传入下表枚举。

1. 单文档条件写、直接读、一次性凭据、限流或在线提示，先看[已有直接入口](#已有直接入口)。
2. 涉及有序步骤、外部结果可能未知、持久延期或部分成功，选可恢复流程。若远端既不可查又不认原键，允许未决就停在未知。若还要求一定成功且恰好一次，拒绝承诺。断网时各方立即独立提交同一键与全局唯一成功也无法兼得。
3. 多副本中只有当前持有者能写最终结果，选独占作业。定时器或收件只负责触发。还需要各副本自己的定时视图时，分别约定本机发布和全站提交。
4. 可重建且只需最新值，按访问取选按需刷新，无人访问也要更新选定时快照。只在有人观看时定期更新用 `Audience::WhileSubscribed`。
5. 每条命令都要保留，成功需提交版本就选同步持久，允许只确认收件就选可靠入队。消费者随后执行持久提交。分别验收命令、事件、版本提示和查询。

只追问会改变选择的缺失条件，条件明确前不生成调用。“尽快处理预订”只需追问返回时必须已提交，还是允许先受理、稍后查询。“每晚执行一次”还需区分每副本一份可重建结果和全站一份正式提交。

## 六种方案的调用与回执

表中链接指向完整示例。把业务参数、类型和导入与调用一起复制。Rust 导入路径从 `chrono_app_runtime` 开始。[默认模块](https://github.com/ChronoAIProject/chrono-app-runtime/blob/2ca7e2af4e443c35006fb889f93207854c9d2a3e/src/lib.rs) 只启用按需刷新，其他模块按表中功能名启用。引入库不会启动后台任务。

| 入口和功能 | 选择和必填输入 | 返回值、代价和使用边界 |
|---|---|---|
| [OnDemandRefresh](https://github.com/ChronoAIProject/chrono-app-runtime/blob/2ca7e2af4e443c35006fb889f93207854c9d2a3e/examples/refresh.rs) · 默认 | 每个独立来源共享 `OnDemandRefresh::new(RefreshTradeoff::RejectExpired)`。用 `cache.get_or_refresh(fresh, retry_ready, fetch, cooldown_error).await` 传入新鲜度、冷却、惰性回源和错误 | 有效命中直接返回 `Arc<T>`，未命中可等待，等待后复查。回源失败或冷却时拒绝失效值。无人访问还要更新时用定时快照 |
| [PeriodicSnapshot](https://github.com/ChronoAIProject/chrono-app-runtime/blob/2ca7e2af4e443c35006fb889f93207854c9d2a3e/examples/periodic.rs) · `periodic` | `PeriodicSnapshot::start(period, PeriodicTradeoff::SkipIntermediateWithin(max_age), Audience::Always, clock, load)?`。周期为正整数毫秒，年龄上限为正，提供 UTC 毫秒时钟和可取消加载器 | 允许跳过中间版本。本机 `Completion::Published(revision)` 后用 `board.read().await` 检查 `stale` 或 `Cold`、`Expired`、`Stopped`。失败不更新时间。逐笔记账不能跳版 |
| [DurableCommand](https://github.com/ChronoAIProject/chrono-app-runtime/blob/2ca7e2af4e443c35006fb889f93207854c9d2a3e/examples/durable_command.rs) · `commands` · `save` | `DurableCommand::WaitForCommitOrReportUnknown.open(journal)`，再用 `writer.commit(&request, Ledger::history).await`。按租户和聚合分流，传请求号、期望版本和输入，历史判断保持纯函数 | 等持久确认才给 `Committed { key, revision }`。同键同参取原版本，异参冲突，缺前置等待，失联查证。不能在提交前给成功凭条 |
| [QueuedCommand](https://github.com/ChronoAIProject/chrono-app-runtime/blob/2ca7e2af4e443c35006fb889f93207854c9d2a3e/examples/queued_command.rs) · `commands` · `main` | `QueuedCommand::AcceptRedeliveryAndDelayedVisibility.enqueue(&commands, &request).await?`。保留原业务键，消息 ID 单独记录 | `Accepted { key, message_id }` 只确认本地刷盘后的受理。允许重复投递和查询滞后。失联按原键核对。要求返回时已提交的请求不能用它 |
| [ExclusiveJob](https://github.com/ChronoAIProject/chrono-app-runtime/blob/2ca7e2af4e443c35006fb889f93207854c9d2a3e/examples/exclusive_job.rs) · `commands` · `publish` | `ExclusiveJob::PauseWritesOnLostOwnership { lease_ms }.acquire(db, table, &key).await?`。使用专用集合、带作用域的作业键和非零 `NonZeroU32` 毫秒租期 | 取得 `Some(lease)` 后，允许延期才续租。硬性持有期限内不能靠续租延长资格。只有 `lease.publish(result).await?` 为真才算同一文档发布完成。接受接管等待。无票或零匹配就停写，失联查原件。租约无法保证外部接口只执行一次 |
| [RecoverableWorkflow](https://github.com/ChronoAIProject/chrono-app-runtime/blob/2ca7e2af4e443c35006fb889f93207854c9d2a3e/examples/recoverable_workflow.rs) · `workflow` · `recover` | `RecoverableWorkflow::new(db, scope, WorkflowTradeoff::PauseUntilReconciled { timeout_ms, max_retries }).await?`。超时为 `NonZeroU32`，重试预算为整项操作共用的 `u16`。用 `run.register(key, input_ref, steps).await?` 绑定不可变输入、计划和非零 `NonZeroU16` 步数 | `run.drive(key, send, probe).await?` 返回进度。先记 `Unknown`，有步骤回执才推进。接受暂停或 `Exhausted`，整项成功看 `Completed`。单文档原子更新足够时直接条件写 |

### 新鲜度、授权和变更通知

- [按需刷新](https://github.com/ChronoAIProject/chrono-app-runtime/blob/2ca7e2af4e443c35006fb889f93207854c9d2a3e/src/refresh.rs) 取消后保留尝试时间。允许回源失败或冷却时返回旧值，才选 `RefreshTradeoff::ServeLastSuccessUpTo(limit)`。上限按上次成功起算，含上限本身。正常命中仍由 `fresh` 判断，硬性年龄上限须同时写进该判断。[验签策略](../api/src/auth_policy.rs) 在缺键且缓存已满 5 秒时刷新，满 300 秒必须重新取，重试冷却 5 秒。固定版本文件把授权域、用户、资源和版本放进实例键，读取前和回传前核对原访问期限。命中不能续期。
- [定时快照](https://github.com/ChronoAIProject/chrono-app-runtime/blob/2ca7e2af4e443c35006fb889f93207854c9d2a3e/src/periodic.rs) 在有人观看时用 `board.subscribe()` 持有订阅。选 `Audience::WhileSubscribed` 时，最后一个订阅释放后不再启动空读，重新订阅后等下一个窗口或变更通知。加载器设置 I/O 超时，返回 `Some((revision, complete_view))` 或失败时的 `None`。年龄按本机成功发布时间算。成功重读同一版本也会刷新发布时间。若业务限制的是采集年龄，请保存可信采集时间，返回和展示前分别核对期限。
- 全局版本覆盖整份视图时用 `board.invalidate(Change::Revision(revision)).await`。每个对象都要核对时用 `board.invalidate(Change::Key(key)).await`。成功只表示已登记变更。加载期间同键合并，异键分别保留，超过 64 个不同待查键转为 `Scope::All`。即使收到 `Scope::Keys` 也要返回完整替换视图。[边界用例](https://github.com/ChronoAIProject/chrono-app-runtime/blob/2ca7e2af4e443c35006fb889f93207854c9d2a3e/tests/periodic.rs) 覆盖 64 和 65 个键。

## 运行和停止

在模板根目录用 Rust 1.97.0 启动。两个程序分别占用一个终端，只监听本机回环地址。它们不自发请求，按 Ctrl+C 后才开始正常停机。省略端口变量时，使用程序打印的随机端口。首次构建需能取得锁定的公开依赖。示例使用内联配置，Summer 可能提示找不到 `./config/app.toml`。

### 看板在首次访问前更新

```sh
export BOARD_FILE="$(mktemp)"
printf '7\n' > "$BOARD_FILE"
printf 'Source file %s\n' "$BOARD_FILE"
BOARD_PORT=38101 cargo +1.97.0 run --locked --manifest-path app-runtime/Cargo.toml --features periodic --example periodic
```

看到 GET 地址时，[看板](examples/periodic.rs)已经发布第一版。在第二个终端把 `BOARD_FILE` 设为刚才打印的绝对路径，先更新源。等下一个 250 毫秒的窗口发布后再第一次读取。

```sh
printf '9\n' > "$BOARD_FILE.next"
mv "$BOARD_FILE.next" "$BOARD_FILE"
curl -i http://127.0.0.1:38101/board
```

预期 200 和正文 `9`。文件中放单调不减的无符号版本号。加载失败不会延长已有值的有效期，超过 1 秒返回 503。首次加载失败直接退出。每个副本独立更新，允许跳版。若只准一个副本发布共享结果，另用独占作业。停机后可删除自己创建的临时源文件。

### 受理发货，再查询打印回执

准备独立的 MongoDB 和 Redis 7.2+，设置 `MONGODB_URI` 和 `REDIS_URL`。Redis 需要 Streams、AOF、`noeviction`、`CONFIG GET` 和 `WAITAOF`。本地演练使用 `appendfsync always`。示例不能加载 `REDIS_CA_FILE`，不得关闭证书验证。Compose 存储端口只在内部网络开放。仅需验收时，可按[隔离实验说明](../docs/reliability-lab.zh.md)执行 `mise run app-dev lab-contracts`。

```sh
export MONGODB_DATABASE="shipping_$(uuidgen | tr -d '-')"
export LABEL_TENANT=warehouse
printf 'Database %s\n' "$MONGODB_DATABASE"
LABEL_PORT=38102 cargo +1.97.0 run --locked --manifest-path app-runtime/Cargo.toml --features commands,workflow --example summer_jobs
```

在另一个终端运行。租户名允许 1–64 个 ASCII 字母、数字或连字符。本地示例没有认证，接入真实服务时从授权上下文取得租户。

```sh
curl -i -X POST http://127.0.0.1:38102/labels/42
curl -i http://127.0.0.1:38102/labels/42
```

[发货程序](examples/summer_jobs.rs)只允许正整数货件号，0 返回 400。202 包含 `shipment` 和 `message_id`，只确认 Redis 本机刷盘。503 的 `Rejected` 表示本次没有入队，`Unknown` 表示结果不明，须按原键查证。仅登记意图不会打印。断开 HTTP 后，真正投递的工作仍可推进。

- GET 的 `Ready` 只说明已登记。`Unknown` 需要按租户、货件、步骤和输入查询。最终成功看 `Completed` 和独立打印日志的原 `receipt`。再次提交同键可得到不同消息 ID，打印凭据保持一致。
- 模拟打印机使用独立的 `printer` 集合。确认拒绝且没有重试预算时进入 `Exhausted`。只有已持久化的完成或最终拒绝才能确认消息。失联且无法查证时保留未决。
- 流名为 `<数据库>:<租户>:labels`。保持 `label-workers` 消费组，每实例同时处理 1 条，接管等待 5 秒。步骤超时 1 秒，自动重发预算 0。部署前按最长处理时长、暂停、网络尾延迟和供应商查证能力重新选值。

### 给现有宿主加一个任务

1. 在准备好的 Summer builder 上注册业务组件。不同用途但类型相同的资源用不同的新类型。把业务回调和原操作的取舍放在一起。用 `RuntimePlugin::new().task("name", callback).install(&mut builder)?` 显式登记。普通 API 的验签路径无需插件。
2. `build().await?` 后调用 `Running::start(&app, startup, grace).await?`。看板首次发布后、发货核对持久性和消费组后，分别由工作函数调用 `worker.ready()`。这时发货已可受理，专用阻塞连接仍可能在建立。把停止通知交给原生处理函数。
3. [共享宿主](examples/host.rs)同时等待退出信号和后台故障，停收、停领，等待 HTTP 和在途工作。HTTP 排空期限为 3 秒，工作任务的启动与退出期限看板各 3 秒、发货各 10 秒。检查退出码。应用不会删除用户数据。再次启动时使用相同库名、租户和消费组。撤回前先按下方步骤核对未决工作。

向[已有 API](../api/src/main.rs)接入时，让 `mount`、`router` 把 `Running` 随路由交给 `host`，在原信号和任务故障任一触发时启动收尾。保留现有 `serve`、单连接两秒 WebSocket 握手、整组最初三秒截止时间和 Presence 停止等待。普通 API 目前只用按需刷新，不需要这项变更。

[看板验收](tests/board/acceptance.rs)和[发货验收](tests/shipping/recovery.rs)分别控制回环客户端和故障。隔离测试账号需要 MongoDB `collMod`、Redis `RENAMENX` 和清理临时库与流的权限。只有测试使用 `TEST_MONGODB_URI`、`TEST_REDIS_URL` 和临时数据。可额外提供隔离的 `TEST_REDIS_NO_AOF_URL` 和 `TEST_REDIS_DENIED_URL` 验证刷盘失败和容量拒写。按下列顺序执行，第二条需要测试存储。

```sh
cargo +1.97.0 test --locked --manifest-path app-runtime/Cargo.toml --all-features
cargo +1.97.0 test --locked --manifest-path app-runtime/Cargo.toml --all-features --example summer_jobs -- --ignored --exact application_job_recovery --show-output
```

## 已有直接入口

| 业务结果 | 直接复用的入口和边界 |
|---|---|
| 单文档写入 | [权限](../api/src/permissions.rs) 的 `Policy::save` 在版本 0 时唯一插入，随后按组织和 `expected_revision` 条件替换并递增版本。重复插入或零匹配返回冲突。[讨论](../api/src/discussions.rs) 的 `load_row` 按已读可见性保护写入，同一可见性下的两次编辑仍可能都成功 |
| 初始化、一次性领取 | [Store::threads](../api/src/store.rs) 用 `OnceCell::get_or_try_init` 建索引，失败可重试。[ReplayGuard::claim](../api/src/replay.rs) 跨副本共享持久存储，重复使用同一有效凭据会被拒绝 |
| 当前在线数、进程内顺序 | [Presence::start](../api/src/presence.rs) 通过 Kameo 顺序处理，WebSocket 和 `watch` 传当前值。重连取新快照。跨节点用 Pub/Sub 发可丢提示，另验租期和连接代次 |
| 可重建查询 | [rebuild](https://github.com/ChronoAIProject/chrono-app-runtime/blob/2ca7e2af4e443c35006fb889f93207854c9d2a3e/tests/storage/commands.rs) 用 `Journal::project_at_least` 补写 `MongoProjection`。查询区分 `Missing`、`Behind`、`Ready` 和存储错误。撤回也写更高版本，漏通知从权威快照和后续事件补建 |
| 单所有者有序写回 | [single_writer](https://github.com/ChronoAIProject/chrono-app-runtime/blob/2ca7e2af4e443c35006fb889f93207854c9d2a3e/tests/storage/commands.rs) 用独立键的 `RedisQueue` 和 `Entity::write_behind_with_queue`。`execute` 只确认入队。交接前停收、`writer.flush().await?` 并等待旧写者退出 |
| 页面、传输和观测 | 浏览器处理可见性、跨页协调和卸载取消。传输用独立信号量和超时，超额可用 `try_acquire_owned` 拒绝，取消时交还许可。阻塞计算放独立执行池。允许丢失的样本用 tracing 并限制退出等待，业务回执独立于指标导出 |

## 架构决定与恢复

[chrono-app-runtime](https://github.com/ChronoAIProject/chrono-app-runtime/tree/2ca7e2af4e443c35006fb889f93207854c9d2a3e) 在独立公共仓库维护六种方案的实现、库测试、编译失败反例和五项严格 Verus 验证。模板维护 API、Summer 应用示例及其存储验收。通用示例的[库仓代码](https://github.com/ChronoAIProject/chrono-app-runtime/blob/2ca7e2af4e443c35006fb889f93207854c9d2a3e/README.zh-CN.md)与依赖锁在同一提交。应用负责身份、业务模型和运行配置。回执类型区分受理和提交，调用方不能把消息 ID 当成提交版本。只有现有六种合同和直接入口都无法满足可复现的业务验收时，才扩展方案。

[API 清单](../api/Cargo.toml)和[示例清单](Cargo.toml)在 `chrono-app-runtime` 依赖中用 `rev` 固定库仓 `main` 上已合入的同一提交。两者独立构建，分别维护 [API 锁文件](../api/Cargo.lock)和[示例锁文件](Cargo.lock)。升级时核对两个清单和两份锁文件中解析出的完整提交号一致，检查对应库版本的验证结果，再复验调用方。构建无需在旁边检出库仓，也不依赖共享 Cargo 工作区。

```text
Summer 注册 Application、MongoDB Database 和已配置的 Redis ConnectionManager
  +-> Axum -> Keys -> 按需刷新 -> 有效快照或身份错误
  +-> 宿主显式启动 Kameo 计时 -> 定时快照 -> 订阅或 GET
  +-> 已授权请求 -> 持久命令 -> Entity -> MongoDB 日志和快照 -> 已提交版本
  +-> 入队 -> Redis 命令组 -> 同一持久提交 -> 通知 -> 确认命令
  |                                          +-> MongoProjection -> 确认通知
  +-> 定时或消息 -> 独占领取 -> 同一文档条件发布或失去资格
  +-> 到期记录 -> 流程尝试 -> 远端查证 -> 下一步、暂停或完成
```

- [Summer 入口](../api/src/main.rs) 在已有 Tokio 运行时装配组件。[公钥](../api/src/identity.rs) 是 API 已接入的按需刷新。其他路径按业务显式启用。本机 actor 串行无法排除另一副本。[独占发布](https://github.com/ChronoAIProject/chrono-app-runtime/blob/2ca7e2af4e443c35006fb889f93207854c9d2a3e/src/commands.rs) 在同一文档上校验服务端时间、持有者、代次和结果缺失。加载与发布分开，可重放的判断禁止发外部请求。
- [chrono-kameo-es 0.7.0](https://github.com/ChronoAIProject/chrono-kameo-es/tree/9102cd16f0f6a793662aabfd758453daec76dc47) 的 [StorageScenario 示例](https://github.com/ChronoAIProject/chrono-kameo-es/blob/9102cd16f0f6a793662aabfd758453daec76dc47/examples/order.rs) 展示固定存储组合。[RedisStream](https://github.com/ChronoAIProject/chrono-kameo-es/blob/9102cd16f0f6a793662aabfd758453daec76dc47/src/messaging.rs) 使用 JSON。按应用、环境、租户、协议版本和用途分流，保持写组与投影组名称稳定、实例名独立。示例用一次性库名隔离。`booking-writers`、`booking-projection` 的示例每次处理一项，接管等待 30 秒。按实际负载的最长处理时间、暂停和网络尾延迟重测。阻塞读使用独立连接。
- 持久提交后发通知再确认命令，[投影](https://github.com/ChronoAIProject/chrono-kameo-es/blob/9102cd16f0f6a793662aabfd758453daec76dc47/src/projection.rs) 写成后确认通知。三次投递耗尽后保留原 ID 与待确认原件。补前置或修复输入后按业务键查证并关联新旧 ID。示例每条流只有预订和撤回两项。实际历史应覆盖整个重试窗口，要求完整重放时保留所有事件，超过文档容量前拆分聚合。
- [保留与容量](https://github.com/ChronoAIProject/chrono-kameo-es/blob/9102cd16f0f6a793662aabfd758453daec76dc47/docs/stream-retention.md) 取决于所有必要组的未读和待确认下界。确认不会释放全部空间。只有已安全消费且满足恢复和保留要求的前缀才可裁剪。按实测每笔字节数、到达率和最长停机时间留预算，扣除既有保留、消费组和 AOF 余量。空间不足拒绝新受理，恢复速率必须高于到达率。
- [流程](https://github.com/ChronoAIProject/chrono-app-runtime/blob/2ca7e2af4e443c35006fb889f93207854c9d2a3e/src/workflow.rs) 按应用、租户和提供方配额分域，用作用域和业务键标识进度，按版本条件更新。外部幂等键固定到操作和步骤，尝试号只用于追踪。重启和到期扫描用 `run.due().await?`，与收件分开，不同键有界并发。`run.defer_scope(deadline).await?` 只延长冷却，暂停未来准入。已发出的请求仍须查证。只有确认原请求已终止且无效果，或原键幂等窗口足够覆盖重放时才可重发。仅对已确认且业务允许撤销的步骤补偿。

## 新建、更新和回退

[原四个模板示例](https://github.com/ChronoAIProject/chrono-app-template/tree/01c84b2e88f7ba27a6119171d5feb15997aa23a9/app-runtime/examples)可按原提交复现。已引用原文件的宿主按自己的版本继续运行。引入新示例前核对同名文件，保留本地改动。

**新建应用。** 默认启用 Summer、MongoDB 和 Redis。按[本地启动说明](../README.zh.md) 在仓库根运行 `mise run app-dev`，用 `mise run app-dev down` 停止。[托管创建](../infra/chrono-cd/src/release.rs) 申请两个附加服务，[部署检查](../infra/chrono-cd/src/deploy.rs) 需平台启用 `redis.enabled`、配额足够且 Redis 就绪。更新服务镜像时保留原附加服务和绑定。

[API 连接](../api/src/store.rs) 支持 `REDIS_URL` 和 `REDIS_CA_FILE`。[消息连接](https://github.com/ChronoAIProject/chrono-kameo-es/blob/9102cd16f0f6a793662aabfd758453daec76dc47/src/messaging.rs) 仅收 URL，不能传入专用 CA。若需要专用信任根，或刷盘、保留和故障切换尚未验证，保留原处理路径，不能承诺持久受理或关闭证书校验。仅增加连接不会切换断言提供者。

**更新已有应用。** 可以不改任何业务代码。先记录当前版本、清单、锁文件、配置、原始数据与回执。在干净工作树按固定模板提交比较同名文件，跳过相同内容，遇到自定义冲突保留原件。再次应用遵循同样规则。

[模板 #297 的指南](https://github.com/ChronoAIProject/chrono-app-template/blob/fd531a85a1d93ba6f9c077868bc8f1b08a72577e/app-runtime/README.zh.md#新建更新和回退)和[旧样本实测](https://github.com/ChronoAIProject/chrono-app-template/issues/288#issuecomment-8120622077)记录了库与应用同仓时的升级和回退。已经采用该版本的应用可以继续使用原代码、依赖、构建输入和锁文件。只想试新版时，在独立模板检出中按上文运行示例，避免覆盖仍由旧 API 使用的同名目录。

1. **零采用。** 不接入新功能时，应用无需新增依赖。也可按下表单独引入示例，从宿主根目录按上文运行。保持旧 API 代码、两份 Cargo 文件、镜像、权限、数据、消费组和部署绑定不变。分别核对仅用 MongoDB 和已经配置 Redis 的旧环境。
2. **只切一个模块。** 从[模板 API 清单](../api/Cargo.toml)复制 `chrono-app-runtime` 的 Git 依赖到宿主 `api/Cargo.toml`，核对更新后的 `api/Cargo.lock`。例如只让模块 A 用 `chrono_app_runtime::refresh` 取公钥。默认库只直接依赖 Tokio。保留 B 的原实现，用相同输入比较 A 和 B 的访问权限、回执和原数据。需要消息时才启用 `commands`，核对 Kameo 和 ES 的依赖来源及协议。
3. **混用和回退。** 旧协议继续由旧实例处理。先验能力，改写入口前停收并排空旧处理器，再只对一个作用域开新写。回退先停新写，保留能解码新消息的处理器直到两个组都没有未读、在途、待确认和未决结果。按原键核对提交版本和查询后恢复旧入口。`chrono-kameo-es` v0.5.1 只能接管原格式。断言沿用[桥接窗口](../api/README.zh.md#断言状态恢复)。恢复该模块原来的调用、清单、锁文件和相关构建输入，复验原数据和其他模块，保留已确认结果。

| 阶段 | 从模板合并到宿主同路径的内容 |
|---|---|
| 可选的应用示例 | 复制 `app-runtime/` 的清单、锁文件、`examples/`、`tests/`、双语指南和三份教程（`booking.zh.md`、`latest.zh.md`、`window.zh.md`）。指向目录外的链接请在同一提交的完整模板中打开，避免误读宿主的同名文件。合并 [FILEMAP.json](../.chrono-harness/FILEMAP.json)、[projects.json](../.chrono-harness/projects.json)、[workflow.json](../.chrono-harness/workflow.json)、[ci/check.json](../.chrono-harness/ci/check.json)、[ci/app-jobs.sh](../.chrono-harness/ci/app-jobs.sh) 中的示例检查，以及 [.gitignore](../.gitignore) 的目标目录 |
| 示例的 CI | [api.yml](../.github/workflows/api.yml) 和 [publish.yml](../.github/workflows/publish.yml) 中的示例测试选择、输入、服务及执行步骤。保留宿主其他作业 |
| 单模块采用 | [生产镜像](../api/Dockerfile)和[开发镜像](../infra/local/api.Dockerfile)按 API 清单和锁文件获取 Git 依赖。只有在所有旧调用方完成迁移和验收后，才撤下旧库的镜像复制步骤、[构建上下文](../.dockerignore)例外及对应本地登记。保留宿主其他检查 |
