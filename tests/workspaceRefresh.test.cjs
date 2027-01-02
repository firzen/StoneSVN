const { test } = require('node:test')
const assert = require('node:assert/strict')
const fs = require('node:fs')
const ts = require('typescript')
const vm = require('node:vm')

function deferred() {
  let resolve, reject
  const promise = new Promise((yes, no) => { resolve = yes; reject = no })
  return { promise, resolve, reject }
}
function harness(options = {}) {
  const remoteChecks = [], requests = [], snapshots = new Map(), writes = [], invalidations = []
  const store = {
    currentPath: '/a', repositoryKind: 'svn', statusList: [], svnInfo: null, gitignorePatterns: [],
    setCurrentPath(path) { this.currentPath = path },
    setStatusList(list) { this.statusList = list },
    setSvnInfo(info) { this.svnInfo = info },
    setStatusIsStale(value) { this.statusIsStale = value },
    setLoading(value) { this.isLoading = value },
    setError(value) { this.error = value },
    setGitignorePatterns(value) { this.gitignorePatterns = value },
    setGitignoreMtime() {}, setGitignoreWorkspacePath() {}, rememberWorkspace() {},
  }
  const matchContext = { exports: {} }
  vm.runInNewContext(ts.transpileModule(fs.readFileSync('src/utils/gitignore.ts', 'utf8'), { compilerOptions: { module: ts.ModuleKind.CommonJS } }).outputText, matchContext)
  const settings = { gitignoreEnabled: false, filterRules: '.gitignore' }
  let filter = async (list, patterns) => matchContext.exports.filterByGitignore(list, patterns)
  const mocks = {
    '@/composables/useIncomingUpdates': { useIncomingUpdates: () => ({ check: async (...args) => { remoteChecks.push(args); return true } }) },
    '@/stores/workspace': { useWorkspaceStore: () => store },
    '@/api/git': { repositoryRoot: async path => path, repositoryKind: options.detect || (async () => options.kind || 'svn') },
    '@/api/svn': {
      svnStatus: (path, force = false) => { const request = { path, force, ...deferred() }; requests.push(request); return request.promise },
      svnLocalRevision: options.revision || (async () => options.kind === 'git' ? 'a'.repeat(40) : 12),
      svnInfo: async () => ({ path: '/git', url: 'https://example.invalid/repo', repository_root: '/git', revision: 'a'.repeat(40), node_kind: 'dir', schedule: 'normal' }),
    },
    '@tauri-apps/plugin-dialog': {},
    '@/composables/useSettings': { useSettings: () => ({ settings }) },
    '@/utils/gitignore': matchContext.exports,
    '@/utils/gitignoreWorker': { filterByGitignoreAsync: (list, patterns) => filter(list, patterns) },
    '@/utils/workspaceSnapshot': { getWorkspaceSnapshot: path => snapshots.get(path) || null, cacheWorkspaceSnapshot: (...args) => writes.push(args), invalidateWorkspaceSnapshot: path => { invalidations.push(path); snapshots.delete(path) } },
    '@/utils/svnInfoCache': { getCachedSvnInfoMetadata: () => ({ url: 'file:///repo' }) },
  }
  const context = { exports: {}, require: name => { assert.ok(name in mocks, name); return mocks[name] } }
  const code = ts.transpileModule(fs.readFileSync('src/composables/useWorkspace.ts', 'utf8'), { compilerOptions: { module: ts.ModuleKind.CommonJS } }).outputText
  vm.runInNewContext(code, context)
  return { remoteChecks, store, settings, requests, snapshots, writes, invalidations, useWorkspace: context.exports.useWorkspace, setFilter: value => { filter = value } }
}

test('separate consumers share an in-flight refresh and background polls reuse fresh state', async () => {
  const h = harness(), a = h.useWorkspace(), b = h.useWorkspace()
  const first = a.refreshStatus(), second = b.refreshStatus()
  assert.equal(first, second)
  assert.equal(h.requests.length, 1)
  h.requests[0].resolve([{ path: 'first' }])
  assert.equal(await first, true)
  assert.deepEqual(h.remoteChecks, [['/a', true, true]])
  await b.refreshStatusIfStale(60_000)
  assert.equal(h.requests.length, 1)
  assert.equal(h.remoteChecks.length, 1)
  const manual = a.refreshStatus()
  assert.equal(h.requests.length, 2)
  h.requests[1].resolve([{ path: 'manual' }])
  assert.equal(await manual, true)
  assert.equal(h.remoteChecks.length, 2)
})

