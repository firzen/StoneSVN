const { test } = require('node:test')
const assert = require('node:assert/strict')
const fs = require('node:fs')
const ts = require('typescript')
const vm = require('node:vm')
const context = { exports: {} }
vm.runInNewContext(ts.transpileModule(fs.readFileSync('src/utils/updateFiles.ts', 'utf8'), { compilerOptions: { module: ts.ModuleKind.CommonJS } }).outputText, context)
const { pathParts, filterUpdateRows } = context.exports

test('update paths preserve Unicode and split Windows and root paths for display', () => {
  assert.equal(pathParts('目录\\子目录\\中文 @.txt').directory, '目录/子目录/')
  assert.equal(pathParts('目录\\子目录\\中文 @.txt').name, '中文 @.txt')
  assert.equal(pathParts('README.md').directory, '.')
  assert.equal(pathParts('docs/').name, 'docs')
})
test('update filters combine status and path search, prioritize conflicts and never mutate input', () => {
  const rows = [{ path: 'src/z.ts', status: 'modified' }, { path: 'docs/new.md', status: 'added' }, { path: 'src/a.ts', status: 'modified' }, { path: 'z/conflict.ts', status: 'conflicted' }]
  const sorted = filterUpdateRows(rows, '', '')
  assert.equal(sorted[0].status, 'conflicted')
  assert.deepEqual(Array.from(filterUpdateRows(rows, 'modified', ' SRC/ '), row => row.path), ['src/a.ts', 'src/z.ts'])
  assert.equal(filterUpdateRows(rows, 'deleted', '').length, 0)
  assert.equal(rows[0].path, 'src/z.ts')
})

test('incoming file pages bound rendered rows and search across the entire revision', async () => {
  const vue = require('vue')
  const rows = Array.from({ length: 10001 }, (_, i) => ({ path: String(i).padStart(5, '0'), status: 'modified' }))
  const source = fs.readFileSync('src/components/UpdateFileList.vue', 'utf8').match(/<script setup lang="ts">([\s\S]*?)<\/script>/)[1]
  const mocks = {
    vue, 'vue-i18n': { useI18n: () => ({}) }, '@/utils/updateFiles': context.exports,
    '@/composables/useRowMenu': { useRowMenu: () => ({ clear() {} }) },
  }
  const scope = {
    exports: {}, defineProps: () => ({ rows, pageSize: 100 }), defineExpose() {}, defineEmits() {},
    require: name => mocks[name] || {},
  }
  vm.runInNewContext(ts.transpileModule(source + '\nexports.page = { offset, visibleRows, query, grouped, groups }',
    { compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022 } }).outputText, scope)
  const { offset, visibleRows, query, grouped, groups } = scope.exports.page
  assert.equal(visibleRows.value.length, 100)
  offset.value = 10000
  grouped.value = true
  assert.equal(groups.value[0].rows.length, 1)
  query.value = '00500'
  await vue.nextTick()
  assert.equal(offset.value, 0)
  assert.equal(visibleRows.value[0].path, '00500')
})
