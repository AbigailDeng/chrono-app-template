# 预订两席，成功时能告诉用户什么

用户点一次预订。如果收据上要写“已订两席”，等日志提交。若只承诺“已收到申请”，可以先返回受理凭据，再让用户查进度。两条路径都可能在提交后暂时查不到最新结果。[回到选型指南](README.zh.md) · [运行对照](tests/booking.rs)

```text
已授权的租户 1、资源 4、请求 1、期望版本 0、两席
   +-- 要提交版本 --> 同步写入 --------------------------------+
   +-- 可延迟确认 --> Redis 命令流 --> Accepted(key, message_id) |
                         |                                      |
                         +--> 写入组按原键提交 -----------------+
                                                                v
                         MongoDB 日志 --> Committed(key, revision)
                                              |
                            发布版本通知成功后才确认入队的命令
                                              |
                            投影组从日志补建成功后才确认通知
                                              |
                         按租户与资源查投影，要求版本至少为 r
                            +-- Missing / Behind --> 尚未就绪
                            +-- Ready --> 核对实际版本与当前状态
                            +-- 存储错误 --> 未知，按原键查证
```

## 调用前写下七项决定

| 记录 | 等到预订成功才返回 | 先受理，稍后查询 |
|---|---|---|
| 方案 | `DurableCommand::WaitForCommitOrReportUnknown` | `QueuedCommand::AcceptRedeliveryAndDelayedVisibility`，写入组仍选左侧持久提交 |
| 必保结果 | 成功时有原业务键与已提交版本 | 成功时 Redis 本机已刷盘，有原业务键和消息 ID |
| 接受的代价 | 响应等待持久写入，失联时结果可能未知 | 允许重复投递、排队和查询滞后，申请仍可能被业务拒绝 |
| 排除近邻的理由 | 消息 ID 无法证明已占到名额 | 允许先收件，等待业务写完会把处理延迟带到请求上 |
| 故障动作 | 按原键和不可变输入查日志，未知时暂停，满足重放条件才重试 | 查原键、原消息及待确认记录，先恢复提交和通知，再分别确认 |
| 实现入口 | [同步示例](https://github.com/ChronoAIProject/chrono-app-runtime/blob/2ca7e2af4e443c35006fb889f93207854c9d2a3e/examples/durable_command.rs) 的 `open` 和 `commit` | [入队示例](https://github.com/ChronoAIProject/chrono-app-runtime/blob/2ca7e2af4e443c35006fb889f93207854c9d2a3e/examples/queued_command.rs) 的 `enqueue` 和[消费端](https://github.com/ChronoAIProject/chrono-app-runtime/blob/2ca7e2af4e443c35006fb889f93207854c9d2a3e/tests/storage/commands.rs#L163-L209) |
| 验收反例 | 提交版本 1 后暂不投影，查询仍为 `Missing`。不得因此再扣一次 | 同键重发拿到不同消息 ID，最终只提交一次。投影失败时通知必须可找回 |

启用 [`commands`](Cargo.toml)。[回执类型和编译反例](https://github.com/ChronoAIProject/chrono-app-runtime/blob/2ca7e2af4e443c35006fb889f93207854c9d2a3e/src/commands.rs#L23-L141)覆盖漏传枚举、用布尔值代替枚举和互换 `Accepted`、`Committed`。接 HTTP 时可以把受理映射成 202。查询使用已提交的业务版本，不能把 Redis 消息 ID 转成最低版本。

## 先跑一笔对照

准备 Rust 1.97.0、可下载锁定依赖的网络和两项**专用测试存储**。把 `TEST_MONGODB_URI`、`TEST_REDIS_URL` 指向隔离的 MongoDB 和 Redis 7.2+。MongoDB 账号需读写、建索引和删除临时库。Redis 需 Streams、消费组、`CONFIG GET`、`WAITAOF`、`DEL`，启用 AOF 和 `noeviction`。实测使用 `appendfsync always`。消息库只收 URL，不能加载 `TEST_REDIS_CA_FILE` 或跳过 TLS 校验。预检失败就停，勿连接业务库。

在模板根目录运行。示例只在显式指定 `--ignored` 后访问存储。

```sh
cargo +1.97.0 test --release --locked --manifest-path app-runtime/Cargo.toml --all-features --test booking -- --ignored --exact paired_receipts --nocapture
```

[对照实验](tests/booking.rs)中 `Pair::observe` 让同一输入分别写入新日志 `Direct/1/4`、`Queued/1/4`。这样两次都是首次写入。每份日志只允许一笔预订。入队路径先打印业务键和 `accepted=<消息 ID> commit=unknown`。两条路径都会打印同一业务键、`committed=1 projection=Missing`，补建后打印 `ready=1 seats=2`。检查最后有 `pending=0 removed_streams=2 dropped=<本次库名>` 和一项测试通过。零项通过不能验收。

本次运行结束后程序自行退出，清理本次随机库和两个流。断言失败也会尝试清理。强杀或存储故障后按 `run=booking_<随机 ID>` 核对原件，确认已停且没有其他使用者后，只清理同名临时库和 `<库名>:1:commands`、`<库名>:1:notices`。无法确认归属时保留现场。

## 换路径、丢回复、撤回时怎样恢复

实际切换路径要沿用**同一份日志**。[业务键](https://github.com/ChronoAIProject/chrono-app-runtime/blob/2ca7e2af4e443c35006fb889f93207854c9d2a3e/examples/support/booking.rs)中的租户来自授权上下文，租户和资源定位日志，请求号在这份日志里唯一。[历史判断](https://github.com/ChronoAIProject/chrono-app-runtime/blob/2ca7e2af4e443c35006fb889f93207854c9d2a3e/examples/support/ledger.rs)对照整个请求，含期望版本和动作。重放时可能多次执行判断，回调内不能扣款或调用外部服务。历史至少覆盖重试和恢复窗口，绝不复用旧键表达新意图。

在 [chrono-app-runtime 的固定版本](https://github.com/ChronoAIProject/chrono-app-runtime/tree/2ca7e2af4e443c35006fb889f93207854c9d2a3e)根目录复现完整业务演练。沿用上述专用存储，故障注入还需要 `SET`、`XCLAIM`、`XPENDING` 和 `XRANGE`。每条命令执行完自行退出，核对退出码和测试数。中断后保留原件，必要时回收本次独占的测试环境。

```sh
cargo +1.97.0 test --release --locked --all-features --doc
cargo +1.97.0 run --release --locked --all-features --example commands
cargo +1.97.0 test --release --locked --all-features --example commands -- --ignored --exact exercise::faults::same_key_takeover_and_lost_replies --nocapture
```

| 在哪里核对 | 通过时应看到的事实 |
|---|---|
| [同步与历史](https://github.com/ChronoAIProject/chrono-app-runtime/blob/2ca7e2af4e443c35006fb889f93207854c9d2a3e/tests/storage/commands.rs#L112-L141) | 两次并发预订都拿到版本 1。同键改三席冲突。租户 2 独立得到版本 1。撤回用请求 2、期望版本 1，提交版本 2，原请求仍可查到版本 1。 |
| [交接和回退](https://github.com/ChronoAIProject/chrono-app-runtime/blob/2ca7e2af4e443c35006fb889f93207854c9d2a3e/tests/storage/commands.rs#L434-L474) | 租户 8 先同步提交，停旧入口并等在途完成，原请求入队。回退时停收，排空写入组和投影组，核对 `handoff accepted=<消息 ID> committed=1 rollback=1 pending=0`。 |
| [丢回复和接管](https://github.com/ChronoAIProject/chrono-app-runtime/blob/2ca7e2af4e443c35006fb889f93207854c9d2a3e/tests/storage/faults.rs#L105-L235) | 租户 19 的 `lost`、`retry` 是两个 ID。提交后通知写失败保留命令，发通知后中断会再发，投影损坏保留通知。修复后 `commits=1 notices=3 pending=0 version=1`。接管用注入的空闲时长，恢复耗时不含真实超时等待。 |
| [投影补建与缺前置](https://github.com/ChronoAIProject/chrono-app-runtime/blob/2ca7e2af4e443c35006fb889f93207854c9d2a3e/tests/storage/commands.rs#L207-L336) | 漏掉撤回通知时，按最低版本 2 查询得到 `Behind { revision: 1 }`。从日志执行 `project_at_least`，再来版本 1 也只能读到版本 2、`active=false`。撤回先到时保留待确认命令，等预订提交后再处理。 |

提交、发布通知和确认消息分属不同操作。同步提交后若进程退出，可能连通知都没有。应用要保证最终可查，须能扫描权威日志补建，或把待发布记录与业务写入放进同一事务后可靠转发。Redis 本机刷盘不保证故障切换无损。失联时暂时查不到也可能还在排队，只有确认原请求已终止且无效果，或同键去重仍覆盖再次提交时，才可重放。保留原件和重试预算，超出预算保持未决。示例在旧消费者已停后才用零等待回收，在线接管须按实际最长处理时间和网络尾延迟定界。

## 比较时间与积压

在模板根目录运行 [`paired_latency`](tests/booking.rs)。两条路径各预热一笔，再测三轮，每轮各 128 笔独立资源，先同步后入队。单进程每次只处理一笔，完成后立即发下一笔。每轮使用相同输入序列和存储策略。

```sh
cargo +1.97.0 test --release --locked --manifest-path app-runtime/Cargo.toml --all-features --test booking -- --ignored --exact paired_latency --nocapture
```

每笔从调用前的同一个单调时钟起点分别计到受理、提交、读到投影，单位微秒。同步路径没有受理阶段。三项是累计延迟，不能相加。`p_us` 依次为升序第 64、122、127 项，代表 P50、P95、P99。`raw_us` 保留输入顺序。每轮 `ready_per_s` 按完整循环计时，包含最后的通知确认。任一步失败即停止，不能剔除失败样本后宣称成功。此短测不含 HTTP、授权、业务抢占或长队等待，尾部样本不足以承诺生产时限。

积压另看[同版负载演练](https://github.com/ChronoAIProject/chrono-app-runtime/blob/2ca7e2af4e443c35006fb889f93207854c9d2a3e/tests/storage/load.rs#L177-L313)的 `exercise::load::release_samples`。在库仓用上方故障测试命令把 `--exact` 后的测试名替换为该名称，还需 Redis `INFO`、`MEMORY USAGE` 和 `XLEN` 权限。暂停消费积累 32 笔，恢复时仍每 50 毫秒尝试新增。按同一窗口的完成数减新增数再除以秒数，只有净速率为正且能维持，积压才会缩短。核对两组待确认数和有效提交数。确认不会自动释放消息空间，按[各组保留边界](https://github.com/ChronoAIProject/chrono-kameo-es/blob/9102cd16f0f6a793662aabfd758453daec76dc47/docs/stream-retention.md)和最长中断时间单独留足容量。
