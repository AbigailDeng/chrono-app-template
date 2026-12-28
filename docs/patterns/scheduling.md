# 调度与工作流 · 分清唤醒、夺取执行权和完成

[场景 03、05、07、10、15–17、24、28、39–43](../scenarios/README.md) · [目录](README.md) · [反例 4、5、13](../anti-patterns/README.md)

日历说“到点了”。配额说“你现在能开始”。业务记录说“这一步还没完成”。正式写端才有资格说“这一次已经生效”。任一步单独成立都不等于整项完成。

## 一个任务耗时 13 秒，周期是 10 秒

以下时刻都从 0 秒起算。若每次都慢于周期，逐窗补跑将长期积压，必须给出处理容量或接受延迟。

| 模式 | 时间线与取舍 | 实现或缺口 |
|---|---|---|
| Fixed Rate | 定频到期点为 0、10、20。允许重叠则第二次在 10 开始，有重复竞争代价 | 设计 · 不允许重叠时必须另定漏跑策略。可跳版的[周期快照](https://github.com/ChronoAIProject/chrono-app-runtime/blob/2f90b4ef5ab5ea9d28366a616bceea701174c73e/src/periodic_policy.rs)按源时钟划窗，不保证每点开工 |
| Fixed Delay | 上次在 13 完成后再等 10，下次在 23 开始。没有并行，节奏随耗时漂移 | 设计 · 严格日历不选它。进程重启后若仍要遵守间隔，须保存上次完成时间 |
| Cron Scheduling | 业务按当地日期和时间定义触发，接受复杂日历处理 | 设计 · [Summer build 调度责任](../../.agents/skills/app-frameworks/SKILL.md#有独立业务日程时接入-summer)归宿主。登记组件后还要显式启动、停止和等待 |
| Misfire Handling | 忽略错过的 10 则等 20。合并为一次在途后的刷新可在 13 发起。逐窗补齐则在 13 补 10，后续仍要补 20 | 组合 · [真实周期测试](https://github.com/ChronoAIProject/chrono-app-runtime/blob/2f90b4ef5ab5ea9d28366a616bceea701174c73e/tests/periodic.rs)核对跳窗、回拨和慢加载。正式结算要持久窗口清单及完成记录 |

以“纽约时间每日 01:30”为例，回拨时同一个本地时间有两个偏移量。每天一次用本地业务日期作唯一键，并指定用哪一个偏移量。每个实际时刻一次则保留偏移量。春季跳过的 02:30 必须另定跳过或顺延规则。将时区规则、窗口边界、租户和日程版本一并确定，不能用主机名生成全站键。停机三天的结算从持久清单逐日补，最新排行只取当前完整视图。[榜单演练](https://github.com/ChronoAIProject/chrono-app-runtime/blob/2f90b4ef5ab5ea9d28366a616bceea701174c73e/window.zh.md)使用合成 UTC 窗口，不能证明任意日历库已实现这些规则。

## 谁先做，能不能拒绝

| 模式 | 保证与成本 | 应当失败的例子 |
|---|---|---|
| Delayed Queue | 设计 · 按到期时间唤醒，允许实际处理晚到。到期后仍要按订单和当前状态提交 | 支付已提交，迟到取消须命中零条。远端支付未明先核实。同类待办可查 [due](https://github.com/ChronoAIProject/chrono-app-runtime/blob/2f90b4ef5ab5ea9d28366a616bceea701174c73e/src/workflow.rs)，它不包含订单判断 |
| Priority Queue | 设计 · 优先级只决定下一个可选项，未承诺抢占或公平 | 高优先级永不为空时低优先级可能永远不执行。若不能接受，给低优先级预留机会 |
| Fair Queuing | 设计 · 按租户轮转或分配带权份额，接受管理成本。工作大小不同按成本计量 | A 持续到达，B 有待办。两者都有机会才有进展。若单项服务时间无界，轮转也无法承诺最长等待。并发 2 仅限制在途 |
| Batch Processing | 设计 · 每 100 件或首项起 5 秒封批，接受首项等待和失败范围变大 | 两个条件同时触发只允许一次 open 到 sealed 的条件变更。持久绑定批号和明细唯一归属，重启对账后只补缺项 |

## 进度写在哪里

| 模式 | 选择与代价 | 中断与恢复 |
|---|---|---|
| Checkpoint / Resume | 组合 · 用不可变输入版本、步骤和回执记录进度，承担落盘成本 | 游标推进必须有逐项证据。外部成功但进度未写时先查证，不从头重跑 |
| Durable Execution | 库 · [RecoverableWorkflow](https://github.com/ChronoAIProject/chrono-app-runtime/blob/2f90b4ef5ab5ea9d28366a616bceea701174c73e/examples/recoverable_workflow.rs)显式登记步骤和持久状态，可在 Unknown 等待 | 只恢复已登记的工作。进程堆栈、任意闭包和未登记待办不自动恢复 |
| Scatter–Gather | 设计 · 向一组执行者分发后以批号、片号和输入版本收集，等待最慢片或返回明确缺片 | [并发汇聚](concurrency.md)还需[分片去重](messaging.md)，重复结果不能补缺。取消后仍须核对外部效果 |
| Workflow Orchestration | 组合 · 一个协调者按证据推进，[步骤与配额](https://github.com/ChronoAIProject/chrono-app-runtime/blob/2f90b4ef5ab5ea9d28366a616bceea701174c73e/examples/summer_jobs.rs)由应用驱动，接受进度存储和查证成本 | 慢任务不能独占扫描。按域延长冷却，独立键有界推进，已完成步骤不重发。撤销需单独的[补偿](consistency.md) |

[流程测试](https://github.com/ChronoAIProject/chrono-app-runtime/blob/2f90b4ef5ab5ea9d28366a616bceea701174c73e/tests/storage/workflow.rs)在独立数据库观察配额暂停、取消、另一任务前进、凭据丢失及查证。每个步骤的外部键包含操作和步骤序号，不能把尝试号当幂等键。到期先取进度，再决定发送、查证或暂停。参考[调度与监督](https://learn.microsoft.com/en-us/azure/architecture/patterns/scheduler-agent-supervisor)。