test('failed refresh is retried rather than treated as fresh', async () => {
  const h = harness(), workspace = h.useWorkspace()
  const failed = workspace.refreshStatus()
  h.requests[0].reject(new Error('status failed'))
  assert.equal(await failed, false)
  const retry = workspace.refreshStatusIfStale(60_000)
  assert.equal(h.requests.length, 2)
  h.requests[1].resolve([])
  assert.equal(await retry, true)
})

test('post-mutation scan supersedes an earlier background scan', async () => {
  const h = harness(), workspace = h.useWorkspace()
  const background = workspace.refreshStatus()
  const mutation = workspace.refreshStatusAfterMutation()
  assert.equal(h.requests.length, 2)
  h.requests[1].resolve([{ path: 'new' }])
  assert.equal(await mutation, true)
  h.requests[0].resolve([{ path: 'old' }])
  assert.equal(await background, false)
  assert.equal(h.store.statusList[0].path, 'new')
  assert.equal(h.store.isLoading, false)
})

test('workspace switch rejects late results from the previous workspace', async () => {
  const h = harness(), workspace = h.useWorkspace()
  const previous = workspace.refreshStatus()
  const current = workspace.loadWorkspace('/b')
  await new Promise(setImmediate) // Repository type is resolved before any SVN command.
  assert.equal(h.requests[1].path, '/b')
  h.requests[1].resolve([{ path: 'b' }])
  assert.equal(await current, true)
  h.requests[0].resolve([{ path: 'a' }])
  assert.equal(await previous, false)
  assert.equal(h.store.statusList[0].path, 'b')
})

test('late worker reply cannot overwrite status after a mutation', async () => {
  const h = harness(), workspace = h.useWorkspace(), worker = deferred()
  h.setFilter(list => list[0]?.path === 'old' ? worker.promise : Promise.resolve(list))
  const old = workspace.refreshStatus()
  h.requests[0].resolve([{ path: 'old' }])
  // Let the old request reach the asynchronous filter.
  for (let i = 0; i < 10; i++) await Promise.resolve()
  const fresh = workspace.refreshStatusAfterMutation()
  h.requests[1].resolve([{ path: 'fresh' }])
  assert.equal(await fresh, true)
  worker.resolve([{ path: 'old' }])
  assert.equal(await old, false)
  assert.equal(h.store.statusList[0].path, 'fresh')
})


test('reopening shows a cached small change list synchronously and verifies it in the background', async () => {
  const h = harness(), workspace = h.useWorkspace()
  h.snapshots.set('/b', { statusList: [{ path: 'cached.ts' }], svnInfo: { revision: 11 } })
  const pending = workspace.loadWorkspace('/b')
  await new Promise(setImmediate) // Repository type is resolved before any SVN command.
  assert.equal(h.store.currentPath, '/b')
  assert.equal(h.store.statusList[0].path, 'cached.ts')
  assert.equal(h.store.svnInfo.revision, 11)
  assert.equal(h.store.statusIsStale, true)
  assert.equal(h.store.isLoading, true)
  assert.equal(h.requests.length, 1)
  h.requests[0].resolve([{ path: 'fresh.ts' }])
  assert.equal(await pending, true)
  assert.equal(h.store.statusList[0].path, 'fresh.ts')
  assert.equal(h.store.statusIsStale, false)
  assert.equal(h.store.isLoading, false)
  assert.equal(h.writes[0][0], '/b')
  assert.equal(h.writes[0][1][0].path, 'fresh.ts')
})

test('an empty cached list is still marked unverified until the scan succeeds', async () => {
  const h = harness()
  h.snapshots.set('/b', { statusList: [], svnInfo: { revision: 11 } })
  const pending = h.useWorkspace().loadWorkspace('/b')
  await new Promise(setImmediate) // Repository type is resolved before any SVN command.
  assert.equal(h.store.statusIsStale, true)
  h.requests[0].resolve([{ path: 'new.ts' }])
  assert.equal(await pending, true)
  assert.equal(h.store.statusIsStale, false)
})

