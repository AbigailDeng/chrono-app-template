# 从业务问题选到实现

[六种调用和参数](https://github.com/ChronoAIProject/chrono-app-runtime/blob/428ab230f2f38adccd2f047bfa49183dd2eaaad4/README.zh-CN.md) · [按模式名称查找](../patterns/README.md) · [出错时反查](../anti-patterns/README.md) · [设计依据](../adr/adr-0002-pattern-catalog.md)

先写一句话，“谁在什么时刻，能凭哪条记录向谁承诺什么”。协议相同的两个请求可以要求不同结果。例如同一笔预订重发要拿到原版本，第二次领取一次性凭据必须被拒，撤销预订则需要**新的操作键和更高版本**。都按“重复就丢弃”处理，三者都会有用户拿不到正确答案。

1. 从已验证的身份取得组织、用户与资源范围。用业务键绑定不可变输入和协议版本。相同范围内同键异参先判冲突。请求号、投递号、尝试号只用于各自的用途。
2. 把受理、正式写入、外部效果和查询可见分开。先找一个原生操作能满足的最小承诺。若多步，逐步给出选择，在两步之间假设进程退出。
3. 只追问会改变动作的缺项。例如“尽快预订”缺少的是返回时必须已提交，还是允许先受理。对“分区两边必须独立成功且同一名额全局只能成功一次”，两个隔离的写者都看见空位就能同时答应。要求全局排他就允许一侧等待或拒绝，否则先给待定结果并另行裁决。
4. 对每个结果给出**方案、必保结果、接受的代价、排除最近替代的理由、故障动作、实际入口、验收反例**。不猜时限、配额或幂等窗口。没有恢复原件就说明缺什么，停止危险动作。

下表使用[站点与同版运行库的锁文件](../adr/adr-0002-pattern-catalog.md)。**直接**用宿主已有能力，**库**用一项显式选择，**组合**由应用衔接多个结果，**设计**给出判据，尚无相应完整实现。最后一栏写怎样推翻承诺。点击题目打开对应专题，专题页首可按题号反查。未标实测的条件仍需使用者在自己的范围验证。

## 既有场景 01–21

对应[最初的触发与恢复条件](https://github.com/ChronoAIProject/chrono-app-template/issues/282#issuecomment-8120678263)和[逐行实测范围](https://github.com/ChronoAIProject/chrono-app-template/issues/309#issuecomment-8131028648)。已运行的历史证据只适用于当时列出的输入。当时的实测覆盖 03–06、08 的预订分支、10 的配额分支、11–17 的示例与存储行为。01、02 复核同版回源行为，07、09、18–21 沿用未改动的宿主实现和原验收范围。真实文件授权、外部提供方和具体浏览器部署均需另验。

| 编号和需求 | 谁决定成功，必须接受什么 | 断点和验收 |
|---|---|---|
| [01 验签过期拒绝](../patterns/cache.md) | 库 · 按签发者共享 [Keys](../../api/src/identity.rs)，过期宁可拒绝 | 满 300 秒回源失败不得放行。重启重新取，不把冷却当有效期 |
| [02 授权域内合并文件读](../patterns/cache.md) | 组合 · 按主体、权限域、对象版本合并读取，等待后再验权 | 返回前到期必须拒绝。只沿用回源测试，具体文件服务未知 |
| [03 无人访问也刷新](../patterns/scheduling.md) | 库 · 每个副本的[看板](https://github.com/ChronoAIProject/chrono-app-runtime/blob/428ab230f2f38adccd2f047bfa49183dd2eaaad4/examples/summer_board.rs)可跳过中间值 | 更新来源后首次 GET 就有新值，加载失败不续期。重启重建 |
| [04 按订阅计时](../patterns/concurrency.md) | 库 · 同一视图只在有订阅时加载，允许重连后等待 | [末个订阅释放](https://github.com/ChronoAIProject/chrono-app-runtime/blob/428ab230f2f38adccd2f047bfa49183dd2eaaad4/tests/periodic.rs)后不再空读。重连等下一窗口 |
| [05 本地快照和全局发布](../patterns/scheduling.md) | 组合 · 允许多个副本计算，按租户、榜单、业务窗口只公布一份 | [接管](../patterns/consistency.md)后旧持有人写入零匹配。正式结果查共享文档 |
| [06 查询晚到与补建](../patterns/messaging.md) | 组合 · 客户端携带最低提交版本，允许查询暂不可用 | 漏通知时读到 Behind 或 Missing，按[日志补建](https://github.com/ChronoAIProject/chrono-app-runtime/blob/428ab230f2f38adccd2f047bfa49183dd2eaaad4/tests/storage/commands.rs)再读 |
| [07 初始化失败可重试](../patterns/domain.md) | 直接 · [Store](../../api/src/store.rs) 按实例准备集合和索引，失败不开放就绪 | 依赖恢复后可再初始化。批处理部分成功另见 15 |
| [08 同版冲突与幂等重放](../patterns/consistency.md) | 直接 · [同版更新](../../api/src/permissions.rs)只许一人赢。库 · [持久预订](https://github.com/ChronoAIProject/chrono-app-runtime/blob/428ab230f2f38adccd2f047bfa49183dd2eaaad4/examples/durable_command.rs)按原键回读版本 | 两份同版编辑一胜一冲突。同键同参预订仍为版本 1，异参拒绝 |
| [09 一次性领取](../patterns/consistency.md) | 直接 · [ReplayGuard](../../api/src/replay.rs) 以签发者、受众、服务和断言标识限定有效期内首领 | 跨副本第二次拒绝。恢复查原提供者，不能换空表 |
| [10 决策版本与配额冷却](../patterns/resilience.md) | 组合 · 决策查提交版本，提供方配额按共享域只延长[冷却](https://github.com/ChronoAIProject/chrono-app-runtime/blob/428ab230f2f38adccd2f047bfa49183dd2eaaad4/src/workflow.rs) | 暂停期不产生新尝试，另域可前进。重启核对截止和旧回执 |
| [11 逐笔受理](../patterns/messaging.md) | 库 · [入队](https://github.com/ChronoAIProject/chrono-app-runtime/blob/428ab230f2f38adccd2f047bfa49183dd2eaaad4/examples/queued_command.rs)只给受理号。逐笔保留，允许重投和延迟 | 命令未确认时重领。读事件版本和实际效果数，不数通知 |
| [12 按键合并失效通知](../patterns/concurrency.md) | 库 · 仅对可替代的完整视图[合并](https://github.com/ChronoAIProject/chrono-app-runtime/blob/428ab230f2f38adccd2f047bfa49183dd2eaaad4/src/periodic.rs)，不逐笔记账 | 加载中到达的键下轮仍核对，64 键后第 65 个不同键触发全读 |
| [13 单写者交接](../patterns/messaging.md) | 直接 · 唯一写者停收、[flush、退出](https://github.com/ChronoAIProject/chrono-app-runtime/blob/428ab230f2f38adccd2f047bfa49183dd2eaaad4/tests/storage/commands.rs)，新写者才接手 | 交接后日志可恢复，查询仍可缺失。多写者改走持久命令 |
| [14 租约换手](../patterns/consistency.md) | 库 · 资源键的[独占发布](https://github.com/ChronoAIProject/chrono-app-runtime/blob/428ab230f2f38adccd2f047bfa49183dd2eaaad4/examples/exclusive_job.rs)接受接管等待和重复计算 | 过期连第一次发布也失败。失联查同一结果文档 |
| [15 步骤续作](../patterns/scheduling.md) | 库 · 租户、操作与步骤绑定输入，按[持久回执](https://github.com/ChronoAIProject/chrono-app-runtime/blob/428ab230f2f38adccd2f047bfa49183dd2eaaad4/examples/recoverable_workflow.rs)恢复 | 完成一步后退出，恢复只继续未完成项，核对每步效果 |
| [16 外部效果未知](../patterns/scheduling.md) | 组合 · [发货](https://github.com/ChronoAIProject/chrono-app-runtime/blob/428ab230f2f38adccd2f047bfa49183dd2eaaad4/examples/summer_jobs.rs)先查原打印凭据，可能一直暂停 | 已打印却断线时不盲发。模拟集合可查，真实提供方未知 |
| [17 慢任务与独立到期](../patterns/resilience.md) | 组合 · 分开收件和[到期处理](https://github.com/ChronoAIProject/chrono-app-runtime/blob/428ab230f2f38adccd2f047bfa49183dd2eaaad4/tests/storage/workflow.rs)，共用同一总预算 | 取消慢项后查 Unknown，另键可完成。未到期不扣尝试数 |
| [18 在线提示重连](../patterns/messaging.md) | 直接 · [Presence](../../api/src/presence.rs)按本机订阅数给当前值，可漏掉中间值 | 断线后取新快照。旧连接迟到退出只能释放自己的订阅 |
| [19 过载下保留健康探针](../patterns/resilience.md) | 直接 · 按进程限资源，允许限时拒绝 | [池满、断库和恢复](../reliability-lab.zh.md)分别看健康与业务响应。文件传输上限另验 |
| [20 排空与观测期限](../patterns/resilience.md) | 直接 · [宿主](../../api/src/main.rs)停收并等在途，观测可丢，不能决定业务成功 | 升级连接沿用单个 2 秒和整组 3 秒，核对任务退出与未决 |
| [21 页面可见性与取消](../patterns/domain.md) | 直接 · [浏览器](../../web/src/useBrowserAccount.ts)管理可见性和卸载，[讨论页](../../web/src/DiscussionsPage.tsx)恢复后重读 | 隐藏后无无效轮询，旧响应不覆盖新值。具体下游多标签协调未知 |

## 增加一个条件，答案怎么变

22–46 是新的决策输入。下面的“设计”只认可条件推导。组合先沿教程核对实际示例的进程范围、依赖和故障观察。业务系统若要求更强保证，应重新核对。

| 编号和变化 | 选择与代价 | 反例和恢复依据 |
|---|---|---|
| [22 连续编辑停止后再检查](../patterns/concurrency.md) | 设计 · 按用户和文档[防抖](../patterns/concurrency.md)，接受持续输入时延期 | 改成每秒至少一次就需要最大等待约束。内存计时不抗重启 |
| [23 旧版本慢完成不得覆盖新版](../patterns/concurrency.md) | 组合 · 持久记录目标版本，写端比较，允许浪费已开始的计算 | 让 7 晚于 8 完成，重启后仍应读到 8。取消本身不保证 |
| [24 并行分片只接受完整汇总](../patterns/concurrency.md) | 设计 · 按批次和分片去重，齐套才交付，最慢片决定延迟 | 副本重复回一片且漏另一片，数量够也不能发布。按缺片清单恢复 |
| [25 同用户限并发与跨用户隔离](../patterns/concurrency.md) | 组合 · 一个执行者内按用户给许可，另一用户单独排队 | 两进程各放行两项可达四项。要求全局上限须有共同准入和失效处理 |
| [26 业务提交后通知中断](../patterns/consistency.md) | 设计 · 要求通知可补发时同事务写待发事实，接受重复投递 | 写完就退出。找不到待发记录或完整可扫描日志就无法补发 |
| [27 收件去重与效果写入中断](../patterns/consistency.md) | 设计 · 同一写域内收件键与更新共同提交，接受去重记录成本 | 只记“处理过”就退出会漏效果。外部效果另按 16 核实 |
| [28 已确认步骤的独立补偿](../patterns/consistency.md) | 组合 · 仅对允许撤回的已知结果创建[独立反向操作](https://github.com/ChronoAIProject/chrono-app-runtime/blob/428ab230f2f38adccd2f047bfa49183dd2eaaad4/tests/storage/workflow.rs) | 后一步未明不能撤。补偿重投一次，原步骤历史仍可查 |
| [29 写后按最低版本读](../patterns/messaging.md) | 组合 · 读者携提交版本，可等待投影或明确告知稍后查询 | 延迟投影不得返回低于目标的成功。消息 ID 不能用于最低版本读 |
| [30 同键乱序和版本缺口](../patterns/messaging.md) | 设计 · 逐笔增量需补齐缺口，完整快照可按版本替换 | 依次投递 2、1、2，增量按序一次，快照不可倒退。历史不足停止 |
| [31 毒消息隔离与受控重放](../patterns/messaging.md) | 设计 · 按原 ID 保留失败输入、原因和修复关系，隔离成功前不丢原件 | 转移时失败仍能找到原件。若要求同键严格有序，后项也得等 |
| [32 大载荷引用在重放前过期](../patterns/messaging.md) | 设计 · 按版本保存不可变对象，引用寿命覆盖恢复窗口 | 对象过期或权限失效须报告未决，不能读同名新内容补位 |
| [33 多层调用共享剩余期限](../patterns/resilience.md) | 直接 · [身份 GET](../../api/src/identity.rs)首次等响应头 4 秒，补读与响应体共用 8 秒 | 延迟响应体，禁止重置总时限。写入不可沿用此规则 |
| [34 多副本同时重试的放大](../patterns/resilience.md) | 设计 · 在一层分配尝试预算，随机错开，允许更晚恢复 | 两层各三次尝试可放大到九次。预算耗尽须停止 |
| [35 慢下游隔离与有限降级](../patterns/resilience.md) | 设计 · 独立资源池，允许非关键读取降级 | 填满慢池探测其他路径。认证失效绝不降级为允许 |
| [36 故障时有界旧值与后台预刷新](../patterns/cache.md) | 库 · [有限旧值](https://github.com/ChronoAIProject/chrono-app-runtime/blob/428ab230f2f38adccd2f047bfa49183dd2eaaad4/examples/refresh.rs)可延迟可见。设计 · 提前刷新还需触发者 | 压到期限再失败，不得滚动续期。无人访问时观察是否真的回源 |
| [37 不存在的对象随后新建](../patterns/cache.md) | 设计 · 分域缓存确认过的不存在，限定短期限或写后失效 | 在期限内创建，验证承诺的可见时点。连接错误不能当不存在 |
| [38 列表并发插入时翻页](../patterns/cache.md) | 设计 · 排序字段加唯一次键，按边界续读，接受跨页变化 | 同值插入验证重复和遗漏。要求整次固定视图须有快照 |
| [39 错过本地日历窗口后的补跑](../patterns/scheduling.md) | 设计 · 业务时区、窗口键和持久清单决定跳过、合并或补齐 | 回拨重现本地时刻，重启跨窗口。逐窗结算不得跳过 |
| [40 延迟取消与支付竞态](../patterns/scheduling.md) | 设计 · 到期仅唤醒，按订单状态和服务端时间条件更新 | 支付先成功时迟到取消写入零条。外部支付不明先查证 |
| [41 按件数或时间封批](../patterns/scheduling.md) | 设计 · 批次有唯一归属和截止，先到的条件触发一次 | 满额与到期同时发生，按明细核对一项只入一批。重启读未完成批 |
| [42 优先级与租户饥饿](../patterns/scheduling.md) | 设计 · 有限资源中为低优先级留份额，牺牲部分峰值 | 高优先级持续有货，观察另一租户最长等待。无服务时间上界就不能给硬期限 |
| [43 到期批次重启后续做](../patterns/scheduling.md) | 组合 · 从[到期记录](https://github.com/ChronoAIProject/chrono-app-runtime/blob/428ab230f2f38adccd2f047bfa49183dd2eaaad4/src/workflow.rs)定位原操作，按步骤凭据继续 | 重启后检查已确认步骤的发送数不增。批次本身需另有持久归属 |
| [44 外部协议变化与领域隔离](../patterns/domain.md) | 设计 · 边界显式转换单位和状态，业务只收已核实的值 | 新协议缺金额单位或出现未知终态时不得记账，保留原响应待查 |
| [45 跨聚合规则和事务边界](../patterns/domain.md) | 设计 · 必须同时成功用共同事务范围，容许中间态才分步 | 两次远程写间退出，按各自回执核对。无法撤回且不容中间态时拒绝 |
| [46 流程状态与策略的非法组合](../patterns/domain.md) | 库 · 类型约束参数，执行时仍要核对[持久状态](https://github.com/ChronoAIProject/chrono-app-runtime/blob/428ab230f2f38adccd2f047bfa49183dd2eaaad4/src/workflow_policy.rs) | 非零时限不能代替重试授权。结果未知且无证据时禁止再次发送 |

选型完成后，对照[反例](../anti-patterns/README.md)找一个会使当前方案失效的输入。若换成这个输入仍无法指出哪一步应停止，先补条件再接入。
