# Waypoint · React Native 模板

[English](README.md) · **简体中文**

从仓库根目录复制下面的目录即可单独开发。示例用 React Native 原生控件和本地矢量图展示三张旅行海报。审核结果只保留在内存中，重新加载后清空。无需网站、API、登录或云端项目。

## 创建项目

准备 Node.js 24、pnpm 10.2.1 和支持 SDK 55 的 Expo Go。iOS 模拟器需要 macOS 和 Xcode，Android 需要 SDK、adb 和已启动的模拟器。在干净检出中运行：

```sh
cp -R mobile ../my-mobile
cd ../my-mobile
pnpm install --frozen-lockfile
pnpm start
```

在 Metro 终端按 `i` 或 `a`。也可用 `pnpm ios`、`pnpm android` 直接启动。实体手机可在同一可信局域网内扫码。首次进入时关闭 Expo Go 的引导，若悬浮按键遮挡右上角，在开发菜单中关闭 Tools button。

替换 `app.json` 的名称、slug、scheme、iOS bundleIdentifier、Android package，以及 `package.json` 的包名。把 `src/ReviewScreen.tsx` 里的品牌名和 `src/Artwork.tsx` 的插图换成自己的素材。`src/Controls.tsx` 提供按钮、文本框、禁用和错误状态。`src/messages.ts` 管理中英文，`src/review.ts` 管理审核规则。在自有项目运行 `pnpm exec expo prebuild` 可生成 iOS 和 Android 工程。生成目录默认忽略，原生定制需通过应用配置和配置插件保留，签名和商店分发由项目自行配置。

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
