# React Native starter

**English** · [简体中文](README.zh.md)

The review queue uses native controls and bundled vector artwork. It holds drafts and decisions in memory until reload. It runs without a website, API, login or cloud project.

<!-- template -->
## Start a new app

From the repository root, use Node.js 24 without installing dependencies first. Choose a new directory outside `mobile/` under an existing parent. The command refuses existing destinations and copies only registered template files. Local environment settings, Git history, dependencies and build outputs stay behind.

```sh
node mobile/init.ts ../my-mobile --name "North Star" --slug north-star --id com.example.northstar --scheme northstar --color '#315B8A'
cd ../my-mobile
```

`--slug` names the Expo project and npm package. Start with a lowercase letter and use lowercase letters, digits and hyphens. Supply a unique dotted iOS and Android identifier with `--id`. The scheme defaults to the slug. Optional `--color` accepts a dark `#RRGGBB` accent for white button labels. Run `node --test mobile/src/init.test.ts` from the repository root to check the initializer.

<!-- /template -->
## Run the app

Use Node.js 24, pnpm 10.2.1 and Expo Go for SDK 55. Start an iOS simulator with Xcode on macOS or an Android emulator with the Android SDK and adb.

```sh
pnpm install --frozen-lockfile
pnpm start
```

Press `i` or `a` in Metro, or start with `pnpm ios` or `pnpm android`. A phone on the same trusted network can scan the QR code. Dismiss the Expo Go introduction and disable its floating Tools button if it covers Settings.

Change `expo.name` and `expo.extra.brandColor` in `app.json` to update the wordmark and accent. Customize the illustrations in `src/Artwork.tsx`. Import buttons and fields from `src/Controls.tsx`, edit translations in `src/messages.ts` and replace the review rules in `src/review.ts`. Run `pnpm exec expo prebuild` in your copy to generate Xcode and Android projects. Generated directories are ignored. Keep native customizations in app config or config plugins. Configure signing and distribution in your own project.

## Choose an environment

Set `APP_VARIANT` in `.env.local` or in the shell before starting Expo. With no value configured, the default is `development`. A blank or unrecognized value stops configuration. Each variant derives its identifiers from `app.json`.

| APP_VARIANT | App name | iOS bundle ID and Android package | URL scheme |
| --- | --- | --- | --- |
| development | Waypoint Dev | com.example.waypointreview.dev | waypoint-review-dev |
| qa | Waypoint QA | com.example.waypointreview.qa | waypoint-review-qa |
| production | Waypoint | com.example.waypointreview | waypoint-review |

```sh
APP_VARIANT=qa pnpm exec expo config --type public
APP_VARIANT=qa pnpm start
```

Restart Metro when changing variants. Use the same setting for prebuild, native builds and JS export. Regenerate native projects in a fresh copy when changing IDs. Expo Go runs inside its own app ID. To check side-by-side installation and custom schemes, install separate native builds. Public config can include a QA capture key, so keep its output private.

## Native acceptance

Use Maestro CLI 2.14 on dedicated simulators with the software keyboard enabled. Stop any previous Metro process for this app before using the explicit device workflow below. Prefer IPv4 when localhost binds only to IPv6.

```sh
NODE_OPTIONS=--dns-result-order=ipv4first pnpm exec expo start --go --localhost --port 8096
```

In a second terminal in the same directory, set IOS_ID or ANDROID_ID to the listed device. Run the corresponding block. Confirm any first-run prompts before starting Maestro.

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

Start each run on the freshly loaded Chinese queue. For development builds, open your own app and supply its application ID. The flow exercises language switching, blank validation, editing, approval, next, return, undo, retained text and settings. Inspect the five screenshots for keyboard overlap and disabled controls. Use synthetic inputs. Check physical devices, low-end performance and signed apps separately before shipping.

For the landscape regression, reload the Chinese queue in portrait and replace `.maestro/review.yaml` with `.maestro/landscape.yaml` in the Maestro command above. Check the three keyboard screenshots and the draft after rotation. On iOS, check the cursor, input and validation in both languages. Android keyboards may use a full-screen editor. Check the review buttons after tapping Done.

Run `node --test src/review.test.ts` for the state rules. This repository registers installation, type checking, tests and JS export for both platforms in GitHub CI. The UI flow needs the devices above.

## Verify native events in PostHog QA

Android Expo Go supports offline review only. For Android sharing, [build the QA debug APK](NETWORK.md) with the local single-post module and your isolated QA configuration. Rebuild when the configuration changes. Use its application ID with Maestro. The manual Release package keeps sharing off. iOS can continue using Expo Go.

Sharing is off by default. The session control only appears in a debug session of the QA variant. Copy `.env.example` to `.env.local`, set both `APP_VARIANT=qa` and `EXPO_PUBLIC_ANALYTICS_ENV=qa`, set `EXPO_PUBLIC_POSTHOG_REGION` to `us` or `eu`, and use an isolated QA project's public ingestion token for `EXPO_PUBLIC_POSTHOG_QA_KEY`. Restart Metro. Check the project and region in PostHog first. Public variables are included in the client and the phc_ prefix cannot distinguish projects. Never supply personal credentials.

Run the device command above with `.maestro/qa.yaml` on a fresh Chinese queue. Only use dedicated simulators. The flow approves and undoes before opting in, triggers a handled sample error, approves, backgrounds and resumes, returns and undoes, then opts out and approves again. Android opens Settings and immediately goes back to resume the review task.

To test Fast Refresh, open Settings on a fresh Chinese queue, opt in and trigger the sample error. In your test copy of `App.tsx`, prefix the Chinese settings note with `界面刷新后，` and save with Fast Refresh enabled. Leave the dialog open and run the same device command with `.maestro/qa-refresh.yaml`. Sharing should be off and approval should stay local. Check the receiver for a sample error under a fresh session ID only after the new opt-in. Restore the note.

In PostHog activity, filter by time, `environment=qa` and `platform` (ios or android). Expect one each of `native_review_approved`, `native_review_returned`, `native_review_undone` and `$exception` per platform. Check Error Tracking for `Demo preview failed`. The local message confirms only that the app caught the sample error. Production crash reporting and symbolication need separate setup.

In Trends, filter `native_performance` by each `metric_name`, break down by platform and inspect sample counts and p75 of `metric_value` in ms. A typical run includes five samples.

| metric_name | Measurement | Count |
| --- | --- | --- |
| js_to_first_layout_ms | JS telemetry module load to first root layout, sent once after consent | 1 |
| resume_to_frame_ms | Foreground transition to next JS frame callback | 1 |
| action_to_frame_ms | Decision or undo to next JS frame callback after commit | 3 |

These timings cannot measure full process startup, display presentation or dropped frames. Set release thresholds on representative devices. Each opt-in uses a fresh random session ID. Payloads exclude titles, user and device identifiers and raw error stacks. The receiver sees the network address. Revoking aborts pending requests and stops sharing. Previously accepted events remain. Requests are never persisted or retried. Run `node --test src/telemetry.test.ts` to check payloads and failure behavior.
