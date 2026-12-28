# 应用架构与领域 · 在负责的位置验证规则

[场景 07–10、15、18、20、21、44–46](../scenarios/README.md) · [目录](README.md) · [反例 4、6、7、9](../anti-patterns/README.md)

当两份授权编辑争用同一组织的版本，决定谁胜出的是数据库中的条件写。再包一层接口不会改变结果。外部提供方把单位从分改成元，却可能要求在进入业务层之前做一次显式转换。

```text
浏览器会话 ----> 校验本人的会话 ----+
受托代理 ------> 校验主体、委托和域 +-> 组织、资源、动作 -> 权限决策 -> 业务操作
服务账号 ------> 校验服务账号身份 --+                 | 拒绝               |
                                                    v                   +-> 状态和版本条件写
                                                 不产生写入             +-> 聚合决策、事件、查询
```

同一主体的可见字段、业务写入和回执应一致。代理须满足额外的身份和委托前提，服务账号沿自己的授权路径。参见[身份通道](../../api/src/auth_policy.rs)、[授权](../../api/src/permissions.rs#L428-L465)和[讨论操作](../../api/src/discussions.rs)。不能把网页按钮是否可见当作服务器授权。

| 模式 | 选用依据和实现 | 代价、边界或反例 |
|---|---|---|
| Hexagonal Architecture | 设计 · 当同一规则需要独立于 HTTP、外部协议和存储执行，先确定业务输入与输出 | 隔离有维护成本。只有一项条件写且接口稳定时保留直接入口 |
| Ports and Adapters | 与上一项共用架构主张。组合 · [流程的 send 和 probe](https://github.com/ChronoAIProject/chrono-app-runtime/blob/428ab230f2f38adccd2f047bfa49183dd2eaaad4/src/workflow.rs)定义需要的操作，[打印与查证](https://github.com/ChronoAIProject/chrono-app-runtime/blob/428ab230f2f38adccd2f047bfa49183dd2eaaad4/examples/summer_jobs.rs#L242-L289)提供适配 | 测试提供方可查不代表真实设备可查。换提供方要复验原键与期限 |
| Dependency Injection | 直接 · [Summer builder](../../api/src/main.rs)共享已配置实例，宿主绑定端口、显式启动和停止 | 同类型不同用途用不同类型标识。组件已能取得仍不能证明工作已启动，[生命周期测试](../../app-runtime/tests/summer_host.rs)分开观察 |
| Repository | 设计 · 按聚合定义读取和保存边界，仅在需要隐藏真实持久化差异时提取 | [Store](../../api/src/store.rs)准备连接与索引，不能自动提供领域仓储。只有原子替换时直接保留写端谓词 |
| Unit of Work | 设计 · 多项修改必须一起提交时明确同一事务的参与对象和失败处理 | 远端提交不能被本地事务回滚。跨聚合没有共同提交又不许中间态时拒绝，否则[分步查证](consistency.md) |
| Aggregate | 库 · [预订历史](https://github.com/ChronoAIProject/chrono-app-runtime/blob/428ab230f2f38adccd2f047bfa49183dd2eaaad4/examples/support/ledger.rs)按租户与业务流判断预订、撤销和重复输入，维护一个版本序列 | 不变量过大导致热点。另一聚合的名额不自动受此流保护 |
| Domain Event | 组合 · 聚合接受的事实写入日志，读取模型可据此补建。通知只提示有新版本 | 重放必须纯计算。观测日志不替代事件，丢通知不能推断事件不存在 |
| Application Service | 组合 · [发货受理](https://github.com/ChronoAIProject/chrono-app-runtime/blob/428ab230f2f38adccd2f047bfa49183dd2eaaad4/examples/summer_jobs.rs#L150-L199)协调登记、受理和响应，消费者另查效果 | 只适用于回环示例，真实应用另验身份。HTTP 受理不能直接填入打印完成时间 |
| Specification | 直接 · [权限判断](../../api/src/permissions/decision.rs)表达主体、范围与条件等可核对谓词 | 判断和写入之间可能变更。若要求仅一次成功，在写端再次比较版本 |
| Strategy | 库 · 调用者选 `RejectExpired` 或 `ServeLastSuccessUpTo`，由业务说明可否降级 | 枚举能约束参数形状，无法证明选的时间值符合授权期限 |
| State Machine | 库 · [admit 与 resolve](https://github.com/ChronoAIProject/chrono-app-runtime/blob/428ab230f2f38adccd2f047bfa49183dd2eaaad4/src/workflow_policy.rs)约束 Ready、Unknown、Completed 和 Exhausted 的动作 | Unknown 先查证。终态停止发送。尚有重试预算也不能无凭据重发 |
| Anti-Corruption Layer | 设计 · 外部语义与领域不同时，在边界转换单位、状态和错误。参考[断言迁移桥接](../../api/src/replay_bridge.rs)的协议隔离范围 | 缺金额单位或新终态时拒绝记账，保留受保护原件。若只是结构变化且语义确定，按版本适配后沿用原判断 |

## 哪些错误在哪一层发现

- 编译期检查取舍类型与必传参数。示例可用 `NonZeroU32` 排除零时限，仍需在构造处拒绝非法输入，不能把它替换成默认值。
- 运行时比较组织、输入、步骤、时限与当前版本。只在同一写端成立的条件不能随意搬到另一个进程。
- [严格 Verus](../../.chrono-harness/USAGE.zh.md#rust-verus)验证已登记生产判断的后置条件。MongoDB 的实际过滤、回调内容和真实外部查证由行为测试覆盖。模板测试示例与生产验证分开。
- 对照 [企业应用模式](https://martinfowler.com/eaaCatalog/) 和[六边形架构](https://alistair.cockburn.us/hexagonal-architecture/)时，逐个说明具体使用者。没有第二种协议、隔离要求或原子性缺口时不引入空的适配层。
