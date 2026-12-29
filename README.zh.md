# Chrono App Template

[English](README.md) · **简体中文**

## 单独体验素材审核

从模板创建并克隆新项目，使用 Node.js 24 或更新版本，在仓库根目录运行以下命令。

```sh
npm ci --prefix web
npm run dev --prefix web -- --host 127.0.0.1 --port 5194 --strictPort
```

打开[中文演示](http://127.0.0.1:5194/zh/demo)或[English demo](http://127.0.0.1:5194/en/demo)。也可从本地开发者中心的项目入口进入。编辑标题，切换语言，逐张通过或退回，再撤销。样例只存在当前页面，刷新即可重置。无需启动 API、数据库或登录服务。生产环境默认不显示演示，只有显式设置 `VITE_REVIEW_DEMO=true` 构建时才启用。

### 查看事件与异常

默认仅显示最近五条本地记录。在“事件与异常”点击“测试异常捕获”，页面捕获一条固定错误，审核仍可继续。要验证 PostHog，请在本地 `web/.env.local` 中设置 `VITE_ANALYTICS_ENV=qa`、`VITE_POSTHOG_REGION=us`（欧洲项目使用 `eu`）、`VITE_POSTHOG_QA_ORIGIN=http://127.0.0.1:5194` 和 `VITE_POSTHOG_QA_KEY`（独立测试项目的公开 `phc_` 采集令牌）。不要提交配置或使用个人密钥。重启前端，确认地址完全匹配且未开启“请勿跟踪”。

选择“同意本次分享”，分别通过、退回、测试异常。在 PostHog 的事件列表按当前时间查找 `demo_review_approved`、`demo_review_returned`、`$exception`，在错误追踪中核对 `Demo preview failed`。页面回执只代表采集接口响应。无标题、URL、原始异常或账号字段，接收端仍可见网络地址。停止分享或刷新后不再上报，历史数据不会从项目中删除。

### 查看移动网页性能

在“页面性能”查看五项读数。先编辑标题并点按按钮，再将页面切到后台并返回。首屏速度看 LCP，点击到页面响应看 INP，内容是否跳动看 CLS。FCP 和 TTFB 分别帮助定位首次显示内容和服务器开始响应的耗时。浏览器缺少相应能力时显示“不支持”，没有采到值时显示“等待采样”。两者都不记为零。页面显示四舍五入后的数值，以原始值评级。

同意分享会发送当前已有的性能读数、此后首次出现的指标及切到后台时的变化。每个指标用独立的递增版本，重复切后台不会重发相同版本。后台请求可能因系统终止而丢失。撤回会中止在途请求，从前进后退缓存恢复后需再次授权。每次授权生成新编号。仅在本地推断系统类别，iPad 桌面模式可能误判。请求体不含设备型号、浏览器标识原文、资源地址、元素路径或输入内容。

在 PostHog 测试项目的事件列表查找自定义事件 `demo_web_vital`。核对 `metric_name`、`metric_value`、`metric_rating`、`revision` 和 `platform`。先查 iOS 和 Android，各自记录样本数；`other` 包括桌面和未识别系统。用 SQL 洞察按授权会话和指标选取最新版本，避免一次操作多次计权。

```sql
SELECT os_family, metric, count() AS samples, quantile(0.75)(latest_value) AS p75
FROM (
    SELECT distinct_id, properties.platform AS os_family, properties.metric_name AS metric,
           argMax(toFloat(properties.metric_value), toInt(properties.revision)) AS latest_value
    FROM events
    WHERE event = 'demo_web_vital' AND properties.environment = 'qa'
      AND timestamp >= now() - INTERVAL 7 DAY
    GROUP BY distinct_id, os_family, metric
)
GROUP BY os_family, metric
ORDER BY os_family, metric
```

建议把查询保存到独立的 QA 看板。第 75 百分位代表四分之三的样本不超过该数值。良好参考值为 LCP ≤ 2500 ms、INP ≤ 200 ms、CLS ≤ 0.1（无单位）、FCP ≤ 1800 ms、TTFB ≤ 800 ms。缺失项单独标记。按系统记录回归版本、网络和样本量，模拟器、本地开发服务器和真实用户数据分开分析。自动化默认不授权。参考 [Web Vitals](https://web.dev/articles/vitals)、[采集库](https://github.com/GoogleChrome/web-vitals) 与 [PostHog SQL](https://posthog.com/docs/data-warehouse/sql)。

### 在 Android 浏览器验收

在电脑上准备好 adb 和 xmllint。用 `adb devices -l` 确认专用模拟器编号，替换 SERIAL。按已安装的浏览器执行 `sh web/review-android.sh SERIAL chrome 5194` 或 `sh web/review-android.sh SERIAL webview 5194`。脚本用 adb、xmllint 和无障碍文本检查软键盘、返回键、横竖屏、中英文审核、性能读数和本地异常回执。未安装 Chrome 时明确失败，不把 WebView 当成 Chrome。脚本保留 6 张本地截图，退出时恢复旋转设置并移除本次端口转发。上线前用实体手机复核中文输入、系统手势和弱网。详见 [Android 测试说明](web/mobile-android.md)。

### 在 iOS Safari 验收

在安装了 Xcode 和兼容 iPhone 16e 的 iOS 运行时的 Mac 上，启动演示后执行 `sh web/review-ios.sh 5194`。脚本创建独立模拟器，在 Safari 中切换中英文，呼出软键盘，修改标题，转屏，验证审核状态、异常回执和性能读数。退出时清理临时设备。

打开命令打印的目录，逐张查看 8 张截图。检查标题是否缺字、输入框是否被键盘挡住、横屏操作是否超出安全区。失败时查阅 xcode.log 和 review.xcresult。上线前在真机用 HTTPS 测试站复查系统手势、底部指示条和后台恢复。记录系统和浏览器版本。详见 [Safari 测试说明](web/mobile-ios.md)。

### 用 EgoLite 验收

按上文启动 Demo。准备好 EgoLite 和 `ego-browser` 命令行，在仓库根目录执行 `sh web/review-smoke.sh 5194`。脚本检查中英文切换、校验、审核、退回、撤销、异常记录和提交按钮的文字对比度。通过返回 0，复现缺陷默认打印草稿并返回 1。其他错误先在本机排查。

桌面使用 1360×900 视口和鼠标。移动网页使用 Chromium 触摸仿真，设备像素比为 3。脚本在 375×812 下编辑，转到 812×375 核对标题并通过审核，再转回竖屏核对进度。每次点按都验证目标按钮收到触摸事件。文本由脚本填写。软键盘、安全区和系统手势需分别在 iOS Safari、Android Chrome 验证。

需要登记真实缺陷时，才在命令末尾加 `--file-issues OWNER/REPO`，目标必须与当前仓库的 GitHub origin 一致。需要已登录的 `gh`、Issue 写入权限和 `bug` 标签。Codex 中还需 `chrono-instructions`、`jq`、`uuidgen` 记录身份。连续两次失败一致才查重，只查未关闭的 Issue，不上传截图、页面输入或凭据。无法定位控件、浏览器异常或查询失败时停止建单。避免并行提交。当前任务所有者可设 `REVIEW_REUSE=1` 复用自己的同名任务空间，留给后续验收。

开发者可以在示例站的开发者中心查看浏览器登录、Agent 身份、布局工作室和发布流程，再从模板创建自己的 Nyx 应用。网页使用 React、TypeScript 和 Vite，API 使用 Rust、Axum、Kameo、Tokio 和 MongoDB。前后端共用一个站点域名，分别由 chrono-cd 把 `/` 和 `/api` 路由到独立服务。[打开开发者中心](https://chrono-app-starter-chronoai.apps.nyxid.ai/zh/developers) · [English developer center](https://chrono-app-starter-chronoai.apps.nyxid.ai/en/developers) · [预览布局与配色](https://chrono-app-starter-chronoai.apps.nyxid.ai/zh/studio) · [用此模板创建仓库](https://github.com/ChronoAIProject/chrono-app-template/generate)

![界面工作室的响应式布局预览](docs/studio.webp)

[快速开始](https://chrono-app-starter-chronoai.apps.nyxid.ai/zh/developers/quickstart) · [API、身份与助手](https://chrono-app-starter-chronoai.apps.nyxid.ai/zh/developers/identity) · [架构与数据](https://chrono-app-starter-chronoai.apps.nyxid.ai/zh/developers/architecture) · [部署与验证](https://chrono-app-starter-chronoai.apps.nyxid.ai/zh/developers/deployment)

让终端 Agent 参与已部署的网站时，将站点的 HTTPS 根地址和参与技能一起交给它。技能涵盖官方 CLI 安装、无头登录、个人连接及业务回执核验。[读取参与技能](https://raw.githubusercontent.com/ChronoAIProject/chrono-app-template/8cc780bee962072e7c8d3827a27403e6eceb53f0/.agents/skills/chrono-app-participate/SKILL.md)

新应用默认使用 Summer、MongoDB 和 Redis。沿[登录与代理验签](docs/architecture.zh.md#登录时怎样取得验签公钥)查看本站如何按需刷新公钥。Cargo 按 [API 锁文件](api/Cargo.lock)获取公共库，其他用法可在[同版库仓](https://github.com/ChronoAIProject/chrono-app-runtime/blob/52d947849e89f43cd702556e1184dd4afe92a28c/README.zh-CN.md)独立运行。[逐个模块采用与回退](docs/architecture.zh.md#升级与回退) · [本地可靠性实验](docs/reliability-lab.zh.md)

## 运行时架构

架构指南沿浏览器请求介绍 chrono-cd、API、NyxID 和 MongoDB 的职责，解释 ReplayGuard，并对照 MongoDB 直接读写、有序 actor 命令、MongoDB 和 Elasticsearch 查询投影的适用场景。[请求路径与恢复](docs/architecture.zh.md#运行时架构) · [业务选型与自动扩容](docs/architecture.zh.md#业务选型与自动扩容)

## 本地启动

在 GitHub 点击 **Use this template → Create a new repository**，克隆自己的新仓库。准备 mise、Docker（含 Compose 和 Buildx）、curl、jq 和 OpenSSL，启动本机 Docker 后在仓库根目录执行。

```sh
mise trust
mise run app-dev
```

打开 <http://localhost:5173/zh/> 进入界面工作室。本地 NyxID 在 <http://localhost:3000>，登录和授权仅使用本机测试账号。首次启动自动创建两个账号及 OAuth 客户端。在仓库的 Git 公共目录（`git rev-parse --path-format=absolute --git-common-dir`）下查看 `chrono-app/dev-cluster/keys/account.json` 和 `second.json`。不要提交、上传或打印凭据。

运行 `mise run app-dev check` 验收跨副本登录、双账号退出隔离、并发读取和单副本故障恢复。运行 `mise run app-dev down` 停止容器，保留数据库和密钥。[本地集群与数据隔离](infra/chrono-cd/README.zh.md#mongodb)

## 使用工作区

桌面侧栏可以收起，窄屏下从左上角打开导航，按 Esc 返回。用户中心分别显示网页登录、服务配置和助手 Key 的状态。只有确认管理权限后才会出现组织权限入口。

讨论和权限草稿只保存在当前页面内。切换语言会保留草稿，离开编辑页前会提示确认。如果权限保存失败，请先核对最新版本。重新应用会把修改带入编辑器，核对差异后需要再次保存。账号或组织变更、管理权限失效时会清除原权限草稿。

按需开启通知中心、连接管理、活动记录与访问统计。四项默认关闭，配置、权限与回退见[工作区模块指南](docs/workspace.zh.md)。

## 使用讨论区

打开**讨论区**可直接浏览公开话题。登录**账号**后可以发起个人话题、调整可见范围，或回复公开话题，包括其他组织发布的公开话题。组织成员可以发起内部讨论，发布为公开由组织管理员决定。受限话题已有的评论受到保护，删除这些评论前无法将话题改为公开。API 会在写入时核对权限。[在线讨论区](https://chrono-app-starter-chronoai.apps.nyxid.ai/zh/discussions) · [权限与存储](api/README.zh.md#讨论空间)

## 选布局和配色

| 布局 | 适用场景 |
| --- | --- |
| 工作台（Workspace） | 并排展示操作入口与当前配置的工作台 |
| 画廊（Gallery） | 用卡片网格浏览工具、资源或项目 |
| 专注阅读（Focus） | 在窄幅单栏中阅读并完成一项任务 |
| ChronoAI 编辑式布局（`corporate`） | 企业或团队的分栏刊头与资源索引 |
| 观测台（`observatory`） | 在全景上通过悬浮控制台访问资源、查看应用配置 |

TruReturing Live 提供三种场景风格。**星穹**（`holo`）在螺旋星河中展示青色轨道站；**矩阵**（`matrix`）在雷达网格上绘制绿色二进制雨；**曜白**（`light`）以日光、刻度星盘和磨砂晶体构图。观测台控制台显示本应用的资源与实际配置。[上游视觉参考](https://github.com/the-omega-institute/trureturing-live/tree/d907967f27b7e7feda791f157aa1a583444b23c0#architecture--interactive-views) · [MIT 许可](web/public/trureturing-license.txt)

在**界面工作室**可为任意布局选择上述风格，也可选 **NyxID**（紫色、黑曜石底）、**Metaverse CMA**（青柠色、石墨灰底）或 **ChronoAI**（品牌蓝、黑与白），然后切换桌面与手机预览。浏览器会记住草稿。点击**导出配置**，用下载的文件替换仓库根目录的 `app.config.json`，把 `name` 改为应用名并提交。首页按该文件显示给所有访客。线上默认值随下一次 API 镜像发布生效。

在**开发者中心 → 组件预览**切换六套配色，试用表单校验与等待状态。预览留在浏览器内，工作室草稿不受影响。在网页构建环境中设置 `VITE_COMPONENT_PREVIEW=false` 可隐藏预览。业务页面可直接复用[共享控件](web/src/ui/Controls.tsx)。按钮、输入框与标签改编自 [Untitled UI React 开源版](https://github.com/untitleduico/react/tree/bff7606f3ce705f0ba5984f383f11f865024e1f7/components/base)，保留 [MIT 许可](web/public/untitled-ui-license.txt)。控件采用 React Aria、模板配色和 Lucide 图标。Tailwind 只在 `web/src/ui` 中扫描 `ui:` 前缀的工具类，未引入全局重置样式。

新增页面会继承当前配色、文字颜色和字体。自己的组件也可以写 `background: var(--panel)` 和 `color: var(--fg)` 来使用这些颜色。要为整站换品牌色，在主题文件的预设层之后添加下面的规则。[主题文件](web/src/theme.css)

```css
:root {
  --accent: #087e78;
  --on-accent: white;
  --text-accent: #68d9d0;
}
```

## 部署到 chrono-cd

1. 在**自己的仓库**运行 **Actions → Publish Nyx app**，填项目名和应用名。个人应用留空组织字段，组织应用填写自己的 NyxID 组织 UUID。
2. 打开该次运行的 **Summary**，按其中的命令登录 NyxID、下载规格并创建应用。私有 GHCR 包还需授予镜像拉取权限。
3. 在响应的 `url` 打开站点，用 Summary 的状态命令确认 `phase` 为 `ready`。以后发布同一个目标时，使用 Summary 中更新两个镜像的命令。[完整部署步骤、私有镜像与回退](infra/chrono-cd/README.zh.md)

已启用连续部署的仓库只需合并 PR。默认分支检查通过后，Actions 会构建并推送两个镜像，使用该仓库的生产部署凭据更新应用，核对线上就绪副本与镜像摘要。模板示例站使用这条流程。[在下游仓库启用 CI/CD](infra/chrono-cd/README.zh.md#启用自动部署)

## 登录与服务注册

按调用者选择浏览器登录、助手授权或代理服务接入。[中文身份指南](docs/identity.zh.md) · [English identity guide](docs/identity.md)

- 在右上角打开「账号 → 使用 NyxID 登录」。登录后，可在同一菜单核对身份或退出。派生应用登记自己的 OAuth 客户端及回调地址，再将客户端密钥交给 API。[体验登录](https://chrono-app-starter-chronoai.apps.nyxid.ai/zh/account) · [OAuth 接入](api/oauth.zh.md)
- 将站点的 `/api/nyxid/openapi.json` 注册为 NyxID 自定义服务，授权的 Agent 即可调用 `getAppConfig` 和 `getMyIdentity`。[注册自己的服务](api/README.zh.md)

## 使用 Nyx Assistant

打开 **Nyx Assistant**，选择「仅文字聊天」或「文字＋语音通话」，再到 NyxID 确认授予哪些服务。可以在文字聊天中试试“打开工作室，用 CMA 配色和画廊布局预览手机版”。要语音交流，请清空输入框并点击「语音通话」。助手会向浏览器请求默认麦克风。找不到麦克风时可以继续打字，接入后再次拨打。在「设置」中取消勾选「启用语音通话」可以关闭语音，浏览器会记住本站的选择。文字和临时语音通话均可调用门户工具。要访问私有讨论，请用拥有助手 Key 的个人账号登录门户。[助手身份、权限与本地存储](docs/identity.zh.md)

API 默认启用助手。设置 `NYX_ASSISTANT_ENABLED=false` 可以关闭挂件。浏览器按需从本站加载 SDK 并使用官方 SDK 转发服务。Dependabot 每天检查 SDK 版本标签、前端 npm 包、Rust crates 和 GitHub Actions。网页锁文件固定 SDK 的具体提交。[网页依赖](web/package.json) · [SDK 发行版](https://github.com/ChronoAIProject/nyx-assistant-sdk/releases)

## 开发自己的功能

| 入口 | 修改内容 |
| --- | --- |
| [app.config.json](app.config.json) | 应用名称、默认布局和配色 |
| [web/src/AppPage.tsx](web/src/AppPage.tsx) | 首页内容、资源与操作入口 |
| [web/src/Studio.tsx](web/src/Studio.tsx) 和 [styles.css](web/src/styles.css) | 外观选择器、通用布局、调色板和响应式样式 |
| [api/src/main.rs](api/src/main.rs) | HTTP 接口。公开配置和健康探针开箱可用 |
| [NyxID 接入说明](api/README.zh.md) | 通过 OpenAPI 登记自己的服务并调用受保护的 `GET /api/v1/me` |

维护这个模板时，运行 `mise run harness-setup` 安装所选工程工具并绑定当前 origin 和默认分支。新仓首次安装、工具选装、PR 提醒和 Dependabot 用法见[工程工具说明](.chrono-harness/USAGE.zh.md)。应用验收见[产品规范](spec/catalog.zh.md)。

## 添加语言

在 [locales.json](locales.json) 的语言列表加入语言代码和本地名称。英文（`en`）是默认语言。例如添加法语 `fr` 时，把 `web/src/messages/en/` 下每个功能的 JSON 复制到 `web/src/messages/fr/`，保留键和占位符并翻译值。语言选择器读取同一登记，缺少的消息键使用默认语言。法语版身份页路径是 `/fr/developers/identity`。[消息目录](web/src/messages)

助手会读取页面语言。随应用打包的 SDK 自带英文和中文挂件文案。选择其他语言时，SDK 会尝试浏览器偏好中的受支持语言，然后使用自身默认语言。要让挂件也显示新增语言，需采用含相应词条的 SDK 版本。

英文文档使用原文件名，新增译文使用同一目录和语言后缀，例如 `README.fr.md`、`api/oauth.fr.md` 和 `docs/identity.fr.md`。更新各语言文档的切换链接，正文引用指向同语言指南。打开新语言的主页，验证切换语言后保留当前页面，登录回跳正常，设置指南可读。更新消息后运行[网页检查](.github/workflows/web.yml)。

[机器文件登记](.chrono-harness/FILEMAP.json)列出了宿主文件。
