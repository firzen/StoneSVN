const { test } = require('node:test')
const assert = require('node:assert/strict')
const fs = require('node:fs')
const ts = require('typescript')
const vm = require('node:vm')
const vue = require('vue')

function harness(checkout, cleanup = async () => ({ success: true })) {
  const calls = [], routes = []
  const route = vue.reactive({ name: 'checkout', query: {} })
  let guard
  const store = vue.reactive({ operationBusy: false, setOperationBusy(value) { this.operationBusy = value }, setCurrentPath(path) { this.currentPath = path } })
  const mocks = {
    vue,
    'vue-router': { useRoute: () => route, useRouter: () => ({ push: route => routes.push(route) }), onBeforeRouteLeave: fn => { guard = fn } },
    'vue-i18n': { useI18n: () => ({ t: key => key === 'common.error' ? '错误' : key }) },
    '@/composables/useWorkspace': { useWorkspace: () => ({ loadWorkspace: async path => { store.setCurrentPath(path); return true } }) },
    '@/stores/workspace': { useWorkspaceStore: () => store },
    '@/api/svn': { svnCleanup: cleanup, svnCheckout: (...args) => { calls.push(args); return checkout(...args) } },
    '@/composables/useSvnProgress': { useSvnProgress: () => ({
      state: {}, start: () => ({}), clear() {}, finish() {},
    }) },
    '@/composables/useSvnOperation': { useSvnOperation: () => ({ run: work => work(undefined) }), operationCancelled: error => String(error) === 'STONE_SVN_OPERATION_CANCELLED' },
    '@tauri-apps/plugin-dialog': {},
  }
  const script = fs.readFileSync('src/views/CheckoutView.vue', 'utf8').match(/<script setup lang="ts">([\s\S]*?)<\/script>/)[1]
  const context = { exports: {}, require: name => { assert.ok(name in mocks, name); return mocks[name] } }
  vm.runInNewContext(ts.transpileModule(script + '\nexports.actions = { form, canCheckout, doCheckout, resetForm, loading, output, outputFailed, lockedRequest, cleanupAndRetry, repositoryType };', { compilerOptions: { module: ts.ModuleKind.CommonJS } }).outputText, context)
  const h = context.exports.actions
  h.form.url = 'https://example.test/repo'
  h.form.path = '/target'
  return { ...h, store, route, calls, routes, guard: () => guard() }
}

test('checkout errors in Chinese and structured failures remain failures and retain input', async () => {
  for (const checkout of [async () => { throw '连接失败' }, async () => ({ success: false, error: '权限不足', output: '' })]) {
    const h = harness(checkout)
    await h.doCheckout()
    assert.equal(h.outputFailed.value, true)
    assert.match(h.output.value, /错误/)
    assert.equal(h.form.path, '/target')
    assert.equal(h.routes.length, 0)
    assert.equal(h.loading.value, false)
    assert.equal(h.store.operationBusy, false)
  }
})

test('checkout prevents reset, duplicate submissions and navigation; success uses captured destination', async () => {
  let resolve
  const h = harness(() => new Promise(yes => { resolve = yes }))
  const pending = h.doCheckout()
  h.resetForm()
  await h.doCheckout()
  assert.equal(h.calls.length, 1)
  assert.equal(h.form.path, '/target')
  assert.equal(h.guard(), false)
  h.form.path = '/changed-programmatically'
  resolve({ success: true, output: 'Checked out' })
  await pending
  assert.equal(h.store.currentPath, '/target')
  assert.equal(h.routes.length, 1)
  assert.equal(h.guard(), true)
  assert.equal(h.store.operationBusy, false)
})

test('cancelled checkout keeps the form and does not open a partial working copy', async () => {
  const h = harness(async () => { throw 'STONE_SVN_OPERATION_CANCELLED' })
  await h.doCheckout()
  assert.equal(h.output.value, 'operation.cancelled')
  assert.equal(h.outputFailed.value, true)
  assert.equal(h.form.path, '/target')
  assert.equal(h.store.currentPath, undefined)
  assert.equal(h.routes.length, 0)
})


