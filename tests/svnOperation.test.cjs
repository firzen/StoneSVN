const { test } = require('node:test')
const assert = require('node:assert/strict')
const fs = require('node:fs')
const ts = require('typescript')
const vm = require('node:vm')
const vue = require('vue')

function harness(invoke = async () => true) {
  const calls = [], timers = new Set()
  const context = { exports: {}, crypto: { randomUUID: () => 'task-id' }, Date,
    setInterval: fn => { timers.add(fn); return fn }, clearInterval: fn => timers.delete(fn),
    require: name => name === 'vue' ? { ...vue, onBeforeUnmount() {} } : { invoke: async (...args) => { calls.push(args); return invoke(...args) } },
  }
  vm.runInNewContext(ts.transpileModule(fs.readFileSync('src/composables/useSvnOperation.ts', 'utf8'), { compilerOptions: { module: ts.ModuleKind.CommonJS } }).outputText, context)
  return { task: context.exports.useSvnOperation(), calls, timers }
}

test('cancel waits for the command to settle and cannot unlock or duplicate a running task', async () => {
  const h = harness()
  let reject, signalReady
  const ready = new Promise(resolve => { signalReady = resolve })
  const pending = h.task.run(options => {
    options.onReady()
    return new Promise((_, no) => { reject = no; signalReady() })
  })
  await ready
  assert.equal(h.task.state.ready, true)
  await h.task.cancel()
  assert.equal(h.task.state.cancelling, true)
  assert.equal(h.task.state.active, true)
  await assert.rejects(h.task.run(async () => {}), /already running/)
  await h.task.cancel()
  assert.equal(h.calls.filter(([name]) => name === 'svn_cancel_operation').length, 1)
  reject('STONE_SVN_OPERATION_CANCELLED')
  await assert.rejects(pending, error => error === 'STONE_SVN_OPERATION_CANCELLED')
  assert.equal(h.task.state.active, false)
  assert.equal(h.timers.size, 0)
  assert.equal(h.calls.at(-1)[0], 'svn_finish_operation')
})

test('preparation and cleanup failures release state without hiding the original error', async () => {
  const h = harness(async name => { if (name === 'svn_finish_operation') throw 'cleanup failed' })
  const pending = h.task.run(async () => { await h.task.cancel(); throw 'connection failed' })
  await assert.rejects(pending, error => error === 'connection failed')
  assert.equal(h.calls.some(([name]) => name === 'svn_cancel_operation'), false)
  assert.equal(h.task.state.active, false)
  assert.equal(h.timers.size, 0)
})
