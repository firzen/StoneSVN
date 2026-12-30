const { test } = require('node:test')
const assert = require('node:assert/strict')
const fs = require('node:fs')
const ts = require('typescript')
const vm = require('node:vm')
const vue = require('vue')

function harness(entries, options = {}) {
  const treeContext = { exports: {} }
  vm.runInNewContext(ts.transpileModule(fs.readFileSync('src/utils/changeTree.ts', 'utf8'), {
    compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2020 },
  }).outputText, treeContext)
  const commits = [], opened = [], deletions = []
  const routes = [], reverts = [], previews = [], confirmations = []
  let refreshes = 0
  const store = vue.reactive({ currentPath: '/wc', repositoryKind: options.kind || 'svn', gitState: options.gitState || null, statusList: entries, commitDrafts: {}, statusIsStale: false,
    operationBusy: false, setOperationBusy(value) { this.operationBusy = value } })
  const mocks = {
    '@/components/OperationScope.vue': {},
    '@/utils/diffSession': { saveDiffSession() {}, clearDiffSession() {} },
    '@/utils/revision': require('./helpers/revision.cjs'),
    vue: { ...vue, getCurrentInstance() {}, onMounted(fn) { options.onMount?.(fn) }, onBeforeUnmount() {} },
    'vue-router': { useRouter: () => ({ push(route) { routes.push(route) }, replace() {} }), useRoute: () => ({ query: options.query || {} }), onBeforeRouteLeave() {} },
    'element-plus/es/components/message-box/index': { ElMessageBox: { confirm: async (...args) => {
      confirmations.push(args)
      if (options.cancel) throw 'cancel'
    } } },
    '@/components/RevertImpactTree.vue': { default: { render() {} } },
    'vue-i18n': { useI18n: () => ({ t: key => key, locale: vue.ref('en-US') }) },
    '@/stores/workspace': { useWorkspaceStore: () => store },
    '@/composables/useSvnOperation': { useSvnOperation: () => ({ run: work => work(undefined), state: {} }), operationCancelled: error => String(error) === 'STONE_SVN_OPERATION_CANCELLED' },
    '@/api/svn': {
      svnLog: options.svnLog,
      openWorkspaceFile: async (...args) => { opened.push(args); if (options.openError) throw options.openError },
      svnDelete: async (...args) => { deletions.push(['svn', ...args]); return { success: !options.deleteError, error: 'delete failed', output: '' } },
      deleteUnversioned: async (...args) => { deletions.push(['disk', ...args]); return { success: true, output: '' } },
      svnCommit: async (...args) => { commits.push(args); if (options.commitError) throw options.commitError; return { success: options.commitSuccess ?? false, output: 'done' } },
      svnRevertPreview: async (...args) => { previews.push(args); return entries },
      svnRevert: async (...args) => { reverts.push(args); return { success: true, output: 'reverted' } },
    },
    '@/composables/useSvnStatus': {},
    '@/composables/useWorkspace': { useWorkspace: () => ({ refreshStatus: async () => { refreshes++; return options.refresh ? options.refresh(store) : true }, refreshStatusAfterMutation: async () => { refreshes++ } }) },
    '@/composables/useSettings': { useSettings: () => ({ settings: { gitignoreEnabled: false } }) },
    '@/utils/changeTree': treeContext.exports,
  }
  const script = fs.readFileSync('src/views/CommitView.vue', 'utf8').match(/<script setup lang="ts">([\s\S]*?)<\/script>/)[1]
  const context = { exports: {}, AbortController, Element: class {}, sessionStorage: { setItem() {}, getItem() {}, removeItem() {} }, setTimeout: options.setTimeout || (() => {}), clearTimeout: options.clearTimeout || (() => {}), require: name => { assert.ok(name in mocks, name); return mocks[name] } }
  vm.runInNewContext(ts.transpileModule(script + '\nexports.actions = { toggleAll, allChangedFiles, showStatusVerification, statusVerificationFailed, deleteSelectedFiles, deleteTargets, fullTree, selectedFiles, isChecked, isPartial, toggleSubtree, toggleNode, toggleSelection, collapsedPaths, flatRows, searchQuery, commitMessage, doCommit, revertFile, viewTimeline, handleRowDoubleClick, loading, output, loadRecentMessages, recentMessages, useRecentMessage, formatFileSize, exactFileSize };', {
    compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2020 },
  }).outputText, context)
  return { ...context.exports.actions, store, deletions, commits, opened, routes, reverts, previews, confirmations, refreshes: () => refreshes }
}
const entry = (path, status_code = 'modified', prop_status = 'none') => ({ path, status_code, prop_status })

