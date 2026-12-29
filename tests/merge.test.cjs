const { test } = require('node:test')
const assert = require('node:assert/strict')
const ts = require('typescript')
const fs = require('node:fs')
const api = {}
const source = fs.readFileSync('src/utils/merge.ts', 'utf8')
new Function('exports', ts.transpileModule(source, {
  compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022 },
}).outputText)(api)

test('pasting mixed ranges selects both endpoints and deduplicates overlapping picks', () => {
  const values = api.parseRevisions('1256,1258,1260-1265, r1262, 1264-1265')
  assert.deepEqual(values, [1256, 1258, 1260, 1261, 1262, 1263, 1264, 1265])
  assert.equal(api.formatRevisions(values.filter(r => r !== 1263)), '1256,1258,1260-1262,1264-1265')
})

test('malformed or excessive selections cannot silently become merge-all', () => {
  for (const input of ['0', '1,', '3-2', '4--6', '1-999999999', '9007199254740992', '1,xyz']) {
    assert.equal(api.parseRevisions(input), null, input)
  }
  assert.deepEqual(api.parseRevisions(''), [])
})

test('merge preview distinguishes property and tree conflicts and retains spaces in paths', () => {
  const rows = api.mergeNotifications("--- Merging r5 into '.':\r\nA    two words.txt\r\nUC   config\n   C folder\n U   .\nText conflicts: 1")
  assert.deepEqual(rows.map(row => [row.path, row.action]), [
    ['two words.txt', 'added'], ['config', 'conflict'], ['folder', 'conflict'], ['.', 'updated'],
  ])
})

function timeline(source, options = {}) {
  const vue = require('vue')
  const store = { currentPath: '/wc', mergeMessages: {}, setOperationBusy(value) { this.operationBusy = value } }
  let fresh = { head: 2, eligible: [8193, 8242] }
  const calls = []
  const mocks = {
    '@/components/icons/materialIcons': {},
    vue: { ...vue, onMounted() {} },
    'vue-router': { useRouter: () => ({}) },
    'vue-i18n': { useI18n: () => ({ t: (key, args) => args?.revisions || key }) },
    '@/stores/workspace': { useWorkspaceStore: () => store },
    '@/composables/useWorkspace': { useWorkspace: () => ({ refreshStatusAfterMutation: async () => true }) },
    '@/utils/merge': api,
    '@/api/svn': {
      mergePlan: async () => fresh,
      ...options,
      svnMerge: async (path, plan, revisions, preview) => {
        calls.push([plan.head, revisions, preview])
        if (!preview) {
          if (options.sourceLog) return { plan, output: 'U    example', source_log: options.sourceLog }
          throw new Error('MERGE_DIRTY')
        }
        if (fresh.head === 4) return { plan: fresh, output: '', missing: ['logs/file.log'], source_log: [{ revision: 8242 }] }
        return { plan: fresh, output: options.output ?? 'U    example' }
      },
    },
  }
  const script = fs.readFileSync('src/components/TimelineMerge.vue', 'utf8').split('<script setup lang="ts">')[1].split('</script>')[0]
  const code = ts.transpileModule(script, { compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022 } }).outputText
  const props = vue.reactive({ workspace: '/wc', source, rows: [], info: { repository_root: 'repo', url: 'repo/trunk' } })
  const ui = new Function('require', 'exports', 'defineProps', 'defineExpose', 'localStorage', code +
    '\nreturn { plan, input, failure, preview, previewSelected, previewMenuAction, allRevisions, revisionCount, affectedCount, needsConfirmation, confirmed, execute, sourceLog, loadPlan, eligible, merged, selectRevisions, selected }')(name => mocks[name], {}, () => props, () => {}, { getItem() {}, setItem() {} })
  return { ui, props, calls, store, update(plan) { fresh = plan } }
}

test('eligible rows are selectable before lazy history resolves and old history cannot replace a refresh', async () => {
  const { nextTick } = require('vue')
  const history = []
  const { ui, props, update } = timeline('^/fast', {
    mergedHistory: () => new Promise(resolve => history.push(resolve)),
  })
  props.rows = [{ revision: 8193 }]
  await ui.loadPlan()
  await nextTick()
  assert.equal(history.length, 0)
  props.rows.push({ revision: 101 })
  await nextTick()
  assert.equal(history.length, 1)
  ui.selectRevisions([8193], true)
  assert.ok(ui.selected.value.has(8193))
  assert.ok(timeline('^/fast').ui.eligible.value.has(8193))
  assert.equal(timeline('^/another').ui.plan.value, undefined)
  update({ head: 5, eligible: [8193] })
  await ui.loadPlan()
  await nextTick()
  history[1]([101])
  await nextTick()
  history[0]([999])
  await nextTick()
  assert.deepEqual([...ui.merged.value], [101])
})

