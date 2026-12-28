# ADR-0002 · 按业务结果选择模式，按实际入口验证

2026-12-28 · 已采用 · 延续 [ADR-0001](adr-0001-summer-host.md) 的进程职责。对应 [app/runtime](../../spec/catalog.zh.md) 和 [#313](https://github.com/ChronoAIProject/chrono-app-template/issues/313)。

## 问题和选择

同一个用户最多跑两个任务。两个副本各给两个许可，就可能同时跑四个。只看到“有信号量”会让接入者作出错误的全局保证。又如，MongoDB 已经保存一笔预订，不代表另一个存储里的通知也已提交。

采用一个[场景入口](../scenarios/README.md)，让开发者或 AI 按每个结果选方案，再从[模式](../patterns/README.md)和[反例](../anti-patterns/README.md)核对成立条件。已有的[六种调用表](https://github.com/ChronoAIProject/chrono-app-runtime/blob/2f90b4ef5ab5ea9d28366a616bceea701174c73e/README.zh-CN.md)是参数与取舍的权威说明。每个业务效果只由控制它的写端确认。

```text
给接入者的导航
需求 -> 作用域和成功时点 -> 能直接满足？ -> 是 -> 原生操作及反例
                          | 否
                          +-> 缺关键条件 -> 只问会改变动作的条件
                          +-> 要求相斥 -> 反例和可放宽的保证
                          +-> 可满足 -> 单项或组合 -> 实际调用 -> 验证、恢复与撤回

运行时调用（箭头指向依赖）
应用 -> Summer 共享组件 / Axum 路由与监听 / Tokio 运行时
    |-> API 原生读写、Kameo Presence、断言迁移桥接
    |-> chrono-app-runtime
            |-> 默认按需刷新 -> Tokio
            |-> periodic -> Kameo
            |-> commands -> chrono-kameo-es 日志、投递与查询 / MongoDB 条件发布
            |-> workflow -> MongoDB 进度 / 应用传入的外部调用和查证
            +-> summer -> 可选的组件与任务登记，宿主显式启动并收回
```

应用持有授权、输入绑定、运行预算、进程和撤回责任。库看不到模板。默认 API 验签不需要消费者。看到连接配置不能推导持久性或启动作业。

| 备选 | 放弃的原因 | 何时重新考虑 |
|---|---|---|
| 按模式名称增加 Rust 枚举 | 多个名字可能落到同一次回源。枚举无法替外部系统提供事务 | 证明两个真实调用者需要同一项可执行约束且现有类型无法表达时 |
| 每个需求各自复制一个应用 | 版本、停止协议与故障修复会分叉，需重复构建 | 有独立进程或外部协议行为必须复现时 |
| 仅靠分散的教程与案例 | 无法从一次失败定位证据范围和最近替代 | 若原生入口已直接回答全部问题，只保留链接 |
| 同版引用和必要的组合演练 | 要维护固定链接和场景映射，且部分条目只能描述缺口 | 以独立读者误选和实测成本决定是否合并或拆分 |

## 同一套判断怎样复用

条目以问题组织。每组把共同的适用范围、作用域、调用与验证入口写一次，每个名称在组内补充差异。检索名可以共用主条目。近邻只有在保证、作用范围和失败动作一致时才可合并。

| 范例 | 输入和责任 | 失败、替代与证据 |
|---|---|---|
| 同版权限编辑 | 直接。授权组织和期望版本交给 [Policy::save](../../api/src/permissions.rs) 的同一条件写，接受冲突 | 两人改同版只一人成功。重复时需要取回原成功版本则改为绑定请求历史 |
| 稍后查询预订 | 库和组合。[入队](https://github.com/ChronoAIProject/chrono-app-runtime/blob/2f90b4ef5ab5ea9d28366a616bceea701174c73e/examples/queued_command.rs)按业务键给消息号，消费者提交才有版本。接受重投和可见延迟 | 断开后查原键和待确认列表。必须马上确认名额时选[同步提交](https://github.com/ChronoAIProject/chrono-app-runtime/blob/2f90b4ef5ab5ea9d28366a616bceea701174c73e/examples/durable_command.rs) |
| 写订单后必发消息 | 设计。若业务变化与待发事实不能共同提交、也无完整可扫描日志，则该要求当前不可兑现 | 数据库提交后、发送前断电就会漏发。要求可靠就补原子边界及恢复协议，否则只承诺可漏提示 |

**依据强度单独判断。** 来源说明给出上游约定，锁与源码证明选中了哪些实现，Verus 后置条件只证明受检函数在前提内的结果，运行回执只覆盖相同输入与外部条件。采用须有真实调用者。未测的接口、环境和容量写未知。一次授权检查不能证明过期后仍可交付数据。

## 固定版本与复用决定

在[基线 API 锁](https://github.com/ChronoAIProject/chrono-app-template/blob/323ee77efe43cbf41266a08a245b420c92e8c952/api/Cargo.lock#L519-L529)和[示例锁](https://github.com/ChronoAIProject/chrono-app-template/blob/323ee77efe43cbf41266a08a245b420c92e8c952/app-runtime/Cargo.lock#L403-L420)核过运行库 [0.1.1](https://github.com/ChronoAIProject/chrono-app-runtime/blob/2ca7e2af4e443c35006fb889f93207854c9d2a3e/README.zh-CN.md) 和事件库 [0.7.0](https://github.com/ChronoAIProject/chrono-kameo-es/blob/9102cd16f0f6a793662aabfd758453daec76dc47/README.md)。使用时以[当前 API 锁](../../api/Cargo.lock)与[同版库锁](https://github.com/ChronoAIProject/chrono-app-runtime/blob/2f90b4ef5ab5ea9d28366a616bceea701174c73e/Cargo.lock)为准。若提交发生变化，重新查下表的分派、特性和故障判据。

| 上游演练 | 能复用的结论 | 缺失前提或范围 |
|---|---|---|
| [order](https://github.com/ChronoAIProject/chrono-kameo-es/blob/9102cd16f0f6a793662aabfd758453daec76dc47/examples/order.rs) 默认、ship、project、reconcile | 内存示例各自独立。具名流按 ID 写，单写者交接等 flush，漏投沿原绑定补建 | [StorageScenario](https://github.com/ChronoAIProject/chrono-kameo-es/blob/9102cd16f0f6a793662aabfd758453daec76dc47/examples/support/business_policy.rs) 只允许 ship 选写入组合、project 选日志，其他固定。不能跨行拼接 |
| [submit、enqueue、consume、project-next、get](https://github.com/ChronoAIProject/chrono-kameo-es/blob/9102cd16f0f6a793662aabfd758453daec76dc47/examples/order/cqrs.rs) | 提交版本与消息号分别核对，处理命令后发提示，处理提示后检查最低版本读 | 不推导日志与通知跨库原子。迟到或丢失时查[重建协议](https://github.com/ChronoAIProject/chrono-kameo-es/blob/9102cd16f0f6a793662aabfd758453daec76dc47/docs/cqrs-service.md) |
| [order_cluster](https://github.com/ChronoAIProject/chrono-kameo-es/blob/9102cd16f0f6a793662aabfd758453daec76dc47/examples/order_cluster.rs#L444-L474) 无参与具名节点 | [三节点演练](https://github.com/ChronoAIProject/chrono-kameo-es/blob/9102cd16f0f6a793662aabfd758453daec76dc47/examples/order_cluster/demo.rs)同一订单只有一次状态转换，主机退出后可更新成员再读 | 成员维护由应用负责，没有演示全局并发上限 |
| [leaderboard](https://github.com/ChronoAIProject/chrono-kameo-es/blob/9102cd16f0f6a793662aabfd758453daec76dc47/examples/order_cluster/leaderboard.rs) | 结果 ID 去重，异参冲突，投影可按赛季补建 | 计分的去重键与窗口唯一发布键用途不同 |
| [tournament](https://github.com/ChronoAIProject/chrono-kameo-es/blob/9102cd16f0f6a793662aabfd758453daec76dc47/examples/order_cluster/tournament.rs) | 名额条件写、终端选择、计分日志、排名投影、可丢浏览计数各有不同回执 | flush-views 不能替计分确认，终端选择不会自动跨设备 |
| [realtime](https://github.com/ChronoAIProject/chrono-kameo-es/blob/9102cd16f0f6a793662aabfd758453daec76dc47/examples/order_cluster/live_demo.rs) | 书签跨设备、卡片冷读与热读、心跳按会话去重，离线广播可丢 | 观赛租期不给发布权，不能拿广播替代持久受理 |
| [bench](https://github.com/ChronoAIProject/chrono-kameo-es/blob/9102cd16f0f6a793662aabfd758453daec76dc47/docs/cluster-benchmarks.md) | 新赛季同并发分别量首次写、重投与 Top N 查询，并核对积分 | 上游负载和网络只用于解释测法，不推算应用容量 |

## 维护和撤回

场景编号由场景表维护，模式名称由对应专题维护，错误时序由反例表维护。技能只做导航。[迁移决策](https://github.com/ChronoAIProject/chrono-app-template/issues/334#issuecomment-8157487876)把两个独立应用、三组组合演练与对应测试交给发布这些能力的库仓。模板保留真实调用、宿主验证和同版隔离复验。这样新站点只维护使用中的依赖，代价是升级时必须同步核对新版本和演练入口。按[文件登记](../../.chrono-harness/FILEMAP.json)选择验证。纯参考文档不会进入服务镜像。网页内引用的架构说明若修改，必须连同 Web 构建与测试验收。登记成本未知时不猜。

更新时按[采用与撤回](../architecture.zh.md#升级与回退)分别核对站点锁定提交、库仓同版结果、真实调用与测试。撤回指南可以恢复旧链接。撤回业务必须先停新受理，保留能读原协议的处理者，逐键确认在途、已提交和仍未知的操作，再切回安全入口。
