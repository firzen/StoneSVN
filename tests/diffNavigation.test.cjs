const { test } = require('node:test')
const assert = require('node:assert/strict')
const fs = require('node:fs')
const ts = require('typescript')
const vm = require('node:vm')
const vue = require('vue')

function harness(source, previous, query = { path: 'file.txt' }, list = { source, files: ['file.txt'] }) {
  const callbacks = [], unmounts = [], listeners = new Map(), calls = []
  const data = new Map([
    ['orca_diff_files', JSON.stringify(list)],
    ['orca_commit_form', JSON.stringify({ workspace: '/wc', scope: 'directory', commitMessage: 'draft', selectedFiles: ['file.txt'] })],
  ])
  const previews = []
  const route = vue.reactive({ query, fullPath: JSON.stringify(query) })
  const router = { options: { history: { state: { back: previous } } },
    resolve: path => typeof path === 'string' ? { name: path.startsWith('/commit') ? 'commit' : 'log' } : { fullPath: JSON.stringify(path.query) },
    back: () => calls.push('back'), replace: target => {
      calls.push(target)
      if (target.query && !target.name) {
        route.query = target.query
        route.fullPath = JSON.stringify(target.query)
      }
    },
  }
  const mocks = {
    '@/utils/diffSession': { saveDiffSession() {}, clearDiffSession: () => data.delete('orca_diff_files'), readDiffSession: () => list },
    '@/utils/revision': require('./helpers/revision.cjs'),
    vue: { ...vue, onMounted: fn => callbacks.push(fn), onBeforeUnmount: fn => unmounts.push(fn) },
    'vue-router': { useRoute: () => route, useRouter: () => router, onBeforeRouteLeave() {} },
    'vue-i18n': { useI18n: () => ({ t: key => key }) },
    '@tauri-apps/plugin-dialog': {},
    'element-plus/es/components/message/index': { ElMessage: { warning() {}, error() {} } },
    '@/composables/useSettings': { useSettings: () => ({ settings: { diffTool: 'builtin', diffSidebarWidth: 240 } }) },
    '@/api/externalDiff': {},
    '@/api/svn': {
      svnComparisonPaths: async () => ['file.txt','other.txt'].map(target => ({ target, status: 'modified' })),
      svnFilePreview: async (...args) => { previews.push(args.slice(0, 4)); return { diff: '' } } },
    '@/stores/workspace': { useWorkspaceStore: () => ({ currentPath: '/wc', statusList: [] }) },
    '@/utils/workspacePath': { toWorkspaceRelativePath: path => path },
  }
  const scope = vue.effectScope()
  const context = { AbortController, setTimeout, clearTimeout, exports: {}, sessionStorage: { setItem: (key, value) => data.set(key, value), getItem: key => data.get(key) ?? null, removeItem: key => data.delete(key) },
    window: { addEventListener: (key, fn) => listeners.set(key, fn), removeEventListener: (key, fn) => { if (listeners.get(key) === fn) listeners.delete(key) } },
    require: name => { assert.ok(name in mocks, name); return mocks[name] },
  }
  const script = fs.readFileSync('src/views/DiffView.vue', 'utf8').match(/<script setup lang="ts">([\s\S]*?)<\/script>/)[1]
  scope.run(() => vm.runInNewContext(ts.transpileModule(script + '\nexports.ui = { oldRev, applyComparison, switchToFile, diffType, handleDiffTypeChange }', { compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2020 } }).outputText, context))
  callbacks.forEach(fn => fn())
  return { ui: context.exports.ui, calls, previews, data, listeners, stop() { unmounts.forEach(fn => fn()); scope.stop() },
    key(options = {}) { const event = { key: 'Escape', preventDefault() { this.defaultPrevented = true }, ...options }; listeners.get('keydown')?.(event); return event },
  }
}

test('Escape returns to the previous commit entry and preserves its draft', () => {
  const h = harness('commit', '/commit?directory=directory')
  assert.equal(h.key().defaultPrevented, true)
  assert.deepEqual(h.calls, ['back'])
  assert.ok(h.data.has('orca_commit_form'))
  assert.equal(h.data.has('orca_diff_files'), false)
  h.stop()
  assert.equal(h.listeners.size, 0)
})

test('commit comparison without commit history explicitly restores the scoped commit page', () => {
  for (const previous of [null, '/log']) {
    const h = harness('commit', previous)
    h.key()
    assert.deepEqual(JSON.parse(JSON.stringify(h.calls)), [{ name: 'commit', query: { directory: 'directory' } }])
    assert.ok(h.data.has('orca_commit_form'))
    h.stop()
  }
})

