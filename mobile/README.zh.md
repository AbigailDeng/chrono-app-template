# React Native 模板

[English](README.md) · **简体中文**

示例用 React Native 原生控件和本地矢量图展示三张旅行海报。审核结果只保留在内存中，重新加载后清空。无需网站、API、登录或云端项目。

<!-- template -->
## 创建项目

在仓库根目录用 Node.js 24 运行以下命令，无需预装依赖。在 `mobile/` 外选择一个父目录已存在的新路径。命令拒绝覆盖任何已有目录，只复制登记过的模板文件，排除本地环境配置、Git 历史、依赖和构建产物。

```sh
node mobile/init.ts ../my-mobile --name "North Star" --slug north-star --id com.example.northstar --scheme northstar --color '#315B8A'
cd ../my-mobile
```

`--slug` 同时设置 Expo 项目标识和 npm 包名，以小写字母开头，限小写字母、数字和短横线。`--id` 为 iOS 和 Android 共用的唯一应用标识，按域名倒序填写。`--scheme` 默认与 slug 一致。`--color` 可选，格式为 `#RRGGBB`，建议选深色以衬托白色按钮文字。可在仓库根目录运行 `node --test mobile/src/init.test.ts` 验证初始化行为。

<!-- /template -->
## 启动应用

在新项目目录准备 Node.js 24、pnpm 10.2.1 和支持 SDK 55 的 Expo Go。iOS 模拟器需要 macOS 和 Xcode，Android 需要 SDK、adb 和已启动的模拟器。

```sh
pnpm install --frozen-lockfile
pnpm start
```

在 Metro 终端按 `i` 或 `a`。也可用 `pnpm ios`、`pnpm android` 直接启动。实体手机可在同一可信局域网内扫码。首次进入时关闭 Expo Go 的引导，若悬浮按键遮挡右上角，在开发菜单中关闭 Tools button。

修改 `app.json` 的 `expo.name` 和 `expo.extra.brandColor` 即可同步页面品牌名和主题色。在 `src/Artwork.tsx` 更换插图。`src/Controls.tsx` 提供按钮、文本框、禁用和错误状态。`src/messages.ts` 管理中英文，`src/review.ts` 管理审核规则。在自有项目运行 `pnpm exec expo prebuild` 可生成 iOS 和 Android 工程。生成目录默认忽略，原生定制需通过应用配置和配置插件保留，签名和商店分发由项目自行配置。

## 选择环境

在 `.env.local` 或启动命令中指定 `APP_VARIANT`。未配置时默认为 `development`，空字符串和未知值会让配置报错。各环境的应用标识均以 `app.json` 为基础生成。

| APP_VARIANT | 应用名 | iOS 和 Android 应用标识 | URL scheme |
| --- | --- | --- | --- |
| development | Waypoint Dev | com.example.waypointreview.dev | waypoint-review-dev |
| qa | Waypoint QA | com.example.waypointreview.qa | waypoint-review-qa |
| production | Waypoint | com.example.waypointreview | waypoint-review |

```sh
APP_VARIANT=qa pnpm exec expo config --type public
APP_VARIANT=qa pnpm start
```

切换环境后重启 Metro。生成原生工程、构建安装包和导出 JS 时保持同一环境。更换标识后在新副本中重新生成原生工程。Expo Go 使用自身应用标识，同机安装和自定义 scheme 需要用各自的原生安装包验收。公开配置的输出可能包含 QA 采集键，请勿贴到公开日志。

## 原生自动化

使用 Maestro CLI 2.14 和专用模拟器。打开系统软键盘，先查设备号，将下文变量替换为相应编号。以下方式可以在多台模拟器并存时准确定位测试设备。若已启动 Metro，请先关闭本项目的旧进程。优先 IPv4 可避免本机只监听 IPv6 导致 Expo Go 连不上服务。

```sh
NODE_OPTIONS=--dns-result-order=ipv4first pnpm exec expo start --go --localhost --port 8096
```

另开终端进入复制好的目录，按需执行对应平台的命令。

```sh
xcrun simctl list devices booted
xcrun simctl openurl "$IOS_ID" exp://127.0.0.1:8096
maestro test --device "$IOS_ID" -e APP_ID=host.exp.Exponent .maestro/review.yaml

adb devices -l
adb -s "$ANDROID_ID" reverse --no-rebind tcp:8096 tcp:8096
adb -s "$ANDROID_ID" shell am start -a android.intent.action.VIEW -d exp://127.0.0.1:8096 -p host.exp.exponent
maestro test --device "$ANDROID_ID" -e APP_ID=host.exp.exponent .maestro/review.yaml
adb -s "$ANDROID_ID" reverse --remove tcp:8096
```

