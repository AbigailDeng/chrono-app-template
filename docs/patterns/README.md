# 应用架构模式目录

从[业务问题](../scenarios/README.md)进入，或按下面的症状查找。每个标题都是实现前必须作出的决定。已有 [Rust 调用表](https://github.com/ChronoAIProject/chrono-app-runtime/blob/52d947849e89f43cd702556e1184dd4afe92a28c/README.zh-CN.md)规定确切的枚举、参数与回执。这里说明何时可以用，什么时候要停下来。

| 我现在要决定什么 | 读哪一组 | 最容易漏掉的反例 |
|---|---|---|
| 哪些工作可丢弃、并行或合并 | [并发与异步](concurrency.md) | 旧计算收到取消信号后仍然写入 |
| 谁有资格落笔，在哪里原子生效 | [分布式一致性](consistency.md) | 旧持有者第一次发布时已过期 |
| 客户端拿到了什么，消费到哪一步 | [事件与消息](messaging.md) | 消息被确认，查询仍然不可见 |
| 何时再试、拒绝、降级或停机 | [容错与韧性](resilience.md) | 每层重试都看似合理，总量相乘 |
| 什么值能复用，用户还能否读取 | [缓存与读取](cache.md) | 等待回源期间授权过期 |
| 错过一轮、同时到期或中途关机怎么办 | [调度与工作流](scheduling.md) | 补了最新值，却漏了两天结算 |
| 规则该写在哪一层 | [应用架构与领域](domain.md) | 一个包装函数无法使两次远程调用成为事务 |

## 读条目的顺序

先确定作用域与成功时点，再用下列标记判断能走多远。每一行的英文名可直接在仓库搜索。**直接**表示已有原生调用。**库**表示有同版运行库类型。**组合**表示还需要宿主提供键、状态或处理顺序。**设计**只给出推导及验证办法，不能宣称已有实现。**拒绝**标出必须先放宽的要求。一个技术名词不等于一个 Cargo 特性，也不代表已经在默认 API 中启用。

每组的条件、表格和验证段合在一起读。术语来源解释含义，代码链接展示真实边界，原始测试只证明对应版本和观察值。[版本与证据](../adr/adr-0002-pattern-catalog.md)说明哪些事实可以继承。最后用[反模式](../anti-patterns/README.md)检查最短错误顺序。

## 例子：只改返回时点

| 要给用户的答案 | 必须已预订 | 允许先受理 |
|---|---|---|
| 方案和保证 | DurableCommand，日志已给出提交版本 | QueuedCommand，消息已按验证过的持久化条件受理 |
| 代价 | 等待权威写入，失联可能未知 | 接受重投、查询晚到与积压成本 |
| 排除近邻 | 队列 ID 不能当成功版本 | 等待提交会改变本次返回语义和时延 |
| 故障动作 | 用原键同参核查历史，异参冲突 | 沿业务键核对流、消费者与已提交结果 |
| 实际调用 | [save](https://github.com/ChronoAIProject/chrono-app-runtime/blob/52d947849e89f43cd702556e1184dd4afe92a28c/examples/durable_command.rs) 选 `WaitForCommitOrReportUnknown` | [入队](https://github.com/ChronoAIProject/chrono-app-runtime/blob/52d947849e89f43cd702556e1184dd4afe92a28c/examples/queued_command.rs) 选 `AcceptRedeliveryAndDelayedVisibility` |
| 反例 | 提交后丢回执，再次调用不产生新版本 | 暂停消费后可受理，仍不能显示“已预订” |

只说“尽快预订”时，先问返回时是否必须已经预订成功。即使两种路径都可行，用户的回答仍然会改变返回值和故障处理。

## 从条目回到应用

- 已有生产入口。[公钥回源](../../api/src/identity.rs)、[同版权限保存](../../api/src/permissions.rs)、[在线状态](../../api/src/presence.rs)。
- Summer 应用。[定时看板与异步发货](https://github.com/ChronoAIProject/chrono-app-runtime/blob/52d947849e89f43cd702556e1184dd4afe92a28c/summer.zh.md)可以独立常驻，客户端不用触发后台工作。
- 组合演练。[预订与可见版本](https://github.com/ChronoAIProject/chrono-app-runtime/blob/52d947849e89f43cd702556e1184dd4afe92a28c/booking.zh.md)、[最新检查结果](https://github.com/ChronoAIProject/chrono-app-runtime/blob/52d947849e89f43cd702556e1184dd4afe92a28c/latest.zh.md)、[窗口排名](https://github.com/ChronoAIProject/chrono-app-runtime/blob/52d947849e89f43cd702556e1184dd4afe92a28c/window.zh.md)使用隔离的测试输入。不要将故障驱动复制到生产 API。
- 交付前记录授权范围、业务键、不可变输入、时间与容量预算、可牺牲的结果和原件位置。不知道必要条件时，只追问会改变决定的部分。
