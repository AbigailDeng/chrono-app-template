# Android review demo

Alongside the [EgoLite mobile check](../README.md#run-the-egolite-browser-check), this test uses Android's UI Automator, input method and window manager on a dedicated phone emulator. Report each browser separately.

1. Start the [local demo](../README.md#try-the-standalone-campaign-review) on loopback. Keep the server running and use an isolated emulator with no personal apps or data. Unlock it, enable the on-screen keyboard and finish browser setup. Install Android SDK Platform Tools on the host and add `adb` to PATH. Make `xmllint` (libxml2) available on the host.
2. Run `adb devices -l` and substitute the intended emulator serial below. Run from the repository root, one test at a time. Use an image with stable Chrome for the Chrome check. The separate WebView check requires the AOSP WebView Browser Tester. Each command fails if its selected package is absent.

   ```sh
   sh web/review-android.sh emulator-5554 chrome 5194
   sh web/review-android.sh emulator-5554 webview 5194
   ```

3. Check the printed result and all six local screenshots. In portrait, confirm the keyboard leaves the title visible and Back hides it. In landscape, confirm the edit survives and English approval works. Back in portrait, check that returning the next poster and undoing it restores the Chinese draft at 1/3. Verify the last screenshot shows local error capture without performance diagnostics. Inspect for clipped or duplicated content, overlap at system bars and unreachable controls. A functional pass still needs this visual check. If a screenshot shows stale pixels after rotation, record the emulator GPU mode and compare with host GPU rendering and a physical phone.

The runner uses accessibility labels and Android tap/swipe input. It appends a fixed test string via adb. It restarts only the WebView test shell on WebView runs, restores the rotation setting and removes its own temporary reverse port on exit. It refuses physical devices and existing port mappings. It never accepts analytics sharing or uploads screenshots. A port conflict, missing keyboard or first-run prompt needs attention before retesting.

## Physical Android release check

On a dedicated phone with stable Chrome, open the same demo on an approved HTTPS QA origin. Repeat the flow above with the real keyboard and system gestures. Check portrait and landscape, font scaling, background/resume and the Android Back gesture. Include a smaller or lower-end phone and a constrained network. Record the commit, OS, Chrome version, viewport, keyboard, network and failing step. Redact screenshots before attaching them. Verify [performance events](../docs/workspace.md#web-vitals-in-posthog) separately in the main application and PostHog. A WebView or emulator result alone leaves physical Chrome unverified.

[Access a local server using adb reverse](https://developer.android.com/develop/ui/views/layout/webapps/access-local-server) · [Android Debug Bridge](https://developer.android.com/tools/adb)
