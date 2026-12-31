# 审核队列 · Review queue

编辑 [posters.ts](src/posters.ts) 中的 `posters`，然后重新加载应用。每项只需填写 `title`。可用 `subject.zh` 和 `subject.en` 设置主题，缺少翻译时按当前语言显示带编号的主题。`artwork` 可选 `lake`、`dunes`、`forest`，默认使用湖景。空数组显示空队列。调整顺序会改变按序号访问的链接。内置 Maestro 流程使用默认三张海报，替换样例后请一起更新对应断言。

Edit `posters` in [posters.ts](src/posters.ts) and reload. Only `title` is required. Missing localized subjects use the poster number. Choose `lake` (default), `dunes` or `forest` for the artwork. An empty array shows the empty state. Reordering posters changes numbered link destinations. Update the Maestro assertions when replacing the three sample posters.

在设置中打开审核队列。按当前语言的主题、状态或海报标题搜索。清除搜索可恢复所有选项，空标题仍可按主题找到。改标题后切换海报不会丢失本次草稿。搜索键盘不应滚动底层编辑器。

Open the queue from Settings. Search by localized subject, decision or poster title. Clear the search to see all drafts, including those with empty titles. Selecting an item keeps its original index. The queue keyboard should not move the underlying editor.

- [Feedback.tsx](src/Feedback.tsx) 提供可滚动弹窗 Dialog、读屏提示 Toast、加载及空白和错误提示 Notice、短列表 ChoiceList。ChoiceList renders every row. Use a virtualized list for large data sets.
- [ReviewSettings.tsx](src/ReviewSettings.tsx) 集成搜索、清空、返回与选中操作。Pass optional controls such as QA consent as children.
- [queue.ts](src/queue.ts) 查询本地数据，直接返回结果。Local search is synchronous and does not need a loading spinner.

按 [启动说明](README.zh.md) 打开系统软键盘并重新加载中文审核页。Run the relevant command against a fresh Chinese session with the software keyboard enabled.

```sh
maestro test --device "$ANDROID_ID" -e APP_ID=host.exp.exponent .maestro/queue.yaml
maestro test --device "$IOS_ID" -e APP_ID=host.exp.Exponent .maestro/queue.yaml
```
