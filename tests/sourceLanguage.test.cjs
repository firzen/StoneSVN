const { test } = require('node:test')
const assert = require('node:assert/strict')
const fs = require('node:fs'), ts = require('typescript'), vm = require('node:vm')
const context = { exports: {} }
vm.runInNewContext(ts.transpileModule(fs.readFileSync('src/utils/sourceLanguage.ts', 'utf8'), { compilerOptions: { module: ts.ModuleKind.CommonJS } }).outputText, context)
const { sourceLanguage } = context.exports
test('syntax detection handles SVN historical targets and preserves username at signs', () => {
  for (const suffix of ['@3304', '@HEAD', '@BASE', '@{2026-12-26}', '@', '']) {
    assert.equal(sourceLanguage('https://qi@svn.example/svn/model.php' + suffix), 'php')
  }
  assert.equal(sourceLanguage('C:\\work\\example.TS@12'), 'typescript')
  assert.equal(sourceLanguage('/work/test.py@name.py@12'), 'python')
  assert.equal(sourceLanguage('/work/README@12'), 'plaintext')
})
