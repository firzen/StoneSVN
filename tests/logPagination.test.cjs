const { test } = require('node:test')
const assert = require('node:assert/strict')
const fs = require('node:fs')
const ts = require('typescript')
const vm = require('node:vm')
const vue = require('vue')

function harness(fetch, { save, open, propertyDetails, exportRevision, messages, live = false, lifecycle = {} } = {}) {
  const calls = [], routes = [], menus = []
  const route = vue.reactive({ name: 'log', query: {} })
  const paths = { exports: {} }
  vm.runInNewContext(ts.transpileModule(fs.readFileSync('src/utils/workspacePath.ts', 'utf8'), { compilerOptions: { module: ts.ModuleKind.CommonJS } }).outputText, paths)
  const store = vue.reactive({
    currentPath: '/wc',
    setError(error) { this.error = error },
    setOperationBusy(busy) { this.operationBusy = busy },
  })
  const mocks = {
    '@/composables/useRowMenu': { useRowMenu: () => ({ clear() {}, open: (_event, row) => menus.push(row.revision) }) },
    '@/utils/diffSession': { saveDiffSession() {}, clearDiffSession() {} },
    '@/components/TimelineMerge.vue': {},
    '@/components/SvnOperationProgress.vue': {},
    '@/composables/useSvnOperation': {
      useSvnOperation: () => ({ run: work => work({ operationId: 'export-test' }) }),
      operationCancelled: error => error === 'STONE_SVN_OPERATION_CANCELLED',
    },
    '@/utils/workspacePath': paths.exports,
    '@/utils/revision': require('./helpers/revision.cjs'),
    vue: { ...vue, watch: live ? vue.watch : () => {}, onActivated(fn) { lifecycle.activate = fn }, onDeactivated(fn) { lifecycle.deactivate = fn }, onUnmounted() {} },
    '@/stores/workspace': { useWorkspaceStore: () => store },
    '@/api/svn': {
      svnLog: async (...args) => { calls.push(args); return fetch(...args) },
      svnExportRevision: exportRevision,
      svnPropertyDetails: propertyDetails,
    },
    '@tauri-apps/plugin-dialog': { save, open },
    'element-plus': { ElMessage: messages },
    'vue-i18n': { useI18n: () => ({ t: key => key, locale: vue.ref('en-US') }) },
    '@/composables/useWorkspace': { useWorkspace: () => ({}) },
    'vue-router': { useRoute: () => route, useRouter: () => ({ push: next => routes.push(next) }) },
  }
  const script = fs.readFileSync('src/views/LogView.vue', 'utf8').match(/<script setup lang="ts">([\s\S]*?)<\/script>/)[1]
  const context = { exports: {}, AbortController, defineExpose(value) { lifecycle.exposed = value }, sessionStorage: { getItem() {}, removeItem() {} }, require: name => { assert.ok(name in mocks, name); return mocks[name] } }
  const code = ts.transpileModule(script + '\nexports.state = { detailOffset, showDetails, cancelLogQuery, logTable, reloadLogs, loadMore, recordScroll, checkViewport, logs, hasMore, loading, filters, selectedLog, detailFiles, exportRevision, exporting, canExportRevision, logTarget, pathInput, applyPath, browseFile, openFileDiff, clearTarget, toggleRevision, selection, offPage, clearSelection, clickRevision, clickDetails, openRevisionMenu };', { compilerOptions: { module: ts.ModuleKind.CommonJS } }).outputText
  vm.runInNewContext(code, context)
  return { ...context.exports.state, calls, store, routes, route, menus }
}
const entries = Array.from({ length: 50 }, (_, index) => ({
  revision: 300 - index * 2, author: index % 2 ? 'alice' : 'bob', message: 'change', date: '', changed_paths: [],
}))
const query = (_path, limit, cursor, _end, _keyword, author) => entries
  .filter(entry => (cursor === undefined || entry.revision <= cursor) && (!author || entry.author === author)).slice(0, limit)

