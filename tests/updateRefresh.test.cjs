const { test } = require('node:test')
const assert = require('node:assert/strict')
const fs = require('node:fs')
const ts = require('typescript')
const vm = require('node:vm')
const vue = require('vue')

function deferred() {
  let resolve, reject
  const promise = new Promise((yes, no) => { resolve = yes; reject = no })
  return { promise, resolve, reject }
}

function harness({ query = {}, logs = [], pathsRequest, remoteRevision = 2, incomingRequest = async () => logs, updated = [], warning = null, updateRequest = async () => {}, confirm = async () => {} } = {}) {
  const update = deferred(), refresh = deferred(), calls = [], updateArgs = [], lifecycle = {}, timers = new Set()
  const store = vue.reactive({
    currentPath: '/wc', isLoading: true, svnInfo: { revision: 1, repository_root: 'https://svn.example.com/repo' }, statusList: [],
    setError(error) { this.error = error },
    setOperationBusy(value) { this.operationBusy = value },
  })
  const mocks = {
    '@/components/OperationScope.vue': {},
    'element-plus/es/components/message-box/index': { ElMessageBox: { confirm } },
    vue: {
      ...vue, watch(source, ...args) { if (Array.isArray(source)) return vue.watch(source, ...args) }, onUnmounted() {},
      onActivated(fn) { lifecycle.activate = fn },
      onDeactivated(fn) { lifecycle.deactivate = fn },
    },
    'vue-router': { useRoute: () => ({ name: 'update', query }), useRouter: () => ({ push(route) { calls.push(route) } }) },
    'vue-i18n': { useI18n: () => ({ t: key => key, locale: vue.ref('en-US') }) },
    'element-plus/es/components/message/index': { ElMessage: { success() {}, error() {}, warning() { calls.push('warning') } } },
    '@/stores/workspace': { useWorkspaceStore: () => store },
    '@/composables/useWorkspace': { useWorkspace: () => ({
      refreshStatusIfStale: async () => false,
      refreshStatusAfterMutation: async () => {
        calls.push('refresh')
        await refresh.promise
        store.svnInfo = { ...store.svnInfo, revision: 2 }
        store.statusList = [{ path: 'conflict.txt', status_code: 'conflicted' }]
        return true
      },
    }) },
    '@/composables/useSettings': { useSettings: () => ({ settings: {} }) },
    '@/composables/useSvnStatus': { isConflicted: file => file.status_code === 'conflicted' || file.prop_status === 'conflicted' },
    '@/composables/useSvnProgress': { useSvnProgress: () => ({
      state: {}, start: () => ({}), clear() {}, finish() {},
    }) },
    '@/composables/useSvnOperation': { useSvnOperation: () => ({ run: work => work(undefined), state: {} }), operationCancelled: error => String(error) === 'STONE_SVN_OPERATION_CANCELLED' },
    '@/api/svn': {
      svnFilePreview: async (...args) => { calls.push(['preview', ...args]) },
      svnUpdate: async (...args) => { updateArgs.push(args); calls.push('update'); await update.promise; await updateRequest(); return { files: updated, warning } },
      svnIncomingPaths: pathsRequest,
      svnIncomingState: async (...args) => { calls.push('incoming'); const result = await incomingRequest(args[6]); return { snapshot: pathsRequest ? 'snapshot' : undefined, revision: remoteRevision, logs: [...result], total: result.length } },
    },
  }
  const sharedContext = { exports: {}, AbortController, require: name => { assert.ok(name in mocks, name); return mocks[name] } }
  vm.runInNewContext(ts.transpileModule(fs.readFileSync('src/composables/useIncomingUpdates.ts', 'utf8'), { compilerOptions: { module: ts.ModuleKind.CommonJS } }).outputText, sharedContext)
  mocks['@/composables/useIncomingUpdates'] = sharedContext.exports
  // Activation starts the global silent check; settle it before exercising mutations.
  const script = fs.readFileSync('src/views/UpdateView.vue', 'utf8').match(/<script setup lang="ts">([\s\S]*?)<\/script>/)[1]
  const code = ts.transpileModule(script + '\nexports.actions = { setTarget, toggleAll, invalidTarget, allIncluded, includedCount, revisionIncluded, toggleRevision, primaryAction, checkAgain, doUpdate, updating, updateAborted, loadUpdateState, incomingLogs, checkState, incomingMessage, updatedFiles, updateCompleted, viewUpdatedDiff, activeTab, updateEndRevision, hasUpdateConflicts, visibleTabs, selectedIncoming, selectIncomingRevision, incomingRows, viewIncomingDiff };', { compilerOptions: { module: ts.ModuleKind.CommonJS } }).outputText
  const context = {
    exports: {}, require: name => { assert.ok(name in mocks, name); return mocks[name] },
    window: {
      setInterval(fn) { timers.add(fn); return fn },
      clearInterval(fn) { timers.delete(fn) },
    },
  }
  vm.runInNewContext(code, context)
  return { ...context.exports.actions, update, refresh, calls, updateArgs, store, lifecycle, timers }
}

