const { test } = require('node:test')
const assert = require('node:assert/strict')
const fs = require('node:fs')
const ts = require('typescript')
const vm = require('node:vm')
const vue = require('vue')

function harness() {
  const calls = [], timers = new Map()
  let timerId = 0
  const store = vue.reactive({ currentPath: '/wc', isLoading: false, operationBusy: false })
  const context = {
    exports: {}, workspaceStore: store, document: { hidden: false }, watch: vue.watch,
    window: { setTimeout(fn) { timers.set(++timerId, fn); return timerId }, clearTimeout(id) { timers.delete(id) } },
    refreshCurrentView() { calls.push('refresh') }, checkIncomingSilently() { calls.push('incoming') },
  }
  const source = fs.readFileSync('src/layouts/MainLayout.vue', 'utf8')
  const block = source.slice(source.indexOf('let activationRefreshPending'), source.indexOf('let incomingTimer'))
  vm.runInNewContext(ts.transpileModule(block + '\nexports.activate = refreshOnActivation', {
    compilerOptions: { module: ts.ModuleKind.CommonJS },
  }).outputText, context)
  return { store, calls, document: context.document, activate: context.exports.activate,
    tick() { const pending = [...timers.values()]; timers.clear(); pending.forEach(fn => fn()) } }
}

test('focus and visibility events coalesce, and a later activation always refreshes', () => {
  const h = harness()
  h.activate(); h.activate(); h.tick()
  assert.deepEqual(h.calls, ['refresh', 'incoming'])
  h.activate(); h.tick()
  assert.equal(h.calls.filter(call => call === 'refresh').length, 2)
})

test('hidden windows do not scan and busy operations defer activation until idle', async () => {
  const h = harness()
  h.document.hidden = true
  h.activate(); h.tick()
  assert.deepEqual(h.calls, [])
  h.document.hidden = false
  h.store.operationBusy = true
  h.activate(); h.tick()
  assert.deepEqual(h.calls, ['incoming'])
  h.store.isLoading = true
  h.store.operationBusy = false
  await vue.nextTick()
  assert.equal(h.calls.includes('refresh'), false)
  h.store.isLoading = false
  await vue.nextTick()
  assert.deepEqual(h.calls, ['incoming', 'refresh'])
})