test('scroll batches append without gaps and reuse cached results', async () => {
  const h = harness(query)
  await h.reloadLogs()
  assert.equal(h.logs.value.length, 20)
  assert.equal(h.hasMore.value, true)
  assert.equal(h.calls[0][1], 21)
  const first = Array.from(h.logs.value, entry => entry.revision)
  await h.loadMore()
  const second = Array.from(h.logs.value, entry => entry.revision)
  assert.equal(h.calls[1][2], first.at(-1) - 1)
  assert.deepEqual(second, entries.slice(0, 40).map(row => row.revision))
  await h.loadMore()
  assert.equal(h.logs.value.length, 50)
  await h.loadMore()
  assert.equal(h.hasMore.value, false)
  await h.reloadLogs()
  assert.deepEqual(Array.from(h.logs.value, entry => entry.revision), first)
  assert.equal(h.calls.length, 3)
})

test('only a fresh query returns to the top', async () => {
  const h = harness(query)
  const positions = []
  h.logTable.value = { setScrollTop(top) { positions.push(top) } }
  await h.reloadLogs()
  await h.loadMore()
  await h.reloadLogs()
  assert.deepEqual(positions, [0, 0])
  assert.equal(h.calls.length, 2)
})

test('filtered results remain bounded and a filter reload resets the page cursor', async () => {
  const h = harness(query)
  await h.reloadLogs()
  await h.loadMore()
  h.filters.author = 'alice'
  await h.reloadLogs(true, true)
  assert.equal(h.logs.value.length, 20)
  assert.ok(h.logs.value.every(entry => entry.author === 'alice'))
  assert.equal(h.calls.at(-1)[1], 21)
  assert.equal(h.calls.at(-1)[2], undefined)
  await h.loadMore()
  assert.equal(h.logs.value.length, 25)
  assert.equal(h.hasMore.value, false)
})

test('empty and exact-size pages do not offer another page', async () => {
  for (const count of [0, 20]) {
    const h = harness(() => entries.slice(0, count))
    await h.reloadLogs()
    assert.equal(h.logs.value.length, count)
    assert.equal(h.hasMore.value, false)
  }
})

test('late response from a superseded query cannot replace the new page', async () => {
  let finish
  const h = harness((_path, _limit, _cursor, _end, keyword) => keyword === 'new'
    ? [entries[1]] : new Promise(resolve => { finish = resolve }))
  const old = h.reloadLogs()
  h.filters.keyword = 'new'
  await h.reloadLogs(true, true)
  assert.equal(h.calls[0][9].signal.aborted, true)
  finish([entries[0]])
  await old
  assert.equal(h.logs.value[0].revision, entries[1].revision)
  assert.equal(h.loading.value, false)
})

test('revision export uses the existing save dialog, guards repeated clicks, and skips deletion-only revisions', async () => {
  const exported = []
  const messages = []
  let chooseDestination
  const h = harness(query, {
    save: options => {
      assert.equal(options.defaultPath, 'wc-r42')
      return new Promise(resolve => { chooseDestination = resolve })
    },
    exportRevision: async (...args) => { exported.push(args) },
    messages: { success: message => messages.push(message) },
  })
  h.selectedLog.value = { revision: 42, changed_paths: [{ action: 'D', path: '/deleted' }] }
  assert.equal(h.canExportRevision.value, false)
  await h.exportRevision()
  h.selectedLog.value.changed_paths.push({ action: 'M', path: '/changed' })
  const firstExport = h.exportRevision()
  assert.equal(h.exporting.value, true)
  assert.equal(h.store.operationBusy, true)
  await h.exportRevision()
  chooseDestination('/exports/r42')
  await firstExport
  assert.deepEqual(exported, [['/wc', 42, '/exports/r42', { operationId: 'export-test' }]])
  assert.deepEqual(messages, ['properties.exported'])
  assert.equal(h.exporting.value, false)
  assert.equal(h.store.operationBusy, false)
})