test('leaving during an update still refreshes the shared revision and conflict list', async () => {
  const h = harness()
  h.lifecycle.activate()
  const pending = h.doUpdate()
  assert.equal(h.store.operationBusy, true)
  h.lifecycle.deactivate()
  assert.equal(h.timers.size, 0)
  h.update.resolve()
  h.refresh.resolve()
  await pending
  assert.deepEqual(h.calls, ['update', 'refresh', 'incoming', 'warning'])
  assert.equal(h.store.svnInfo.revision, 2)
  assert.equal(h.store.statusList[0].status_code, 'conflicted')
  assert.equal(h.updating.value, false)
  assert.equal(h.store.operationBusy, false)
})

test('deactivation during the post-update refresh still updates the global badge', async () => {
  const h = harness()
  h.lifecycle.activate()
  const pending = h.doUpdate()
  h.update.resolve()
  for (let i = 0; i < 10; i++) await Promise.resolve()
  assert.deepEqual(h.calls, ['update', 'refresh'])
  h.lifecycle.deactivate()
  h.refresh.resolve()
  await pending
  assert.deepEqual(h.calls, ['update', 'refresh', 'incoming', 'warning'])
  assert.equal(h.store.svnInfo.revision, 2)
})

test('an active update refreshes local state once before querying the remote revision', async () => {
  const h = harness()
  h.lifecycle.activate()
  const pending = h.doUpdate()
  h.update.resolve()
  h.refresh.resolve()
  await pending
  assert.deepEqual(h.calls, ['update', 'refresh', 'incoming', 'warning'])
})

test('completion in a different workspace does not refresh that workspace', async () => {
  const h = harness()
  h.lifecycle.activate()
  const pending = h.doUpdate()
  h.store.currentPath = '/other'
  h.update.resolve()
  await pending
  assert.deepEqual(h.calls, ['update'])
})


test('a lower root revision does not create incoming commits when SVN reports no remote changes', async () => {
  const h = harness({ remoteRevision: 4 })
  h.lifecycle.activate()
  h.refresh.resolve()
  await h.loadUpdateState(true)
  assert.equal(h.store.svnInfo.revision, 2)
  assert.equal(h.incomingLogs.value.length, 0)
  assert.deepEqual(h.calls, ['refresh', 'incoming'])
})

test('incoming file changes are shown even when the root revision equals HEAD', async () => {
  const h = harness({ logs: [{ revision: 1, changed_paths: [{ path: '/file', action: 'M' }] }] })
  h.lifecycle.activate()
  h.refresh.resolve()
  await h.loadUpdateState(true)
  assert.equal(h.store.svnInfo.revision, 2)
  assert.equal(h.incomingLogs.value.length, 1)
  assert.equal(h.incomingLogs.value[0].revision, 1)
  assert.equal(h.primaryAction.value, 'update')
})


test('SSL failure leaves update availability unknown and a successful retry restores it', async () => {
  let fail = true
  const h = harness({ incomingRequest: async () => {
    if (fail) throw new Error('svn: E120171: SSL communication failed')
    return []
  } })
  h.lifecycle.activate()
  h.refresh.resolve()
  await h.loadUpdateState(true)
  assert.equal(h.checkState.value, 'failed')
  assert.equal(h.incomingMessage.value, 'update.checkFailed')
  assert.match(h.store.error, /E120171/)
  fail = false
  await h.loadUpdateState(true)
  assert.equal(h.checkState.value, 'ready')
  assert.equal(h.incomingMessage.value, 'update.noIncoming')
  assert.equal(h.store.error, null)
})

