# Chrono App Template

**English** · [简体中文](README.zh.md)

## Try the standalone campaign review

Create and clone a project from the template. With Node.js 24 or newer, run these commands at the repository root.

```sh
npm ci --prefix web
npm run dev --prefix web -- --host 127.0.0.1 --port 5194 --strictPort
```

Open the [English](http://127.0.0.1:5194/en/demo) or [Chinese](http://127.0.0.1:5194/zh/demo) demo, also linked under Project links in the local Developer Center. Edit a headline, switch languages, approve or return each poster and undo a decision. Refresh to reset the in-memory samples. No API, database or sign-in service is required. Production builds exclude this demo by default. Set `VITE_REVIEW_DEMO=true` at build time to enable it.

### Check events and errors

The panel shows up to five local results. Test error capture catches a fixed error and leaves the review usable. To verify PostHog, set `VITE_ANALYTICS_ENV=qa`, `VITE_POSTHOG_REGION=us` (or `eu`), `VITE_POSTHOG_QA_ORIGIN=http://127.0.0.1:5194` and `VITE_POSTHOG_QA_KEY` (a dedicated test project's public `phc_` token) in a local `web/.env.local`. Never commit the file or use a personal key. Restart the frontend. The exact origin must match and Do Not Track disables sharing.

Select Share this session. Approve, request changes and test an error. Look for `demo_review_approved`, `demo_review_returned` and `$exception` in the project's recent events and `Demo preview failed` in Error Tracking. The panel only confirms the collector response. No headlines, URLs, raw errors or account fields are sent. Network addresses remain visible to the collector. Stop sharing or reload to prevent future sends. This does not delete data already sent.

### Read mobile web performance

In Page performance, edit a headline and tap a button, then background and return to the page. LCP measures when the largest visible content appears, INP measures responsiveness and CLS tracks layout shifts. FCP and TTFB help diagnose rendering and response time. Unsupported and waiting readings stay out of the data until measured. Ratings use unrounded values.

Sharing sends existing readings, newly available metrics and changed values on backgrounding. Each metric has an increasing revision. The collector gets no duplicate revision within a sharing session. The OS can drop background requests. Revoking aborts pending sends. A back/forward cache restore requires new consent. Every opt-in has a fresh random ID. OS family is inferred locally and can misclassify iPads. Payloads omit device models, raw user agent strings, resource URLs, element selectors and user input.

Find the custom event `demo_web_vital` in the PostHog QA project. Inspect `metric_name`, `metric_value`, `metric_rating`, `revision` and `platform`. Compare iOS and Android separately. The `other` group includes desktops and unrecognized systems. Save this SQL insight to a QA dashboard to count only the latest revision per sharing session and metric.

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

Compare the 75th percentile against LCP ≤ 2500 ms, INP ≤ 200 ms, CLS ≤ 0.1 (unitless), FCP ≤ 1800 ms and TTFB ≤ 800 ms. Report missing readings, network, revision and sample sizes. Separate emulator and local development results from field data. Automated flows leave sharing off. See [Web Vitals](https://web.dev/articles/vitals), the [measurement library](https://github.com/GoogleChrome/web-vitals) and [PostHog SQL](https://posthog.com/docs/data-warehouse/sql).

### Run Android browser checks

Run `sh web/review-android.sh SERIAL chrome 5194` or `sh web/review-android.sh SERIAL webview 5194` one at a time on dedicated Android emulators. The runner uses adb, xmllint and UI Automator labels to exercise keyboard, Back, rotation, bilingual review, performance readings and local error capture. Chrome absence fails explicitly. See [the Android procedure and physical-device checklist](web/mobile-android.md).

### Run iOS Safari checks

Run `sh web/review-ios.sh 5194` on a Mac with Xcode and a compatible iOS runtime. A fresh iPhone simulator exercises both languages, keyboard visibility, rotation, approval, local error capture and performance readings. Inspect the eight screenshots, including the Chinese glyphs and screen edges. See the [Safari procedure and physical phone checklist](web/mobile-ios.md).

### Run the EgoLite browser check

Start the demo above, then run `sh web/review-smoke.sh 5194` from the repository root with EgoLite and its `ego-browser` CLI. The test covers language switching, validation, decisions, undo, local error capture and submit button contrast. Exit 0 means all checks passed. A confirmed failure prints a draft and exits 1. Investigate other errors locally.

The desktop pass uses a mouse at 1360×900. The mobile pass uses Chromium touch emulation at a device pixel ratio of 3. It edits at 375×812, rotates to 812×375 to verify the draft and approve it, then returns to portrait to check progress. Every tap must reach the intended button as a touch event. Text entry uses scripted filling. Check software keyboards, safe areas and system gestures separately in iOS Safari and Android Chrome.

Only if you intend to create GitHub issues, add `--file-issues OWNER/REPO` for this checkout’s GitHub origin. This requires authenticated `gh`, issue access and the `bug` label. Inside Codex, make `chrono-instructions`, `jq` and `uuidgen` available for attribution. The script compares two runs, checks the marker against open issues and never posts screenshots, free text from the page or secrets. A missing control, browser error or failed lookup stops filing. Do not run concurrent reporters. A live task owner may set `REVIEW_REUSE=1` to reuse its own matching task space and keep it for further checks.

Build a Nyx app from this GitHub template. The developer center shows how to connect browser sign-in and agent identity, customize the interface, and publish your own site through chrono-cd. React and TypeScript serve the web interface at `/`. A Rust API built with Axum, Kameo, Tokio and MongoDB runs as a separate service on the same origin at `/api`. [Use this template](https://github.com/ChronoAIProject/chrono-app-template/generate) · [Open the developer center](https://chrono-app-starter-chronoai.apps.nyxid.ai/en/developers) · [中文开发者中心](https://chrono-app-starter-chronoai.apps.nyxid.ai/zh/developers)

[Quick start](https://chrono-app-starter-chronoai.apps.nyxid.ai/en/developers/quickstart) · [API, identity and Assistant](https://chrono-app-starter-chronoai.apps.nyxid.ai/en/developers/identity) · [Architecture and data](https://chrono-app-starter-chronoai.apps.nyxid.ai/en/developers/architecture) · [Deploy and verify](https://chrono-app-starter-chronoai.apps.nyxid.ai/en/developers/deployment)

To use a deployed site with a terminal agent, give the agent the site's HTTPS origin and the participation skill. It covers official CLI installation, headless sign-in, personal connections and verifying a requested action. [Read the participation skill](https://raw.githubusercontent.com/ChronoAIProject/chrono-app-template/8cc780bee962072e7c8d3827a27403e6eceb53f0/.agents/skills/chrono-app-participate/SKILL.md)

New apps use Summer, MongoDB and Redis. Follow [sign-in and proxy verification](docs/architecture.md#how-sign-in-obtains-a-verification-key) to see how this site refreshes signing keys. Cargo fetches the library pinned in the [API lockfile](api/Cargo.lock). Try other features in the [matching library checkout](https://github.com/ChronoAIProject/chrono-app-runtime/blob/52d947849e89f43cd702556e1184dd4afe92a28c/README.md). [Incremental adoption and rollback](docs/architecture.md#upgrades-and-rollback) · [Local reliability lab](docs/reliability-lab.md)

## Runtime architecture

The architecture guide follows requests from the browser through chrono-cd to the API, NyxID and MongoDB. It explains ReplayGuard and compares MongoDB CRUD, ordered actor commands, and indexed MongoDB and Elasticsearch read models. [Request routing and recovery](docs/architecture.md#runtime-architecture) · [Storage and scaling](docs/architecture.md#choosing-storage-and-scaling-the-service)

## Run your own app

Choose **Use this template → Create a new repository** and clone the new repository. Install mise, Docker with Compose and Buildx, curl, jq and OpenSSL. Start your local Docker engine. Run the following commands at the repository root.

```sh
mise trust
mise run app-dev
```

Open <http://localhost:5173>. Local NyxID is at <http://localhost:3000>. First startup creates two local test accounts and a confidential OAuth client. Find `chrono-app/dev-cluster/keys/account.json` and `second.json` under the directory returned by `git rev-parse --path-format=absolute --git-common-dir`. Keep these credentials private and local.

Run `mise run app-dev check` to verify cross-replica sign-in, account isolation at logout, concurrent reads and single-replica recovery. Run `mise run app-dev down` to stop containers and retain data and keys. [Local cluster and isolation](infra/chrono-cd/README.md#mongodb)

## Connect identity

Choose **API, identity and Assistant** in the developer center to follow a request from a browser or an agent and see which identity reaches the app. Choose **Account → Sign in with NyxID** in the header. Open the same menu to check your identity or sign out. Use your deployment's own OAuth client for browser sessions and register its `/api/nyxid/openapi.json` document so authorized agents can invoke `getAppConfig` and `getMyIdentity`. [Identity guide](docs/identity.md) · [中文身份指南](docs/identity.zh.md) · [Browser OAuth setup](api/oauth.md) · [Register your API](api/README.md)

## Use Nyx Assistant

Open **Nyx Assistant**, choose **Text only** or **Text and voice calls**, then approve the requested services in NyxID. Try “Show me the Gallery layout in the CMA palette on mobile” in text chat. To talk, leave the composer empty and select **Voice call**. The Assistant requests the browser’s default microphone. If there is no microphone, you can keep typing and call again after connecting one. Open **Settings** and clear **Enable voice calls** to turn voice off. Your browser remembers this choice for the site. Text and temporary voice calls can use the same portal tools. For private discussions, sign in to the portal with the personal account that owns the Assistant key. [Assistant identity, permissions and storage](docs/identity.md)

The API enables the widget by default. Set `NYX_ASSISTANT_ENABLED=false` to turn it off. The browser loads the SDK from the app’s own bundle and uses the official SDK relay. Dependabot checks SDK release tags, web npm packages, Rust crates and GitHub Actions daily. The web lockfile pins the SDK commit. [Web dependencies](web/package.json) · [SDK releases](https://github.com/ChronoAIProject/nyx-assistant-sdk/releases)

## Use the workspace

Collapse the sidebar on desktop or open the navigation drawer on a small screen. Press Escape to return. The account page separates browser sign-in, service setup and Assistant Key verification. The organization permissions link appears after the app confirms administrator access.

Discussion and permission drafts live in memory on the current page. Switching languages keeps edits intact. Leaving the editor prompts you to confirm. If a policy save fails, check the current version first. Applying your edits updates the editor. Review the differences and save again to publish. A change of account, organization or administrator access clears the old permission draft.

[Optional workspace modules](docs/workspace.md) covers the inbox, connection checks, scoped activity table and session-only consent for analytics. All four start disabled.

## Try the discussion spaces

Open **Discussions** to browse public threads without signing in. Sign in on the **Account** page to start a personal discussion, change its visibility or reply to a public thread, including one published by another organization. In the organization space, members can start internal threads. An administrator controls publication. Comments added to a restricted thread keep their original audience until they are removed. The API enforces that rule on every write. [Live discussions](https://chrono-app-starter-chronoai.apps.nyxid.ai/en/discussions) · [Permissions and storage](api/README.md#discussion-spaces)

## Choose a layout and palette

| Layout | Use it for |
| --- | --- |
| Workspace | A dashboard with actions alongside the current configuration |
| Gallery | A card grid for projects, resources or tools |
| Focus | A single task or reading column |
| ChronoAI editorial (`corporate`) | A split masthead and a resource index for a company or team |
| Observatory (`observatory`) | A panoramic scene with resource links and configuration readouts in a floating console |

TruReturing Live contributes three scene styles. **Holo** (`holo`) pairs a cyan orbital station with spiral stars. **Matrix** (`matrix`) draws green binary rain over a radar grid. **Light** (`light`) shows an engraved astrolabe and frosted geometry in daylight. The portal uses its own resources and app configuration in the observatory console. [Upstream visual reference](https://github.com/the-omega-institute/trureturing-live/tree/d907967f27b7e7feda791f157aa1a583444b23c0#architecture--interactive-views) · [MIT license](web/public/trureturing-license.txt)

Open **Interface studio** and combine any layout with a TruReturing style, **NyxID** (violet on obsidian), **Metaverse CMA** (lime on graphite) or **ChronoAI** (brand blue, black and white). Preview desktop and mobile sizes. The browser keeps the draft. Use **Export config** to replace the repository's `app.config.json`, set `name` to your app's name and commit. The next API image publishes these defaults for all visitors. [Try the studio](https://chrono-app-starter-chronoai.apps.nyxid.ai/en/studio)

Open **Developer Center → Component preview** to try six palettes, field validation and pending actions locally. This example sends no data and leaves the Studio draft untouched. To omit the preview, set `VITE_COMPONENT_PREVIEW=false` in the web build environment. Reuse [the shared controls](web/src/ui/Controls.tsx) in other pages. They adapt the button, input and badge from [Untitled UI React](https://github.com/untitleduico/react/tree/bff7606f3ce705f0ba5984f383f11f865024e1f7/components/base) under its [MIT license](web/public/untitled-ui-license.txt). The React Aria controls use the template’s colors and Lucide icons. Tailwind scans only `web/src/ui` for `ui:` utilities with Preflight omitted.

New pages inherit the active palette, text color and font. Use the same CSS variables in your components, for example `background: var(--panel)` and `color: var(--fg)`. To apply your brand across the app, add a rule after the preset layer in [theme.css](web/src/theme.css).

```css
:root {
  --accent: #087e78;
  --on-accent: white;
  --text-accent: #68d9d0;
}
```

![Interface studio showing a responsive layout preview](docs/studio.webp)

## Deploy through chrono-cd

1. Open **Actions → Publish Nyx app** in your new repository. Enter a project and app name. Leave the organization empty for a personal app, or enter your organization's NyxID UUID.
2. In the successful run's **Summary**, follow the commands to sign in, download the manifests and create the app. Private GHCR packages require pull access.
3. Open the `url` in the response. Check the status command in the Summary for `phase: ready`, ready service replicas and a serving route.

To deploy on merge, configure your repository's default branch, destination variables and production credential. Actions checks the app, publishes both images and verifies the running image digests before reporting the deployment URL. [Deployment, updates and rollback](infra/chrono-cd/README.md) · [Production credential setup](infra/chrono-cd/credentials.md)

## Extend the portal

| Change | Starting point |
| --- | --- |
| Name, default layout or palette | [App configuration](app.config.json) |
| Navigation, overview or studio | [Web entry point](web/src/main.tsx), [overview](web/src/AppPage.tsx), [interface studio](web/src/Studio.tsx) |
| HTTP routes and agent discovery | [API implementation](api/src/main.rs), [OpenAPI definition](api/src/catalog.rs) |
| Documentation and interface language | [Locale registry](locales.json), [message catalogs](web/src/messages), [identity guide](docs/identity.md) |

### Add another language

Add the language code and native label to `locales.json`. English (`en`) is the default. Use the same code for the URL, catalogs and translations, for example `fr`, `/fr/developers/identity` and `README.fr.md`. Copy each feature catalog from `web/src/messages/en/` into `web/src/messages/fr/` and translate values while preserving keys and placeholders. The language selector reads the registry and the UI falls back to default messages for missing keys.

The assistant reads the document language. The bundled SDK supplies English and Chinese widget labels. For another language, the SDK tries its supported browser preferences and then its own default. To translate the widget itself, use an SDK release that includes that catalog.

Keep the English edition at each unsuffixed Markdown path. For each new language add a sibling such as `api/oauth.fr.md` and `docs/identity.fr.md`, translate the text and point its links to the corresponding editions. Include the new language in the selectors of related documents. Open the localized portal, switch languages within a page, follow its setup links and check both sign-in and return navigation. Run the registered web checks after editing the catalogs. [Web checks](.github/workflows/web.yml)

For work on this repository, run `mise run harness-setup` to bind the installed development tools to the current origin and default branch. [Engineering tools](.chrono-harness/USAGE.md) · [Working rules in English](CLAUDE.en.md) · [Product requirements](spec/catalog.json)

The [machine file registry](.chrono-harness/FILEMAP.json) records the files in this host.