test('file sizes distinguish empty files from unavailable sizes and retain exact bytes', () => {
  const { formatFileSize, exactFileSize } = harness([])
  assert.equal(formatFileSize(undefined), '—')
  assert.equal(formatFileSize(0), '0 B')
  assert.equal(formatFileSize(1536), '1.5 KiB')
  assert.equal(exactFileSize(1536), '1,536 B')
})

test('revert previews and confirms the target, then refreshes; cancellation and unversioned files do not mutate', async () => {
  const file = entry('a.txt')
  const h = harness([file])
  await h.revertFile(file)
  assert.equal(h.confirmations.length, 1)
  assert.deepEqual(Array.from(h.previews[0]), ['/wc', 'a.txt'])
  assert.equal(h.reverts[0][0], '/wc')
  assert.deepEqual(Array.from(h.reverts[0][1]), ['a.txt'])
  assert.equal(h.reverts[0][2][0], file)
  assert.equal(h.refreshes(), 1)
  assert.equal(h.store.operationBusy, false)
  assert.equal(h.loading.value, false)
  const cancelled = harness([file], { cancel: true })
  await cancelled.revertFile(file)
  assert.equal(cancelled.reverts.length, 0)
  assert.equal(cancelled.store.operationBusy, false)
  const unversioned = harness([entry('new.txt', 'unversioned')])
  await unversioned.revertFile(unversioned.store.statusList[0])
  assert.equal(unversioned.previews.length, 0)
})

test('double-click opens file diff and timeline opens history, excluding directory and unversioned history', () => {
  const h = harness([entry('a.txt'), entry('dir/b.txt'), entry('new.txt', 'unversioned')])
  const node = path => h.flatRows.value.find(row => row.node.path === path).node
  h.handleRowDoubleClick({ target: null }, node('a.txt'))
  assert.equal(h.routes[0].name, 'diff')
  assert.equal(h.routes[0].query.path, 'a.txt')
  h.handleRowDoubleClick({ target: null }, node('dir'))
  assert.equal(h.routes.length, 1)
  h.viewTimeline(node('a.txt'))
  assert.equal(h.routes[1].name, 'log')
  assert.equal(h.routes[1].query.path, 'a.txt')
  h.viewTimeline(node('new.txt'))
  h.viewTimeline(node('dir'))
  h.store.setOperationBusy(true)
  h.handleRowDoubleClick({ target: null }, node('a.txt'))
  assert.equal(h.routes.length, 2)
})

test('a directory checkbox changes only its own selection and preserves child selections', () => {
  const h = harness([entry('dir', 'normal', 'modified'), entry('dir/a.txt'), entry('dir/nested/b.txt'), entry('other.txt')])
  const directory = h.fullTree.value.find(node => node.path === 'dir')
  h.selectedFiles.value = ['dir/a.txt', 'other.txt']
  h.toggleNode(directory, true)
  assert.deepEqual(Array.from(h.selectedFiles.value).sort(), ['dir', 'dir/a.txt', 'other.txt'])
  assert.equal(h.isChecked(directory), true)
  assert.equal(h.isPartial(directory), false)
  h.toggleNode(directory, false)
  assert.deepEqual(Array.from(h.selectedFiles.value).sort(), ['dir/a.txt', 'other.txt'])
  assert.equal(h.isChecked(directory), false)
  h.store.statusIsStale = true
  h.toggleNode(directory, true)
  assert.equal(h.isChecked(directory), false)
})

