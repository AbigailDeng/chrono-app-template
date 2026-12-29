#!/bin/sh
# Run from the checkout root. The browser receives a loopback port, never GitHub credentials.
set -eu
port=${1:-5194}
case $port in ''|*[!0-9]*) echo 'Expected a loopback port' >&2; exit 2;; esac
[ "$port" -gt 0 ] && [ "$port" -le 65535 ] || exit 2
repo=
if [ "$#" -gt 1 ]; then
  [ "$#" = 3 ] && [ "$2" = --file-issues ] || exit 2
  repo=$3
  case "$(git remote get-url origin)" in
    "https://github.com/$repo.git"|"https://github.com/$repo"|"git@github.com:$repo.git") ;;
    *) echo 'Specify the owner/repository of this checkout’s origin.' >&2; exit 2;;
  esac
fi
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
# The CLI executes scripts outside this checkout. Only the numeric port is interpolated.
cat > "$work/run" <<'JS'
const name = '模板审核验收'
const url = 'http://127.0.0.1:PORT/zh/demo'
const existing = (await listTaskSpaces()).find(space => space.name === name)
if (existing && !REUSE) throw new Error("A review is already running")
if (!existing && REUSE) throw new Error("Missing review space")
if (existing && existing.ownership !== 'agent') throw new Error('Review space is in use')
const task = existing ? await useTaskSpace(name) : await createTaskSpace(name)
const page = task.page('p1')
if (existing && ![url, url.replace('/zh/', '/en/')].includes(await page.url())) throw new Error('Review tab is busy')
const inspect = () => page.snapshot({ scope: 'full_page' })
const click = async label => {
  const snapshot = await inspect()
  if (!snapshot.includes('role:button[name="' + label + '"]')) throw new Error('Cannot locate action ' + label)
  await page.click('role:button[name="' + label + '"]')
}
const failures = new Set()
const check = (ok, reason) => { if (!ok) failures.add(reason) }
for (const width of [1360, 375]) {
  await page.cdp('Emulation.setDeviceMetricsOverride', { width, height: 900, deviceScaleFactor: 1, mobile: width < 500 })
  await page.goto(url)
  await page.waitForFunction(() => document.querySelector('.review form input') !== null, undefined, { timeout: 10000 })
  await inspect()
  const metrics = await page.evaluate(() => {
    const button = getComputedStyle(document.querySelector('.review form button[type=submit]'))
    if (![button.color, button.backgroundColor].every(c => /^rgb\(\d+, \d+, \d+\)$/.test(c))) throw new Error("Unsupported button color")
    const luminance = rgb => rgb.match(/[\d.]+/g).slice(0,3).reduce((sum, v, i) => {
      const c = Number(v) / 255
      return sum + [.2126, .7152, .0722][i] * (c <= .04045 ? c / 12.92 : ((c + .055) / 1.055) ** 2.4)
    }, 0)
    const a = luminance(button.color), b = luminance(button.backgroundColor)
    return { width: innerWidth, overflow: document.documentElement.scrollWidth > innerWidth,
      contrast: (Math.max(a, b) + .05) / (Math.min(a, b) + .05),
      api: performance.getEntriesByType('resource').some(r => new URL(r.name).pathname.startsWith('/api/')) }
  })
  if (width !== metrics.width || !Number.isFinite(metrics.contrast)) throw new Error('Invalid viewport or color measurement')
  console.log(metrics)
  check(!metrics.api, 'api')
  check(!metrics.overflow, 'overflow')
  check(metrics.contrast >= 4.5, 'contrast')
  await page.fill('.review form input', '   ')
  await click('通过审核')
  check((await inspect()).includes('不能只填写空格'), 'validation')
  await page.fill('.review form input', 'Spring review')
  await click('English')
  check(await page.evaluate(() => document.documentElement.lang === 'en' && document.querySelector('form input')?.value === 'Spring review'), 'language')
  await click('Approve')
  check(await page.evaluate(() => document.querySelector('progress').value === 1 && document.documentElement.scrollWidth <= innerWidth), 'approve')
  await click('Next in review')
  await click('Request changes')
  check(await page.evaluate(() => document.querySelector('progress').value === 2), 'returned')
  await click('Undo review')
  await click('简体中文')
  await click("测试异常捕获")
  check(await page.evaluate(() => {
    const log = document.querySelector(".review-monitor")?.textContent ?? ""
    return ["demo_review_approved", "demo_review_returned", "$exception", "仅本地"].every(e => log.includes(e))
  }), "events")
  check(await page.evaluate(() => document.querySelector('progress').value === 1 && document.querySelector('form input')?.value === '穿过风吹过的沙丘'), 'undo')
}
await page.cdp('Emulation.clearDeviceMetricsOverride')
console.log('REVIEW_RESULT ' + ([...failures].sort().join(',') || 'pass'))
JS
run_review() {
  sed "s/:PORT\//:$port\//;s/REUSE/$reuse/g" "$work/run" > "$work/browser"
  if ! ego-browser nodejs < "$work/browser" > "$work/log"; then cat "$work/log"; return 2; fi
  cat "$work/log"
  result=$(sed -n 's/^REVIEW_RESULT //p' "$work/log")
  [ -n "$result" ] || return 2
}
reuse=false
[ "${REVIEW_REUSE:-0}" != 1 ] || reuse=true
run_review
first=$result
if [ "$first" != pass ]; then
  reuse=true
  run_review
