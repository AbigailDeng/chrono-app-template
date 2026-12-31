# 审核和历史 · Review and history

底部标签可切换审核与本次会话的记录。点记录可回到对应海报，撤销后该记录消失。Android 系统返回键从记录回到审核，再按一次交给系统。设置弹窗打开时忽略外部跳转。草稿与审核结果由同一份内存状态管理，重载后清空。

The tabs share in-memory drafts, decisions and language. Select a history row to reopen the poster. Undo removes it from history. Android Back returns to review before deferring to the OS. External links are ignored while settings are open. Reloading clears the session.

| Route | Destination |
| --- | --- |
| `history` | 本次已审列表 · Current decisions |
| `review` | 当前海报 · Current poster |
| `review/2` | 第 2 张海报 · Second poster, numbered from 1 |

独立应用使用当前 Expo 配置的 scheme，例如 `waypoint-review://history`。更换 scheme 需要重新构建。只允许上表路径和有效编号，不解析额外参数或片段。链接不能操作审核或修改授权。

A standalone app uses the configured scheme, e.g. `waypoint-review://history`. Rebuild when changing schemes. Only the routes above with valid poster numbers are accepted. Links cannot change decisions or consent. Expo Go uses the Metro URL with a /--/ separator, as below.

Follow [setup](README.md) first. Start the flow from a fresh Chinese session. Run only the command for your device. Replace the port and IDs as needed. For Android localhost, set up adb reverse as described in the README.

```sh
maestro test --device "$ANDROID_ID" -e APP_ID=host.exp.exponent .maestro/navigation.yaml
adb -s "$ANDROID_ID" shell am start -W -a android.intent.action.VIEW -d exp://127.0.0.1:8096/--/history -p host.exp.exponent
maestro test --device "$IOS_ID" -e APP_ID=host.exp.Exponent .maestro/navigation.yaml
xcrun simctl openurl "$IOS_ID" exp://127.0.0.1:8096/--/review/2
```
