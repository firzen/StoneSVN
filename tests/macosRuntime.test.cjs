const { test } = require('node:test')
const assert = require('node:assert/strict')
const { spawnSync } = require('node:child_process')

test('pinned macOS runtime rejects tampering, unsafe archives and raised deployment targets', () => {
  const result = spawnSync(process.platform === 'win32' ? 'python' : 'python3', ['scripts/test_reuse_macos_svn.py'], {
    encoding: 'utf8', env: { ...process.env, PYTHONDONTWRITEBYTECODE: '1' }, timeout: 30000,
  })
  assert.equal(result.status, 0, `${result.error || ''}\n${result.stdout}\n${result.stderr}`)
  assert.match(result.stderr, /Ran 10 tests/)
})
