#!/bin/sh
# Run on macOS from the repo root. Exercise the actual workflow and install snippets.
set -eu
tmp=$(mktemp -d "${TMPDIR:-/tmp}/native-qa.XXXXXXXX")
trap 'rm -rf -- "$tmp"' EXIT
mkdir "$tmp/bin"
export PATH="$tmp/bin:/usr/bin:/bin:/usr/sbin:/sbin"
export QA_IOS_ID=com.example.waypointreview.qa QA_ANDROID_ID=com.example.waypointreview.qa
export JAVA_HOME_17_X64="$tmp/jdk" ANDROID_HOME="$tmp/sdk" NODE_ENV=production
export REPO=example/test RUN_ID=42 ATTEMPT=2 EXPECTED_SHA=abcdef ANDROID_ID=emulator IOS_ID=simulator

# Keep builds, signing, network and device commands offline. Use real plutil, ditto and ZIPs.
cat > "$tmp/mock" <<'MOCK'
#!/bin/sh
set -eu
case ${0##*/} in
    pod) test "$*" = install ;;
    xcodebuild)
        test "$*" = "-workspace QA App.xcworkspace -scheme QA App -configuration Release -sdk iphonesimulator -destination generic/platform=iOS Simulator -derivedDataPath $RUNNER_TEMP/Derived ARCHS=arm64 CODE_SIGN_IDENTITY=- build"
        touch "$RUNNER_TEMP/built" ;;
    vtool)
        test "$*" = "-arch arm64 -show-build $APP/QA App"
        if [ "$fault" = device-binary ]; then echo ' platform IOS'; else echo ' platform IOSSIMULATOR'; fi ;;
    codesign) test "$*" = "--verify --strict $APP" && test "$fault" != bad-signature ;;
    gradlew) test "$*" = '--no-daemon :app:assembleRelease' ;;
    keytool)
        test "$*" = '-exportcert -keystore app/debug.keystore -alias androiddebugkey -storepass android'
        printf test-cert ;;
    apksigner)
        test "$*" = "verify --print-certs $APK"
        test "$fault" != invalid-apk
        cert=$(printf test-cert | shasum -a 256 | cut -d ' ' -f 1)
        if [ "$fault" = wrong-key ]; then cert=other; fi
        echo "Signer #1 certificate SHA-256 digest: $cert"
        if [ "$fault" = extra-key ]; then echo 'Signer #2 certificate SHA-256 digest: other'; fi ;;
    aapt)
        test "$*" = "dump badging $APK"
        id=$QA_ANDROID_ID
        if [ "$fault" = wrong-id ]; then id=com.example.waypointreview; fi
        echo "package: name='$id' versionCode='1'" ;;
    gh)
        test "$*" = "run download $RUN_ID -R $REPO -n native-qa-$platform-$EXPECTED_SHA-$ATTEMPT"
        cp "$ARTIFACT"/* .
        test "$fault" != download
        if [ "$fault" = corrupt ]; then printf damage >> "$package"; fi
        if [ "$fault" = forged ]; then
            printf damage >> "$package"
            shasum -a 256 "$package" REVISION > SHA256SUMS
        fi
        if [ "$fault" = revision ]; then
            echo other > REVISION
            shasum -a 256 "$package" REVISION > SHA256SUMS
        fi
        if [ "$fault" = manifest ]; then echo bad > SHA256SUMS; fi ;;
    adb|xcrun)
        echo "$*" >> "$RUNNER_TEMP/device"
        case "$*" in
            "simctl install $IOS_ID simulator/QA App.app") test -s "$4/main.jsbundle" ;;
            "-s $ANDROID_ID install -r mobile-qa.apk") test -s "$5" ;;
            "simctl launch $IOS_ID $QA_IOS_ID"|"-s $ANDROID_ID shell am start -n $QA_ANDROID_ID/.MainActivity") ;;
            *) exit 98 ;;
        esac ;;
    *) exit 99 ;;
esac
MOCK
chmod +x "$tmp/mock"
tools="$ANDROID_HOME/build-tools/36.0.0"
mkdir -p "$tools" "$ANDROID_HOME/build-tools/9.0.0"
for cmd in pod xcodebuild vtool codesign keytool gh adb xcrun; do ln -s "$tmp/mock" "$tmp/bin/$cmd"; done
for cmd in aapt apksigner; do ln -s "$tmp/mock" "$tools/$cmd"; done

workflow=.github/workflows/native-test-builds.yml
export platform fault RUNNER_TEMP ARTIFACT APP APK package
APK=app/build/outputs/apk/release/app-release.apk
for platform in ios android; do
    # Only the platform-specific run block, never the install/prebuild steps.
    sed -n "/^        if: matrix.platform == '$platform'$/,/^      - /p" "$workflow" |
        sed -n '/^        run: |$/,$s/^          //p' > "$tmp/build"
    test -s "$tmp/build"
    if [ "$platform" = ios ]; then
        section='iOS Simulator'
        package=mobile-qa.app.zip
        faults='no-workspace two-workspaces no-scheme two-schemes no-app two-apps
            no-plist no-id wrong-id wrong-type device wrong-platform bad-executable
            device-binary bad-signature no-js empty-js'
    else
        section=Android
        package=mobile-qa.apk
        faults='invalid-apk wrong-key extra-key wrong-id no-js empty-js'
    fi
    for fault in good $faults; do
        RUNNER_TEMP="$tmp/$platform $fault"
        out="$RUNNER_TEMP/qa-packages"
        mkdir -p "$out" "$RUNNER_TEMP/$platform"
        if [ "$platform" = ios ]; then
            ios="$RUNNER_TEMP/ios"
            schemes="$ios/QA App.xcodeproj/xcshareddata/xcschemes"
            APP="$RUNNER_TEMP/Derived/Build/Products/Release-iphonesimulator/QA App.app"
            mkdir -p "$schemes" "$APP"
            [ "$fault" = no-workspace ] || mkdir "$ios/QA App.xcworkspace"
            [ "$fault" = no-scheme ] || touch "$schemes/QA App.xcscheme"
            plist="$APP/Info.plist"
            plutil -create binary1 "$plist"
            plutil -insert CFBundleIdentifier -string "$QA_IOS_ID" "$plist"
            plutil -insert CFBundlePackageType -string APPL "$plist"
            plutil -insert DTPlatformName -string iphonesimulator "$plist"
            plutil -insert CFBundleSupportedPlatforms -json '["iPhoneSimulator"]' "$plist"
            plutil -insert CFBundleExecutable -string 'QA App' "$plist"
            printf binary > "$APP/QA App"
            printf bundle > "$APP/main.jsbundle"
            case $fault in
                two-workspaces) mkdir "$ios/Z.xcworkspace" ;;
                two-schemes) touch "$schemes/Z.xcscheme" ;;
                no-app) mv "$APP" "$ios/unused" ;;
                two-apps) mkdir "${APP%/*}/Z.app" ;;
                no-plist) rm "$plist" ;;
                no-id) plutil -remove CFBundleIdentifier "$plist" ;;
                wrong-id) plutil -replace CFBundleIdentifier -string com.example.waypointreview "$plist" ;;
                wrong-type) plutil -replace CFBundlePackageType -string FMWK "$plist" ;;
                device) plutil -replace DTPlatformName -string iphoneos "$plist" ;;
                wrong-platform) plutil -replace CFBundleSupportedPlatforms -json '["iPhoneOS"]' "$plist" ;;
                bad-executable) plutil -replace CFBundleExecutable -string ../other "$plist" ;;
                no-js) rm "$APP/main.jsbundle" ;;
                empty-js) : > "$APP/main.jsbundle" ;;
            esac
        else
            (
                cd "$RUNNER_TEMP/android"
                ln -s "$tmp/mock" gradlew
                mkdir -p "${APK%/*}" assets
                printf bundle > assets/index.android.bundle
                case $fault in
                    no-js) mv assets/index.android.bundle assets/other ;;
                    empty-js) : > assets/index.android.bundle ;;
                esac
                zip -q "$APK" assets/*
            )
        fi
        rc=0
        (cd "$RUNNER_TEMP" && /bin/bash --noprofile --norc -e -o pipefail "$tmp/build") > "$tmp/log" 2>&1 || rc=$?
        echo "$platform $fault exit=$rc"
        if [ "$fault" = good ]; then
            [ "$rc" = 0 ] && [ -s "$out/$package" ] || { cat "$tmp/log"; exit 1; }
            ARTIFACT=$out
        else
            [ "$rc" != 0 ] && [ ! -e "$out/$package" ] || { cat "$tmp/log"; exit 1; }
            case $fault in *workspace*|*scheme*) test ! -e "$RUNNER_TEMP/built" ;; esac
        fi
    done

    sed -n "/^### $section"'$/,/^```$/p' mobile/BUILDS.md | sed '1,/^```sh$/d; /^```$/d' > "$tmp/install"
    test -s "$tmp/install"
    sed -n '/^      - name: Record revision and SHA-256$/,/^      - /p' "$workflow" |
        sed -n '/^        run: |$/,$s/^          //p' > "$tmp/checksums"
    RUNNER_TEMP=${ARTIFACT%/*}
    GITHUB_SHA="$EXPECTED_SHA" GITHUB_STEP_SUMMARY="$tmp/summary-$platform" \
        /bin/bash --noprofile --norc -e -o pipefail "$tmp/checksums"
    cmp "$ARTIFACT/SHA256SUMS" "$tmp/summary-$platform"
    PACKAGE_SHA256=$(head -n 1 "$tmp/summary-$platform" | cut -d ' ' -f 1)
    export PACKAGE_SHA256
    for fault in good download corrupt manifest forged revision; do
        RUNNER_TEMP="$tmp/$platform-install-$fault"
        mkdir "$RUNNER_TEMP"
        rc=0
        (cd "$RUNNER_TEMP" && /bin/bash "$tmp/install") > "$tmp/log" 2>&1 || rc=$?
        echo "$platform install $fault exit=$rc"
        if [ "$fault" = good ]; then
            [ "$rc" = 0 ] || { cat "$tmp/log"; exit 1; }
            grep -q ' install ' "$RUNNER_TEMP/device"
        else
            [ "$rc" != 0 ] && [ ! -e "$RUNNER_TEMP/device" ] || { cat "$tmp/log"; exit 1; }
        fi
    done
done
