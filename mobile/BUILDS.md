# 原生测试包 · Native QA packages

## 中文

[手动构建工作流](../.github/workflows/native-test-builds.yml) 合入仓库默认分支后，进入 GitHub Actions → Native QA packages → Run workflow。选择已审阅且含工作流的分支或标签，再选择 android（默认）、ios 或 both。仅复制 mobile 目录时，需一并保留仓库根目录的工作流和 mobile 目录结构。需要 Actions 可用及运行配额。macOS 作业可能消耗更多额度。

- 每个平台单独生成一个 3 天有效的下载包，名称含平台、提交 SHA 和重跑次数。在对应运行的 Artifacts 中下载并解压到独立目录，检查 REVISION 是否对应预期提交，再核对 SHA256SUMS 和运行摘要。
- 构建使用 APP_VARIANT=qa，包名追加 `.qa`，URL scheme 追加 `-qa`。仅有静态配置时临时修改运行器中的 app.json。默认包名是 `com.example.waypointreview.qa`，改过品牌的项目需替换下文命令中的包名。
- 两端都构建内嵌 JS 的 Release 版本，无需 Metro。没有启用 PostHog、上传商店、生产签名或 EAS。Android 使用 Expo 生成工程的公开调试签名，仅限受控测试设备。iOS 只提供 Apple Silicon 模拟器应用，无法安装到实体 iPhone 或通过 TestFlight 分发。

在已经解压的对应平台目录执行以下命令。先把设备变量设为目标设备编号。Android 安装到同一 QA 包名会更新已有测试应用。如果现有签名不匹配，请换一个专用测试设备，避免误删数据。

## English

After the [workflow](../.github/workflows/native-test-builds.yml) reaches the default branch, open **Actions → Native QA packages → Run workflow**. Choose a reviewed ref containing the workflow, then select android (default), ios or both. Keep the workflow at the repository root and the app in mobile/. GitHub-hosted runners require Actions availability and quota. macOS jobs may consume more minutes.

Each platform uploads a separate artifact for three days. Download it from the run and extract it to an empty directory. Match REVISION to the chosen commit and compare SHA256SUMS with the job summary before installing.

The workflow sets APP_VARIANT=qa, adds `.qa` to the application IDs and `-qa` to the scheme, and verifies the resulting IDs. Static projects receive these changes on the runner only. Substitute your QA identifier below if you changed the defaults. Both Release builds embed JS and run without Metro. No PostHog collection, EAS, production credentials, or store publication. The APK uses the generated Expo project's public debug key. Use dedicated devices. The app archive is for Apple Silicon iOS simulators only. It cannot be installed on an iPhone or distributed via TestFlight.

Set the relevant device variable before running these commands. Installing over an existing QA package updates it. If the signing key differs, use another dedicated device to avoid losing data.

### Android

```sh
shasum -a 256 -c SHA256SUMS
adb devices -l
adb -s "$ANDROID_ID" install -r mobile-qa.apk
adb -s "$ANDROID_ID" shell am start -n com.example.waypointreview.qa/.MainActivity
```

### iOS Simulator

```sh
shasum -a 256 -c SHA256SUMS
xcrun simctl list devices booted
ditto -x -k mobile-qa.app.zip simulator
xcrun simctl install "$IOS_ID" simulator/*.app
xcrun simctl launch "$IOS_ID" com.example.waypointreview.qa
```

选择已运行的专用模拟器，验证冷启动后执行 [审核流程](.maestro/review.yaml)。将 APP_ID 换为实际 QA 包名。安装包生成成功后仍需验证启动和交互。

Use an already booted test simulator. Verify a fresh launch, then run the [review flow](.maestro/review.yaml) with the actual QA application ID. Packaging alone does not verify launch or interactions.
