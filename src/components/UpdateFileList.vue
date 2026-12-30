<template>
  <div class="file-list">
    <div class="file-toolbar">
      <div v-if="counts.length > 1" class="status-filters segments" role="group" :aria-label="$t('commit.status')">
        <button type="button" :class="{ active: !status }" :aria-pressed="!status" @click="status = ''">{{ $t('update.allItems') }} {{ rows.length }}</button>
        <button v-for="entry in counts" :key="entry.status" type="button" :class="{ active: status === entry.status }"
          :aria-pressed="status === entry.status" @click="status = entry.status">{{ $t(getStatusLabelKey(entry.status)) }} {{ entry.count }}</button>
      </div>
      <el-input v-model="query" clearable :placeholder="$t('update.searchFiles')" :aria-label="$t('update.searchFiles')" class="file-search"><template #prefix><el-icon><Search /></el-icon></template></el-input>
      <el-checkbox v-model="grouped" size="small">{{ $t('update.groupDirectory') }}</el-checkbox>
    </div>
    <div v-if="pageSize && filtered.length > pageSize" class="file-pages">
      <el-button size="small" text :disabled="offset === 0" @click="offset -= pageSize">{{ $t('update.previousPage') }}</el-button>
      <span aria-live="polite">{{ offset + 1 }}–{{ offset + visibleRows.length }} / {{ filtered.length }}</span>
      <el-button size="small" text :disabled="offset + pageSize >= filtered.length" @click="offset += pageSize">{{ $t('update.nextPage') }}</el-button>
    </div>
    <el-dropdown v-if="target" ref="menu" virtual-triggering :virtual-ref="anchor" trigger="contextmenu"
      placement="bottom-start" popper-class="app-context-menu" :show-arrow="false" @visible-change="visibility" @command="command">
      <template #dropdown><el-dropdown-menu><el-dropdown-item command="copy">{{ $t('update.copyPath') }}</el-dropdown-item></el-dropdown-menu></template>
    </el-dropdown>
    <div ref="scroll" class="file-scroll">
      <div class="file-head"><span>{{ $t('commit.status') }}</span><span>{{ $t('commit.file') }}</span><span>{{ $t('common.action') }}</span></div>
      <template v-for="group in groups" :key="group.path">
        <button v-if="grouped" class="directory-heading" type="button" :aria-expanded="!collapsed.has(group.path)" @click="toggleGroup(group.path)">
          <span>{{ collapsed.has(group.path) ? '▸' : '▾' }}</span><el-icon><Folder /></el-icon><span class="directory-path">{{ group.path }}</span><span>{{ group.rows.length }}</span>
        </button>
        <template v-if="!grouped || !collapsed.has(group.path)">
          <div v-for="row in group.rows" :key="row.path" class="file-row" :class="{ selected: selected === row.path }" @click="selected = row.path" @dblclick="$emit('diff', row)">
            <span><el-tag size="small" :type="tagType(row.status)" :class="getStatusClass(row.status)">{{ $t(getStatusLabelKey(row.status)) }}</el-tag></span>
            <button type="button" class="file-name" :title="row.path" @keydown.enter.prevent="$emit('diff', row)"
              @contextmenu.prevent="open($event, row)" @keydown.shift.f10.prevent="open($event, row)" @keydown.context-menu.prevent="open($event, row)">
              <el-icon><Folder v-if="row.directory" /><Document v-else /></el-icon>
              <span class="file-text">{{ row.path }}</span>
            </button>
            <button type="button" class="diff-action" @click.stop="$emit('diff', row)" @dblclick.stop>{{ $t('update.viewDiff') }}</button>
          </div>
        </template>
      </template>
      <div v-if="!filtered.length" class="file-empty">{{ rows.length ? $t('update.noMatches') : emptyText }}</div>
    </div>
  </div>
