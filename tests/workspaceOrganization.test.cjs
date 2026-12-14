const { test } = require('node:test')
const assert = require('node:assert/strict')
const fs = require('node:fs')
const vm = require('node:vm')
const ts = require('typescript')
const { createPinia, setActivePinia } = require('pinia')
function harness(saved = new Map()) {
  setActivePinia(createPinia())
  const context = { exports: {}, crypto: require('node:crypto'), localStorage: {
    getItem: key => saved.get(key), setItem: (key, value) => saved.set(key, value), removeItem: key => saved.delete(key),
  }, require: id => id === '@/utils/workspaceSnapshot' ? { invalidateWorkspaceSnapshot() {} }
    : id === '@/utils/statusSnapshot' ? { sameStatusSnapshot: () => false } : require(id) }
  vm.runInNewContext(ts.transpileModule(fs.readFileSync('src/stores/workspace.ts', 'utf8'), {
    compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2020 },
  }).outputText, context)
  return { store: context.exports.useWorkspaceStore(), saved }
}
const paths = ['/a/03-Build', '/b/03-Build', '/c/03-Build']
test('legacy paths retain order, names are independent and survive restart', () => {
  const h = harness(new Map([['orcasvn-recent-workspaces', JSON.stringify(paths)]]))
  assert.deepEqual(Array.from(h.store.groupPaths('')), paths)
  assert.equal(h.store.workspaceName(paths[0]), '03-Build')
  h.store.setWorkspaceName(paths[0], '  Project A  ')
  assert.equal(h.store.workspaceName(paths[0]), 'Project A')
  assert.equal(h.store.workspaceName(paths[1]), '03-Build')
  const restored = harness(h.saved).store
  assert.equal(restored.workspaceName(paths[0]), 'Project A')
  restored.setWorkspaceName(paths[0], ' ')
  assert.equal(restored.workspaceName(paths[0]), '03-Build')
})
test('groups preserve membership, collapse and ordering; deletion retains all paths', () => {
  const h = harness(); const s = h.store
  paths.forEach(path => s.rememberWorkspace(path))
  assert.equal(s.saveGroup('Company'), true)
  assert.equal(s.saveGroup('Company'), false)
  assert.equal(s.saveGroup(' '), false)
  s.saveGroup('Clients')
  const [a,b] = s.organization.groups.map(group => group.id)
  s.assignGroup(paths[0], a); s.assignGroup(paths[2], a)
  s.moveProject(paths[2], paths[0])
  assert.deepEqual(Array.from(s.groupPaths(a)), [paths[2], paths[0]])
  const before = Array.from(s.recentWorkspaces)
  s.moveProject(paths[1], paths[0])
  assert.deepEqual(Array.from(s.recentWorkspaces), before)
  s.toggleGroup(a); s.moveGroup(b, -1)
  const restored = harness(h.saved).store
  assert.equal(restored.organization.groups[0].id, b)
  assert.equal(restored.organization.groups[1].collapsed, true)
  assert.deepEqual(Array.from(restored.groupPaths(a)), [paths[2], paths[0]])
  restored.removeGroup(a)
  assert.deepEqual(Array.from(restored.groupPaths('')), before)
  restored.assignGroup(paths[0], 'missing')
  assert.equal(restored.projectGroup(paths[0]), '')
})
test('malformed organization falls back safely and stale group references become ungrouped', () => {
  for (const raw of ['null', '[]', 'broken', JSON.stringify({groups:[null, {id:'x',name:'X'}, {id:'x',name:'Y'}], membership:{'/a':'missing'}, names:{'/a': 4}})]) {
    const s = harness(new Map([['stonesvn-workspace-organization-v1', raw]])).store
    assert.equal(s.projectGroup('/a'), '')
    assert.equal(s.workspaceName('/a'), 'a')
    assert.ok(s.organization.groups.length <= 1)
  }
})
