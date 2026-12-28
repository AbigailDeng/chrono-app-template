---
name: app-frameworks
description: 分析应用需求、比较架构模式、审查反模式或接入并发、定时、异步、幂等和独占操作时使用。按业务回执选择现有 API、chrono-app-runtime 六种方案或 chrono-kameo-es 原生能力。
---

# 在模板中接入应用功能

先问自己**调用方拿到成功时，哪件事必须已经发生**。从宿主 SPEC 和用户要求中确定触发时机、业务键与授权范围、允许的等待与陈旧上限、能否合并或重复、失联时能否停写。按[唯一选型表、运行方式与恢复条件](https://github.com/ChronoAIProject/chrono-app-runtime/blob/e20e5fb82810cab7970ae66d48b8de113fab90a6/README.zh-CN.md)逐个判断可观察的结果。

- 条件齐全，先用一句话说明保证、代价和需求依据。随后列出方案、必保结果、接受的代价、排除最接近方案的理由、故障动作、实现入口、验收反例。在真实调用或注册处传入相应 Rust 枚举和边界值，不能从连接配置推断。
- 只说“用 Redis 尽快处理预订”时，只追问“返回时必须已预订成功，还是允许先给受理凭据、稍后查询结果？”条件已经明确就直接选。缺少决定性条件时先不生成调用，也不代填时限。
- 如果要求网络分区时双方都能独立写入且全局只有一次成功，说明这两个保证冲突，连接或写入前停止。外部操作的效果未知且无法查证时保留未决，禁止盲目重发。

## 从场景查模式和反例

从[业务问题](../../../docs/scenarios/README.md)找一组相邻选择。对照[模式目录](../../../docs/patterns/README.md)核对作用域和最近替代，再用[最短错误时序](../../../docs/anti-patterns/README.md)检查交付承诺。给出适用场景编号和真实代码位置。遇到仅有设计的模式说明缺少哪些证据，不要生成不存在的运行库调用。

遇到多个承诺，分别列出上面的七项决定，并假设进程在两个回执之间退出。逐项定位原键、权威记录、恢复者和不能盲目执行的动作。三个可运行的组合都使用隔离的测试输入。

- [同一笔预订](https://github.com/ChronoAIProject/chrono-app-runtime/blob/e20e5fb82810cab7970ae66d48b8de113fab90a6/booking.zh.md)区分消息 ID、提交版本和最低版本读取。
- [最新版本检查](https://github.com/ChronoAIProject/chrono-app-runtime/blob/e20e5fb82810cab7970ae66d48b8de113fab90a6/latest.zh.md)用写端条件防止旧结果覆盖。单进程每用户上限不能推导全局限额。
- [窗口榜单](https://github.com/ChronoAIProject/chrono-app-runtime/blob/e20e5fb82810cab7970ae66d48b8de113fab90a6/window.zh.md)允许重复计算，通过同一文档的持有代次与截止时间控制正式发布。

## 从业务承诺定位调用

先看[站点的业务路径](../../../docs/architecture.zh.md#business-design)与下文的框架接入位置。需要协调时依次检查外部步骤、独占提交、可重建的最新值、逐笔命令。同一需求有多个回执时逐步选择。例如定时生成共享榜单，本机生成快照和全站发布是两项结果。

| 调用方的要求 | 打开的真实代码 |
| --- | --- |
| 外部步骤中断后要查证再继续 | [RecoverableWorkflow 的 `recover`](https://github.com/ChronoAIProject/chrono-app-runtime/blob/e20e5fb82810cab7970ae66d48b8de113fab90a6/examples/recoverable_workflow.rs) 选择 `PauseUntilReconciled`。在 [发货程序](https://github.com/ChronoAIProject/chrono-app-runtime/blob/e20e5fb82810cab7970ae66d48b8de113fab90a6/examples/summer_jobs.rs)的 `lookup` 中核对原凭据。 |
| 重新领取后必须拒绝旧持有者提交 | [ExclusiveJob 的 `publish`](https://github.com/ChronoAIProject/chrono-app-runtime/blob/e20e5fb82810cab7970ae66d48b8de113fab90a6/examples/exclusive_job.rs) 选择 `PauseWritesOnLostOwnership`。到期或失联时停止旧写。持有期限有硬上限时禁止续期，接管期间可能重复计算。 |
| 按访问合并回源，过期公钥不得放行 | [API 的 `Keys::new` 和 `key_set`](../../../api/src/identity.rs) 给 OnDemandRefresh 传 `RejectExpired`。[可重建读示例](https://github.com/ChronoAIProject/chrono-app-runtime/blob/e20e5fb82810cab7970ae66d48b8de113fab90a6/examples/refresh.rs) 另演示业务允许的 `ServeLastSuccessUpTo`。 |
| 无人访问仍按窗口更新，只需最近完整值 | [PeriodicSnapshot 的 `mount` 和 `current`](https://github.com/ChronoAIProject/chrono-app-runtime/blob/e20e5fb82810cab7970ae66d48b8de113fab90a6/examples/summer_board.rs) 选 `SkipIntermediateWithin` 和 `Audience::Always`，由 Summer 注册，首次 GET 前已发布。区分本机发布时间、源数据采集年龄和客户端展示期限。 |
| 返回时预订已提交 | [DurableCommand 的 `save`](https://github.com/ChronoAIProject/chrono-app-runtime/blob/e20e5fb82810cab7970ae66d48b8de113fab90a6/examples/durable_command.rs) 选 `WaitForCommitOrReportUnknown`，确认后返回提交版本。 |
| 允许先受理预订、稍后查询 | [QueuedCommand 的 `main`](https://github.com/ChronoAIProject/chrono-app-runtime/blob/e20e5fb82810cab7970ae66d48b8de113fab90a6/examples/queued_command.rs) 选 `AcceptRedeliveryAndDelayedVisibility`，先给消息 ID。与同步命令用同一预约输入，核对受理和提交的时点。 |

从 [API 清单](../../../api/Cargo.toml) 读取 `chrono-app-runtime` 的 `rev`，核对 [Cargo.lock](../../../api/Cargo.lock) 中同名包的来源与提交。使用该提交的[库入口](https://github.com/ChronoAIProject/chrono-app-runtime/blob/e20e5fb82810cab7970ae66d48b8de113fab90a6/src/lib.rs)和示例。模板站在 [Keys::claims](../../../api/src/identity.rs) 使用默认按需刷新，过期策略在 [auth_policy.rs](../../../api/src/auth_policy.rs)。页面的[在线人数](../../../web/src/connectionStream.ts)由站点的 Presence 维护。只为真实业务启用可选功能。

库仓的六个正例分别说明取舍和回执，故障和容量演练独立存放。研究常驻任务时看同版库仓的 [Summer 看板](https://github.com/ChronoAIProject/chrono-app-runtime/blob/e20e5fb82810cab7970ae66d48b8de113fab90a6/examples/summer_board.rs)和[异步发货标签](https://github.com/ChronoAIProject/chrono-app-runtime/blob/e20e5fb82810cab7970ae66d48b8de113fab90a6/examples/summer_jobs.rs)。看板在第一次 HTTP 请求前就发布结果。发货标签通过组件共享依赖，202 只代表队列已受理，打印结果要另查，确认丢失时先查原凭据。不要把库内的故障注入或压力工具复制到业务 API。

实际运行按[示例说明](https://github.com/ChronoAIProject/chrono-app-runtime/blob/e20e5fb82810cab7970ae66d48b8de113fab90a6/summer.zh.md)准备隔离服务。逐笔保留的事件不能用只发布最新值的快照代替。把声明与实测分开，验收同时核对提交次数、最终版本和可读时间。

### 需要常驻工作时

1. 先看[与应用同版的六个最小调用](https://github.com/ChronoAIProject/chrono-app-runtime/blob/e20e5fb82810cab7970ae66d48b8de113fab90a6/README.zh-CN.md)。普通条件写、验签回源和现有 Presence 沿用各自直接入口。常驻任务才启用 `summer` 和所选特性。按[宿主决定](../../../docs/adr/adr-0001-summer-host.md)区分日历触发、每副本加载、持有者发布。
2. 按[装配和停止示例](https://github.com/ChronoAIProject/chrono-app-runtime/blob/e20e5fb82810cab7970ae66d48b8de113fab90a6/README.zh-CN.md#在-summer-中管理常驻任务)声明具名回调和业务取舍。不同用途的同类型组件用新类型区分。由 `RuntimePlugin` 登记，`build` 后显式 `Running::start`。工作函数用真实依赖和首个结果判定就绪。浏览器、测试端和全局 App 都不负责启动。
3. 按[共享宿主](https://github.com/ChronoAIProject/chrono-app-runtime/blob/e20e5fb82810cab7970ae66d48b8de113fab90a6/examples/support/host.rs)同时处理故障和停止，在接收请求前核实就绪。快照自行计时，消费交给 `RedisStream::consume`。只在持久成功或已记录最终拒绝后确认。用[独立驱动](https://github.com/ChronoAIProject/chrono-app-runtime/blob/e20e5fb82810cab7970ae66d48b8de113fab90a6/tests/shipping/recovery.rs)复现结果未知、接管和排空，留意测试与生产入口的配置差异。

## 新建与更新

新建应用默认启用 **Summer、MongoDB 和 Redis**。[首次托管创建](../../../infra/chrono-cd/src/release.rs)需 `redis.enabled`、可用配额和就绪实例。[API 连接](../../../api/src/store.rs)支持 `REDIS_CA_FILE`，但 chrono-kameo-es v0.7.0 的 [RedisStream](https://github.com/ChronoAIProject/chrono-kameo-es/blob/9102cd16f0f6a793662aabfd758453daec76dc47/src/messaging.rs) 只接收 URL 和流键。需要专用 CA 或无法确认刷盘、保留和切主条件时，保留原处理路径，不承诺可靠入队，不关闭 TLS 验证。

更新旧应用按[零采用、单模块切换和回退](../../../docs/architecture.zh.md#升级与回退)走。零采用可以保留原代码、清单、锁文件、存储绑定、消费者和镜像。已采用[模板 #297](https://github.com/ChronoAIProject/chrono-app-template/pull/297) 中的本地库时，先在独立的运行库检出试用示例，保留旧 API 仍需的目录。选择切换时只改目标调用、对应依赖和锁文件，按旧配置复验未切换模块。回退前停收、排空并核对原回执和未决结果。新增 Redis 连接不会自动切换[一次性断言的存储](../../../api/src/replay.rs)。

## 从需求到可验收的架构

1. 在负责仓复用或创建需求 Issue。写出谁在什么入口遇到什么问题、现有路径的证据、对应 SPEC，以及用户怎样观察到成功或失败。把各项验收分别写成任务项。
2. 涉及多个组件、仓库或交付阶段时，将父 Issue 作为路线图。按可独立验收的结果建立原生子 Issue，列明负责仓、前置依赖、实施顺序与交付目标。共性缺口在上游修复，下游子项负责采用和验证。
3. 选组件前，按下表清点锁定版本的完整 DEMO。沿入口读到命令处理、写入、查询及故障断言。在设计 Issue 记录固定源码与验收出处、适用的业务操作和关键差异。对其余示例简述不适用的原因。升级依赖时重新从示例入口枚举子命令。
4. 对每条业务操作画出调用方、写者、权威源、派生数据和读者。在设计中比较现有路径与可行替代，写清成功回执、权限与隔离键、跨副本竞争、允许陈旧多久、断线或重启后的恢复方式。按实际规模估算键数、保留期、外部调用与延迟，注明待测数据。涉及迁移时给出切换和回退条件。
5. 将选择落实到生产入口、SPEC 及已登记的检查。用同一业务输入核对正常、重复、竞争或中断后的可见结果。落地后按各子项的验收逐项勾选、附证并以完成状态关闭，最后核对父项的跨仓结果。

## 逐项分析 chrono-kameo-es 的 DEMO

从宿主 [API 锁文件](../../../api/Cargo.lock) 核对来源。同版[库锁文件](https://github.com/ChronoAIProject/chrono-app-runtime/blob/e20e5fb82810cab7970ae66d48b8de113fab90a6/Cargo.lock)与站点所用的 `chrono-kameo-es` 均指向 v0.7.0 的 `9102cd16f0f6a793662aabfd758453daec76dc47`。旧应用按自己的锁和既有绑定核对，不能直接套用新版消息协议。前端另查 `web/package-lock.json`。

在依赖仓的固定提交按[运行条件和场景白名单](https://github.com/ChronoAIProject/chrono-kameo-es/blob/9102cd16f0f6a793662aabfd758453daec76dc47/README.md)复现。无参 `cargo run --locked --example order` 无需数据库。`cargo run --locked --example order_cluster -- tournament` 需要带专用库名的 `MONGODB_URI`，`realtime` 还要提供 `REDIS_URL`。先查[订单分派](https://github.com/ChronoAIProject/chrono-kameo-es/blob/9102cd16f0f6a793662aabfd758453daec76dc47/examples/support/business_policy.rs)和[集群子命令](https://github.com/ChronoAIProject/chrono-kameo-es/blob/9102cd16f0f6a793662aabfd758453daec76dc47/examples/order_cluster.rs)，再沿对应入口读到以下结果。

| 演练 | 要核对的选择和故障结果 |
| --- | --- |
| [order](https://github.com/ChronoAIProject/chrono-kameo-es/blob/9102cd16f0f6a793662aabfd758453daec76dc47/examples/order.rs) 默认入口、`ship`、`project`、`reconcile` | 三个进程的内存状态各自独立。具名订单按 ID 分派，写回发货等待 `flush`。漏投按原绑定补建。见[重启与重建验收](https://github.com/ChronoAIProject/chrono-kameo-es/blob/9102cd16f0f6a793662aabfd758453daec76dc47/docs/order-acceptance.md)。 |
| [order 的命令与查询](https://github.com/ChronoAIProject/chrono-kameo-es/blob/9102cd16f0f6a793662aabfd758453daec76dc47/examples/order/cqrs.rs) | `submit` 等待提交，`enqueue` 只确认受理。`consume` 完成提交和版本通知才确认命令。`project-next` 更新投影后确认通知。`get` 传最低版本。见[常驻消费](https://github.com/ChronoAIProject/chrono-kameo-es/blob/9102cd16f0f6a793662aabfd758453daec76dc47/docs/cqrs-service.md)和[组进度与容量](https://github.com/ChronoAIProject/chrono-kameo-es/blob/9102cd16f0f6a793662aabfd758453daec76dc47/docs/stream-retention.md)。 |
| [order_cluster 默认三节点](https://github.com/ChronoAIProject/chrono-kameo-es/blob/9102cd16f0f6a793662aabfd758453daec76dc47/examples/order_cluster/demo.rs) | 同一订单只接受一次。宿主退出、成员表更新后仍能读到版本 1。应用负责维护成员。 |
| [leaderboard](https://github.com/ChronoAIProject/chrono-kameo-es/blob/9102cd16f0f6a793662aabfd758453daec76dc47/examples/order_cluster/leaderboard.rs) | 同一结果 ID 重投不重复加分，异参冲突。追加后投影中断可补投或按赛季重建。 |
| [tournament](https://github.com/ChronoAIProject/chrono-kameo-es/blob/9102cd16f0f6a793662aabfd758453daec76dc47/examples/order_cluster/tournament.rs) | 逐项区分条件写名额、终端选择、持久计分、贡献投影与可丢浏览计数。核对旧版本冲突及 `flush-views` 后的读数。 |
| [realtime](https://github.com/ChronoAIProject/chrono-kameo-es/blob/9102cd16f0f6a793662aabfd758453daec76dc47/examples/order_cluster/live_demo.rs) | 核对跨设备书签与关注、赛果卡冷读和热读、离线漏收广播、会话租期与心跳去重。[观赛示例的期限](https://github.com/ChronoAIProject/chrono-kameo-es/blob/9102cd16f0f6a793662aabfd758453daec76dc47/docs/realtime-audience.md)仅适用于其业务。 |
| [bench](https://github.com/ChronoAIProject/chrono-kameo-es/blob/9102cd16f0f6a793662aabfd758453daec76dc47/docs/cluster-benchmarks.md) | 在新赛季和专用库、同一并发度下比较首次写、重投、Top N 查询的吞吐量、分位延迟与最终积分。 |

遵守 [StorageScenario](https://github.com/ChronoAIProject/chrono-kameo-es/blob/9102cd16f0f6a793662aabfd758453daec76dc47/src/providers.rs) 的完整组合，不能跨行拼装。订单示例仅 `ship` 和 `project` 接受对应存储选择器。区分 Redis 命令流、事件日志、单写者 FIFO 与在线 Pub/Sub，见[存储与队列合同](https://github.com/ChronoAIProject/chrono-kameo-es/blob/9102cd16f0f6a793662aabfd758453daec76dc47/docs/storage-contracts.md)。上游演练不能替代宿主的性能和恢复验收。

## 框架接入位置

- [API 主入口](../../../api/src/main.rs) 通过 Summer 的 `add_component` 登记共享实例，在现有 Axum 路由核对身份、HTTP 状态和 OpenAPI。复用 [MongoDB 连接与索引初始化](../../../api/src/store.rs)。[讨论](../../../api/src/discussions.rs)按已读可见性保护写入。同版编辑只允许一次成功时看[权限的 `Policy::save`](../../../api/src/permissions.rs)。一次性领取看 [ReplayGuard](../../../api/src/replay.rs)，第二次领取必须拒绝。
- 只需独立的版本化查询文档时，查[MongoCrud](https://github.com/ChronoAIProject/chrono-kameo-es/blob/9102cd16f0f6a793662aabfd758453daec76dc47/docs/crud.md)和[MongoProjection](https://github.com/ChronoAIProject/chrono-kameo-es/blob/9102cd16f0f6a793662aabfd758453daec76dc47/src/projection.rs)。用最低版本读取、乱序更新和漏通知补建验证结果。固定版本缓存按权限域与版本隔离，按业务期限失效，核对冷读、热读和回源次数。
- [在线连接](../../../api/src/presence.rs) 用 Kameo 和 Tokio `watch` 发布当前值，重连先读最新快照。页面可见性、跨标签协调和卸载取消由 [Web 客户端](../../../web/src/LiveConnections.tsx) 所在的前端处理。只需限制并发时用原生信号量与超时，阻塞计算隔离执行，取消时归还许可。指标与日志沿用宿主的关停期限。
- 例如每十分钟更新本机榜单，参照[定时示例](https://github.com/ChronoAIProject/chrono-app-runtime/blob/e20e5fb82810cab7970ae66d48b8de113fab90a6/examples/summer_board.rs)传入周期、允许的最大年龄、时钟与加载器。业务只要求有人订阅才更新时才选 `Audience::WhileSubscribed`。验收包括冷启动、时钟回拨、无人访问、慢加载、恢复与 `shutdown().await`。需要逐个核对变化对象时调用 `board.invalidate(Change::Key(key)).await`，收到确认只代表登记了变更。见[定时测试](https://github.com/ChronoAIProject/chrono-app-runtime/blob/e20e5fb82810cab7970ae66d48b8de113fab90a6/tests/periodic.rs)和[架构与数据](../../../docs/architecture.zh.md#business-design)。

## 把 SPEC 的判断落到生产代码

公共库仓维护六种方案的代码、库测试、编译失败反例及按需刷新、定时快照、命令、流程和 Summer 生命周期五项严格 Verus 验证。库仓还负责两个 Summer 应用与三组组合演练。模板负责站点调用、Summer 装配与关停，以及本地集群对同版发货恢复的复验。升级时先核对固定提交的库仓结果，再验证模板使用方，保留两处回执。

为每项 Rust 业务判断找出 HTTP、actor 或恢复任务实际调用的生产函数，把 SPEC 允许的结果和边界写入该函数的 Verus 后置条件。例如，若旧审核结果只有在仓库、候选版本和检查身份全部匹配时才能复用，契约须分别表达这些必要条件。JSON 解码层把观察值交给有契约的函数。将函数纳入已登记的证明根，用项目严格 Verus 操作验证，并记录生产函数名、操作与结果。用行为测试另外核对外部 I/O，例如重启后从 Mongo 找回待办、陈旧事件引发零次外部写入，或缓存到期后的首次 GET 确实回源。[Rust 业务验证](../../../.chrono-harness/USAGE.zh.md#rust-verus)

## 有独立业务日程时接入 Summer

模板用 Summer 0.7.2 的 `build()` 装配组件，通过 `summer_web::finalize_router` 取得路由，由 `main` 调用 `axum::serve`。这条路径将调度器的启动和停止交给 `main`。`AppBuilder::run()` 会执行已登记的 scheduler 回调，适合由 Summer 管理整个服务的应用。[Summer 生命周期](https://docs.rs/summer/0.7.2/summer/app/struct.AppBuilder.html) · [WebPlugin](https://docs.rs/summer-web/0.7.3/summer_web/struct.WebPlugin.html)

需要额外的独立业务日历时，先核对宿主依赖。保留模板的 Axum 监听方式，可在同一 Summer builder 登记 `summer_job::JobPlugin`，构建后通过 `get_expect_component::<summer_job::JobScheduler>()` 取得调度器。使用 `add(job).await` 登记独立作业并调用 `start().await`，服务关闭时调用 `shutdown().await` 并等待已受理的工作。若作业需要唤醒 actor，回调只投递事件，actor 根据自己的时钟和状态决定是否刷新。按产品要求选择时区，`summer-job` 0.7.1 的 `Job::cron` 使用本地时区，`tokio-cron-scheduler` 0.15.1 的 `Job::new_async` 使用 UTC。[JobPlugin](https://docs.rs/summer-job/0.7.1/summer_job/struct.JobPlugin.html) · [异步 cron 任务](https://docs.rs/crate/tokio-cron-scheduler/0.15.1/source/src/job/mod.rs)
