# iPhone Safari review check

On a Mac with full Xcode, install an iOS Simulator runtime that supports iPhone 16e. Start the [review demo](../README.md#try-the-standalone-campaign-review) and run this from the repository root.

```sh
sh web/review-ios.sh 5194
```

Use the Vite port if different. The script opens `/zh/demo` on loopback, creates a fresh iPhone 16e, targets only that simulator by ID, runs one XCUITest and removes the simulator on exit. This exercises Safari and the iOS software keyboard alongside the [EgoLite checks](../README.md#run-the-egolite-browser-check). It requires no Appium server, credentials, or change to desktop Safari settings.

Exit 0 requires all assertions and seven PNGs. The script prints its temporary evidence directory. Inspect the images before signing off on visual quality. For a nonzero exit, check `boot.log`, `xcode.log` and `review.xcresult`. Keep logs and screenshots local unless reviewed for sharing.

| Screenshots | What to verify |
| --- | --- |
| 01–02 | Chinese text renders legibly. Tap English and verify the English controls appear. |
| 03 | Landscape preserves the language and keeps primary controls within the page width. Inspect the edges near the notch. |
| 04 | Return to portrait, edit the headline with the software keyboard, and check that the field remains visible above it. |
| 05–06 | Approve the change, rotate again and check that Undo review and the approval event remain available. |
| 07 | Return to portrait, trigger the sample error and check the local `$exception` entry without a performance panel. |

The four-character heading once appeared as boxes in iOS 26.3.1 Safari while accessibility still reported the correct string. Xcode 26.3 measured the broken heading at 312 × 38 points and the readable one at 108 × 38. The width check catches that regression. It cannot detect every missing glyph.

The run keeps sharing off. Use the [QA instructions](../README.md#check-events-and-errors) for review events. Verify [performance reporting](../docs/workspace.md#web-vitals-in-posthog) separately in the main app and PostHog. For release testing, repeat on a physical iPhone with an HTTPS QA site and record the OS and Safari versions. Check the home indicator, keyboard and back gesture. Simulator timings do not describe end-user performance.
