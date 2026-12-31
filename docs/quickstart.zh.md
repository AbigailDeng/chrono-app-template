# 快速开始

[English](quickstart.md) · **简体中文**

## 创建并运行应用

模板包含 `web/` 和 [`mobile/`](../mobile/README.zh.md)。下面的 Docker 步骤仅用于网页项目。要改用自己的模板，先在目标仓库开启 **Template repository**，再启动 Vite 时设置 `TEMPLATE_REPOSITORY=组织名/仓库名`，或作为网页 Docker 构建参数传入。该设置只影响开发者中心的创建入口，源码链接仍由 `SOURCE_REPOSITORY` 决定。

1. 在 GitHub 选择 **Use this template → Create a new repository**，然后克隆自己创建的仓库。[使用此模板](https://github.com/AbigailDeng/chrono-app-template/generate)
2. 按本地启动说明安装工具并启动本机 Docker。在新仓库根目录运行已登记的开发命令。[本地启动与数据库选项](../README.zh.md#本地启动)

   ```sh
   mise trust
   mise run app-dev
   ```

3. 打开 <http://localhost:5173/zh/>，再访问同源的 <http://localhost:5173/api/app>。模板初始配置返回的 JSON 中，`name` 为 `Chrono Studio`，`layout` 为 `workspace`，`theme` 为 `nyx`。

## 预览并保存默认外观

1. 在本地门户选择**界面工作室**。填写公开名称，选好布局、配色和[可选模块](workspace.zh.md)，分别查看**桌面预览**和**手机预览**。浏览器会保存草稿。[布局和配色选项](../README.zh.md#选布局和配色)
2. 可以先**撤销**编辑或**恢复默认**。检查 JSON 后点击**导出配置**，用下载的文件替换仓库根目录的 `app.config.json`。若开启 [Agent 任务](reports.zh.md)，还需配置组织并单独授权。
3. 再次运行 `mise run app-dev`，让 API 重新加载配置。刷新首页和 `/api/app`，核对 `name`、`layout`、`theme` 和可选的 `modules` 与保存的配置一致后，提交 `app.config.json`。

发布包含该提交的分支。API 镜像会包含保存的默认配置。[部署应用](deployment.zh.md)
