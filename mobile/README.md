# Waypoint · React Native starter

**English** · [简体中文](README.zh.md)

Copy this directory from a clean checkout. The review queue uses native controls and bundled vector artwork. It holds drafts and decisions in memory until reload. It runs without a website, API, login or cloud project.

## Start a new app

Use Node.js 24, pnpm 10.2.1 and Expo Go for SDK 55. Start an iOS simulator with Xcode on macOS or an Android emulator with the Android SDK and adb.

```sh
cp -R mobile ../my-mobile
cd ../my-mobile
pnpm install --frozen-lockfile
pnpm start
```

Press `i` or `a` in Metro, or start with `pnpm ios` or `pnpm android`. A phone on the same trusted network can scan the QR code. Dismiss the Expo Go introduction and disable its floating Tools button if it covers Settings.

Replace name, slug, scheme, ios.bundleIdentifier and android.package in `app.json`, then rename the package. Customize the wordmark in `src/ReviewScreen.tsx` and the illustrations in `src/Artwork.tsx`. Import buttons and fields from `src/Controls.tsx`, edit translations in `src/messages.ts` and replace the review rules in `src/review.ts`. Run `pnpm exec expo prebuild` in your copy to generate Xcode and Android projects. Generated directories are ignored. Keep native customizations in app config or config plugins. Configure signing and distribution in your own project.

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