test('checking root or newly added directories submits only the directory target', async () => {
  for (const [path, status, props] of [['.', 'normal', 'modified'], ['new', 'added', 'none']]) {
    const child = path === '.' ? 'child.txt' : 'new/child.txt'
    const h = harness([entry(path, status, props), entry(child, 'added')])
    const directory = h.fullTree.value[0]
    h.toggleNode(directory, true)
    assert.deepEqual(Array.from(h.selectedFiles.value), [path])
    h.commitMessage.value = 'directory only'
    await h.doCommit()
    assert.equal(h.commits.length, 1)
    assert.deepEqual(Array.from(h.commits[0][2]), [path])
    assert.equal(h.store.operationBusy, false)
  }
})

test('include children explicitly selects descendants; synthetic groups never become targets', () => {
  const h = harness([entry('dir', 'normal', 'modified'), entry('dir/a.txt'), entry('dir/b.txt')])
  const directory = h.fullTree.value[0]
  h.toggleSubtree(directory, true)
  assert.deepEqual(Array.from(h.selectedFiles.value).sort(), ['dir', 'dir/a.txt', 'dir/b.txt'])
  h.toggleSubtree(directory, false)
  assert.equal(h.selectedFiles.value.length, 0)
  const grouped = harness([entry('group/a.txt'), entry('group/b.txt')])
  grouped.toggleNode(grouped.fullTree.value[0], true)
  assert.deepEqual(Array.from(grouped.selectedFiles.value).sort(), ['group/a.txt', 'group/b.txt'])
})


test('shift ranges select and deselect in both directions while retaining selections outside the range', () => {
  const h = harness(['a', 'b', 'c', 'd', 'e'].map(path => entry(path)))
  const node = path => h.flatRows.value.find(row => row.node.path === path).node
  h.selectedFiles.value = ['e']
  h.toggleSelection(node('b'), true)
  h.toggleSelection(node('d'), true, true)
  assert.deepEqual([...h.selectedFiles.value].sort(), ['b', 'c', 'd', 'e'])
  h.toggleSelection(node('c'), false, true)
  assert.deepEqual([...h.selectedFiles.value].sort(), ['d', 'e'])
  h.toggleSelection(node('d'), false)
  h.toggleSelection(node('b'), false, true)
  assert.deepEqual([...h.selectedFiles.value], ['e'])
})

test('shift selection spans virtual offscreen rows and skips collapsed or filtered descendants', async () => {
  const entries = [entry('group/visible'), entry('group/hidden'), ...Array.from({ length: 200 }, (_, i) => entry(`file-${String(i).padStart(3, '0')}`))]
  const h = harness(entries)
  const node = path => h.flatRows.value.find(row => row.node.path === path).node
  h.collapsedPaths.value = new Set(['group'])
  h.toggleSelection(node('group'), false)
  h.toggleSelection(node('file-199'), true, true)
  assert.equal(h.selectedFiles.value.length, 200)
  assert.ok(!h.selectedFiles.value.includes('group/hidden'))
  h.selectedFiles.value = ['group/hidden']
  h.searchQuery.value = 'file-'
  await vue.nextTick()
  h.toggleSelection(node('file-000'), true)
  h.toggleSelection(node('file-199'), true, true)
  assert.equal(h.selectedFiles.value.length, 201)
  assert.ok(h.selectedFiles.value.includes('group/hidden'))
})

test('changing filters or hiding the anchor resets a shift range; stale status blocks changes', async () => {
  const h = harness([entry('folder/a'), entry('folder/b'), entry('folder/c'), entry('other')])
  const node = path => h.flatRows.value.find(row => row.node.path === path).node
  h.toggleSelection(node('folder/a'), true)
  h.collapsedPaths.value = new Set(['folder'])
  h.toggleSelection(node('other'), true, true)
  assert.deepEqual([...h.selectedFiles.value].sort(), ['folder/a', 'other'])
  h.collapsedPaths.value = new Set()
  h.toggleSelection(node('folder/a'), true)
  h.searchQuery.value = 'folder'
  await vue.nextTick()
  h.toggleSelection(node('folder/c'), true, true)
  assert.deepEqual([...h.selectedFiles.value].sort(), ['folder/a', 'folder/c', 'other'])
  h.store.statusIsStale = true
  h.toggleSelection(node('folder/a'), false, true)
  assert.equal(h.selectedFiles.value.length, 3)
})