test('other origins use history, direct entry falls back to workspace, and handled Escape does not navigate', () => {
  const h = harness('log', '/log')
  for (const event of [{ defaultPrevented: true }, { isComposing: true }, { repeat: true }, { key: 'Enter' }]) h.key(event)
  assert.deepEqual(h.calls, [])
  h.key()
  assert.deepEqual(h.calls, ['back'])
  h.stop()
  const direct = harness(null, null)
  direct.key()
  assert.deepEqual(JSON.parse(JSON.stringify(direct.calls)), [{ name: 'workspace' }])
  direct.stop()
})


test('update comparison loads both exact revisions against the pegged repository target', () => {
  const h = harness(null, '/update', { path: 'deleted.txt', target: 'file:///repo/deleted.txt@3', oldRev: '3', newRev: '8' })
  assert.deepEqual(h.previews, [['/wc', 'file:///repo/deleted.txt@3', 3, 8]])
  h.key()
  assert.deepEqual(h.calls, ['back'])
  h.stop()
})

test('applying a revision range replaces the file list and working mode reloads each local file', async () => {
  const h = harness('log', '/log', { path: 'file.txt', oldRev: '11', newRev: '42' }, {
    source: 'log', scope: '.', files: ['file.txt'], entries: [{ target: 'file.txt', status: 'modified' }],
  })
  h.ui.oldRev.value = '20'
  await h.ui.applyComparison()
  await vue.nextTick()
  h.ui.switchToFile(1)
  await vue.nextTick()
  await new Promise(resolve => setTimeout(resolve, 120))
  assert.deepEqual(h.previews.at(-1), ['/wc', 'other.txt', 20, 42])
  h.ui.diffType.value = 'working'
  h.ui.handleDiffTypeChange()
  await vue.nextTick()
  await new Promise(resolve => setTimeout(resolve, 120))
  assert.deepEqual(h.previews.at(-1), ['/wc', 'other.txt', undefined, undefined])
  h.ui.switchToFile(0)
  await vue.nextTick()
  await new Promise(resolve => setTimeout(resolve, 120))
  assert.deepEqual(h.previews.at(-1), ['/wc', 'file.txt', undefined, undefined])
  h.stop()
})

test('large comparisons never stringify into session storage and quota failures keep navigation available', () => {
  const storage = new Map()
  let writes = 0
  const ctx = { exports: {}, sessionStorage: {
    getItem: key => storage.get(key), removeItem: key => storage.delete(key),
    setItem() { writes++; throw new Error('QuotaExceededError') },
  } }
  vm.runInNewContext(ts.transpileModule(fs.readFileSync('src/utils/diffSession.ts', 'utf8'), {
    compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2020 },
  }).outputText, ctx)
  const { saveDiffSession, readDiffSession, clearDiffSession } = ctx.exports
  const files = Array.from({ length: 20000 }, (_, i) => 'https://example.org/' + 'directory/'.repeat(15) + i)
  saveDiffSession({ files, source: 'log' })
  assert.equal(writes, 0)
  assert.equal(readDiffSession().files, files)
  saveDiffSession({ files: ['one'], source: 'commit' })
  assert.equal(writes, 1)
  assert.equal(readDiffSession().files[0], 'one')
  clearDiffSession()
  assert.equal(readDiffSession(), undefined)
})

test('rapid navigation skips intermediate files and loads the final selection', async () => {
  const h = harness('log', '/log', { path: 'a' }, { source: 'log', files: ['a', 'b', 'c'] })
  h.ui.switchToFile(1)
  await vue.nextTick()
  h.ui.switchToFile(2)
  await vue.nextTick()
  await new Promise(resolve => setTimeout(resolve, 125))
  assert.deepEqual(h.previews.map(args => args[1]), ['a', 'c'])
  h.stop()
})

test('restoring a shell comparison preserves the original file restriction', () => {
  const h = harness('commit', null)
  const shell = { finder: '1', finderWorkspace: '/wc', files: ['file.txt'], request: '3' }
  h.data.set('orca_commit_form', JSON.stringify({ workspace: '/wc', scope: '', shell }))
  h.key()
  assert.deepEqual(JSON.parse(JSON.stringify(h.calls)), [{ name: 'commit', query: shell }])
  h.stop()
})
