# 缓存与读取 · 命中后还要核对什么

[场景 01–04、12、13、21、36–38](../scenarios/README.md) · [目录](README.md) · [反例 9、12](../anti-patterns/README.md)

文件缓存先按授权域、用户、对象、版本和可见字段隔离。交付前再核对原权限期限。A 和 B 读同一版本但可见字段不同，不能共用完整响应。即使允许共用底层不可变字节，也必须分别验权。此处是应用设计，模板未接入具体的文件提供商。

| 模式 | 采用与代价 | 边界和验证方法 |
|---|---|---|
| Cache Aside | 组合 · 应用先查缓存，未中再装载，应用自己处理失效 | 写源后旧读迟到可能把旧值填回。使用版本条件或分版本键，冷读与热读分别计一次实际回源量 |
| Read Through | 组合 · 使用方只调用同一读取接口，由加载器控制来源和缓存生命周期 | [Keys](../../api/src/identity.rs)封装了判旧和加载。通用回源器仍需宿主传入加载方法，不会自行推断授权 |
| Write Through | 设计 · 若写入成功要求持久源也确认，返回须等源。额外承担同步延迟 | 两次独立写无法共同原子生效。源已成功而更新缓存失败时先失效并核对原版本 |
| Write Behind | 组合 · [single_writer](https://github.com/ChronoAIProject/chrono-app-runtime/blob/e20e5fb82810cab7970ae66d48b8de113fab90a6/tests/storage/commands.rs#L385-L433)展示有序异步写回，接受落后和交接等待 | 成功入队不能作持久提交。交接先停收、flush、退出，再核对日志，投影另查。可丢内存队列不满足持久受理 |
| Stale While Revalidate | 设计 · 授权仍有效时先返回许可范围内的旧值，同时由受监督的任务刷新 | 实验要观察先响应后刷新。[按需刷新](https://github.com/ChronoAIProject/chrono-app-runtime/blob/e20e5fb82810cab7970ae66d48b8de113fab90a6/src/refresh.rs)未命中时等待，不自动提供这个行为 |
| Stale If Error | 库 · `ServeLastSuccessUpTo(limit)` 允许回源失败或冷却时取上次成功，接受有限陈旧 | 上次成功后 35 秒上限含 35 秒，超过即拒绝。正常命中的 fresh 也要限制硬上限，没有值不能降级 |
| Negative Caching | 设计 · 确认不存在时短暂记忆，隔离权限和查询范围，降低空读压力 | 授权失败或网络错误不能当不存在。新建后要求立刻可见，必须主动失效或绕过负缓存 |
| Cache Stampede Prevention | 组合 · 同源失效时用[并发合并](concurrency.md)降低峰值，必要时按来源错开刷新 | 统计多个副本同时冷启动后的总回源次数。进程内单次装载不等于整个集群只调用一次 |
| Refresh Ahead | 设计 · 到期前有独立任务预取，牺牲空闲成本。无人访问也需要新值时比较 [Always](https://github.com/ChronoAIProject/chrono-app-runtime/blob/e20e5fb82810cab7970ae66d48b8de113fab90a6/examples/summer_board.rs) | 让所有用户离开，再读来源调用次数。周期快照按固定窗口触发，逐项预取还需要过期时间表 |
| Versioned Cache | 组合 · 以不可变版本隔离内容，另行读取当前指针。保留旧键有成本 | 迟到旧响应不能改写新指针。命中不会延长授权，依据访问与恢复窗口回收 |
| Request Collapsing | 库 · 同一来源的并发回源见 [Singleflight](concurrency.md)，此处复用同一实例 | [刷新测试](https://github.com/ChronoAIProject/chrono-app-runtime/blob/e20e5fb82810cab7970ae66d48b8de113fab90a6/tests/refresh.rs)覆盖首个读取取消后冷却、等待者复核及慢刷新期间有效命中。不同作用域不得合并 |
| Keyset Pagination | 设计 · 以更新时间和唯一 ID 排序，游标绑定租户、筛选、排序及二元边界 | 同时间两项按 ID 续读，下一页严格越过边界。翻页中插入或移动行仍可能改变结果。要求固定视图时另用快照 |

## 按真实调用判断期限

[验签判断](../../api/src/auth_policy.rs#L131-L151)使用缓存年龄的整秒数。请求缺键时，年龄不足 5 秒不因该键重取，满 5 秒才请求刷新。有效命中到 299 秒仍可用，满 300 秒强制刷新。失败后还有 5 秒尝试冷却。`RejectExpired` 遇到必须刷新又不能成功时返回错误，不回退到过期键。不能把这个阈值用于文件授权。

[窗口榜单](https://github.com/ChronoAIProject/chrono-app-runtime/blob/e20e5fb82810cab7970ae66d48b8de113fab90a6/window.zh.md)分开检查采集时间、加载成功后的本机单调时钟年龄和正式发布时间。成功重读旧版能更新本机发布时间，无法把旧数据变成新采集。浏览器恢复可见性后重新取值，丢弃旧页面请求迟到的响应。来源时间不可知时不能承诺采集年龄。

验证时给冷读、热读、失败、取消和跨授权域分别计数，验证到期前、恰好到期和到期后的返回值。参考 [Cache-Aside](https://learn.microsoft.com/en-us/azure/architecture/patterns/cache-aside) 与 [RFC 5861](https://www.rfc-editor.org/rfc/rfc5861)。HTTP 的缓存扩展不能直接当作本机 Rust API 的保证。
