import assert from 'node:assert/strict'
import { once } from 'node:events'
import { createServer, get } from 'node:http'
import test from 'node:test'
import { apiProxy } from './vite.config.ts'

test('rotate per connection, skip a stopped replica, then use it after recovery', async t => {
  const servers = [0, 1, 2].map(i => createServer((_, res) => res.end(String(i))))
  t.after(() => servers.forEach(server => server.close()))
  const ports = await Promise.all(servers.map(async server => {
    server.listen(0, '127.0.0.1')
    await once(server, 'listening')
    return server.address().port
  }))
  const { ws, target, agent } = apiProxy(ports)
  assert.equal(ws, true)
  const read = () => new Promise((resolve, reject) => {
    get(target, { agent }, res => {
      let body = ''
      res.on('data', chunk => body += chunk)
      res.on('end', () => resolve(body))
    }).on('error', reject)
  })
  assert.deepEqual(await Promise.all([read(), read(), read()]), ['0', '1', '2'])
  servers[0].close()
  await once(servers[0], 'close')
  assert.equal(await read(), '1')
  servers[0].listen(ports[0], '127.0.0.1')
  await once(servers[0], 'listening')
  assert.deepEqual(await Promise.all([read(), read(), read()]), ['1', '2', '0'])
  await Promise.all(servers.map(server => new Promise(resolve => server.close(resolve))))
  await assert.rejects(read(), { code: 'ECONNREFUSED' })
})

test('component preview renders each palette and can be excluded from the portal', async () => {
  const { createServer: vite } = await import('vite')
  const { createElement } = await import('react')
  const { renderToStaticMarkup } = await import('react-dom/server')
  const { themes } = await import('./src/config.ts')
  for (const enabled of [true, false]) {
    const server = await vite({
      define: { 'import.meta.env.VITE_COMPONENT_PREVIEW': JSON.stringify(String(enabled)) },
      server: { middlewareMode: true, watch: null, hmr: false },
      optimizeDeps: { noDiscovery: true, include: [] },
    })
    try {
      const css = await server.transformRequest('/src/ui/controls.css?direct')
      assert.ok(css?.code.includes('.ui\\:inline-flex'))
      assert.ok(!css.code.includes('::file-selector-button'), 'avoid a global Preflight reset')
      const { DeveloperCenter } = await server.ssrLoadModule('/src/DeveloperCenter.tsx')
      for (const locale of ['en', 'zh']) for (const theme of themes) {
        const html = renderToStaticMarkup(createElement(DeveloperCenter, { locale, theme }))
        assert.equal(html.includes('id="component-heading"'), enabled)
        if (!enabled) continue
        assert.ok(html.includes('data-theme="' + theme + '"'))
        assert.equal(html.match(/name="preview-theme"/g)?.length, themes.length)
        assert.ok(html.includes(locale === 'zh' ? '应用名称' : 'Application name'))
        assert.ok(html.includes('type="submit"'))
        assert.ok(html.includes('disabled=""'))
      }
    } finally {
      await server.close()
    }
  }
})

test('nested workspace pages link to localized parents and guests have no admin entry', async () => {
  const { createServer: vite } = await import('vite')
  const { createElement } = await import('react')
  const { renderToStaticMarkup } = await import('react-dom/server')
  const server = await vite({
    server: { middlewareMode: true, watch: null, hmr: false },
    optimizeDeps: { noDiscovery: true, include: [] },
  })
  try {
    const { WorkspaceNavigation } = await server.ssrLoadModule('/src/WorkspaceNavigation.tsx')
    const { PermissionsPage } = await server.ssrLoadModule('/src/PermissionsPage.tsx')
    for (const locale of ['zh', 'en']) {
      for (const [page, parent] of [['identity', 'developers'], ['permission-guide', 'account']]) {
        const html = renderToStaticMarkup(createElement(WorkspaceNavigation, { locale, page, title: 'Guide', tools: null }))
        assert.ok(html.includes('href="/' + locale + '/' + parent + '" aria-current="location"'))
        assert.ok(html.includes('aria-current="page" title="Guide"'))
        assert.ok(html.includes('aria-haspopup="dialog"'))
        assert.ok(!html.includes('href="/' + locale + '/admin"'))
      }
      const account = { error: '', leaving: false, session: { enabled: true, user: null } }
      const guest = renderToStaticMarkup(createElement(PermissionsPage, { locale, account }))
      assert.ok(guest.includes('href="/' + locale + '/account"'))
      assert.ok(!guest.includes('permission-editor'))
      assert.ok(guest.includes(locale === 'zh' ? '管理员' : 'administrator'))
    }
  } finally {
    await server.close()
  }
})

test('the standalone review opens from Developer Center with a usable localized first draft', async () => {
  const { createServer: vite } = await import('vite')
  const { createElement } = await import('react')
  const { renderToStaticMarkup } = await import('react-dom/server')
  const server = await vite({
    server: { middlewareMode: true, watch: null, hmr: false },
    optimizeDeps: { noDiscovery: true, include: [] },
  })
  try {
    const { DeveloperCenter } = await server.ssrLoadModule('/src/DeveloperCenter.tsx')
    const { Review } = await server.ssrLoadModule('/src/demo/Review.tsx')
    for (const locale of ['zh', 'en']) {
      const links = renderToStaticMarkup(createElement(DeveloperCenter, { locale, theme: 'light' }))
      assert.ok(links.includes('href="/' + locale + '/demo"'))
      const html = renderToStaticMarkup(createElement(Review, { initialLocale: locale }))
      assert.ok(html.includes(locale === 'zh' ? '去湖边，等一场日出' : 'Meet the morning by the lake'))
      assert.ok(html.includes(locale === 'zh' ? '通过审核' : 'Approve'))
      assert.ok(html.includes(locale === 'zh' ? '页面性能' : 'Page performance'))
      for (const name of ['LCP', 'INP', 'CLS', 'FCP', 'TTFB']) assert.ok(html.includes('>' + name + '<'))
      assert.equal(html.match(/aria-pressed=/g)?.length, 3)
      assert.ok(html.includes('type="submit"'))
    }
  } finally {
    await server.close()
  }
})
