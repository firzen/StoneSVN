const { test } = require('node:test')
const assert = require('node:assert/strict')
const fs = require('node:fs')
const vm = require('node:vm')
const ts = require('typescript')
function harness(workspace = '/work/project') {
  const source = fs.readFileSync('src/components/PropertyProjectTree.vue', 'utf8')
  const action = source.slice(source.indexOf('async function runContextAction'), source.indexOf('const viewport ='))
  const calls = []
  const context = {
    props: { workspace }, store: { operationBusy: false, setError: error => calls.push(['error', error]) },
    router: { push: async route => calls.push(['route', JSON.parse(JSON.stringify(route))]) },
    revealWorkspaceFile: async (...args) => calls.push(['reveal', ...args]),
    writeClipboardText: async text => calls.push(['copy', text]),
  }
  vm.runInNewContext(ts.transpileModule(action, { compilerOptions: { target: ts.ScriptTarget.ES2022 } }).outputText, context)
  return { context, calls, row: { type: 'entry', workspace, path: '目录/a@b.txt' }, run: context.runContextAction }
}
test('property tree context actions preserve the clicked target and root history', async () => {
  const h = harness()
  await h.run('reveal', h.row)
  await h.run('copy', h.row)
  await h.run('timeline', h.row)
  await h.run('timeline', { ...h.row, path: '目录', directory: true })
  await h.run('timeline', { ...h.row, path: '.' })
  assert.deepEqual(h.calls, [
    ['reveal', '/work/project', '目录/a@b.txt'], ['copy', '/work/project/目录/a@b.txt'],
    ['route', { name: 'log', query: { path: '目录/a@b.txt', workspace: '/work/project', kind: 'file' } }],
    ['route', { name: 'log', query: { path: '目录', workspace: '/work/project', kind: 'dir' } }],
    ['route', { name: 'log', query: {} }],
  ])
})
test('property tree copies Windows absolute paths and leaves root intact', async () => {
  const h = harness('C:\\work\\project\\')
  await h.run('copy', h.row)
  await h.run('copy', { ...h.row, path: '.' })
  assert.deepEqual(h.calls, [['copy', 'C:\\work\\project\\目录\\a@b.txt'], ['copy', 'C:\\work\\project\\']])
})
test('property tree rejects busy, stale and placeholder rows and reports errors', async () => {
  const h = harness()
  await h.run('timeline', { ...h.row, type: 'loading' })
  await h.run('timeline', { ...h.row, workspace: '/old' })
  h.context.store.operationBusy = true
  await h.run('copy', h.row)
  assert.equal(h.calls.length, 0)
  h.context.store.operationBusy = false
  h.context.revealWorkspaceFile = async () => { throw new Error('missing target') }
  await h.run('reveal', h.row)
  assert.deepEqual(h.calls, [['error', 'Error: missing target']])
})
