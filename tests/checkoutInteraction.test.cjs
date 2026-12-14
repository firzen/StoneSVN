const { test } = require('node:test')
const assert = require('node:assert/strict')
const fs = require('node:fs')
const ts = require('typescript')
const vm = require('node:vm')
const vue = require('vue')

function harness(checkout) {
  const calls = [], routes = []
  let guard
  const store = vue.reactive({ operationBusy: false, setOperationBusy(value) { this.operationBusy = value }, setCurrentPath(path) { this.currentPath = path } })
  const mocks = {
    vue,
    'vue-router': { useRouter: () => ({ push: route => routes.push(route) }), onBeforeRouteLeave: fn => { guard = fn } },
    'vue-i18n': { useI18n: () => ({ t: key => key === 'common.error' ? '错误' : key }) },
    '@/composables/useWorkspace': { useWorkspace: () => ({ loadWorkspace: async path => { store.setCurrentPath(path); return true } }) },
    '@/stores/workspace': { useWorkspaceStore: () => store },
    '@/api/svn': { svnCheckout: (...args) => { calls.push(args); return checkout(...args) } },
    '@/composables/useSvnOperation': { useSvnOperation: () => ({ run: work => work(undefined) }), operationCancelled: error => String(error) === 'STONE_SVN_OPERATION_CANCELLED' },
    '@tauri-apps/plugin-dialog': {},
  }
  const script = fs.readFileSync('src/views/CheckoutView.vue', 'utf8').match(/<script setup lang="ts">([\s\S]*?)<\/script>/)[1]
  const context = { exports: {}, require: name => { assert.ok(name in mocks, name); return mocks[name] } }
  vm.runInNewContext(ts.transpileModule(script + '\nexports.actions = { form, selectedUrl, doCheckout, resetForm, loading, output, outputFailed };', { compilerOptions: { module: ts.ModuleKind.CommonJS } }).outputText, context)
  const h = context.exports.actions
  h.form.url = 'https://example.test/repo'
  h.form.path = '/target'
  h.selectedUrl.value = h.form.url
  return { ...h, store, calls, routes, guard: () => guard() }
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