test('a failed recheck retains the last incoming commits and marks them stale', async () => {
  let fail = false
  const h = harness({ incomingRequest: async () => {
    if (fail) throw new Error('connection failed')
    return [{ revision: 3, changed_paths: [] }]
  } })
  assert.equal(h.incomingMessage.value, 'update.notChecked')
  h.lifecycle.activate()
  h.refresh.resolve()
  await h.loadUpdateState(true)
  assert.equal(h.incomingLogs.value.length, 1)
  fail = true
  await h.loadUpdateState(true)
  assert.equal(h.checkState.value, 'failed')
  assert.equal(h.incomingLogs.value.length, 1)
  assert.equal(h.incomingMessage.value, 'update.checkFailed')
})


test('completed update retains its files after incoming commits disappear and opens the update revisions', async () => {
  const file = { path: '中文 @.txt', action: 'M', old_revision: 2, new_revision: 8, target: 'file:///repo/name@8' }
  const h = harness({ updated: [file] })
  h.lifecycle.activate()
  const pending = h.doUpdate()
  h.update.resolve()
  h.refresh.resolve()
  await pending
  assert.equal(h.incomingLogs.value.length, 0)
  assert.equal(h.updateCompleted.value, true)
  assert.equal(h.updatedFiles.value[0].path, file.path)
  await h.loadUpdateState(true)
  assert.equal(h.updatedFiles.value.length, 1)
  h.viewUpdatedDiff(h.updatedFiles.value[0])
  const route = h.calls.at(-1)
  assert.equal(route.name, 'diff')
  assert.equal(route.query.oldRev, '2')
  assert.equal(route.query.newRev, '8')
  assert.equal(route.query.target, file.target)
  assert.equal(route.query.path, file.path)
})


test('slow remote history does not hold a completed update busy or repeat the local scan', async () => {
  const remote = deferred()
  const h = harness({ incomingRequest: () => remote.promise })
  h.lifecycle.activate()
  const pending = h.doUpdate()
  h.update.resolve()
  h.refresh.resolve()
  await pending
  assert.equal(h.updating.value, false)
  assert.equal(h.store.operationBusy, false)
  assert.equal(h.updateCompleted.value, true)
  assert.equal(h.checkState.value, 'checking')
  assert.deepEqual(h.calls, ['update', 'refresh', 'incoming', 'warning'])
  remote.resolve([])
  for (let i = 0; i < 10; i++) await Promise.resolve()
  assert.equal(h.checkState.value, 'ready')
})


test('completion selects the result tab and warns about conflicts or unavailable details', async () => {
  for (const options of [{ updated: [{ path: 'conflict.txt', action: 'C' }] }, { warning: 'metadata unavailable' }]) {
    const h = harness(options)
    h.lifecycle.activate()
    const pending = h.doUpdate()
    h.update.resolve()
    h.refresh.resolve()
    await pending
    assert.equal(h.activeTab.value, 'result')
    assert.equal(h.primaryAction.value, 'conflicts')
    assert.equal(h.updateEndRevision.value, 2)
    assert.ok(h.calls.includes('warning'))
    assert.equal(h.hasUpdateConflicts.value, true)
  }
})


test('incoming versions select their own file list and fall back when the selected revision disappears', async () => {
  const logs = [
    { revision: 9, changed_paths: [{ path: '/trunk/new.txt', action: 'A' }] },
    { revision: 8, changed_paths: [{ path: '/trunk/old.txt', action: 'D' }] },
  ]
  const h = harness({ logs })
  h.lifecycle.activate()
  h.refresh.resolve()
  await h.loadUpdateState(true)
  assert.equal(h.visibleTabs.value.length, 1)
  assert.equal(h.visibleTabs.value[0].key, 'incoming')
  assert.equal(h.selectedIncoming.value.revision, 9)
  assert.equal(h.incomingRows.value[0].status, 'added')
  h.selectIncomingRevision(h.incomingLogs.value[1])
  assert.equal(h.selectedIncoming.value.revision, 8)
  assert.equal(h.incomingRows.value[0].path, '/trunk/old.txt')
  assert.equal(h.incomingRows.value[0].status, 'deleted')
  h.viewIncomingDiff(h.incomingRows.value[0])
  assert.equal(h.calls.at(-1).query.path, 'https://svn.example.com/repo/trunk/old.txt@7')
  assert.equal(h.calls.at(-1).query.revision, '8')
  logs.splice(1)
  await h.loadUpdateState(true)
  assert.equal(h.selectedIncoming.value.revision, 9)
  logs.splice(0)
  await h.loadUpdateState(true)
  assert.equal(h.selectedIncoming.value, null)
  assert.equal(h.incomingRows.value.length, 0)
})


