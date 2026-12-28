# 并发与异步 · 什么可以少做，什么必须做完

[场景 02、04、12、17、19、22–25](../scenarios/README.md) · [目录](README.md) · [错误时序 1–3、11](../anti-patterns/README.md)

先按授权域、资源和版本判定“相同”。等待一个结果、合并多个触发、取消旧计算和拒绝过时写入是四个独立决定。逐笔扣款不允许少做，则从[逐条命令](messaging.md)开始。

| 模式与适用条件 | 可接受的代价和最小实现 | 何时改选、怎样验 |
|---|---|---|
| Singleflight · 并发读同一来源 | 库 · 共享一个 [OnDemandRefresh](https://github.com/ChronoAIProject/chrono-app-runtime/blob/9ad03277b69af94f60fa93eded86a7cc52942ecc/src/refresh.rs)，未命中者等待并复查 | 同时读十次观察实际回源次数。取消首个调用后仍有冷却，失败不能承诺永远只试一次 |
| Debounce · 希望最后一次编辑之后安静一段时间 | 设计 · 每次编辑重置同文档的计时，接受连续输入无限推迟 | 持续输入不能推迟时改用节流或另设最晚执行期限。重启需要持久目标 |
| Throttle · 连续上报只允许固定频率 | 设计 · 按用户与操作限制时间窗内的启动，说明保留首个还是末个 | 连续编辑仍应按约获得机会。需要最终值时确认末项也会处理，不能用并发数代替频率 |
| Coalescing · 一次全读能覆盖多个失效提示 | 库 · [按键或版本失效](https://github.com/ChronoAIProject/chrono-app-runtime/blob/9ad03277b69af94f60fa93eded86a7cc52942ecc/src/periodic.rs)，可丢中间值 | 同键重复合并，异键保留。不能合并逐笔事件，失败后先全读 |
| Latest Wins · 较新的检查结果覆盖旧值 | 组合 · [保存目标并条件发布](https://github.com/ChronoAIProject/chrono-app-runtime/blob/9ad03277b69af94f60fa93eded86a7cc52942ecc/latest.zh.md)，接受废弃计算 | 7 在 8 后完成，7 写入必须零命中。只取消旧 future 无法阻止已发出的写 |
| Worker Pool · 工作可排队，执行数必须有界 | 组合 · 用有限工作者或许可把执行数限制在一个执行者内，队列另设上限 | 池满时明确等多久或拒绝，跟踪等待数和归还数。两个独立池不能共同执行一个全局额度 |
| Fan-out / Fan-in · 一次请求分成多个任务 | 设计 · 有界分派，主任务持有子任务并按分片 ID 收集，慢片决定整批时延 | 两份相同片号不补缺片。允许部分成功时须返回缺片清单，持久恢复另见[批次协调](scheduling.md) |
| Pipeline · 多个处理阶段速率不同 | 设计 · 每段有容量和停止动作，慢段可能拖慢整条链 | 停下末段检查上游是否停止领新工作。需跨进程恢复用持久阶段记录 |
| Producer–Consumer · 生产时无需等效果 | 组合 · [发货](https://github.com/ChronoAIProject/chrono-app-runtime/blob/9ad03277b69af94f60fa93eded86a7cc52942ecc/examples/summer_jobs.rs)经持久流交接，生产者只报受理 | 消费者退出后核对积压与重领。允许重启丢失才选进程内通道 |
| Structured Concurrency · 需要观察任务的整个生命周期 | 组合 · [宿主](https://github.com/ChronoAIProject/chrono-app-runtime/blob/9ad03277b69af94f60fa93eded86a7cc52942ecc/examples/support/host.rs)持有 [Running](https://github.com/ChronoAIProject/chrono-app-runtime/blob/9ad03277b69af94f60fa93eded86a7cc52942ecc/src/summer.rs)，观察错误，停收再等待，超时要报出 | 第二项启动失败也收回第一项。只保存顶层句柄不能约束回调中另起的游离任务 |
| Actor Model · 一个实例内按消息维护状态 | 直接 · [Presence](../../api/src/presence.rs)串行维护本机连接变化，接受跨副本不同 | 连接先后重叠再断开，读最终计数。全站唯一写入需[写端约束](consistency.md) |
| Backpressure · 生产持续快于消费 | 组合 · 限制在途、队列和存储，满时让生产者等或明确拒绝 | 让消费者停住后再提交，观察内存、排队、拒绝数和待确认。无限创建等待许可的任务仍然无界 |

## 把两类上限分开测

同一用户的 A、B 占满两个许可时，C 只能等待或按约被拒。对另一个用户 D，若要求独立推进就保留独立准入机会。A 取消必须等实际执行区退出才归还许可。若阻塞计算仍在另一线程运行，不能因等待者取消就归还。租约能挡住旧结果，但未必能停止旧 CPU 计算。

[同版周期测试](https://github.com/ChronoAIProject/chrono-app-runtime/blob/9ad03277b69af94f60fa93eded86a7cc52942ecc/tests/periodic.rs)覆盖加载期间更高版本、慢读与被阻塞的邮箱、64 个不同待查键和第 65 个键全读。读到已覆盖的版本可以跳过多余扫描。按键失效仍需返回完整替换视图。用[刷新测试](https://github.com/ChronoAIProject/chrono-app-runtime/blob/9ad03277b69af94f60fa93eded86a7cc52942ecc/tests/refresh.rs)核对等待者复查、慢回源时已有有效读取和取消冷却。任务退出参考 [Tokio 的关闭方法](https://tokio.rs/tokio/topics/shutdown)。

在[同版库根目录](https://github.com/ChronoAIProject/chrono-app-runtime/tree/9ad03277b69af94f60fa93eded86a7cc52942ecc)运行 `cargo +1.97.0 test --locked --all-features --test periodic --test refresh`。核对 `bounded_dirty_set_rechecks_every_key_or_requests_a_full_read` 与 `slow_load_coalesces_newer_versions_while_another_key_can_finish` 均通过。模板侧的许可与迟到写按[最新版本演练](https://github.com/ChronoAIProject/chrono-app-runtime/blob/9ad03277b69af94f60fa93eded86a7cc52942ecc/latest.zh.md)另验。