fi
if [ "${REVIEW_REUSE:-0}" != 1 ]; then
  ego-browser nodejs <<'JS'
const task = await useTaskSpace('模板审核验收')
await task.finish({ keep: [] })
JS
fi
[ "$result" = "$first" ] || { echo 'Inconsistent results, investigate locally.' >&2; exit 2; }
[ "$result" != pass ] || exit 0
if [ -n "$repo" ] && [ -n "${CODEX_THREAD_ID:-}" ]; then task=${REVIEW_TASK:-$(uuidgen | tr A-Z a-z)}; fi
for key in $(echo "$result" | tr ',' ' '); do
  case $key in
    events) defect='审核操作或测试异常的本地记录不完整'; expected='可以看到通过、退回和异常三条本地记录' ;;
    contrast) defect='通过审核按钮的文字对比度低于 4.5 比 1'; expected='通过审核按钮的普通文本对比度至少为 4.5 比 1' ;;
    api) defect='演示页请求了业务接口'; expected='演示页不请求 /api/ 路径' ;;
    overflow) defect='演示页超出视口'; expected='页面宽度不超过视口' ;;
    validation) defect='空白标题未显示校验提示'; expected='空白标题无法通过并显示提示' ;;
    language) defect='切换英文后编辑内容不符'; expected='英文页面保留编辑中的标题' ;;
    approve) defect='通过审核后进度或布局异常'; expected='通过后已审核数为 1，页面无横向溢出' ;;
    returned) defect='退回第二张后进度异常'; expected='退回后已审核数为 2' ;;
    undo) defect='撤销并切回中文后状态异常'; expected='第二张恢复待审核和中文标题，已审核数为 1' ;;
    *) exit 2 ;;
  esac
  title="[EgoLite] $defect"
  {
    echo "在本地素材审核 Demo 连续两次观察到同一问题。${defect}。"
    echo
    echo '从仓库根目录启动演示，打开 /zh/demo。分别用 1360 和 375 CSS 像素宽度，提交空白标题，改为 Spring review，切到英文，通过第一张，退回下一张，再撤销、切回中文并测试异常捕获。'
    echo
    if [ "$key" = contrast ]; then
      echo '在输入前读取提交按钮的文字和背景计算样式，按相对亮度计算。'
      sed -n 's/.*contrast: \([0-9.]*\).*/实测对比度为 \1 比 1。/p' "$work/log" | sort -u
    fi
    echo
    echo "- [ ] ${expected}。"
    echo '- [ ] 在两种宽度重新运行通过。'
    echo
    echo "<!-- review-smoke-$key -->"
    if [ -n "$repo" ] && [ -n "${CODEX_THREAD_ID:-}" ]; then
      echo
      jq -n --arg task "$task" --arg session "$CODEX_THREAD_ID" --arg event "$(uuidgen | tr A-Z a-z)" \
        --arg model "${REVIEW_MODEL:-unknown}" \
        '{agent:"codex/review",parent:"-",task:$task,session:$session,event:$event,model:$model,action:"issue",state:"started",target:"self"}' > "$work/event"
      chrono-instructions event-format < "$work/event"
    fi
  } > "$work/body"
  cat "$work/body"
  [ -n "$repo" ] || continue
  gh api --paginate "repos/$repo/issues?state=open&per_page=100" \
    --jq ".[] | select(.pull_request == null and ((.body // \"\") | contains(\"<!-- review-smoke-$key -->\"))) | .html_url" > "$work/matches"
  if [ -s "$work/matches" ]; then
    cat "$work/matches"
  else
    gh issue create --repo "$repo" --label bug --title "$title" --body-file "$work/body"
  fi
done
exit 1
