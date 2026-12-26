const { test } = require('node:test')
const assert = require('node:assert/strict')
const fs = require('node:fs')
const ts = require('typescript')
const vm = require('node:vm')
const vue = require('vue')

test('unified preview skips full reads and switching files discards late split results', async () => {
  const calls = []
  const props = vue.reactive({
    workspacePath: '/wc',
    result: { preview_kind: 'text', path: 'a.php', source_path: 'https://example.org/a.php@7', compare_old: 6, compare_new: 7 },
  })
  const mocks = {
    vue: { ...vue, onBeforeUnmount() {} },
    'vue-i18n': { useI18n: () => ({}) },
    'element-plus/es/components/message/index': {},
    '@/composables/useSettings': { useSettings: () => ({ settings: { diffView: 'unified' } }) },
    '@/api/svn': { svnCompareContents: (...args) => new Promise(resolve => calls.push({ args, resolve })) },
  }
  const context = { exports: {}, defineExpose() {}, defineProps: () => props, defineEmits: () => () => {}, require: name => mocks[name] }
  const script = fs.readFileSync('src/components/FilePreview.vue', 'utf8').match(/<script setup lang="ts">([\s\S]*?)<\/script>/)[1]
  const code = ts.transpileModule(script + '\nexports.state = { view, contents }', {
    compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2020 },
  }).outputText
  const scope = vue.effectScope()
  scope.run(() => vm.runInNewContext(code, context))
  const { view, contents } = context.exports.state
  assert.equal(calls.length, 0)
  view.value = 'split'
  await vue.nextTick()
  assert.deepEqual(calls[0].args, ['/wc', props.result.source_path, 6, 7, undefined])
  props.result = { preview_kind: 'text', path: 'b.php' }
  await vue.nextTick()
  calls[1].resolve({ original: 'b', modified: 'B' })
  calls[0].resolve({ original: 'a', modified: 'A' })
  await new Promise(resolve => setImmediate(resolve))
  assert.equal(contents.value.original, 'b')
  view.value = 'unified'
  await vue.nextTick()
  view.value = 'split'
  await vue.nextTick()
  assert.equal(calls.length, 2)
  scope.stop()
})
