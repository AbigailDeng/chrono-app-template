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
const failures = new Set()
const check = (ok, reason) => { if (!ok) failures.add(reason) }
async function rotate(landscape) {
  const [width, height] = landscape ? [812, 375] : [375, 812]
  const type = landscape ? 'landscapePrimary' : 'portraitPrimary'
  await page.cdp('Emulation.setDeviceMetricsOverride', {
    width, height, mobile: true, deviceScaleFactor: 3, screenWidth: width, screenHeight: height,
    screenOrientation: { type, angle: landscape ? 90 : 0 },
  })
}
async function checkPhone(landscape) {
  const state = await page.evaluate(() => ({
    width: document.documentElement.clientWidth, height: innerHeight,
    landscape: matchMedia('(orientation: landscape)').matches, dpr: devicePixelRatio,
    touch: navigator.maxTouchPoints, coarse: matchMedia('(pointer: coarse)').matches,
    overflow: document.documentElement.scrollWidth > document.documentElement.clientWidth,
  }))
  console.log('Chromium mobile emulation', state)
  if (state.width !== (landscape ? 812 : 375) || state.height !== (landscape ? 375 : 812)
    || state.landscape !== landscape || state.dpr !== 3 || state.touch !== 5 || !state.coarse) {
    throw new Error('Mobile emulation unavailable')
  }
  check(!state.overflow, 'overflow')
}
async function activate(label, mobile) {
  const snapshot = await inspect()
  if (!snapshot.includes('role:button[name="' + label + '"]')) throw new Error('Cannot locate action ' + label)
  if (!mobile) return page.click('role:button[name="' + label + '"]')
  // CDP uses viewport CSS pixels. Verify the intended control received a touch, even if it unmounts.
  const point = await page.evaluate(async text => {
    await document.fonts.ready
    const buttons = [...document.querySelectorAll('.review button')].filter(b => b.innerText.trim() === text)
    if (buttons.length !== 1) return null
    const button = buttons[0]
    button.scrollIntoView({ block: 'center', behavior: 'instant' })
    const rect = button.getBoundingClientRect()
    const x = rect.left + rect.width / 2, y = rect.top + rect.height / 2
    if (!button.contains(document.elementFromPoint(x, y))) return null
    window.reviewTouch = false
    button.addEventListener('pointerdown', event => {
      window.reviewTouch = event.isTrusted && event.pointerType === 'touch'
    }, { once: true, capture: true })
    return { x, y }
  }, label)
  if (!point) throw new Error('Cannot target touch for ' + label)
  await page.cdp('Input.dispatchTouchEvent', { type: 'touchStart', touchPoints: [point] })
  await page.cdp('Input.dispatchTouchEvent', { type: 'touchEnd', touchPoints: [] })
  if (!await page.evaluate(() => window.reviewTouch)) throw new Error('No touch received by ' + label)
  console.log('Touch received', label)
}
async function run(mobile) {
  const click = label => activate(label, mobile)
  const width = mobile ? 375 : 1360
  if (mobile) {
    await page.cdp('Emulation.setTouchEmulationEnabled', { enabled: true, maxTouchPoints: 5 })
    await rotate(false)
  } else {
    await page.cdp('Emulation.setDeviceMetricsOverride', { width, height: 900, deviceScaleFactor: 1, mobile: false })
  }
  await page.goto(url)
  await page.waitForFunction(() => document.querySelector('.review form input') !== null, undefined, { timeout: 10000 })
  if (mobile) await checkPhone(false)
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
  if (mobile) {
    await rotate(true)
    await checkPhone(true)
    check(await page.evaluate(() => document.querySelector('form input')?.value === 'Spring review'), 'rotation')
  }
  await click('English')
  check(await page.evaluate(() => document.documentElement.lang === 'en' && document.querySelector('form input')?.value === 'Spring review'), 'language')
  await click('Approve')
  check(await page.evaluate(() => document.querySelector('progress').value === 1 && document.documentElement.scrollWidth <= innerWidth), 'approve')
  if (mobile) {
    await rotate(false)
    await checkPhone(false)
    check(await page.evaluate(() => document.querySelector('progress').value === 1
      && document.querySelector('.review-poster strong')?.textContent === 'Spring review'), 'rotation')
  }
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
  const vitals = await page.evaluate(() => {
    const rows = [...document.querySelectorAll('.review-vitals dl > div')]
    return rows.map(row => [row.querySelector('strong')?.textContent, row.querySelector('dd')?.innerText])
  })
  console.log('Local Web Vitals', vitals)
  check(vitals.map(row => row[0]).join(',') === 'LCP,INP,CLS,FCP,TTFB'
    && vitals.some(row => /^\d+ ms/.test(row[1])), 'vitals')
  check(await page.evaluate(() => document.querySelector('progress').value === 1 && document.querySelector('form input')?.value === '穿过风吹过的沙丘'), 'undo')
}
try {
  await run(false)
  await run(true)
} finally {
  await page.cdp('Emulation.setTouchEmulationEnabled', { enabled: false })
  await page.cdp('Emulation.clearDeviceMetricsOverride')
}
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
    rotation) defect='转屏后标题或审核状态改变'; expected='转屏后保留标题与已审核数量' ;;
    vitals) defect='性能面板缺少指标或未产生任何耗时读数'; expected='显示五个指标并获得至少一项浏览器耗时读数' ;;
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
    echo '打开 /zh/demo。在桌面和移动仿真中先提交空白标题，再改为 Spring review。移动端从 375×812 转为 812×375。切到英文并通过第一张后转回竖屏，退回下一张，再撤销、切回中文并测试异常捕获。'
    echo
    if [ "$key" = contrast ]; then
      echo '在输入前读取提交按钮的文字和背景计算样式，按相对亮度计算。'
      sed -n 's/.*contrast: \([0-9.]*\).*/实测对比度为 \1 比 1。/p' "$work/log" | sort -u
    fi
    echo
    echo "- [ ] ${expected}。"
    echo '- [ ] 桌面和移动网页横竖屏回归通过。'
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
