const { test } = require('node:test')
const assert = require('node:assert/strict')
const fs = require('node:fs'), ts = require('typescript'), vm = require('node:vm')
function harness(preview = () => ({ diff: "patch" })) {
  const calls = []
  const native = async (command, args) => { calls.push({ command, args }); if (command === 'svn_file_preview') return preview(args); return command === 'git_configure' ? '/git/bin/git' : { success: true } }
  const mocks = { '@tauri-apps/api/core': { invoke: native }, './connection': { invokeWithConnectionPrompt: native } }
  const context = { exports: {}, localStorage: { getItem: () => '' }, require: name => mocks[name] }
  vm.runInNewContext(ts.transpileModule(fs.readFileSync('src/api/svn.ts', 'utf8'), { compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2020 } }).outputText, context)
  return { api: context.exports, calls }
}
test('existing SVN calls never configure Git and keep their original commands', async () => {
  const { api, calls } = harness(); api.registerRepository('/svn', 'svn')
  await api.svnStatus('/svn'); await api.svnInfo('/svn')
  assert.deepEqual(calls.map(c => c.command), ['svn_status', 'svn_info'])
})
test('the existing commit API dispatches Git once, with exact selection and no separate staging or SVN connection', async () => {
  const { api, calls } = harness(); api.registerRepository('/git', 'git')
  await api.svnCommit('/git', 'message', ['a.txt', '中文.txt'])
  assert.deepEqual(calls.map(c => c.command), ['git_configure', 'git_workspace_command'])
  assert.equal(calls[1].args.command, 'svn_commit')
  assert.deepEqual(Array.from(calls[1].args.args.files), ['a.txt', '中文.txt'])
  await api.svnPropertyDetails('/git', 'a.txt')
  assert.equal(calls[2].args.command, 'svn_property_details')
})
test('shared filesystem actions keep using their existing native handlers in a Git workspace', async () => {
  const { api, calls } = harness(); api.registerRepository('/git', 'git')
  await api.workspaceChildren('/git', '.')
  await api.openWorkspaceFile('/git', 'a.txt')
  assert.deepEqual(calls.map(c => c.command), ['workspace_children', 'open_workspace_file'])
})

test('pinned previews share pending and completed reads, while local files stay fresh', async () => {
  const { api, calls } = harness()
  const file = 'https://example.org/repo/a.php@7'
  const first = api.svnFilePreview('/wc', file, 6, 7, true)
  const opened = api.svnFilePreview('/wc', file, 6, 7)
  assert.equal(await first, await opened)
  await api.svnFilePreview('/wc', file, 6, 7)
  assert.equal(calls.length, 1)
  await api.svnFilePreview('/wc', file, 5, 7)
  await api.svnFilePreview('/other', file, 6, 7)
  await api.svnFilePreview('/wc', 'a.php')
  await api.svnFilePreview('/wc', 'a.php')
  assert.equal(calls.length, 5)
})

test('failed silent previews retry on open and oversized patches are released', async () => {
  let attempts = 0
  const { api } = harness(() => {
    if (!attempts++) throw Error('offline')
    return { diff: 'a'.repeat(1_000_001) }
  })
  const file = 'https://example.org/repo/a.php@7'
  const background = api.svnFilePreview('/wc', file, 6, 7, true)
  const opened = api.svnFilePreview('/wc', file, 6, 7)
  await assert.rejects(background, /offline/)
  assert.equal((await opened).compare_new, 7)
  await api.svnFilePreview('/wc', file, 6, 7)
  assert.equal(attempts, 3)
})
