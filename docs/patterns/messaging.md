# 事件与消息 · 受理、提交、通知、可见

[场景 06、11、13、18、26、27、29–32](../scenarios/README.md) · [目录](README.md) · [反例 6、8、14](../anti-patterns/README.md)

先看同一业务键对应哪条事实。消息 ID 定位一次投递，业务键绑定不可变输入，事件版本指向聚合历史，尝试号只用于查错。用户拿到受理号时，查询可以还没有任何数据。

```text
入队 -> Accepted(key, message_id) -> 命令组领到 -> 同参提交或查回原版本
直接提交 -----------------------------------------> Committed(key, revision)
                                                       |
命令组确认 <--- 该处理路径要求的版本提示已发 <-----------+
                              |
                      投影组按最低版本重建 -> 确认提示
                              |
读取(key, min_revision) -> Missing / Behind / Ready，另行处理存储错误
```

这是[预订路径](https://github.com/ChronoAIProject/chrono-app-runtime/blob/e20e5fb82810cab7970ae66d48b8de113fab90a6/tests/storage/commands.rs#L137-L191)。[发货](https://github.com/ChronoAIProject/chrono-app-runtime/blob/e20e5fb82810cab7970ae66d48b8de113fab90a6/examples/summer_jobs.rs#L274-L308)另有终态约定。工作流 Completed 或已持久 Exhausted 才允许消费确认。后者是终止而非打印成功。Ready 和 Unknown 保留待处理。

## 源和读者

| 模式 | 选用与代价 | 失联后查什么 |
|---|---|---|
| Event Sourcing | 库 · [聚合历史](https://github.com/ChronoAIProject/chrono-app-runtime/blob/e20e5fb82810cab7970ae66d48b8de113fab90a6/examples/support/ledger.rs)保存已发生的事件，按版本恢复，需维护历史兼容性 | 用快照与后续事件还原。只需要覆盖当前值可选单文档条件写 |
| CQRS | 组合 · [命令与查询](https://github.com/ChronoAIProject/chrono-kameo-es/blob/9102cd16f0f6a793662aabfd758453daec76dc47/examples/order/cqrs.rs)分开，查询可晚到。读写分离不要求事件溯源 | 按最低版本区分无文档与版本不够，不能把数据库异常解释成缺失 |
| Materialized View | 组合 · [MongoProjection](https://github.com/ChronoAIProject/chrono-kameo-es/blob/9102cd16f0f6a793662aabfd758453daec76dc47/src/projection.rs)用额外写与空间换读性能 | 漏提示后从权威源补建到 2，再送 1 不得回滚。不能恢复的事实不能只放在视图 |
| Event-Carried State Transfer | 设计 · 传送足够的已授权状态，接收方少回源，增加载荷和演进成本 | 明确是完整替换还是增量。仅发版本提示就必须仍可访问源 |
| Event Replay | 组合 · 在隔离投影重放受支持的历史，接受重建期间的旧读或等待 | 校验历史覆盖与版本，纯计算不发外部请求。快照加尾部未必支持任意历史回放 |

## 谁收消息

| 模式 | 作用域与代价 | 失败实验和恢复 |
|---|---|---|
| Publish–Subscribe | 直接 · [在线演练](https://github.com/ChronoAIProject/chrono-kameo-es/blob/9102cd16f0f6a793662aabfd758453daec76dc47/examples/order_cluster/live_demo.rs)允许订阅者离线错过提示 | 重连读当前值。逐笔必须送达每个用途时按用途建稳定的持久组 |
| Competing Consumers | 库 · 同组多实例分工，处理者名独立。重领可能与旧处理重叠 | 在提交后切断确认，查待确认、接管、原版本和实际效果。重领期限应覆盖正常长尾 |
| Idempotent Consumer | 组合 · 持久历史按业务键同参返回原版本，接受重复传输与查证成本 | 同一工作用不同消息号重投仍只提交一次。原键异参拒绝。收件事务另见[一致性](consistency.md) |
| Dead Letter Queue | 设计 · 受控转移要保留原始字节、原 ID、错误、组与版本，先保证隔离副本可恢复 | [现有失败用例](https://github.com/ChronoAIProject/chrono-app-runtime/blob/e20e5fb82810cab7970ae66d48b8de113fab90a6/tests/storage/faults.rs)保留原流待确认，不自动转移。修复后关联新旧 ID，核对效果后才能处理原件 |
| Message Router | 设计 · 按已经核验的组织、业务类型、协议版本和用途分派。切换路由需维护旧组进度 | 无法识别类型时保留原件。禁止默认转入其他租户或自动跳过 |
| Aggregator | 设计 · 持久存一批的预期片号与结果，齐套后发布。等待或显式部分成功 | 两个相同片号不能顶替缺片。按批次、分片和版本去重，超时公开缺片 |
| Resequencer | 设计 · 增量需要按键缓存乱序项并限制等待和空间，允许其他键推进 | 输入 2、1、2，增量按 1、2 一次应用。缺 1 时补建或停止该键。完整快照可直接保留 2 |
| Process Manager | 组合 · [流程记录](https://github.com/ChronoAIProject/chrono-app-runtime/blob/e20e5fb82810cab7970ae66d48b8de113fab90a6/src/workflow.rs)持有步骤、期限与回执，应用决定调用谁 | 进程退出按原键和 due 恢复。短小、无状态的单次路由不值得存流程 |
| Claim Check | 设计 · 大对象独立保存，消息只带作用域、不可变引用和版本，承担存储、授权和回收成本 | 引用期限需覆盖队列等待和重放期。对象过期或无权读取就暂停，不读取同名新内容 |

## 流的准入与回收

[RedisStream](https://github.com/ChronoAIProject/chrono-kameo-es/blob/9102cd16f0f6a793662aabfd758453daec76dc47/src/messaging.rs)与单写者 RedisQueue 不可互换。后者在交接前必须由唯一写者停收、flush 并退出。对流，先核对 URL 信任、刷盘、保留与切主。需要专用 CA 且当前 URL 接口无法提供时不能关闭验证。无法确认耐久性时保留原路径。独立阻塞读连接不能占住普通写入口。

举例，组 A 已处理到 90，组 B 的 41 仍待确认且 61 起未读。即使 A 已确认全部，裁掉 41 也会破坏 B 的恢复。只裁所有必要组都不再需要、且符合历史保留要求的前缀。按每项字节、到达率、最长停机和现有留存估算空间，另计组和 AOF 开销。净消化速率用同一窗口内有效处理量减新增量再除时长，重投不算新增效果。

按[预订教程](https://github.com/ChronoAIProject/chrono-app-runtime/blob/e20e5fb82810cab7970ae66d48b8de113fab90a6/booking.zh.md)核对[重投与补建](https://github.com/ChronoAIProject/chrono-app-runtime/blob/e20e5fb82810cab7970ae66d48b8de113fab90a6/tests/storage/commands.rs#L245-L325)。原始日志、未读、待确认、有效结果、隔离和未知分别对账。参考[流保留条件](https://github.com/ChronoAIProject/chrono-kameo-es/blob/9102cd16f0f6a793662aabfd758453daec76dc47/docs/stream-retention.md)、[Redis Streams](https://redis.io/docs/latest/develop/data-types/streams/) 与 [Enterprise Integration Patterns](https://www.enterpriseintegrationpatterns.com/patterns/messaging/)。
