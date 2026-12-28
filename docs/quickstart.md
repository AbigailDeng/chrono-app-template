# Quickstart

**English** · [简体中文](quickstart.zh.md)

## Create and run your app

1. On GitHub, choose **Use this template → Create a new repository**. Clone the repository you created. [Use this template](https://github.com/ChronoAIProject/chrono-app-template/generate)
2. Install the local prerequisites and start Docker. From the root of your new repository, run the registered development task. [Local setup and database options](../README.md#run-your-own-app)

   ```sh
   mise trust
   mise run app-dev
   ```

3. Open <http://localhost:5173/en/>. On the same origin, <http://localhost:5173/api/app> should return JSON with `name` set to `Chrono Studio`, `layout` to `workspace` and `theme` to `nyx` for a fresh copy of the template.

## Preview and save your defaults

1. Choose **Interface studio** in the local portal. Pick a layout and palette, then check **Desktop preview** and **Mobile preview**. The browser keeps your draft. [Layout and palette options](../README.md#choose-a-layout-and-palette)
2. Select **Export config**. Replace the repository’s root `app.config.json` with the download and set `name` to your app’s display name.
3. Run `mise run app-dev` again so the API reads the new file. Reload the home page and `/api/app` to verify the saved `name`, `layout` and `theme`. Commit `app.config.json` when they match.

Publish the branch containing that commit. The API image includes the saved defaults. [Deploy your app](deployment.md)

## Develop with AI agents

Run `mise run harness-setup` at the root of your repository to bind the pinned Chrono Harness tools, then install the [OpenChrono](https://github.com/ChronoAIProject/OpenChrono) plugin in your coding agent for ChronoAI's shared engineering guidelines, backend CI extension gates and lifecycle workflows:

| Agent harness | Install command |
| --- | --- |
| Codex | `codex plugin marketplace add ChronoAIProject/OpenChrono` then `codex plugin add openchrono@openchrono` |
| Claude Code | `/plugin install openchrono --marketplace ChronoAIProject/OpenChrono` |
| Antigravity (`agy`) | `agy plugin install https://github.com/ChronoAIProject/OpenChrono` |

Pair OpenChrono with this repository's root [working rules](../CLAUDE.en.md) and local [application frameworks skill](../.agents/skills/app-frameworks/SKILL.md) when choosing runtime contracts and verifying changes.