test('double-click opens context, changed, empty and root directories in the file manager', async () => {
  const h = harness([entry('dir/child.txt'), { ...entry('empty', 'added'), directory: true }, { ...entry('.'), directory: true }])
  h.selectedFiles.value = ['dir/child.txt']
  for (const path of ['dir', 'empty', '.']) {
    const node = h.flatRows.value.find(row => row.node.path === path).node
    await h.handleRowDoubleClick({ target: null }, node)
  }
  assert.deepEqual(h.opened.map(args => Array.from(args)), [['/wc', 'dir'], ['/wc', 'empty'], ['/wc', '.']])
  assert.deepEqual(Array.from(h.selectedFiles.value), ['dir/child.txt'])
  assert.equal(h.routes.length, 0)
  h.loading.value = true
  await h.handleRowDoubleClick({ target: null }, h.fullTree.value[0])
  h.loading.value = false
  h.store.operationBusy = true
  await h.handleRowDoubleClick({ target: null }, h.fullTree.value[0])
  assert.equal(h.opened.length, 3)
})

test('directory open failures are reported', async () => {
  const h = harness([entry('dir/child.txt')], { openError: 'directory missing' })
  await h.handleRowDoubleClick({ target: null }, h.fullTree.value[0])
  assert.match(h.output.value, /directory missing/)
})


test('batch deletion confirms, separates SVN and unversioned targets, and refreshes', async () => {
  const h = harness([entry('a.txt'), entry('new.txt', 'unversioned'), entry('gone.txt', 'deleted')])
  h.selectedFiles.value = ['a.txt', 'new.txt', 'gone.txt']
  await h.deleteSelectedFiles()
  assert.equal(h.confirmations.length, 1)
  assert.equal(h.deletions.length, 2)
  assert.equal(h.deletions[0][0], 'svn')
  assert.deepEqual(Array.from(h.deletions[0][2]), ['a.txt'])
  assert.equal(h.deletions[1][0], 'disk')
  assert.deepEqual(Array.from(h.deletions[1][2]), ['new.txt'])
  assert.equal(h.refreshes(), 1)
  assert.equal(h.store.operationBusy, false)
})

test('batch deletion cancellation does nothing and failure still refreshes', async () => {
  for (const options of [{ cancel: true }, { deleteError: true }]) {
    const h = harness([entry('a.txt')], options)
    h.selectedFiles.value = ['a.txt']
    await h.deleteSelectedFiles()
    assert.equal(h.deletions.length, options.cancel ? 0 : 1)
    assert.equal(h.refreshes(), options.cancel ? 0 : 1)
    assert.equal(h.loading.value, false)
    assert.equal(h.store.operationBusy, false)
    if (options.deleteError) assert.match(h.output.value, /delete failed/)
  }
})

test('batch deletion collapses selected descendants under a selected directory', () => {
  const h = harness([{ ...entry('dir', 'unversioned'), directory: true }, entry('dir/a.txt', 'unversioned')])
  h.selectedFiles.value = ['dir', 'dir/a.txt']
  assert.deepEqual(Array.from(h.deleteTargets.value, file => file.path), ['dir'])
})


