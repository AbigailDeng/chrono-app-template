import { UnconfirmedWrite } from './data/write.ts'
import test from 'node:test'
import assert from 'node:assert/strict'
import { hasThreadDraft, destination, feedHref, feedPath, threadHref, canPost, canPublish, overLimit, limits, discussionRequest, DiscussionError, errorKey, appendPage } from './discussions.ts'
import type { DiscussionContext } from './discussions.ts'
import { languageLocation, resolveRoute } from './locale.ts'

test('feed and thread links remain scoped when switching languages or sharing', () => {
  const href = threadHref('en', 'thread-123')
  const url = new URL(href, 'https://app.test')
  assert.equal(resolveRoute(url, null).page, 'discussions')
  assert.equal(languageLocation(url, 'zh'), '/zh/discussions/thread/thread-123')
  assert.deepEqual(destination(href, 'en'), { threadId: 'thread-123' })
  const feed = { space: 'organization' as const, orgId: 'org:a' }
  assert.deepEqual(destination(feedHref('zh', feed), 'zh'), feed)
  assert.equal(feedPath(feed), '/api/v1/threads?space=organization&orgId=org%3Aa')
  for (const bad of ['/en/discussions/thread', '/en/discussions/thread/a%2Fb', '/en/discussions/thread/%', '/en/discussions/thread/..']) {
    assert.deepEqual(destination(bad, 'en'), { invalid: true })
  }
})

test('only eligible owners can create threads; pagination merges duplicate IDs', () => {
  const context: DiscussionContext = { actor: { subject: 'me', name: null, kind:'browser' }, organizations: [
    { id: 'a', name: 'A', role: 'admin' }, { id: 'm', name: 'M', role:'member' }, { id:'v', name:'V', role:'viewer' },
  ], organizationsUnavailable: false }
  assert.equal(canPost(null, { space:'public' }), false)
  assert.equal(canPost(context, { space:'personal' }), true)
  for (const [id, expected] of [['a',true],['m',true],['v',false],['other',false]] as const) {
    assert.equal(canPost(context,{ space:'organization', orgId:id }), expected)
  }
  assert.equal(canPublish(context,{ space:'organization', orgId:'a' }), true)
  assert.equal(canPublish(context,{ space:'organization', orgId:'m' }), false)
  const proxy: DiscussionContext = { ...context, actor: { subject: 'me', name: null, kind: 'proxy' } }
  assert.equal(canPost(proxy, { space: 'personal' }), false)
  assert.equal(canPublish(proxy, { space: 'organization', orgId: 'a' }), false)
  assert.deepEqual(appendPage([{ id:'a' }], [{ id:'a' },{ id:'b' }]), [{ id:'a' },{ id:'b' }])
})

test('mutations use browser cookies, distinguish organization recovery, and accept an empty deletion response', async () => {
  const send = async (url: RequestInfo|URL, init?: RequestInit) => {
    assert.equal(url, '/api/v1/threads/t/comments')
    assert.equal(init?.method, 'POST')
    assert.equal(init?.credentials, 'same-origin')
    assert.deepEqual(JSON.parse(String(init?.body)), { body:'reply', expectedVisibility:'public' })
    return Response.json({ comment:{id:'c'} }, { status:201 })
  }
  assert.deepEqual(await discussionRequest('/api/v1/threads/t/comments','POST',{body:'reply',expectedVisibility:'public'},undefined,send), { comment:{id:'c'} })
  assert.equal(await discussionRequest('/api/v1/threads/t','DELETE',undefined,undefined,async()=>new Response(null,{status:204})),undefined)
  assert.equal(errorKey(new DiscussionError(401,'organization_sign_in_required')), 'orgLogin')
  assert.equal(errorKey(new DiscussionError(404,'')), 'notFound')
})

test('composer limits and privacy conflict match the API', () => {
  assert.equal(overLimit('🌙'.repeat(160),limits.title), false)
  assert.equal(overLimit('🌙'.repeat(161),limits.title), true)
  assert.equal(overLimit('文'.repeat(2001),limits.comment), true)
  assert.equal(errorKey(new DiscussionError(409,'visibility_conflict')), 'visibilityConflict')
  assert.equal(errorKey(new DiscussionError(409,'thread_full')), 'threadFull')
})

test('draft status follows actual title, message and audience changes, including reversions', () => {
  const saved = { title: 'Roadmap', body: 'Hello', visibility: 'private' as const }
  assert.equal(hasThreadDraft(undefined, 'public', { title: '', body: '', visibility: 'public' }), false)
  assert.ok(hasThreadDraft(undefined, 'internal', { title: '', body: '', visibility: 'public' }))
  assert.equal(hasThreadDraft(saved, 'private', { ...saved }), false)
  assert.ok(hasThreadDraft(saved, 'private', { ...saved, title: 'Edited' }))
  assert.ok(hasThreadDraft(saved, 'private', { ...saved, body: '' }))
  assert.ok(hasThreadDraft(saved, 'private', { ...saved, visibility: 'public' }))
})

test('lost, timed out and malformed write responses stay unconfirmed without replaying the request', async () => {
  const path = '/api/v1/threads'
  const headers = { 'X-Request-Id': 'test-request-1' }
  for (const [method, reply, expectedId] of [
    ['POST', undefined, undefined],
    ['PATCH', new Response(null, { status: 408, headers }), 'test-request-1'],
    ['DELETE', Response.json({ error: 'database_unavailable' }, { status: 503, headers }), 'test-request-1'],
    ['POST', new Response(null, { status: 204 }), undefined],
    ['POST', Response.json({ thread: { id: 'pending' } }, { status: 202 }), undefined],
    ['PATCH', Response.json({ thread: { id: 'different' } }), undefined],
    ['POST', new Response('{', { status: 201, headers }), 'test-request-1'],
    ['POST', Response.json({ comment: { id: 'wrong' } }), undefined],
    ['PATCH', Response.json({ thread: { id: '' } }, { headers: { 'X-Request-Id': 'invalid value' } }), undefined],
    ['DELETE', Response.json({}), undefined],
  ] as const) {
    let sent = 0
    await assert.rejects(discussionRequest(path, method, undefined, undefined, async () => {
      sent++
      if (!reply) throw new TypeError('connection reset')
      return reply
    }), cause => cause instanceof UnconfirmedWrite && cause.requestId === (expectedId ?? ''))
    assert.equal(sent, 1)
  }
})

test('explicit rejection, failed read and pre-dispatch cancellation keep their original meaning', async () => {
  const path = '/api/v1/threads'
  await assert.rejects(discussionRequest(path, 'PATCH', {}, undefined, async () =>
    Response.json({ error: 'visibility_conflict' }, { status: 409 })), cause => errorKey(cause) === 'visibilityConflict')
  await assert.rejects(discussionRequest(path, 'GET', undefined, undefined, async () =>
    new Response(null, { status: 503 })), cause => errorKey(cause) === 'unavailable')
  let sent = false
  await assert.rejects(discussionRequest(path, 'DELETE', undefined, AbortSignal.abort(), async () => {
    sent = true
    return new Response(null, { status: 204 })
  }), { name: 'AbortError' })
  assert.equal(sent, false)
})

test('cancelling a dispatched discussion write leaves the server outcome unknown', async () => {
  const controller = new AbortController()
  let sends = 0
  await assert.rejects(discussionRequest('/api/v1/threads', 'POST', {}, controller.signal, async (_, init) => {
    sends++
    controller.abort()
    init!.signal!.throwIfAborted()
    throw new Error('expected caller cancellation')
  }), UnconfirmedWrite)
  assert.equal(sends, 1)
})