</template>
<script setup lang="ts">
import { computed, nextTick, ref, watch } from 'vue'
import { useRowMenu } from '@/composables/useRowMenu'
import { useI18n } from 'vue-i18n'
import { ElMessage } from 'element-plus/es/components/message/index'
import { getStatusClass, getStatusLabelKey } from '@/composables/useSvnStatus'
import { filterUpdateRows, pathParts, type UpdateListRow } from '@/utils/updateFiles'
const props = defineProps<{ rows: UpdateListRow[]; emptyText: string; pageSize?: number }>()
defineEmits<{ diff: [row: UpdateListRow] }>()
const { t } = useI18n()
const status = ref(''), query = ref(''), selected = ref('')
const grouped = ref(false)
const collapsed = ref(new Set<string>())
const counts = computed(() => {
  const map = new Map<string, number>()
  for (const row of props.rows) map.set(row.status, (map.get(row.status) || 0) + 1)
  return [...map].map(([status, count]) => ({ status, count })).sort((a, b) => Number(b.status === 'conflicted') - Number(a.status === 'conflicted') || a.status.localeCompare(b.status))
})
watch(counts, entries => { if (entries.length < 2 || !entries.some(entry => entry.status === status.value)) status.value = '' })
defineExpose({
  async showConflicts() {
    offset.value = 0
    query.value = ''
    collapsed.value.clear()
    status.value = counts.value.length > 1 ? 'conflicted' : ''
    await nextTick()
    if (scroll.value) {
      scroll.value.scrollTop = 0
      scroll.value.querySelector<HTMLButtonElement>('.file-name')?.focus()
    }
  },
})
const scroll = ref<HTMLElement | null>(null)
const filtered = computed(() => filterUpdateRows(props.rows, status.value, query.value))
const offset = ref(0)
const visibleRows = computed(() => props.pageSize ? filtered.value.slice(offset.value, offset.value + props.pageSize) : filtered.value)
watch(filtered, () => { offset.value = 0 })
const groups = computed(() => {
  if (!grouped.value) return [{ path: '', rows: visibleRows.value }]
  const map = new Map<string, UpdateListRow[]>()
  for (const row of visibleRows.value) {
    const directory = pathParts(row.path).directory
    if (!map.has(directory)) map.set(directory, [])
    map.get(directory)!.push(row)
  }
  return [...map].map(([path, rows]) => ({ path, rows }))
})
const toggleGroup = (path: string) => { if (collapsed.value.has(path)) collapsed.value.delete(path); else collapsed.value.add(path) }
const tagType = (status: string) => {
  if (status === 'conflicted' || status === 'deleted') return 'danger'
  if (status === 'added') return 'success'
  if (status === 'modified' || status === 'missing' || status === 'obstructed') return 'warning'
  return 'info'
}
const copyPath = async (path: string) => {
  try { await navigator.clipboard.writeText(path); ElMessage.success(t('update.pathCopied')) }
  catch { ElMessage.error(t('update.copyFailed')) }
}
const { menu, target, anchor, open, visibility, command, clear } = useRowMenu<UpdateListRow>((_, row) => copyPath(row.path))
watch(visibleRows, () => {
  clear()
  if (scroll.value) scroll.value.scrollTop = 0
})
</script>
<style scoped>
.file-list { display: flex; flex: 1; min-height: 0; flex-direction: column; }
.file-toolbar { display: flex; align-items: center; flex-wrap: wrap; gap: 4px 12px; padding: 4px 12px; border-bottom: 1px solid var(--workbench-border); }
.file-pages { display: flex; align-items: center; justify-content: center; gap: 8px; font-variant-numeric: tabular-nums; }
.status-filters { flex-wrap: wrap; }
.file-search { margin-left: auto; width: 220px; }
.file-scroll { flex: 1; min-height: 0; overflow: auto; }
.file-head, .file-row { display: grid; grid-template-columns: 110px minmax(0, 1fr) 130px; align-items: center; gap: 8px; padding: 3px 12px; }
.file-head { position: sticky; top: 0; z-index: 1; background: var(--workbench-heading); color: var(--commit-muted); }
.file-row { box-sizing: border-box; min-height: 32px; padding-top: 2px; padding-bottom: 2px; border-bottom: 1px solid var(--workbench-border); }
.file-row:hover { background: var(--workbench-hover); }
.file-row.selected { background: var(--workbench-selected); }
.file-row .status-added { background: var(--app-color-status-added-bg); color: var(--app-color-status-added-text); border-color: transparent; }
.file-row .status-modified, .file-row .status-replaced { background: var(--app-color-status-modified-bg); color: var(--app-color-status-modified-text); border-color: transparent; }
.file-row .status-deleted, .file-row .status-conflicted, .file-row .status-obstructed, .file-row .status-missing { background: var(--app-color-status-error-bg); color: var(--app-color-status-error-text); border-color: transparent; }
.file-row .status-unversioned { background: var(--app-color-status-unversioned-bg); color: var(--app-color-status-unversioned-text); border-color: transparent; }
.file-name { display: flex; align-items: center; gap: 6px; width: 100%; min-width: 0; padding: 0; line-height: 20px; border: 0; background: transparent; color: var(--commit-text); font: inherit; text-align: left; cursor: pointer; }
.diff-action { height: var(--app-size-action); padding: 0 6px; background: transparent; border: 0; border-radius: 4px; color: var(--commit-accent); font: inherit; cursor: pointer; }
.diff-action:hover { background: var(--workbench-selected); }
.file-name > .el-icon { flex-shrink: 0; }
.file-text { min-width: 0; white-space: normal; overflow-wrap: anywhere; font-family: var(--app-font-family-mono); }
.directory-heading { display: flex; width: 100%; align-items: center; gap: 6px; padding: 5px 12px; border: 0; border-bottom: 1px solid var(--workbench-border); background: var(--workbench-toolbar); color: var(--commit-muted); font: inherit; text-align: left; cursor: pointer; }
.directory-path { overflow-wrap: anywhere; }
.file-empty { padding: 24px 12px; text-align: center; color: var(--commit-muted); }
button:focus-visible { outline: 2px solid var(--commit-accent); outline-offset: -2px; }
@media (max-width: 650px) { .file-head, .file-row { grid-template-columns: 84px minmax(0, 1fr) 96px; gap: 6px; padding-left: 8px; padding-right: 8px; } .file-search { flex: 1; min-width: 150px; } }
</style>