test('timeline scopes pages and comparisons to a file, and clears the path for project history', async () => {
  const h = harness(query)
  h.route.query = { workspace: '/wc', path: '目录/a@b.txt', kind: 'file' }
  h.filters.author = 'alice'
  await h.reloadLogs()
  await h.loadMore()
  assert.equal(h.calls[1][8], '目录/a@b.txt')
  assert.equal(h.calls[1][5], 'alice')
  assert.equal(h.calls[1][2], entries[39].revision - 1)
  h.openFileDiff(h.logs.value[20])
  assert.equal(h.routes[0].query.path, '目录/a@b.txt')
  assert.equal(h.routes[0].query.revision, String(entries[41].revision))
  h.route.query = { workspace: '/wc', path: '目录', kind: 'dir' }
  h.openFileDiff(h.logs.value[0])
  assert.equal(h.routes.length, 1)
  h.clearTarget()
  assert.equal(h.routes[1].name, 'log')
  assert.equal(h.routes[1].query, undefined)
  h.route.query.workspace = '/other'
  assert.equal(h.logTarget.value, undefined)
})

test('timeline rejects outside paths and drops stale file results', async () => {
  const pending = new Map(), warnings = []
  const h = harness((...args) => new Promise(resolve => pending.set(args[8], resolve)), { messages: { warning: e => warnings.push(e) } })
  h.route.query = { path: 'a.php', kind: 'file' }
  const first = h.reloadLogs()
  h.route.query.path = 'b.php'
  const second = h.reloadLogs(false, true)
  pending.get('b.php')([entries[1]]); await second
  pending.get('a.php')([entries[0]]); await first
  assert.equal(h.logs.value[0].revision, entries[1].revision)
  for (const input of ['/other/a.php', '../outside.php']) {
    h.pathInput.value = input
    await h.applyPath()
    assert.equal(h.pathInput.value, 'b.php')
  }
  assert.equal(warnings.length, 2)
  assert.equal(h.calls.length, 2)
})

test('Git file timeline keeps SHA cursors and revision navigation', async () => {
  const rows = entries.map((row, i) => ({ ...row, revision: String(i).padStart(40, 'a') }))
  const h = harness((_wc, limit, cursor) => rows.slice(cursor ? 20 : 0).slice(0, limit))
  h.store.repositoryKind = 'git'
  h.route.query = { path: 'a.txt', kind: 'file' }
  await h.reloadLogs()
  await h.loadMore()
  assert.equal(h.calls[1][2], rows[19].revision)
  h.openFileDiff(h.logs.value[20])
  assert.equal(h.routes[0].query.revision, rows[20].revision)
})

test('detail paths shorten only an exact workspace prefix shared by every file', () => {
  const h = harness(query)
  h.store.repositoryKind = 'svn'
  h.store.svnInfo = { url: 'https://example.test/repo/branches/a%20b', repository_root: 'https://example.test/repo' }
  const path = '/branches/a b/scripts/中文@file.sh'
  h.selectedLog.value = { changed_paths: [{ path }] }
  assert.equal(h.detailFiles.value[0].directory, 'scripts/')
  assert.equal(h.detailFiles.value[0].name, '中文@file.sh')
  assert.equal(h.detailFiles.value[0].row.path, path)
  h.selectedLog.value.changed_paths.push({ path: '/branches/a b2/scripts/中文@file.sh' })
  assert.equal(h.detailFiles.value[0].directory, '/branches/a b/scripts/')
  assert.equal(h.detailFiles.value[1].directory, '/branches/a b2/scripts/')
  h.selectedLog.value = { changed_paths: [{ path: '/branches/other/file.sh' }] }
  assert.equal(h.detailFiles.value[0].directory, '/branches/other/')
})