test('recent commit messages skip blanks and duplicates across SVN log batches', async () => {
  const logs = [
    { revision: 100, message: 'latest\nmessage' },
    { revision: 99, message: ' ' },
    ...Array.from({ length: 48 }, (_, i) => ({ revision: 98 - i, message: ' latest\nmessage  ' })),
    ...Array.from({ length: 25 }, (_, i) => ({ revision: 50 - i, message: `older ${i}` })),
  ]
  const calls = []
  const h = harness([], {
    svnLog: async (path, limit, startRev, endRev) => {
      calls.push([path, startRev, endRev])
      return logs.filter(entry => startRev === undefined || entry.revision <= startRev).slice(0, limit)
    },
  })
  await h.loadRecentMessages()
  assert.deepEqual(calls, [['/wc', undefined, undefined], ['/wc', 50, 1]])
  assert.deepEqual(Array.from(h.recentMessages.value, entry => entry.message), [
    'latest\nmessage',
    ...Array.from({ length: 19 }, (_, i) => `older ${i}`),
  ])
  assert.equal(h.recentMessages.value[0].id, '100')
  h.useRecentMessage(h.recentMessages.value[0].message)
  assert.equal(h.commitMessage.value, 'latest\nmessage')
})


test('cancelled commit keeps message and selection, refreshes partial changes, and releases busy state', async () => {
  const h = harness([entry('a.txt')], { commitError: 'STONE_SVN_OPERATION_CANCELLED' })
  h.commitMessage.value = 'Keep this draft'
  h.selectedFiles.value = ['a.txt']
  await h.doCommit()
  assert.equal(h.output.value, 'operation.commitCancelled')
  assert.equal(h.commitMessage.value, 'Keep this draft')
  assert.deepEqual(Array.from(h.selectedFiles.value), ['a.txt'])
  assert.equal(h.refreshes(), 1)
  assert.equal(h.store.operationBusy, false)
  assert.equal(h.loading.value, false)
})

test('Git untracked files use the original commit selection and commit in one action without SVN add/review', async () => {
  const h = harness([entry('new.txt', 'unversioned')], { kind: 'git' });
  h.commitMessage.value = 'new file'; h.selectedFiles.value = ['new.txt'];
  await h.doCommit();
  assert.equal(h.commits.length, 1);
  assert.deepEqual(Array.from(h.commits[0][2]), ['new.txt']);
  assert.equal(h.refreshes(), 1);
});
test('the original commit action retries a recorded Git upload even when the working tree is clean', async () => {
  const h = harness([], { kind: 'git', gitState: { pending: { base: 'a', commit: 'b', remote: 'origin', target: 'refs/heads/main', files: ['a.txt'] }, update: null } });
  await h.doCommit();
  assert.equal(h.commits.length, 1);
  assert.equal(h.commits[0][2].length, 0);
  assert.equal(h.store.operationBusy, false);
});

test('commit history is fetched only when the recent messages menu opens', async () => {
  let mount, calls = 0
  const h = harness([], {
    onMount(fn) { mount = fn },
    svnLog: async () => { calls++; return [] },
  })
  mount()
  await h.loadRecentMessages(false)
  assert.equal(calls, 0)
  await Promise.all([h.loadRecentMessages(true), h.loadRecentMessages(true)])
  assert.equal(calls, 1)
})


test('opening Commit refreshes external changes while retaining the draft selection', async () => {
  let mount, finish
  const h = harness([entry('a.txt')], {
    onMount(fn) { mount = fn },
    refresh: store => new Promise(resolve => { finish = () => { store.statusList = [entry('a.txt'), entry('external.txt')]; resolve(true) } }),
  })
  h.store.commitDrafts['/wc'] = { message: 'Keep draft', files: ['a.txt'], search: '', filter: 'all' }
  const pending = mount()
  assert.equal(h.refreshes(), 1)
  assert.equal(h.commitMessage.value, 'Keep draft')
  finish()
  await pending
  await vue.nextTick()
  assert.ok(h.fullTree.value.some(node => node.path === 'external.txt'))
  assert.deepEqual([...h.selectedFiles.value], ['a.txt'])
  assert.equal(h.commitMessage.value, 'Keep draft')
})


test('Commit route selections include files discovered by the opening scan', async () => {
  let mount
  const h = harness([], {
    query: { files: 'external.txt' },
    onMount(fn) { mount = fn },
    refresh: async store => { store.statusList = [entry('external.txt')]; return true },
  })
  await mount()
  assert.deepEqual([...h.selectedFiles.value], ['external.txt'])
})


