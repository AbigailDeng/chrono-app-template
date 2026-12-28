# 分布式一致性 · 找到真正控制效果的写端

[场景 08、09、14、25–29、45](../scenarios/README.md) · [目录](README.md) · [反例 5–8、13、14](../anti-patterns/README.md)

两个调用者同时读到版本 3，各自在内存中认定可以改。如果写入仅匹配 ID，后写会覆盖前写。让最终存储在**同一个操作**比较组织、ID、版本再更新，后写得到零匹配。重试该请求是否应该拿回成功结果，还要看是否保留原操作历史。

## 谁能提交

| 模式 | 前提和可观察结果 | 代价、替代和失败动作 |
|---|---|---|
| Idempotency Key | 库 · [持久命令](https://github.com/ChronoAIProject/chrono-app-runtime/blob/52d947849e89f43cd702556e1184dd4afe92a28c/examples/durable_command.rs)把请求键和不变输入绑定到聚合。历史能识别同参原版本和异参冲突 | 保存历史至少覆盖重放期。换租户另一个键。若是[一次性领取](../../api/src/replay.rs)，有效期内第二次必须拒绝，不能重放成功 |
| Optimistic Concurrency Control | 直接 · 允许并行编辑，[Policy::save](../../api/src/permissions.rs#L285-L310)按组织及期望版本替换，初版唯一插入 | 接受冲突后重读。相同版本的两个编辑至多一个成功。冲突不能说明当前请求此前成功 |
| Compare-and-Swap | 直接 · 将“仍是我读到的版本”放到写端谓词，状态、内容与下一版共同落地 | 这是实现乐观并发的一种操作。值能来回切换时要比较递增版本。I/O 失败要回读，不能当作零匹配 |
| Distributed Lease | 库 · [ExclusiveJob](https://github.com/ChronoAIProject/chrono-app-runtime/blob/52d947849e89f43cd702556e1184dd4afe92a28c/examples/exclusive_job.rs)按资源领取，使用服务器时间，允许等待接管和重复计算 | 允许延期才续租。固定 30 秒硬上限不能续。获取失败不做正式写，失联查原键 |
| Fencing Token | 库 · [Lease::update](https://github.com/ChronoAIProject/chrono-app-runtime/blob/52d947849e89f43cd702556e1184dd4afe92a28c/src/commands.rs#L293-L324) 同文档核对 owner、generation、结果不存在和租期仍有效 | 代次只保护执行该检查的端点。另一系统若不校验旧代次，仍可能接受迟到操作。结果未知要查文档 |
| Leader Election | 设计 · 在一组成员中选协调者，需要成员变更、仲裁和失效处理 | 协调者可能暂不可用。只需按作业键提交时选租约。选出领导者也不能免除旧写检查 |

在[窗口演练](https://github.com/ChronoAIProject/chrono-app-runtime/blob/52d947849e89f43cd702556e1184dd4afe92a28c/window.zh.md)里，让 A 首次写入前就过期。此时即使 B 还没领取也要拒绝 A。B 领取并发布后 A 再写仍失败。另见[续租测试](https://github.com/ChronoAIProject/chrono-app-runtime/blob/52d947849e89f43cd702556e1184dd4afe92a28c/tests/storage/commands.rs#L339-L372)，A 到期后续租失败，换手后不能再释放或发布。换到下一窗口，使用新业务键。写端若是外部打印机，必须另有它自己认得的原键或凭据。

## 两个系统能否共同提交

| 模式 | 使用条件和恢复点 | 反例与替代 |
|---|---|---|
| Transactional Outbox | 设计 · 业务修改与可枚举待发事实共同提交。转发者持久记录进度，容忍延迟、重复发送和占用空间 | 写库后、写流前断电时必须能发现并补发。日志要能完整扫描并保留到恢复结束才能承担此职责。不能从现有双写推定 |
| Transactional Inbox | 设计 · 接收者在同一事务内去重并写入本地效果，保存原键、输入和结果 | 若先记已收再退出，重投会跳过效果。仅聚合内操作可复用持久历史。发到外部另查凭据 |
| Saga | 组合 · 各参与者独立提交，业务允许观察到中间态。以[持久进度](https://github.com/ChronoAIProject/chrono-app-runtime/blob/52d947849e89f43cd702556e1184dd4afe92a28c/src/workflow.rs)协调，应用另定暂停或补偿规则 | 不允许任何中间态时需要共同原子边界。一次远端超时不能授权反向操作 |
| Compensating Transaction | 组合 · 仅撤销业务允许且可查的已有效果。用新操作键引用旧凭据，重试补偿也去重 | [compensate_draft](https://github.com/ChronoAIProject/chrono-app-runtime/blob/52d947849e89f43cd702556e1184dd4afe92a28c/tests/storage/workflow.rs#L347-L379)在确认发布未发生后撤草稿。已完成发布不得撤，原回执仍保留。仅看次数耗尽不够 |
| Reconciliation | 组合 · 比较权威历史与派生结果，按原键补投或重建。接受额外读和落后窗口 | [rebuild](https://github.com/ChronoAIProject/chrono-app-runtime/blob/52d947849e89f43cd702556e1184dd4afe92a28c/tests/storage/commands.rs#L137-L147)只重建查询。远端“暂时查不到”不证明没有执行，仍要暂停 |
| Read Your Writes | 组合 · 写者把已确认的提交版本传给下次查询，要求至少此版本 | [投影](messaging.md)落后时等待、回权威源或明确稍后再查。只拿到消息号的请求还没有版本下界 |

**按时间线验证。** 转发后、标记完成前崩溃会重发。收件键必须覆盖这段重放期。消费事务提交后、确认前崩溃，重新投递仍只能有一份业务效果。若原子提交只覆盖本地，故障测试必须再查外部效果。不能用流里的消息条数替代这个读数。

参考 [MongoDB 原子写入](https://www.mongodb.com/docs/manual/core/write-operations-atomicity/)、[事务发件箱](https://microservices.io/patterns/data/transactional-outbox.html)、[Saga](https://microservices.io/patterns/data/saga.html)。它们给出前提，未替具体部署证明事务范围。