每次从重新加载的中文待审页开始。首次需确认系统打开提示。用自己的开发包时，先启动 App，把 APP_ID 换为实际包名。流程检查切换语言、清空标题、键盘避让、填写标题、通过、下一张、退回、撤销、草稿保留和设置弹窗。在输出的五张截图中复核输入法和按钮的相对位置。截图含测试输入，请仅用虚构数据。发布前另测真机、低端设备和签名安装包。

横屏回归从重新加载的中文竖屏页开始。把上面 Maestro 命令中的 `.maestro/review.yaml` 换成 `.maestro/landscape.yaml`。核对三张键盘截图和转屏后保留的草稿。在 iOS 检查光标、输入框与中英文空值提示。Android 输入法可能使用全屏编辑器，点完成后再检查审核按钮。

`node --test src/review.test.ts` 检查审核规则。仓库的 GitHub CI 为 mobile 单独登记锁文件安装、类型检查、测试和双平台 JS 导出。模拟器测试需要以上设备环境。

## 在 PostHog QA 验收原生事件

Android Expo Go 仅支持离线审核。Android 分享需要使用独立的 QA 配置和本地单次提交模块[构建调试 APK](NETWORK.md)，配置变化后重新构建。Maestro 使用实际 QA 包名。手动 Release 测试包仍关闭分享。iOS 可继续使用 Expo Go。

默认关闭。只有 QA 环境的调试模式且配置有效时，设置里才有本次分享选项。将 `.env.example` 复制为 `.env.local`，将 `APP_VARIANT` 和 `EXPO_PUBLIC_ANALYTICS_ENV` 都设为 `qa`、`EXPO_PUBLIC_POSTHOG_REGION` 设为 `us` 或 `eu`，把独立 QA 项目的公开采集键填入 `EXPO_PUBLIC_POSTHOG_QA_KEY`，重新启动 Metro。公开变量会打入客户端，不能填个人密钥。仅凭 phc_ 前缀无法区分项目用途，先在 PostHog 确认项目名称和区域。

1. 从中文初始页开始，把上面 Maestro 命令的文件换成 `.maestro/qa.yaml`。流程会在同意前通过、撤销，然后开启分享、触发受控异常、通过、切后台再恢复、退回、撤销，最后停止分享并再次通过。Android 通过打开系统设置再返回来恢复审核任务，不修改系统选项。仅在专用模拟器和隔离的 QA 项目运行。
2. 在 PostHog 活动页按时间、`environment=qa` 和 `platform=ios` 或 `android` 过滤。每个平台预期各一条 `native_review_approved`、`native_review_returned`、`native_review_undone` 和 `$exception`。在错误追踪核对固定的 `Demo preview failed`。本地“已捕获”只表示异常已处理。正式崩溃采集和符号化需另行配置。
3. 在趋势分析中选择 `native_performance`，按 `metric_name` 单独筛选，按平台分组，查看样本数及 `metric_value` 的 p75（毫秒）。每次完整流程通常有五条样本。不要混合不同指标或用开发模拟器结果设定生产阈值。

另测 Fast Refresh。重新加载中文队列，在设置中同意分享并触发测试异常。保持弹窗打开，在测试副本的 `App.tsx` 设置说明“审核结果只保留”前加上“界面刷新后，”并保存，触发热刷新。用上述设备命令运行 `.maestro/qa-refresh.yaml`。检查分享已关闭，通过审核只在本地生效。核对接收记录，只有再次明确同意后才有新会话的测试异常。最后恢复说明文字。

| metric_name | 起点到终点 | 正常样本数 |
| --- | --- | --- |
| js_to_first_layout_ms | JS 监控模块加载到应用根视图首次布局，获同意后仅补报一次 | 1 |
| resume_to_frame_ms | 切回前台到下一个 JS 动画帧回调 | 1 |
| action_to_frame_ms | 通过、退回或撤销到状态提交后的下一个 JS 动画帧回调 | 3 |

这些值不能代表进程冷启动、实际屏幕呈现或丢帧率。每次同意生成随机会话标识，不含标题、用户标识、设备标识或原始错误栈。接收服务仍能看到网络地址。停止分享会取消请求，不删除已经收到的数据。不持久化、不补发失败请求。用 `node --test src/telemetry.test.ts` 验证请求约束与失败分支。