test('cancelled update refreshes partial local changes before unlocking and retains a warning', async () => {
  const h = harness()
  const pending = h.doUpdate()
  h.update.reject('STONE_SVN_OPERATION_CANCELLED')
  h.refresh.resolve()
  await pending
  assert.equal(h.store.error, 'operation.cancelled')
  assert.ok(h.calls.includes('refresh'))
  assert.equal(h.store.operationBusy, false)
  assert.equal(h.updating.value, false)
  assert.equal(h.updateCompleted.value, false)
})

test('Git recovery continues and aborts through the existing update action and lifecycle', async () => {
  for (const action of [undefined, 'abort']) {
    const h = harness();
    h.store.repositoryKind = 'git'; h.store.gitState = { update: { phase: 'merge' }, pending: null };
    const pending = h.doUpdate(action);
    assert.equal(h.updateArgs[0][3], action || 'continue');
    h.update.resolve(); h.refresh.resolve(); await pending;
    assert.equal(h.store.operationBusy, false);
    assert.equal(h.updating.value, false);
    assert.equal(h.updateAborted.value, action === 'abort');
  }
});
test('ambiguous Git restoration requires confirmation before the shared update action finishes recovery', async () => {
  const h = harness({ confirm: async () => { throw 'cancel' } });
  h.store.repositoryKind = 'git'; h.store.gitState = { update: { phase: 'restore-review', stash: 'retained-copy' }, pending: null };
  await h.doUpdate();
  assert.equal(h.updateArgs.length, 0);
  assert.equal(h.store.operationBusy, false);
  assert.equal(h.updating.value, false);
});


test('a failed second update clears the previous successful result before the request', async () => {
  let fail = false
  const h = harness({ updated: [{ path: 'old.txt', action: 'A' }], updateRequest: async () => {
    if (fail) throw new Error('conflict requires resolution')
  } })
  h.update.resolve(); h.refresh.resolve()
  await h.doUpdate()
  assert.equal(h.updateCompleted.value, true)
  assert.equal(h.updatedFiles.value.length, 1)
  fail = true
  const retry = h.doUpdate()
  assert.equal(h.updateCompleted.value, false)
  assert.equal(h.updatedFiles.value.length, 0)
  assert.equal(h.activeTab.value, 'incoming')
  await retry
  assert.equal(h.updateCompleted.value, false)
  assert.match(h.store.error, /conflict requires resolution/)
})

test('active SVN results silently warm only the first non-conflicted file', async () => {
  const h = harness({ updated: [
    { path: 'dir', directory: true },
    { path: 'conflict.txt', action: 'C' },
    { path: 'first.php', target: 'https://example.org/first.php@7', old_revision: 6, new_revision: 7 },
    { path: 'second.php', target: 'https://example.org/second.php@7', old_revision: 6, new_revision: 7 },
  ] })
  h.store.repositoryKind = 'svn'
  h.lifecycle.activate()
  const pending = h.doUpdate()
  h.update.resolve()
  h.refresh.resolve()
  await pending
  assert.deepEqual(h.calls.filter(Array.isArray), [['preview', '/wc', 'https://example.org/first.php@7', 6, 7, true]])
})

test('manual recheck opens incoming versions and preserves the last update result', async () => {
  const h = harness()
  h.lifecycle.activate()
  h.refresh.resolve()
  h.update.resolve()
  await h.doUpdate()
  h.store.statusList = []
  assert.equal(h.activeTab.value, 'result')
  assert.equal(h.primaryAction.value, 'check')
  await h.checkAgain()
  assert.equal(h.activeTab.value, 'incoming')
  assert.equal(h.visibleTabs.value[1].key, 'result')
  assert.equal(h.primaryAction.value, 'check')
})