test('commit verification delays brief scans, cancels pending hints, and immediately reports failures', async () => {
  const timers = new Map()
  let nextTimer = 0
  const h = harness([], {
    setTimeout(fn, delay) { assert.equal(delay, 300); timers.set(++nextTimer, fn); return nextTimer },
    clearTimeout(id) { timers.delete(id) },
  })
  h.store.statusIsStale = true
  h.store.isLoading = true
  await vue.nextTick()
  assert.equal(h.showStatusVerification.value, false)
  h.store.statusIsStale = false
  h.store.isLoading = false
  await vue.nextTick()
  assert.equal(timers.size, 0)
  h.store.statusIsStale = true
  h.store.isLoading = true
  await vue.nextTick()
  for (const fn of timers.values()) fn()
  assert.equal(h.showStatusVerification.value, true)
  h.store.statusIsStale = false
  h.store.isLoading = false
  await vue.nextTick()
  assert.equal(h.showStatusVerification.value, false)
  h.store.statusIsStale = true
  h.store.error = 'scan failed'
  await vue.nextTick()
  assert.equal(h.statusVerificationFailed.value, true)
  assert.equal(h.showStatusVerification.value, true)
  h.store.currentPath = '/other'
  h.store.error = null
  h.store.isLoading = true
  await vue.nextTick()
  assert.equal(h.showStatusVerification.value, false)
})

test('large selections collapse descendants without excluding similarly named siblings', () => {
  const rows = Array.from({ length: 10000 }, (_, i) => entry('dir/' + i))
  rows.push({ ...entry('dir'), directory: true }, entry('dir2/a'), entry('dir\\nested\\file'))
  const h = harness(rows)
  h.selectedFiles.value = rows.map(row => row.path)
  assert.deepEqual(Array.from(h.deleteTargets.value, row => row.path), ['dir', 'dir2/a'])
})

test('recent message batches show early results and stop when the menu closes', async () => {
  let finish, signal
  const h = harness([], { svnLog: async (...args) => {
    assert.equal(args[9].messagesOnly, true)
    signal = args[9].signal
    if (args[2] == null) return Array.from({ length: 50 }, (_, i) => ({ revision: 100 - i, message: 'same' }))
    return new Promise(resolve => { finish = resolve })
  } })
  const pending = h.loadRecentMessages()
  await new Promise(resolve => setImmediate(resolve))
  assert.equal(h.recentMessages.value[0].message, 'same')
  await h.loadRecentMessages(false)
  assert.equal(signal.aborted, true)
  finish([{ revision: 50, message: 'late' }])
  await pending
  assert.equal(h.recentMessages.value.length, 1)
})

test('shell commit restricts the list, select-all and submission to the requested paths', async () => {
  for (const [selection, expected] of [
    [{ files: 'a' }, ['a']],
    [{ files: ['a', 'dir/b'] }, ['a', 'dir/b']],
    [{ files: 'clean' }, []],
    [{ directory: 'dir' }, ['dir/b']],
    [{ directory: '.' }, ['a', 'dir/b', 'dir2/c']],
  ]) {
    let mount
    const h = harness(['a', 'dir/b', 'dir2/c'].map(path => entry(path)), {
      query: { finder: '1', finderWorkspace: '/wc', ...selection }, onMount(fn) { mount = fn },
    })
    await mount()
    assert.deepEqual(Array.from(h.allChangedFiles.value, item => item.path), expected)
    h.toggleAll(true)
    assert.deepEqual([...h.selectedFiles.value], expected)
    h.commitMessage.value = 'Selected files'
    await h.doCommit()
    assert.deepEqual([...(h.commits[0]?.[2] || [])], expected)
  }
})

test('successful commits clear the message while failed commits retain it', async () => {
  for (const commitSuccess of [true, false]) {
    const h = harness([entry('a.txt')], { commitSuccess })
    h.selectedFiles.value = ['a.txt']
    h.commitMessage.value = 'test message'
    await h.doCommit()
    assert.equal(h.commits.length, 1)
    assert.equal(h.commitMessage.value, commitSuccess ? '' : 'test message')
  }
})