test('locked checkout cleans captured destination before retrying with the same revision', async () => {
  const events = []
  let attempts = 0
  const h = harness(async () => {
    events.push('checkout')
    if (++attempts === 1) throw 'svn: E155004: working copy locked'
    return { success: true, output: 'Checked out' }
  }, async path => { events.push(['cleanup', path]); return { success: true } })
  h.form.revision = 42
  await h.doCheckout()
  assert.ok(h.lockedRequest.value)
  await h.cleanupAndRetry()
  assert.deepEqual(events, ['checkout', ['cleanup', '/target'], 'checkout'])
  assert.equal(h.calls[1][2], 42)
  assert.equal(h.routes.length, 1)
  assert.equal(h.lockedRequest.value, null)
})

test('cleanup failure preserves recovery and never retries checkout', async () => {
  const h = harness(async () => { throw 'E155037: previous operation unfinished' }, async () => ({ success: false, error: 'cleanup failed' }))
  await h.doCheckout()
  await h.cleanupAndRetry()
  assert.equal(h.calls.length, 1)
  assert.match(h.output.value, /cleanup failed/)
  assert.ok(h.lockedRequest.value)
  assert.equal(h.store.operationBusy, false)
  h.form.path = '/other'
  assert.equal(h.lockedRequest.value, null)
})

test('unrelated errors do not offer cleanup', async () => {
  const h = harness(async () => { throw 'E170001: authorization failed' })
  await h.doCheckout()
  assert.equal(h.lockedRequest.value, null)
})

test('cleanup blocks duplicate actions and navigation until recovery finishes', async () => {
  let finish
  let cleanups = 0
  let attempts = 0
  const h = harness(async () => {
    if (++attempts === 1) throw 'E155004: locked'
    return { success: true, output: 'done' }
  }, () => { cleanups++; return new Promise(resolve => { finish = resolve }) })
  await h.doCheckout()
  const pending = h.cleanupAndRetry()
  await h.cleanupAndRetry()
  await h.doCheckout()
  h.resetForm()
  assert.equal(cleanups, 1)
  assert.equal(h.calls.length, 1)
  assert.equal(h.guard(), false)
  assert.equal(h.store.operationBusy, true)
  finish({ success: true })
  await pending
  assert.equal(h.calls.length, 2)
  assert.equal(h.guard(), true)
})

test('a pasted SVN URL can be checked out without browsing the repository', async () => {
  const h = harness(async () => ({ success: true, output: '' }))
  const url = 'https://user@example.test:8443/svn/project/branches/test'
  h.form.url = '   '
  assert.equal(h.canCheckout.value, false)
  await h.doCheckout()
  assert.equal(h.calls.length, 0)
  h.form.url = ` ${url} `
  assert.equal(h.canCheckout.value, true)
  await h.doCheckout()
  assert.equal(h.calls[0][0], url)
})

test('Git initialization accepts a destination without a remote URL', async () => {
  const h = harness(async () => ({ success: true, output: '' }))
  h.repositoryType.value = 'git'
  h.form.url = ''
  assert.equal(h.canCheckout.value, true)
  await h.doCheckout()
  assert.equal(h.calls[0][0], '')
  assert.equal(h.calls[0][4], 'git')
})

test('Explorer preselects the SVN destination without starting checkout', async () => {
  const h = harness(() => assert.fail('Unexpected checkout'))
  h.repositoryType.value = 'git'
  h.route.query = { request: '1', destination: 'C:/项目 @/new folder' }
  await vue.nextTick()
  assert.equal(h.form.path, h.route.query.destination)
  assert.equal(h.repositoryType.value, 'svn')
  assert.equal(h.calls.length, 0)
})