test('preview retains pasted revisions and writes only against the reviewed plan', async () => {
  const { ui, calls, update } = timeline('^/feature')
  const initial = { head: 1, eligible: [8193, 8242] }
  ui.plan.value = initial
  ui.input.value = '8193,8242'
  await ui.preview([8193, 8242])
  await ui.execute()
  assert.deepEqual(calls, [[1, [8193, 8242], true], [2, [8193, 8242], false]])
  assert.equal(ui.failure.value, 'merge.dirty')
  assert.equal(ui.input.value, '8193,8242')
  update({ head: 3, eligible: [8242] })
  await ui.preview([8193, 8242])
  assert.equal(ui.failure.value, '8193')
  await ui.execute()
  assert.equal(calls.length, 3)
  update({ head: 4, eligible: [8242] })
  await ui.preview([8242])
  assert.match(ui.failure.value, /E195016/)
  assert.equal(ui.sourceLog.value[0].revision, 8242)
  await ui.execute()
  assert.equal(calls.length, 4)
  assert.equal(ui.input.value, '8193,8242')
})

test('clearing the final selection cannot trigger a full merge, even with an invalid range', async () => {
  const { ui, calls } = timeline('^/selected-only')
  await ui.loadPlan()
  ui.selectRevisions([8193], true)
  await ui.previewSelected()
  ui.selectRevisions([8193], false)
  await ui.previewSelected()
  ui.input.value = '8242,42'
  assert.deepEqual([...ui.selected.value], [42, 8242])
  await ui.previewSelected()
  await ui.previewMenuAction('unknown')
  assert.deepEqual(calls, [[2, [8193], true]])
})

test('explicit merge-all uses the refreshed scope and counts distinct paths', async () => {
  const { ui, calls, update } = timeline('^/all', { output: 'U    file\n U   file\n U   .' })
  await ui.loadPlan()
  ui.selectRevisions([8193], true)
  update({ head: 5, eligible: [8193, 8242, 8250] })
  await ui.previewMenuAction('all')
  assert.equal(ui.allRevisions.value, true)
  assert.equal(ui.revisionCount.value, 3)
  assert.equal(ui.affectedCount.value, 2)
  assert.deepEqual(calls, [[2, null, true]])
})

test('conflicts require fresh confirmation for both selected and full merges', async () => {
  for (const output of ['C    text', ' C   prop', '   C tree', '  Text conflicts: 1']) {
    const { ui, calls } = timeline('^/conflicts', { output })
    await ui.loadPlan()
    await ui.previewMenuAction('all')
    assert.equal(ui.needsConfirmation.value, true)
    await ui.execute()
    assert.equal(calls.length, 1)
    ui.confirmed.value = true
    await ui.preview([8193])
    assert.equal(ui.confirmed.value, false)
    await ui.execute()
    assert.equal(calls.length, 2)
    ui.confirmed.value = true
    await ui.execute()
    assert.deepEqual(calls[2], [2, [8193], false])
  }
})

test('merge message retains its header and full original messages in revision order', () => {
  const header = 'Merge r3,5 from ^/feature into ^/trunk'
  assert.equal(api.mergeCommitMessage(header, [
    { revision: 5, message: 'Second\n\nDetails' },
    { revision: 4, message: '' },
    { revision: 3, message: 'First' },
  ]), header + '\n\nFirst\n-----\nSecond\n\nDetails')
  assert.equal(api.mergeCommitMessage(header, []), header)
})

test('successful merge stores complete original messages from execution, beyond loaded rows', async () => {
  const { ui, store } = timeline('^/messages', { sourceLog: [
    { revision: 8242, message: 'Later\nDetails' }, { revision: 8193, message: 'Earlier' },
  ] })
  await ui.loadPlan()
  await ui.previewMenuAction('all')
  await ui.execute()
  assert.match(store.mergeMessages['/wc'], /^Merge r8193,8242 from \^\/messages into /)
  assert.ok(store.mergeMessages['/wc'].endsWith('\n\nEarlier\n-----\nLater\nDetails'))
})
