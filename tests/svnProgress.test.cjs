const { test } = require('node:test')
const assert = require('node:assert/strict')
const fs = require('node:fs')
const ts = require('typescript')
const vm = require('node:vm')

test('SVN progress counts every notification, keeps recent paths and isolates retries', () => {
  class Channel {
    constructor(handler) { this.onmessage = handler }
  }
  const code = ts.transpileModule(fs.readFileSync('src/composables/useSvnProgress.ts', 'utf8'), {
    compilerOptions: { module: ts.ModuleKind.CommonJS },
  }).outputText
  const context = {
    exports: {},
    require: name => name === '@tauri-apps/api/core' ? { Channel } : require(name),
  }
  vm.runInNewContext(code, context)
  const { state, start, finish, clear } = context.exports.useSvnProgress()
  const first = start()
  first.onmessage({ type: 'phase', phase: 'updating' })
  first.onmessage({
    type: 'items',
    items: Array.from({ length: 2050 }, (_, i) => ({ action: 'updated', path: `file ${i}` })),
  })
  first.onmessage({
    type: 'items',
    items: [{ action: 'deleted', path: 'replaced' }, { action: 'added', path: 'replaced' }],
  })
  finish('cancelled')
  assert.equal(state.phase, 'cancelled')
  assert.equal(state.active, false)
  assert.equal(state.total, 2052)
  assert.equal(state.counts.updated, 2050)
  assert.equal(state.counts.deleted, 1)
  assert.equal(state.counts.added, 1)
  assert.equal(state.items.length, 2000)
  assert.equal(state.items.at(-2).path, 'replaced')
  assert.equal(state.items.at(-1).path, 'replaced')

  const second = start()
  first.onmessage({ type: 'phase', phase: 'finalizing' })
  assert.equal(state.phase, 'connecting')
  assert.equal(state.total, 0)
  second.onmessage({ type: 'phase', phase: 'scanning' })
  assert.equal(state.phase, 'scanning')
  clear()
  assert.equal(state.phase, '')
})