test('selecting an update revision includes earlier revisions and passes the target to SVN', async () => {
  const h = harness()
  h.store.repositoryKind = 'svn'
  h.toggleRevision(3304, true)
  assert.equal(h.revisionIncluded(3303), true)
  assert.equal(h.revisionIncluded(3304), true)
  assert.equal(h.revisionIncluded(3305), false)
  const pending = h.doUpdate()
  assert.equal(h.updateArgs[0][1], 3304)
  h.update.resolve()
  h.refresh.resolve()
  await pending
  assert.equal(h.revisionIncluded(3305), true)
})

test('SVN range selection follows the preview, preserves explicit browsing and blocks empty updates', async () => {
  const h = harness({ logs: [9, 7, 3].map(revision => ({ revision })), remoteRevision: 9 })
  h.store.repositoryKind = 'svn'
  h.refresh.resolve()
  await h.loadUpdateState(true)
  assert.equal(h.allIncluded.value, true)
  h.toggleRevision(9, false)
  assert.equal(h.includedCount.value, 2)
  assert.equal(h.selectedIncoming.value.revision, 7)
  h.selectIncomingRevision(h.incomingLogs.value[0])
  assert.equal(h.revisionIncluded(9), false)
  h.toggleRevision(3, false)
  assert.equal(h.includedCount.value, 0)
  await h.doUpdate()
  assert.equal(h.updateArgs.length, 0)
  h.toggleRevision(7, true)
  assert.equal(h.includedCount.value, 2)
  h.toggleAll(false)
  assert.equal(h.invalidTarget.value, true)
  h.setTarget('1e4', true)
  assert.equal(h.invalidTarget.value, true)
  h.toggleAll(true)
  assert.equal(h.allIncluded.value, true)
  h.update.resolve()
  await h.doUpdate()
  assert.equal(h.updateArgs[0][1], undefined)
})

test('only the selected incoming revision loads paths and late replies cannot replace the selection', async () => {
  const first = deferred(), requests = []
  const h = harness({
    logs: [{ revision: 9 }, { revision: 8 }],
    pathsRequest: async (snapshot, revision) => {
      requests.push([snapshot, revision])
      return revision === 9 ? first.promise : [{ path: '/current', action: 'D' }]
    },
  })
  h.lifecycle.activate()
  h.refresh.resolve()
  await h.loadUpdateState(true)
  await vue.nextTick()
  assert.deepEqual(requests, [['snapshot', 9]])
  h.selectIncomingRevision(h.incomingLogs.value[1])
  await new Promise(resolve => setImmediate(resolve))
  assert.equal(h.incomingRows.value[0].path, '/current')
  first.resolve([{ path: '/stale', action: 'A' }])
  await new Promise(resolve => setImmediate(resolve))
  assert.equal(h.incomingRows.value[0].path, '/current')
  assert.deepEqual(requests, [['snapshot', 9], ['snapshot', 8]])
  h.viewIncomingDiff(h.incomingRows.value[0])
  assert.equal(h.calls.at(-1).query.path, 'https://svn.example.com/repo/current@7')
  assert.equal(h.calls.at(-1).query.revision, '8')
})

test('repeated shell updates reset the revision and use the new selection for preview and execution', async () => {
  const query = vue.reactive({ finderWorkspace: '/wc', targets: 'a', request: '1' })
  const previews = []
  const h = harness({ query, incomingRequest: async targets => { previews.push([...targets]); return [] } })
  h.store.repositoryKind = 'svn'
  h.store.isLoading = false
  h.lifecycle.activate()
  h.setTarget('123', true)
  query.targets = ['dir/b', 'dir/c']
  query.request = '2'
  await vue.nextTick()
  assert.deepEqual(previews, [['a'], ['dir/b', 'dir/c']])
  const pending = h.doUpdate()
  assert.equal(h.updateArgs[0][1], undefined)
  assert.deepEqual([...h.updateArgs[0][4]], ['dir/b', 'dir/c'])
  h.update.resolve()
  h.refresh.resolve()
  await pending
})

test('a stale shell selection cannot fall back to updating another workspace', async () => {
  const h = harness({ query: { finderWorkspace: '/old', targets: 'a' } })
  await h.doUpdate()
  assert.equal(h.updateArgs.length, 0)
})
