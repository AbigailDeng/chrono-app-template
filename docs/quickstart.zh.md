# 快速开始

[English](quickstart.md) · **简体中文**

## 创建并运行应用

1. 在 GitHub 选择 **Use this template → Create a new repository**，然后克隆自己创建的仓库。[使用此模板](https://github.com/ChronoAIProject/chrono-app-template/generate)
2. 按本地启动说明安装工具并启动本机 Docker。在新仓库根目录运行已登记的开发命令。[本地启动与数据库选项](../README.zh.md#本地启动)

   ```sh
   mise trust
   mise run app-dev
   ```

3. 打开 <http://localhost:5173/zh/>，再访问同源的 <http://localhost:5173/api/app>。模板初始配置返回的 JSON 中，`name` 为 `Chrono Studio`，`layout` 为 `workspace`，`theme` 为 `nyx`。

## 预览并保存默认外观

1. 在本地门户选择**界面工作室**。选好布局和配色，分别查看**桌面预览**和**手机预览**。浏览器会保存草稿。[布局和配色选项](../README.zh.md#选布局和配色)
2. 点击**导出配置**，用下载的文件替换仓库根目录的 `app.config.json`，将 `name` 改为应用的显示名称。
3. 再次运行 `mise run app-dev`，让 API 重新加载配置。刷新首页和 `/api/app`，核对 `name`、`layout`、`theme` 与保存的配置一致后，提交 `app.config.json`。

发布包含该提交的分支。API 镜像会包含保存的默认配置。[部署应用](deployment.zh.md)

## 使用 AI Agent 开发

在仓库根目录执行 `mise run harness-setup` 绑定 Chrono Harness 工具后，在所使用的编程 Agent 中安装 [OpenChrono](https://github.com/ChronoAIProject/OpenChrono) 插件，直接启用 ChronoAI 统一工程规范、后端 CI 扩展门禁与研发工作流：

| Agent 客户端 | 安装命令 |
| --- | --- |
| Codex | `codex plugin marketplace add ChronoAIProject/OpenChrono`，再执行 `codex plugin add openchrono@openchrono` |
| Claude Code | `/plugin install openchrono --marketplace ChronoAIProject/OpenChrono` |
| Antigravity (`agy`) | `agy plugin install https://github.com/ChronoAIProject/OpenChrono` |

开发时结合本仓根 [CLAUDE.md](../CLAUDE.md) 与内置[应用框架技能](../.agents/skills/app-frameworks/SKILL.md)完成运行库选型、代码实现与门禁验收。