test('cancelled revision export releases the workspace and keeps the selected revision', async () => {
  const messages = []
  const h = harness(query, {
    save: async () => '/exports/r42',
    exportRevision: async () => { throw 'STONE_SVN_OPERATION_CANCELLED' },
    messages: { info: key => messages.push(key) },
  })
  h.selectedLog.value = { revision: 42, changed_paths: [{ action: 'M', path: '/changed' }] }
  await h.exportRevision()
  assert.deepEqual(messages, ['svnProgress.cancelled'])
  assert.equal(h.selectedLog.value.revision, 42)
  assert.equal(h.exporting.value, false)
  assert.equal(h.store.operationBusy, false)
})

test('a hidden timeline postpones workspace reads until returning to the route', async () => {
  const scope = vue.effectScope()
  const h = scope.run(() => harness(query, { live: true }))
  await vue.nextTick()
  assert.equal(h.calls.length, 1)
  h.route.name = 'properties'
  await vue.nextTick()
  h.store.currentPath = '/other'
  await vue.nextTick()
  assert.equal(h.calls.length, 1)
  h.route.name = 'log'
  await vue.nextTick()
  assert.equal(h.calls.length, 2)
  assert.equal(h.calls[1][0], '/other')
  scope.stop()
})

test('timeline file picker restores the active scope on invalid selections and ignores stale failures', async () => {
  const messages = []
  let rejectLookup
  const h = harness(query, {
    open: async () => '/other/file.txt',
    propertyDetails: () => new Promise((_, reject) => { rejectLookup = reject }),
    messages: { warning: key => messages.push(key), error: text => messages.push(text) },
  })
  await h.browseFile()
  assert.equal(h.pathInput.value, '')
  h.route.query = { workspace: '/wc', path: 'src', kind: 'dir' }
  await h.browseFile()
  assert.equal(h.pathInput.value, 'src')
  h.pathInput.value = 'missing'
  const first = h.applyPath()
  rejectLookup('not found')
  await first
  assert.equal(h.pathInput.value, 'src')
  h.pathInput.value = 'old'
  const next = h.applyPath()
  h.pathInput.value = 'new'
  rejectLookup('late')
  await next
  assert.equal(h.pathInput.value, 'new')
  assert.deepEqual(messages, ['diff.fileOutsideWorkspace', 'diff.fileOutsideWorkspace', 'not found'])
  assert.equal(h.routes.length, 0)
})

test('shift selection follows displayed order and survives appends', async () => {
  const h = harness(query)
  await h.reloadLogs()
  const rows = [h.logs.value[2], h.logs.value[0], h.logs.value[3], h.logs.value[1]]
  h.logTable.value = { store: { states: { data: { value: rows } } }, setScrollTop() {} }
  h.toggleRevision(rows[0], false)
  h.toggleRevision(rows[2], true)
  assert.deepEqual([...h.selection.value], rows.slice(0, 3).map(row => row.revision))
  await h.loadMore()
  assert.equal(h.offPage.value, 0)
  assert.equal(h.selection.value.size, 3)
  h.clearSelection()
  assert.equal(h.selection.value.size, 0)
})

test('auto-fill keeps loading while the viewport is empty and stops at the last revision', async () => {
  const h = harness(query)
  const area = { clientHeight: 1500, scrollTop: 0, get scrollHeight() { return Math.max(this.clientHeight, h.logs.value.length * 30) } }
  h.logTable.value = { $el: { querySelector: () => area }, setScrollTop() {} }
  await h.reloadLogs()
  await new Promise(resolve => setImmediate(resolve))
  assert.equal(h.logs.value.length, 50)
  assert.equal(h.calls.length, 3)
})

