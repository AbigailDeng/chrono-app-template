# Optional workspace modules

[简体中文](workspace.zh.md) · [Back to setup](../README.md)

Add the following `modules` object to the root of `app.config.json`, keep the site's other keys, and restart the API. Roll out the same config to all replicas. Omitted flags are off. Use a JSON boolean for each flag. The API rejects unknown module names. Links follow the published configuration. A bookmarked disabled route shows a return link without starting that module.

```json
{
  "modules": {
    "notifications": true,
    "activity": true,
    "connections": true,
    "analytics": false
  }
}
```

## Data and access

| Flag and page | Data and recovery |
| --- | --- |
| `notifications` · Inbox | Signed-in personal threads with replies, including your own. Open a thread to mark it read or toggle the envelope. Bulk actions and counts cover loaded threads, up to 200 conversations. Load older threads to include earlier pages. |
| `activity` · Activity | One row per accessible thread. The time is the latest thread edit or reply update. Select a current organization to see its threads. Switching scopes clears the table. Lost access hides the data and gives you a retry and account link. |
| `connections` · Connections | Check the public health endpoint with an eight-second timeout and recheck the current browser session. The service row shows the deployment binding. Follow the account and identity links to check an individual Agent Key with NyxID. |
| `analytics` · Privacy | On a configured site, allow users to share module visits, web performance and reliability events for this session. Enabling this flag alone sends no events. |
| `tasks` · Agent tasks | Request a [discussion report](reports.md) with a configured `NYXID_ORG_ID` and explicit grants. |
| `approvals` · Require approval | Requires `tasks`. A different authorized administrator must approve before the owner can run. |
| `costs` · Show cost details | Requires `tasks`. Show the estimate separately from usage after completion. |

The first two modules use `GET /api/v1/threads` with a pinned browser subject. A request loads up to 20 threads in creation order. The server applies the existing space check before projecting the optional `lastReplyAt` time. No discussion bodies are returned by the list. The inbox sorts replies within the loaded set. The activity view summarizes the current state, so a deletion can remove a row. It provides no permanent audit log. Refresh, returning to the tab or editing discussions in this page updates the data. Refresh loads the first batch.

Inbox markers contain only thread ID, reply time and count. They are scoped to the permission namespace and subject in session storage. Each new reply revision can become unread again. Storage failure falls back to memory. Clear the tab's session storage to remove them. No server read receipt or cross-device sync is created.

Reuse [DataTable](../web/src/modules/DataTable.tsx) by supplying authorized rows, a stable row key, translated labels, a search projection and column renderers with text or numeric sort values. It filters before sorting and paging, defaults to eight rows, and renders a focusable scroll region on small screens. Keep server cursors separate from local pages. Pass only fields the user may see.

## Choosing where state lives

| Example | Owner | What happens |
| --- | --- | --- |
| Inbox and Activity show the same personal discussions | [TanStack Query](../web/src/modules/workspaceQueries.ts) | Both screens subscribe to one paginated feed. Opening Activity while the feed is fresh reuses the loaded pages and any in-flight request. |
| Mark a reply as read or switch to Unread | [Zustand](../web/src/modules/inboxStore.ts) | The list and sidebar badge reflect the change immediately without an API call. The filter survives navigation in this session. Only read markers persist across reloads. |
| Type a search term, sort a table or open a dialog | Local React state | The component owns the interaction and resets it when it unmounts. |
| Sign in or check permissions | Browser session and API | The server decides access. Keep tokens, session objects and grants out of the workspace stores. |

Use Zustand when multiple parts of the UI must agree on a local choice or when that choice needs to survive a route change. For example, a bulk selection can drive a table, a separate toolbar and a confirmation dialog. Store the selected IDs and derive the selected rows from the current authorized query. Clear the selection when the account or scope changes. A dialog that only needs an open flag can use `useState`.

Use TanStack Query for remote reads that benefit from deduplication, pagination or freshness rules. The [feed hook](../web/src/modules/useUpdates.ts) passes the query cancellation signal to the shared HTTP client. The key includes the permission namespace, subject and organization. Personal feeds stay fresh for 30 seconds and are eligible for removal 30 seconds after the last observer leaves. This is an in-memory cache. The browser HTTP cache stays disabled.

Organization lists and feeds recheck access on mount and have zero inactive retention time. A failed read hides previous rows. Changing accounts removes the old workspace queries and creates a new preferences store. Refresh, reconnect, tab return and confirmed changes reset active feeds to page one. Failed writes are never replayed by the query cache.

## Requests and recovery

Use [apiJson](../web/src/data/api.ts) for same-origin JSON calls to the app API. Pass the caller's abort signal and validate the result in the feature. The default 15-second deadline includes reading the body. Health checks use eight seconds. The client bypasses the browser cache and never retries automatically.

Concurrent account checks share one in-flight request. A sign-in change from another tab replaces it. A 401 from permissions, discussions or reports can trigger a session check for a signed-in user. Repeated challenges have a 30-second cooldown. The app relies on the browser session cookie and keeps OAuth tokens out of application storage.

Confirmed discussion changes refresh the workspace feed. If the response is lost or the receipt is unexpected, keep the form open. Check the linked discussion in a new tab before enabling submission again. A request ID, when available, can help support look up the request. Closing the form can discard the draft.

