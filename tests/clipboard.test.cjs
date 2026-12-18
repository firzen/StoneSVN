const { test } = require('node:test')
const assert = require('node:assert/strict')
const fs = require('node:fs')
const vm = require('node:vm')
const ts = require('typescript')

test('desktop clipboard writes text through Tauri after an asynchronous lookup', async () => {
  const calls = []
  const context = {
    exports: {},
    navigator: { clipboard: { writeText() { throw new Error('WebView clipboard requires a user gesture') } } },
    require(name) {
      if (name === '@tauri-apps/api/core') return { isTauri: () => true }
      assert.equal(name, '@tauri-apps/plugin-clipboard-manager')
      return { writeText: async text => { calls.push(text) } }
    },
  }
  vm.runInNewContext(ts.transpileModule(fs.readFileSync('src/utils/clipboard.ts', 'utf8'), {
    compilerOptions: { module: ts.ModuleKind.CommonJS },
  }).outputText, context)
  const url = await Promise.resolve('https://svn.example.com/project/branches/test')
  await context.exports.writeClipboardText(url)
  assert.deepEqual(calls, [url])
})