test('scrolling loads once near the bottom and failed appends require manual retry', async () => {
  let fail = true
  const h = harness((...args) => {
    if (args[2] && fail) throw Error('offline')
    return query(...args)
  })
  const area = { clientHeight: 400, scrollHeight: 900, scrollTop: 0 }
  h.logTable.value = { $el: { querySelector: () => area }, setScrollTop() {} }
  await h.reloadLogs()
  h.recordScroll({ scrollTop: area.scrollTop = 100 })
  assert.equal(h.calls.length, 1)
  h.recordScroll({ scrollTop: area.scrollTop = 450 })
  h.recordScroll({ scrollTop: area.scrollTop = 500 })
  await new Promise(resolve => setImmediate(resolve))
  h.checkViewport()
  assert.equal(h.calls.length, 2)
  assert.equal(h.logs.value.length, 20)
  fail = false
  area.scrollHeight = 1600
  await h.loadMore()
  assert.equal(h.logs.value.length, 40)
})

test('a repeating cursor response cannot trigger endless auto-fill', async () => {
  const h = harness(() => entries.slice(0, 21))
  await h.reloadLogs()
  await h.loadMore()
  assert.equal(h.logs.value.length, 20)
  assert.equal(h.hasMore.value, false)
})

test('Command and Control clicks toggle revisions without opening details', async () => {
  const h = harness(query)
  await h.reloadLogs()
  h.clickDetails(entries[0], { metaKey: true })
  h.clickRevision(entries[1], undefined, { ctrlKey: true })
  assert.deepEqual([...h.selection.value], [300, 298])
  assert.ok(!h.selectedLog.value)
  h.clickDetails(entries[0], { metaKey: true })
  assert.deepEqual([...h.selection.value], [298])
  h.store.operationBusy = true
  h.clickRevision(entries[2], undefined, { metaKey: true })
  assert.deepEqual([...h.selection.value], [298])
})

test('right-click preserves a selected comparison pair and replaces it for an unrelated row', async () => {
  const h = harness(query)
  await h.reloadLogs()
  h.toggleRevision(entries[0], false)
  h.toggleRevision(entries[1], false)
  let prevented = 0
  const event = { preventDefault() { prevented++ } }
  h.openRevisionMenu(entries[0], undefined, event)
  assert.deepEqual([...h.selection.value], [300, 298])
  h.openRevisionMenu(entries[2], undefined, event)
  assert.deepEqual([...h.selection.value], [296])
  assert.deepEqual(h.menus, [300, 296])
  assert.equal(prevented, 2)
})


test('Timeline activation and exposed refresh bypass cached HEAD results', async () => {
  const lifecycle = {}
  let head = 300
  const h = harness(() => [{ ...entries[0], revision: head }], { lifecycle })
  await h.reloadLogs()
  lifecycle.activate() // Initial activation shares the initial query.
  assert.equal(h.calls.length, 1)
  head = 302
  lifecycle.activate()
  await new Promise(setImmediate)
  assert.equal(h.logs.value[0].revision, 302)
  head = 304
  await lifecycle.exposed.refresh()
  assert.equal(h.logs.value[0].revision, 304)
  assert.equal(h.calls.length, 3)
})

test('cancelling a timeline read ignores late rows and lets the next search complete', async () => {
  let finish
  const h = harness(() => new Promise(resolve => { finish = resolve }))
  const first = h.reloadLogs()
  h.cancelLogQuery()
  assert.equal(h.calls[0][9].signal.aborted, true)
  assert.equal(h.loading.value, false)
  finish(entries)
  await first
  assert.equal(h.logs.value.length, 0)
  const next = h.reloadLogs()
  finish([entries[1]])
  await next
  assert.equal(h.logs.value.length, 1)
})

test('large revision dialogs page only the visible rows while retaining every diff and export path', () => {
  const h = harness(query)
  const paths = Array.from({ length: 10001 }, (_, i) => ({ path: '/dir/' + i, action: 'M' }))
  h.showDetails({ revision: 111, changed_paths: paths })
  assert.equal(h.detailFiles.value.length, 100)
  h.detailOffset.value = 10000
  assert.equal(h.detailFiles.value[0].name, '10000')
  assert.equal(h.selectedLog.value.changed_paths.length, 10001)
  h.showDetails({ revision: 112, changed_paths: paths.slice(0, 1) })
  assert.equal(h.detailFiles.value[0].name, '0')
})