## Optional PostHog capture

Use separate PostHog projects and Web builds. Set these **public build values** in Vite or pass their names as Docker build arguments. Only provide the selected environment's public ingestion key. Never supply a personal API key. Changing a value requires rebuilding Web.

| Variable | QA build | Production build |
| --- | --- | --- |
| `VITE_ANALYTICS_ENV` | `qa` | `production` |
| `VITE_POSTHOG_REGION` | `us` or `eu` | Region of the production project |
| `VITE_POSTHOG_QA_ORIGIN`, `VITE_POSTHOG_QA_KEY` | Exact origin such as `https://qa.example.org` and QA project key | Unset |
| `VITE_POSTHOG_PRODUCTION_ORIGIN`, `VITE_POSTHOG_PRODUCTION_KEY` | Unset | Exact HTTPS origin and production project key |

An origin includes the scheme and optional port, without a path or trailing slash. Local loopback is allowed only for QA. A missing key, unsupported region, mismatched origin, duplicated pair of keys or origins within one build, or Do Not Track set to 1 prevents capture. Restrict any site Content Security Policy to the chosen ingestion region.

Set `modules.analytics` to `true` and restart the API. After **Privacy → Allow for this session**, the main app reports web performance in the background. Visits to Inbox, Activity and Connections also emit `workspace_module_viewed` with the module name. All three event types carry the environment and share a random ID generated for each opt-in. Person profiles and GeoIP enrichment are disabled. No cookies, referrer, URLs, account identifiers, thread titles, content, search terms, tasks, credentials or session recordings are included. PostHog still sees network metadata such as IP. Set the project's access and retention before enabling. Withdrawal, account change or reload stops future events and forgets the random ID. Withdrawal cannot delete a prior delivery.

### Reliability in PostHog

For each opt-in, the app attempts one `web_reliability` event per `kind`. These events show which sessions encountered a problem. Repeated failures in the same category do not increase the count.

- `4xx`, `5xx`, `network`, `timeout` and `invalid` cover HTTP failures, transport failures, missed deadlines and unreadable JSON. A successful request taking at least five seconds emits `slow`. The `elapsed` field groups requests into `under_1s`, `1_to_5s` (below five seconds) and `5s_plus`.
- `render`, `script` and `promise` cover React error boundaries, window errors and unhandled promise rejections. These events omit timing.

Requests started before consent and caller cancellations are excluded. Withdrawal aborts pending deliveries. Request IDs stay local. The app excludes API paths, payloads, exception messages and stack traces from these events.

### Web Vitals in PostHog

On iOS and Android, opt in on the main QA site, interact with the page, then switch apps. Look for `web_vital` in the project's recent events. Check `metric_name`, `metric_value`, `metric_rating`, `revision` and `platform`. The standalone demo neither collects nor displays these metrics.

[Web Vitals](https://web.dev/articles/vitals) measure the document across in-app navigation. After consent, the [library](https://github.com/GoogleChrome/web-vitals) can use buffered load timings. Late opt-in, unsupported APIs and interrupted background requests may leave gaps. INP needs an interaction. INP and CLS usually arrive when the page is hidden. Leave missing samples out of the calculation. A measured zero is valid.

Only the first opt-in per page load starts performance reporting. Withdrawing consent or changing accounts discards further measurements for this document. Opting in again resumes module events immediately. Reload and opt in again to start a fresh performance sample.

OS detection is approximate. The `other` group includes desktops and unrecognized systems. For a seven-day QA comparison, use a [PostHog SQL insight](https://posthog.com/docs/data-warehouse/sql) to keep the latest revision per consent ID and metric before computing the 75th percentile (p75).

```sql
SELECT os_family, metric, count() AS samples, quantile(0.75)(latest_value) AS p75
FROM (
    SELECT distinct_id, properties.platform AS os_family, properties.metric_name AS metric,
           argMax(toFloat(properties.metric_value), toInt(properties.revision)) AS latest_value
    FROM events
    WHERE event = 'web_vital' AND properties.environment = 'qa'
      AND timestamp >= now() - INTERVAL 7 DAY
    GROUP BY distinct_id, os_family, metric
)
GROUP BY os_family, metric
ORDER BY os_family, metric
```

Good p75 targets are LCP ≤ 2500 ms, INP ≤ 200 ms, CLS ≤ 0.1 (unitless), FCP ≤ 1800 ms and TTFB ≤ 800 ms. Check sample counts. For field data, run this query separately in the production project with `properties.environment = 'production'`.

## Check a deployment

1. Start with no flags. Check the absent links and zero analytics traffic. Toggle each flag separately. Sign in with a test account and reply in a personal thread.
2. At 375 px, mark one notification, then all, and filter for unread. Add a reply and refresh. Check the new revision. In Activity try a second page, sort, search for an absent title, Tab to Clear search and press Enter. Repeat in the other language.
3. Remove test organization access or inject a denied response. Check that previous rows disappear. Simulate a health failure and recover with **Check again**.
4. With a test transport or an isolated QA project confirm zero requests before opting in, the exact event fields after consent and zero further requests after withdrawal. A QA build on the production origin must stay silent. To roll back, disable the flag and redeploy all API replicas.
