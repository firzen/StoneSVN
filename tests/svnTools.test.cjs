const { test } = require('node:test')
const assert = require('node:assert/strict')
const fs = require('node:fs')
const ts = require('typescript')
const vm = require('node:vm')
const vue = require('vue')

function load(file, mocks, names = '', context = {}) {
  let source = fs.readFileSync(file, 'utf8')
  if (file.endsWith('.vue')) source = source.match(/<script setup lang="ts">([\s\S]*?)<\/script>/)[1]
  const js = ts.transpileModule(source + '\nObject.assign(exports, {' + names + '})', {
    compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2020 },
  }).outputText
  const exports = {}
  vm.runInNewContext(js, { exports, require: key => { assert.ok(key in mocks, key); return mocks[key] }, defineExpose() {}, ...context })
  return exports
}

async function branches(options = {}) {
  const calls = []
  const store = { currentPath: '/wc', recentWorkspaces: ['/wc/sub', '/other'], setOperationBusy(value) { this.operationBusy = value } }
  const actions = load('src/components/SvnBranches.vue', {
    vue, 'vue-i18n': { useI18n: () => ({ t: key => key }) },
    'vue-router': { useRouter: () => ({}) },
    'element-plus': { ElMessageBox: { confirm: async () => { if (options.cancel) throw 'cancel' } } },
    '@/stores/workspace': { useWorkspaceStore: () => store },
    '@/composables/useIncomingUpdates': { useIncomingUpdates: () => ({ invalidate() {} }) },
    '@/composables/useWorkspace': { useWorkspace: () => ({ refreshStatusAfterMutation: async () => true }) },
    '@/utils/svnInfoCache': { invalidateSvnInfoMetadata() {} },
    '@/utils/workspaceSnapshot': { invalidateWorkspaceSnapshot: path => calls.push(['invalidate', path]) },
    '@/api/svn': {
      svnInfo: async () => ({ url: 'https://host/svn/team/trunk', repository_root: 'https://host/svn' }),
      mergeDirectories: async (_, path) => { if (path.endsWith('/tags')) throw 'W160013'; return [] },
      svnCreateBranch: async (...args) => { calls.push(['copy', ...args]); return 'r9' },
      svnSwitch: async (...args) => { calls.push(['switch', ...args]); throw 'MERGE_DIRTY' },
    },
  }, 'open, address, mode, resetTarget, name, revision, message, alsoSwitch, valid, destination, submit, error, done')
  await actions.open('/wc')
  return { ...actions, calls, store }
}

test('successful copy survives a failed switch without duplicate commits', async () => {
  const a = await branches()
  a.mode.value = 'branch'
  await a.resetTarget()
  a.name.value = 'feature'
  a.message.value = 'create'
  a.revision.value = '7'
  a.alsoSwitch.value = true
  await a.submit()
  await a.submit()
  assert.deepEqual(a.calls, [
    ['copy', '/wc', 'https://host/svn/team/trunk', '^/team/branches/feature', 7, 'create'],
    ['switch', '/wc', 'https://host/svn/team/trunk', '^/team/branches/feature'],
    ['invalidate', '/wc'], ['invalidate', '/wc/sub'],
  ])
  assert.equal(a.done.value, 'svnTools.created')
  assert.equal(a.error.value, 'svnTools.MERGE_DIRTY')
  assert.equal(a.store.operationBusy, false)
})

test('missing tags folder allows HEAD copy and never switches', async () => {
  const a = await branches()
  a.mode.value = 'tag'
  await a.resetTarget()
  assert.equal(a.error.value, '')
  a.name.value = 'v1'
  a.message.value = 'tag'
  a.alsoSwitch.value = true
  await a.submit()
  assert.deepEqual(a.calls, [['copy', '/wc', 'https://host/svn/team/trunk', '^/team/tags/v1', undefined, 'tag']])
})

test('switch validates repository URLs and respects cancellation', async () => {
  const a = await branches({ cancel: true })
  for (const path of ['https://host/svn2/x', '^/../other', 'https://host/svn/%2E%2E/x']) {
    a.address.value = path
    assert.equal(a.valid.value, false)
  }
  a.address.value = 'https://host/svn/team/a%20b'
  assert.equal(a.destination.value, '^/team/a b')
  await a.submit()
  assert.deepEqual(a.calls, [])
})

test('binary comparison preserves the pegged URL and sends only references to Rust', async () => {
  const api = load('src/api/externalDiff.ts', {
    '@tauri-apps/api/core': {}, './connection': { invokeWithConnectionPrompt: (name, args) => [name, args] },
  })
  const file = 'https://host/svn/a%20b@2.png@17'
  const [command, args] = await api.openSvnBinaryDiff({ diffTool: 'custom' }, '/wc',
    { path: 'local.png', source_path: file, compare_old: 10, compare_new: 17 })
  assert.equal(command, 'open_svn_binary_diff')
  assert.equal(args.filename, 'a b@2.png')
  assert.deepEqual({ ...args.comparison }, { workspace: '/wc', file, oldRev: 10, newRev: 17 })
  assert.equal('original' in args, false)
})

test('blame ignores stale reads and follows a pegged file to the selected revision', async () => {
  const file = 'https://host/svn/team/file.txt@7'
  const row = { author: 'developer_longname', revision: 3, line: 'hello' }
  let resolve, timer, route, logArgs
  const a = load('src/components/BlameButton.vue', {
    vue: { ...vue, onBeforeUnmount() {}, onMounted() {} },
    '@/utils/sourceLanguage': load('src/utils/sourceLanguage.ts', {}),
    'vue-i18n': { useI18n: () => ({ t: key => key }) },
    'vue-router': { useRouter: () => ({ push: value => { route = value } }) },
    '@/stores/workspace': { useWorkspaceStore: () => ({ currentPath: '/wc' }) },
    '@/api/svn': {
      svnBlame: (...args) => {
        assert.deepEqual(args, ['/wc', file, 7])
        return new Promise(done => { resolve = done })
      },
      svnLog: async (...args) => { logArgs = args; return [{ message: 'before rename' }] },
    },
    './VirtualViewport.vue': {},
  }, 'open, cancel, rows, hover, messages, inspect', {
    defineProps: () => ({ file, revision: 7 }), defineEmits: () => () => {},
    setTimeout: callback => { timer = callback }, clearTimeout() {},
  })
  const first = a.open()
  a.cancel()
  resolve([row])
  await first
  assert.equal(a.rows.value.length, 0)
  const second = a.open()
  resolve([row])
  await second
  a.hover(row)
  await timer()
  assert.equal(logArgs.at(-1), '^/')
  assert.equal(a.messages.value[3], 'before rename')
  a.inspect(row)
  assert.equal(route.name, 'diff')
  assert.deepEqual({ ...route.query }, { path: file, revision: '3' })
})