test('failed verification preserves the cached view but does not mark it fresh', async () => {
  const h = harness(), workspace = h.useWorkspace()
  h.snapshots.set('/b', { statusList: [{ path: 'cached.ts' }], svnInfo: { revision: 11 } })
  const pending = workspace.loadWorkspace('/b')
  await new Promise(setImmediate) // Repository type is resolved before any SVN command.
  h.requests[0].reject(new Error('workspace unavailable'))
  assert.equal(await pending, false)
  assert.equal(h.store.currentPath, '/b')
  assert.equal(h.store.statusList[0].path, 'cached.ts')
  assert.equal(h.store.statusIsStale, true)
  assert.match(h.store.error, /workspace unavailable/)
  assert.equal(h.writes.length, 0)
  const retry = workspace.refreshStatus()
  h.requests[1].resolve([])
  assert.equal(await retry, true)
  assert.equal(h.store.statusIsStale, false)
})

test('post-mutation scan invalidates persistence and old file actions until fresh status arrives', async () => {
  const h = harness()
  h.snapshots.set('/a', { statusList: [{ path: 'old.ts' }], svnInfo: { revision: 11 } })
  const pending = h.useWorkspace().refreshStatusAfterMutation()
  assert.deepEqual(h.invalidations, ['/a'])
  assert.equal(h.snapshots.has('/a'), false)
  assert.equal(h.store.statusIsStale, true)
  h.requests[0].resolve([])
  await pending
  assert.equal(h.store.statusIsStale, false)
})

test('filesystem-scoped background checks do not satisfy an explicit complete refresh', async () => {
  const h = harness(), workspace = h.useWorkspace()
  const background = workspace.refreshStatusIfStale(0)
  assert.equal(h.requests[0].force, false)
  const manual = workspace.refreshStatus()
  assert.equal(h.requests[1].force, true)
  h.requests[1].resolve([{ path: 'verified.ts' }])
  assert.equal(await manual, true)
  h.requests[0].resolve([{ path: 'old.ts' }])
  assert.equal(await background, false)
  assert.equal(h.store.statusList[0].path, 'verified.ts')
})

test('refresh applies only global rules, clears them when disabled, and never exposes raw paths', async () => {
  const h = harness(), workspace = h.useWorkspace()
  h.settings.gitignoreEnabled = true
  h.settings.filterRules = '.gitignore\n/_tmp1010/log*'
  const pendingFilter = deferred()
  h.setFilter(() => pendingFilter.promise)
  const first = workspace.refreshStatus()
  h.requests[0].resolve([{ path: '.gitignore' }, { path: '_tmp1010/log/x' }, { path: 'source.ts' }])
  await new Promise(resolve => setImmediate(resolve))
  assert.equal(h.store.statusList.length, 0)
  assert.equal(h.store.statusIsStale, true)
  pendingFilter.resolve([{ path: 'source.ts' }])
  assert.equal(await first, true)
  assert.equal(h.store.gitignorePatterns.length, 2)
  assert.equal(h.store.statusIsStale, false)

  h.settings.gitignoreEnabled = false
  const second = workspace.refreshStatus()
  h.requests[1].reject(new Error('offline'))
  assert.equal(await second, false)
  assert.equal(h.store.gitignorePatterns.length, 0)
  assert.equal(h.store.statusIsStale, true)
})

test('enabled filters select names at any depth and paths only at the workspace root', async () => {
  const h = harness(), workspace = h.useWorkspace()
  h.settings.gitignoreEnabled = true
  h.settings.filterRules = '.gitignore\n/_tmp1010/log*'
  const refresh = workspace.refreshStatus()
  h.requests[0].resolve(['.gitignore', 'src/.gitignore', '_tmp1010/logs/x', 'other/_tmp1010/logs/x', 'source.ts'].map(path => ({ path })))
  assert.equal(await refresh, true)
  assert.deepEqual(h.store.statusList.map(file => file.path), ['other/_tmp1010/logs/x', 'source.ts'])
})

test('Git uses the same workspace loading and refresh lifecycle with native SHA revisions', async () => {
  const h = harness({ kind: 'git' });
  const loaded = h.useWorkspace().loadWorkspace('/git');
  await new Promise(setImmediate);
  h.requests[0].resolve([{ path: 'a.txt', status_code: 'modified' }]);
  assert.equal(await loaded, true);
  assert.equal(h.store.repositoryKind, 'git');
  assert.equal(h.store.svnInfo.revision, 'a'.repeat(40));
  assert.equal(h.store.statusList[0].path, 'a.txt');
  assert.equal(h.store.isLoading, false);
  const refreshed = h.useWorkspace().refreshStatus();
  h.requests[1].resolve([]);
  assert.equal(await refreshed, true);
  assert.equal(h.remoteChecks.length, 1);
});
test('late repository detection cannot change the active repository type', async () => {
  const first = deferred();
  const h = harness({ detect: path => path === '/old' ? first.promise : Promise.resolve('git') });
  const workspace = h.useWorkspace();
  const old = workspace.loadWorkspace('/old');
  const current = workspace.loadWorkspace('/new');
  await new Promise(setImmediate);
  h.requests[0].resolve([]);
  assert.equal(await current, true);
  first.resolve('svn');
  assert.equal(await old, false);
  assert.equal(h.store.repositoryKind, 'git');
  assert.equal(h.store.currentPath, '/new');
  assert.equal(h.requests.length, 1);
});
test('failed repository detection ends loading and retains the prior workspace', async () => {
  const h = harness({ detect: async () => { throw new Error('inaccessible directory') } });
  assert.equal(await h.useWorkspace().loadWorkspace('/missing'), false);
  assert.equal(h.store.currentPath, '/a');
  assert.equal(h.store.repositoryKind, 'svn');
  assert.equal(h.store.isLoading, false);
  assert.match(h.store.error, /inaccessible/);
});

