const { test } = require('node:test')
const assert = require('node:assert/strict')
const fs = require('node:fs')
const ts = require('typescript')
const vm = require('node:vm')
const vue = require('vue')

const path = 'C:\\项目 @'
const files = ['src/a@b', '-b c']
const code = ts.transpileModule(fs.readFileSync('src/composables/useExplorer.ts', 'utf8'), {
  compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022 },
}).outputText

function harness(actions, confirm = true) {
  const calls = [], routes = []
  const store = vue.reactive({
    statusList: files.map(path => ({ path, status_code: 'unversioned' })),
    repositoryKind: 'svn', currentPath: path, operationBusy: false, isLoading: false,
    setOperationBusy(value) { this.operationBusy = value },
  })
  let wake
  const mocks = {
    vue: { ...vue, onUnmounted() {} },
    'vue-router': { useRouter: () => ({ push: route => routes.push(route) }) },
    'vue-i18n': { useI18n: () => ({ t: key => key }) },
    'element-plus/es/components/message-box/index': { ElMessageBox: { confirm: async () => {
      calls.push('confirm')
      if (!confirm) throw new Error('cancel')
    } } },
    'element-plus/es/components/message/index': { ElMessage: { success() {}, warning: msg => calls.push(msg), error: msg => calls.push(msg) } },
    '@tauri-apps/api/core': { invoke: async () => { const item = actions.shift(); if (item === 'invalid-selection') throw item; return item ?? null } },
    '@tauri-apps/api/event': { listen: async (_, callback) => { wake = callback } },
    '@/api/svn': {
      svnRevertPreview: async (_, file) => [{ path: file }],
      svnRevert: async (_, file, preview) => calls.push(['revert', ...file, preview[0].path]),
      svnAdd: async (_, files, filters) => calls.push(['add', ...files, ...filters]),
      svnCleanup: async target => calls.push(['cleanup', target]),
    },
    '@/stores/workspace': { useWorkspaceStore: () => store },
    './usePropertyTree': { propertyTree: { project: () => ({ expanded: new Set() }), open() {}, select: (_, file) => calls.push(['properties', file]) } },
    './useSettings': { useSettings: () => ({ settings: { gitignoreEnabled: true, filterRules: '*.tmp' } }) },
    './useWorkspace': { useWorkspace: () => ({
      refreshStatus: async () => true, refreshStatusAfterMutation: async () => calls.push('refresh'),
      loadWorkspace: async target => { store.currentPath = target; return true },
    }) },
  }
  const context = { exports: {}, require: name => { assert.ok(name in mocks, name); return mocks[name] } }
  vm.runInNewContext(code, context)
  return { start: context.exports.useExplorer(), routes, calls, store, wake: () => wake() }
}

test('Explorer routes preserve file lists, directory scope and root selection', async () => {
  const h = harness([
    { view: 'commit', path, files },
    { view: 'update', path, files },
    { view: 'commit', path, files: ['src'], directory: 'src' },
    { view: 'commit', path, files: [] },
    { view: 'diff', path, files: [files[0]] },
    { view: 'properties', path, files: [files[0]] },
  ])
  await h.start()
  assert.deepEqual(h.routes[0].query.files, files)
  assert.deepEqual(h.routes[1].query.targets, files)
  assert.equal(h.routes[1].query.finderWorkspace, path)
  assert.equal(h.routes[2].query.directory, 'src')
  assert.equal(h.routes[3].query.directory, '.')
  assert.equal(h.routes[4].query.path, files[0])
  assert.deepEqual(h.calls, [['properties', files[0]]])
})

test('Explorer waits for a busy window and restores each reviewed target only after confirmation', async () => {
  const queue = []
  const h = harness(queue)
  await h.start()
  h.store.operationBusy = true
  queue.push({ view: 'revert', path, files })
  h.wake()
  await vue.nextTick()
  assert.deepEqual(h.calls, [])
  h.store.operationBusy = false
  await new Promise(resolve => setImmediate(resolve))
  assert.deepEqual(h.calls, ['confirm', ...files.map(file => ['revert', file, file]), 'refresh'])
  assert.equal(h.store.operationBusy, false)
})

test('Explorer cancellation prevents mutations and add respects configured filters', async () => {
  for (const view of ['revert', 'add', 'cleanup']) {
    const h = harness([{ view, path, files: view === 'cleanup' ? [] : files }], false)
    await h.start()
    assert.deepEqual(h.calls, ['confirm'])
  }
  const h = harness([{ view: 'add', path, files }])
  await h.start()
  assert.deepEqual(h.calls, ['confirm', ['add', ...files, '*.tmp'], 'refresh'])
})

test('a rejected cross-workspace request does not discard the next command', async () => {
  const h = harness(['invalid-selection', { view: 'log', path, files: [files[0]] }])
  await h.start()
  assert.deepEqual(h.calls, ['settings.explorerSelection'])
  assert.deepEqual(h.routes[0].query.targets, [files[0]])
})
