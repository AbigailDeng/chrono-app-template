# 每个副本可以刷新，谁能公布正式榜单？

[选型指南](README.zh.md) · [完整 Rust 演练](tests/window.rs) · [无数据库的 Summer 看板](examples/periodic.rs)

用户希望无人访问时仍能看到近期最高分。每个副本都可以算。若还要在每个业务窗口公布一份**全站结果**，就要在共享的写入端限制谁有资格提交。这里演示同一进程内两个独立 actor 和两个 MongoDB 客户端。普通看板保持原来的文件输入和启动方式。

```text
同一份分数和采集时间 --> A 计算本地最高分 --> 领取窗口，暂停至过期
                       +-> B 计算本地最高分 --> 接管相同窗口，条件发布
                                         |
              A 迟到、B 再写 --> 零匹配   +--> 重启客户端，按原窗口键读回 B 的结果
```

## 按两个回执选择

| 决策 | 本机快照 | 正式榜单 |
|---|---|---|
| 方案 | `PeriodicSnapshot` 定时读取完整分数 | `ExclusiveJob` 保护一份 MongoDB 窗口文档 |
| 必保结果 | 无订阅也回源，失败不刷新发布时间。取值时另验来源年龄 | 每个业务键最多一次有效发布。通过原键可查到结果 |
| 代价 | 每个副本重复计算，允许中间版本被跳过 | 原持有者暂停时接管者需要等。来源过期时可能没有结果 |
| 排除最近替代 | `WhileSubscribed` 在无人订阅时不主动加载 | 只有进程锁或本机定时器，挡不住另一个副本写入 |
| 故障动作 | 来源过旧或读失败时返回 `None`，保留旧采集时间和旧发布时间 | 过期停写。写入响应丢失先查原文档，无法确认就保持未决 |
| 实际入口 | [replica 和 local](tests/window.rs) 调用 [start、read、shutdown](https://github.com/ChronoAIProject/chrono-app-runtime/blob/2ca7e2af4e443c35006fb889f93207854c9d2a3e/src/periodic.rs) | [exercise 和 restart](tests/window.rs) 调用 [acquire 和 publish](https://github.com/ChronoAIProject/chrono-app-runtime/blob/2ca7e2af4e443c35006fb889f93207854c9d2a3e/src/commands.rs#L243-L324) |
| 验收反例 | 重读旧分数时若只验版本，刚缓存的分数依然可能过期 | A 的首发已经过期，B 成功后 A 迟到或 B 重投，三次都应返回 `false` |

## 一次运行并读回结果

在模板根目录运行。使用 Rust 1.97.0 和**专用测试 MongoDB**，账号需允许建立和删除本例的临时数据库。先把 `TEST_MONGODB_URI` 设为该实例的连接串。这里只用 `commands` 中的独占操作，不会访问 Redis。默认测试忽略需要数据库的演练，下面的命令同时执行两项。

```sh
cargo +1.97.0 test --release --manifest-path app-runtime/Cargo.toml --locked --all-features --test window -- --include-ignored --nocapture --test-threads=1
```

1. 在合成 UTC 毫秒时钟上，源数据到达时已有 200 毫秒，恰好可用。再过 1 毫秒就应拒绝交付。时钟回拨一窗不重算，随后跳过一窗。重读过期的同版本、下一次读取失败，两次都收到 `Failed`。看到 `source_reads=3 last_revision=7 stale=true published_at_unchanged=true`，说明初始一次和后两次回源均被观察，旧本机值仍在但不能当作有效来源发布。
2. 每轮用同一份三个分数，让一个 actor 计算基线，再让两个 actor 同时计算。看到 `local_reads=1 pair_reads=2`。两个本地值都正确，全站发布仍须另验。A 的 100 毫秒固定租期到期，首发失败。B 以 30 秒租期接管，同一份文档的第二代发布最高分。核对 `published=1 expired_write=false late_write=false duplicate=false`。
3. 预热和三次测量使用连续四个独立窗口，最高分依次为 42、43、44、45。停止原客户端，重新连接 MongoDB，按原键核对每份文档的结果且不能重新领取。末尾应有 `recovered=4`、与 `isolated_db` 同名的 `dropped=board_…`、两项通过和退出码 0。若中途被强制终止导致缺少清理回执，仅在确认实例身份、原始随机库名和任务已结束后处理该临时库。

## 接入时保留的约束

- **先确定是哪一窗。** 测试键为 `demo/tenant1/top/{utc_ms / 100}`，同一轮内冻结业务输入时钟。真实身份和租户应来自授权上下文，所有副本共用同一时区规则、窗口宽度与不可变来源。日历窗口遇到重复的本地时间须定义是否分为两窗。不要用进程名或投递编号区分同一笔发布。保留已完成的键直到所有可能的迟到重试均已失效。
- **有三套时间依据。** 每 100 毫秒一个示例窗口，传入 `PeriodicTradeoff::SkipIntermediateWithin(Duration::from_secs(5))` 和 `Audience::Always`。5 秒只限制本机快照的单调时钟年龄。调用方在加载及正式发送前依据采集时间复核 200 毫秒上限，未来时间也拒绝。MongoDB 用自己的服务端时间判断租约。测试的冻结时钟不能证明数据在真实网络提交时仍满足时限。如果保证必须覆盖整个提交过程，写端还需要独立核对来源期限与窗口。
- **保留恢复责任。** `ExclusiveJob::PauseWritesOnLostOwnership` 接受非零毫秒租期。演练两次都选择固定截止，不续租。只有业务明确允许延长时才考虑 `renew`。持有者、代次、截止时间和缺少结果必须与结果更新在同一份文档上核对。这无法阻止远程系统执行第二次副作用。未领到资格可能是被占用或已完成。读取原记录才能区分。演练验证关闭和重建客户端后的持久读回，实际断网和数据库切主需另测。
- **漏窗要分业务。** 只要最新视图时，恢复后重新计算当前窗口即可。若要求逐窗结算，必须有持久的应处理窗口清单和逐窗输入，重启核对缺口、原回执和补跑范围。单靠快照和租约无法找回遗漏的结算义务。加载器只读来源，持续服务的启停交回[已有宿主](README.zh.md#给现有宿主加一个任务)。

## 比较成本

第 0 轮预热，第 1–3 轮逐条保留。每轮等前一轮结束后投递一个新窗口，无额外流量。计时使用本机单调时钟，单位微秒。读到的 `local_us` 和 `pair_us` 分别包含单个和两个 actor 的启动、加载、读取与停止。`takeover_us` 从 A 领到票计至 B 接管，包含故意暂停 110 毫秒和 A 过期写入的往返。`commit_us` 从双 actor 启动计至 B 拿到正式提交回执，已经包含 `pair_us` 和 `takeover_us`。不要把三个时间相加。只要有一窗发布数量错误或无法恢复就视为失败。这里没有生产延迟指标，三次短测也不能估计尾延迟、持续吞吐或多机故障时的可用性。
