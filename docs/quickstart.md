# Quickstart

**English** · [简体中文](quickstart.zh.md)

## Create and run your app

The template includes both `web/` and [`mobile/`](../mobile/README.md). The Docker steps below apply to the web app. To host your own template, set `TEMPLATE_REPOSITORY=owner/repository` when starting Vite or as a web Docker build argument. This changes the developer center’s creation links independently of `SOURCE_REPOSITORY`. Enable **Template repository** on the target first.

1. On GitHub, choose **Use this template → Create a new repository**. Clone the repository you created. [Use this template](https://github.com/AbigailDeng/chrono-app-template/generate)
2. Install the local prerequisites and start Docker. From the root of your new repository, run the registered development task. [Local setup and database options](../README.md#run-your-own-app)

   ```sh
   mise trust
   mise run app-dev
   ```

3. Open <http://localhost:5173/en/>. On the same origin, <http://localhost:5173/api/app> should return JSON with `name` set to `Chrono Studio`, `layout` to `workspace` and `theme` to `nyx` for a fresh copy of the template.

## Preview and save your defaults

1. Choose **Interface studio** in the local portal. Set the public name, layout and palette. Choose [optional modules](workspace.md), then check **Desktop preview** and **Mobile preview**. The browser keeps your draft. [Layout and palette options](../README.md#choose-a-layout-and-palette)
2. Use **Undo** or **Reset** to revise the draft. Inspect the JSON, select **Export config** and replace the root `app.config.json` with the download. [Agent tasks](reports.md) also requires an organization and explicit grants.
3. Run `mise run app-dev` again so the API reads the new file. Reload the home page and `/api/app` to verify the saved `name`, `layout`, `theme` and any `modules` flags. Commit `app.config.json` when they match.

Publish the branch containing that commit. The API image includes the saved defaults. [Deploy your app](deployment.md)
