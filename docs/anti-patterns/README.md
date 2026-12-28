# 反模式 · 哪两个动作之间会出错

[按业务问题查](../scenarios/README.md) · [按模式查](../patterns/README.md) · [可运行的最小调用](https://github.com/ChronoAIProject/chrono-app-runtime/blob/e20e5fb82810cab7970ae66d48b8de113fab90a6/README.zh-CN.md)

沿每行从左到右，先确定用户不能失去的结果，再把进程退出、超时或另一个写者插入最窄的空隙。**用例**链接指向可核对的正常或故障路径。**推演**说明假设下的后果，并给出实测要观察的量，不代表生产事故。只用隔离状态复现，不能向默认 API 暴露故障开关。

## 丢失工作、耗尽资源

| 编号和错误选择 | 最短失败顺序与损害 | 替换与回归判断 | 适用例外 |
|---|---|---|---|
| 1 脱离监督的任务 · Fire and Forget | 接口答应已接单，子任务失败，父任务仍正常退出，找不到原单 | [宿主监督](https://github.com/ChronoAIProject/chrono-app-runtime/blob/e20e5fb82810cab7970ae66d48b8de113fab90a6/examples/support/host.rs)持有任务并观察失败。需重启恢复时写持久待办。[用例](https://github.com/ChronoAIProject/chrono-app-runtime/blob/e20e5fb82810cab7970ae66d48b8de113fab90a6/tests/board/acceptance.rs)验证失败后停止准入并处理在途 | 允许丢弃的采样可放弃结果，仍要有容量上限 |
| 2 无界队列 · Unbounded Queue | 消费停住，生产每秒再接 10 项，一分钟净增 600 项，最终挤占内存或磁盘 | [推演](../patterns/messaging.md)。限定队列和存储，满后拒绝或限时等。观察积压、拒绝数及恢复后的业务效果 | 只有上游总量本身有经过核实的硬上界，才可省去重复限制 |
| 3 无界并发 · Unbounded Concurrency | 为每个输入先启动任务再等池，等待者持续增长，取消后仍占资源 | [演练](https://github.com/ChronoAIProject/chrono-app-runtime/blob/e20e5fb82810cab7970ae66d48b8de113fab90a6/latest.zh.md)观察峰值与许可归还。生产还要在创建无限等待者前限制准入，满载时测健康与拒绝 | 有限且已预算的一小批可全部并发 |
| 10 重试风暴 · Retry Storm | 两层各尝试三次，故障时每次原请求可带来九次调用，同步唤醒又叠加峰值 | [推演](../patterns/resilience.md)。共同预算上限三次时，计原请求在内不超过三次。退避加抖动，记录实际到达和等待 | 独立请求可各有预算，仍要受总容量约束 |
| 11 持全局互斥锁等待 I/O · Global Mutex Around I/O | A 持锁等待慢来源，B 已有有效值仍被卡住 | 用短临界区和按来源的加载许可。[用例](https://github.com/ChronoAIProject/chrono-app-runtime/blob/e20e5fb82810cab7970ae66d48b8de113fab90a6/tests/refresh.rs)观察有效命中先返回，等待者再复核。取消后不悬挂锁 | 必须串行的单个资源可在有界时限内持专属锁 |

## 重复或遗漏业务效果

| 编号和错误选择 | 最短失败顺序与损害 | 替换与回归判断 | 适用例外 |
|---|---|---|---|
| 4 盲目重试 · Blind Retry | 打印已完成，回执丢失，新键重发又打一次 | [发货用例](https://github.com/ChronoAIProject/chrono-app-runtime/blob/e20e5fb82810cab7970ae66d48b8de113fab90a6/tests/shipping/recovery.rs)查原步骤凭据，核对实际效果为一。查不清保留 Unknown | 证明旧请求已终止且无效果，或同参同键受完整窗口保护后才可再发 |
| 5 写端不校验持有代次 · Distributed Lock Without Fencing | A 暂停，B 接管写完，A 恢复覆盖 B | [窗口演练](https://github.com/ChronoAIProject/chrono-app-runtime/blob/e20e5fb82810cab7970ae66d48b8de113fab90a6/window.zh.md)在最终写入同时核对所有者、代次、服务器时间和未完成。旧写零匹配 | 重复计算可以接受时，可放弃计算独占。正式发布仍要受约束 |
| 6 跨存储直接双写 · Dual Write | 订单提交，通知还未发进程就退出，订阅者永远等不到 | [推演](../patterns/consistency.md)。同事务待发记录或可恢复日志，重启须能枚举缺项。发送后再崩溃也只能有一份业务效果 | 允许漏掉的在线提示可由当前快照恢复 |
| 7 先查后改 · Check Then Act | 两写者同读版本 3，各按 ID 覆盖，前一写入消失 | [同版更新](../../api/src/permissions.rs#L285-L310)比较组织与期望版本。并发两次只一胜，另一次冲突。[迟到版本](https://github.com/ChronoAIProject/chrono-app-runtime/blob/e20e5fb82810cab7970ae66d48b8de113fab90a6/latest.zh.md)须命中零条 | 可交换、允许合并的计数可用原子增量，另判重复输入 |
| 8 提交前确认消息 · Ack Before Commit | 先确认，刚好退出，既无待办也无提交 | [实际消费](https://github.com/ChronoAIProject/chrono-app-runtime/blob/e20e5fb82810cab7970ae66d48b8de113fab90a6/examples/summer_jobs.rs#L274-L308)只在规定终态后确认。[中断用例](https://github.com/ChronoAIProject/chrono-app-runtime/blob/e20e5fb82810cab7970ae66d48b8de113fab90a6/tests/shipping/recovery.rs)查原件、未决和重领后的效果 | 仅允许丢失的通知可放弃处理，不能据此返回提交凭据 |
| 13 每副本定时器重复全站提交 · Cron on Every Replica | 两副本同时收到零点触发，各发一份正式账单 | [窗口演练](https://github.com/ChronoAIProject/chrono-app-runtime/blob/e20e5fb82810cab7970ae66d48b8de113fab90a6/tests/window.rs)按业务窗口核对每窗一次，下一窗允许新发布 | 每个副本独立重建本机值正需要各自触发 |
| 14 把投递一次当作外部效果恰好一次 · Exactly Once Assumption | 远端生效，进度写入失败。另一消费者只能看到未决 | [原件查证](https://github.com/ChronoAIProject/chrono-app-runtime/blob/e20e5fb82810cab7970ae66d48b8de113fab90a6/tests/storage/workflow.rs)按业务键和步骤查远端。无法查询且不认原键时拒绝恰好一次，保持未决 | 单一原子边界内可证明的效果只覆盖该边界，不自动延伸到外部 |

## 给错人或给了过期数据

| 编号和错误选择 | 最短失败顺序与损害 | 替换与回归判断 | 适用例外 |
|---|---|---|---|
| 9 缓存键缺授权域 · Cache Without Authorization Scope | A 获得授权内容，B 以同一对象 ID 命中，读到无权字段 | [推演](../patterns/cache.md)。作用域、主体、版本、可见字段分开。同名跨租户不能共享响应，A 等待中授权到期也必须拒绝 | 可公开的相同字节可以共享，受控交付仍需独立验权 |
| 12 过期值无限续期 · Infinite Stale Cache | 来源断开，每次命中却重置年龄，旧键永久有效 | 按最后成功与真实采集时间分别设限。[同版用例](https://github.com/ChronoAIProject/chrono-app-runtime/blob/e20e5fb82810cab7970ae66d48b8de113fab90a6/tests/refresh.rs)在失败时重新算年龄。[榜单用例](https://github.com/ChronoAIProject/chrono-app-runtime/blob/e20e5fb82810cab7970ae66d48b8de113fab90a6/tests/window.rs)核实旧来源无法续期 | 明确按历史版本查档可保留旧值，但必须标明版本且授权仍有效 |

若只在假设中能复现，先记录前提和应观察的失败。若固定依赖的行为与其已发布约定不符，保留实际输入、版本、原始错误和退出状态，抽取通用反例后在负责处处理。
