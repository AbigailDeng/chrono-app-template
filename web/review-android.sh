#!/bin/sh
# Dedicated Android phone emulator only. Choose the browser explicitly.
set -eu
usage() { echo 'Usage: sh web/review-android.sh emulator-5554 chrome|webview [5194]' >&2; exit 2; }
fail() { echo "FAIL [$browser] $*" >&2; exit 1; }
[ "$#" -ge 2 ] && [ "$#" -le 3 ] || usage
serial=$1 browser=$2 port=${3:-5194}
case "$browser" in
  chrome) package=com.android.chrome ;;
  webview) package=org.chromium.webview_shell ;;
  *) usage ;;
esac
case "$serial" in emulator-?*) ;; *) usage ;; esac
case "${serial#emulator-}$port" in *[!0-9]*) usage ;; esac
[ "$port" -gt 0 ] && [ "$port" -le 65535 ] || usage
device() { adb -s "$serial" "$@"; }
android() { device shell "$@"; }
command -v xmllint >/dev/null || fail 'Missing xmllint'
[ "$(android getprop ro.kernel.qemu)" = 1 ] || fail 'Use a dedicated Android emulator'
android pm list packages "$package" | grep -Fxq "package:$package" || fail "$package unavailable. No browser fallback."
rotation=$(android wm user-rotation)
case "$rotation" in free|'lock '[0-3]) ;; *) fail 'Unsupported rotation setting' ;; esac

out=$(mktemp -d)
xml=$out/page.xml
echo "Android $(android getprop ro.build.version.release) $package screenshots: $out"
device reverse --no-rebind "tcp:$port" "tcp:$port" >/dev/null
cleanup() {
  rm -f "$xml"
  # Only the validated values free or lock N from wm are accepted.
  android wm user-rotation $rotation || echo 'Could not restore rotation' >&2
  device reverse --remove "tcp:$port" || echo 'Could not remove port mapping' >&2
}
trap cleanup EXIT
trap 'exit 1' INT HUP TERM

view="(//node[@package='$package' and @class='android.webkit.WebView'][.//node[contains(@text,'Waypoint')]])[1]"
xpath() { xmllint --nonet --xpath "$1" "$xml"; }
inspect() {
  expected="$view and /hierarchy[@rotation='$orientation']"
  for label in "$@"; do expected="$expected and $view//node[@text='$label']"; done
  for attempt in 1 2 3 4 5; do
    device exec-out uiautomator dump /dev/tty | sed -n 's|</hierarchy>.*|</hierarchy>|p' > "$xml"
    if [ -s "$xml" ] && [ "$(xpath "boolean($expected)")" = true ]; then return; fi
    sleep 1
  done
  fail "Expected $*, rotation $orientation. Check browser setup and server."
}
bounds() { xpath "string($1/@bounds)" | tr '[], ' '    '; }
capture() { device exec-out screencap -p > "$out/$1.png"; }
keyboard() {
  for attempt in 1 2 3 4 5; do
    if android dumpsys input_method | grep -q "mInputShown=$1"; then echo "Keyboard visible=$1"; return; fi
    sleep 1
  done
  fail "Expected keyboard visible=$1"
}

# Locate controls by their accessible labels. Scroll within the web content only.
tap() {
  target=$1 direction=${2:-down} kind=${3:-Button}
  control="$view//node[@class='android.widget.$kind' and @enabled='true' and (@hint='$target' or @text='$target' or @content-desc='$target')]"
  for step in 1 2 3 4 5 6 7 8; do
    inspect
    set -- $(bounds "$view")
    [ "$#" = 4 ] || fail 'Missing web content bounds'
    left=$1 top=$2 right=$3 bottom=$4
    if [ "$(xpath "count($control)")" = 1 ]; then
      set -- $(bounds "$control")
      if [ "$#" = 4 ] && [ "$1" -ge "$left" ] && [ "$3" -le "$((right+3))" ] &&
         [ "$2" -ge "$top" ] && [ "$4" -le "$((bottom+3))" ] && [ "$(($4-$2))" -ge 32 ]; then
        android input tap "$((($1+$3)/2))" "$((($2+$4)/2))"
        echo "Tapped $target"
        return
      fi
    fi
    x=$(((left+right)/2)) a=$((top+(bottom-top)/4)) b=$((bottom-(bottom-top)/4))
    if [ "$direction" = up ]; then android input swipe "$x" "$a" "$x" "$b" 500
    else android input swipe "$x" "$b" "$x" "$a" 500; fi
  done
  fail "Could not reach $target"
}
rotate() { orientation=$1; android wm user-rotation lock "$1"; }

rotate 0
# The AOSP test shell ignores new intents while active and retains prior decisions.
if [ "$browser" = webview ]; then android am force-stop "$package"; fi
android am start -W -p "$package" -a android.intent.action.VIEW -d "http://127.0.0.1:$port/zh/demo" >/dev/null
inspect 素材审核 '0 / 3'
capture 01-zh
tap 海报标题 down EditText
keyboard true
android input keyevent KEYCODE_MOVE_END
android input text MobileQA
draft='去湖边，等一场日出MobileQA'
inspect "$draft"
set -- $(bounds "$view//node[@class='android.widget.EditText' and @focused='true' and @text='$draft']")
[ "$#" = 4 ] && [ "$4" -gt "$2" ] || fail 'Focused headline is outside the visible view'
keyboard true
capture 02-keyboard
android input keyevent KEYCODE_BACK
keyboard false
rotate 1
inspect "$draft"
capture 03-landscape
tap English up
inspect 'Creative review' "$draft"
tap Approve
inspect '1 / 3' "$draft" 'Undo review'
capture 04-approved
rotate 0
inspect '1 / 3' "$draft"
tap 'Next in review'
tap 'Request changes'
inspect '2 / 3' 'Undo review'
tap 'Undo review'
tap 简体中文 up
inspect 素材审核 '1 / 3' 穿过风吹过的沙丘
capture 05-undo
# Capture the actual panel too. Omit unsupported metrics rather than inventing values.
tap 测试异常捕获
inspect "页面性能" '$exception'
for step in 1 2 3; do
  set -- $(bounds "$view")
  [ "$#" = 4 ] || fail "Missing web content bounds"
  x=$((($1+$3)/2))
  android input swipe "$x" "$(($4-150))" "$x" "$(($2+150))" 400
done
inspect "页面性能" "首字节时间"
[ "$(xpath "boolean($view//node[contains(@text, ' ms')])")" = true ] || fail "No timing available"
capture 06-vitals
echo "PASS $browser keyboard, rotation, draft, language, approval, return and undo"