test('missing revision preserves fresh SVN status without reusing stale metadata', async () => {
  let available = false
  const h = harness({ revision: async () => {
    if (!available) throw new Error('revision unavailable')
    return 0
  } })
  const workspace = h.useWorkspace()
  h.snapshots.set('/b', { statusList: [], svnInfo: { revision: 11 } })
  const load = workspace.loadWorkspace('/b')
  await new Promise(setImmediate)
  h.requests[0].resolve([{ path: 'added' }])
  assert.equal(await load, true)
  assert.equal(h.store.currentPath, '/b')
  assert.equal(h.store.svnInfo, null)
  assert.equal(h.store.statusIsStale, false)
  assert.equal(h.store.statusList[0].path, 'added')
  assert.match(h.store.error, /revision unavailable/)
  assert.equal(h.snapshots.has('/b'), false)
  const refresh = workspace.refreshStatus()
  h.requests[1].resolve([{ path: 'fresh' }])
  assert.equal(await refresh, true)
  assert.equal(h.store.statusList[0].path, 'fresh')
  assert.equal(h.writes.length, 0)
  available = true
  const retry = workspace.refreshStatus()
  h.requests[2].resolve([])
  assert.equal(await retry, true)
  assert.equal(h.store.svnInfo.revision, 0)
  assert.equal(h.store.error, null)
})

test('changing filters reuses raw rows across composables without a scan or remote check', async () => {
  const h = harness()
  h.settings.gitignoreEnabled = true
  const refresh = h.useWorkspace().refreshStatusIfStale(0)
  const rows = ['.gitignore', 'src/out.log', 'main.ts'].map(path => ({ path }))
  h.requests[0].resolve(rows)
  await refresh
  assert.deepEqual(h.store.statusList, rows.slice(1))
  h.settings.filterRules = '*.log'
  await h.useWorkspace().refilterStatus()
  assert.deepEqual(h.store.statusList, [rows[0], rows[2]])
  h.settings.gitignoreEnabled = false
  await h.useWorkspace().refilterStatus()
  assert.deepEqual(h.store.statusList, rows)
  assert.equal(h.requests.length, 1)
  assert.equal(h.remoteChecks.length, 0)
})

test('rule changes during a scan reuse it and discard outdated worker results', async () => {
  const h = harness(), workspace = h.useWorkspace()
  const old = deferred()
  h.settings.gitignoreEnabled = true
  h.setFilter(() => old.promise)
  const scan = workspace.refreshStatus()
  h.requests[0].resolve([{ path: '.gitignore' }])
  await new Promise(setImmediate)
  h.settings.gitignoreEnabled = false
  h.setFilter(async list => list)
  const refilter = workspace.refilterStatus()
  old.resolve([])
  assert.equal(await scan, true)
  assert.equal(await refilter, true)
  assert.equal(h.requests.length, 1)
  assert.equal(h.store.statusList[0].path, '.gitignore')
})

test('a late local filter cannot overwrite a mutation scan', async () => {
  const h = harness(), workspace = h.useWorkspace()
  const scan = workspace.refreshStatus()
  h.requests[0].resolve([{ path: 'before' }])
  await scan
  const old = deferred()
  h.setFilter(() => old.promise)
  const refilter = workspace.refilterStatus()
  h.setFilter(async list => list)
  const mutation = workspace.refreshStatusAfterMutation()
  h.requests[1].resolve([{ path: 'after' }])
  await mutation
  old.resolve([])
  assert.equal(await refilter, false)
  assert.equal(h.store.statusList[0].path, 'after')
})
