<template>
  <section class="text-compare" tabindex="-1" @keydown="shortcut">
        <div class="reader-tools"><slot name="view-controls" /><span class="toolbar-space"></span><div class="search-group"><span aria-hidden="true">⌕</span>
      <input ref="searchInput" v-model="query" type="search" :placeholder="t('diff.findPlaceholder')" :title="t('diff.findText')" :aria-label="t('diff.findText')" @keydown.enter.prevent="find($event.shiftKey ? -1 : 1)" />
      <span v-if="noMatch" class="no-match">{{ t('diff.noMatch') }}</span>
      <button :title="t('diff.previousMatch')" :aria-label="t('diff.previousMatch')" @click="find(-1)">‹</button><button :title="t('diff.nextMatch')" :aria-label="t('diff.nextMatch')" @click="find(1)">›</button>
      </div>
      <div class="font-controls"><button :aria-label="t('diff.decreaseFontSize')" :disabled="settings.diffFontSize <= 10" @click="updateSettings({ diffFontSize: settings.diffFontSize - 1 })">−</button><span>{{ settings.diffFontSize }}px</span><button :aria-label="t('diff.increaseFontSize')" :disabled="settings.diffFontSize >= 28" @click="updateSettings({ diffFontSize: settings.diffFontSize + 1 })">+</button></div>
      <button class="copy-button" :title="t('diff.copyAll')" :aria-label="t('diff.copyAll')" @click="copy"><svg viewBox="0 0 24 24" aria-hidden="true"><rect x="8" y="8" width="12" height="13" rx="2"/><path d="M15 5V3H4v13h2"/></svg></button>
    </div>
    <div class="version-headings" :style="split ? { gridTemplateColumns: `minmax(0, ${ratio}%) 44px minmax(0, 1fr) 10px` } : undefined"><span>{{ t('diff.oldRevision') }} <b>{{ originalLabel }}</b></span><i v-if="split"></i><span>{{ t('diff.newRevision') }} <b>{{ modifiedLabel }}</b></span></div>
    <div v-if="preparing" role="status">{{ t('diff.preparing') }}</div>
    <div class="panes" :class="{ split }" :style="{ '--ratio': `${ratio}%` }">
      <template v-for="side in sides" :key="side">
        <VirtualViewport :ref="value => setViewport(side, value)" :window-step="12" :item-count="displayRows.length" :row-height="rowHeight" :content-width="widths[side]" class="text-lines" :style="{ fontSize: `${settings.diffFontSize}px` }" @scroll="sync(side)">
          <template #default="{ start, end }">
            <div v-for="(row, offset) in displayRows.slice(start, end)" :key="start + offset" v-memo="[row, side, query, file, settings.diffFontSize]" class="text-row" :class="[row.kind === 'changed' ? (side === 'left' ? 'removed' : 'added') : row.kind, { empty: text(row, side) === undefined }]" :style="{ height: `${rowHeight}px`, lineHeight: `${rowHeight}px` }">
              <span class="line-number" :data-label="number(row, side)"></span>
              <span v-if="!split" class="marker" :data-label="row.kind === 'removed' ? '-' : row.kind === 'added' ? '+' : ''"></span>
              <code><span v-for="(part, index) in parts(row, side)" :key="index" :class="[part.kind, { 'word-change': part.changed, 'search-match': part.match }]">{{ part.text }}</span></code>
            </div>
          </template>
        </VirtualViewport>
        <div v-if="split && side === 'left'" class="bridge" role="separator" aria-orientation="vertical" tabindex="0" @pointerdown="startResize" @keydown.left.self.prevent="ratio = Math.max(20, ratio - 2)" @keydown.right.self.prevent="ratio = Math.min(80, ratio + 2)">
          <DiffConnectors :blocks="blocks" :row-height="rowHeight" :scroll-top="readScrollTop" @reveal="reveal" />
        </div>
      </template>
      <div class="overview" v-memo="[blocks, displayRows.length]"><button v-for="block in overviewBlocks" :key="block.index" :class="block.kind" :style="{ top: `${block.start / Math.max(1, displayRows.length) * 100}%` }" :aria-label="t('diff.nextChange')" @click="reveal(block.index)"></button></div>
    </div>
    <div class="reader-footer"><span>{{ t('diff.changeCount', { count: blocks.length }) }}</span><button :aria-label="t('diff.previousChange')" aria-keyshortcuts="ArrowLeft" :title="t('diff.previousChange') + ' (←)'" @click="navigate(-1)">↑</button><button :aria-label="t('diff.nextChange')" aria-keyshortcuts="ArrowRight" :title="t('diff.nextChange') + ' (→)'" @click="navigate(1)">↓</button><span v-if="split" class="sync-label">{{ t('diff.syncScroll') }}</span></div>
  </section>
</template>
<script setup lang="ts">
import { computed, shallowRef, nextTick, onBeforeUnmount, ref, watch, type ComponentPublicInstance } from 'vue'
import { useI18n } from 'vue-i18n'
import { ElMessage } from 'element-plus/es/components/message/index'
import DiffConnectors from './DiffConnectors.vue'
import VirtualViewport from './VirtualViewport.vue'
import { indexedRows, type RowIndex } from '@/utils/rowIndex'
import { measureRows, compareRows, unifiedRows, changedRange, syntaxReader, highlightParts, matchIndex, type CompareRow, type CompareBlock } from '@/utils/textCompare'
import { diffStats } from '@/utils/diffDocument'
import { writeClipboardText } from '@/utils/clipboard'
import { useSettings } from '@/composables/useSettings'
const props = defineProps<{ original: string; modified: string; file: string; originalLabel: string; modifiedLabel: string; split: boolean; diff: string }>()
const emit = defineEmits<{ stats: [value: { added: number; removed: number }] }>()
const { t } = useI18n(), { settings, updateSettings } = useSettings()
type Side = 'left' | 'right' | 'unified'
const viewports: Partial<Record<Side, InstanceType<typeof VirtualViewport>>> = {}
function setViewport(side: Side, value: Element | ComponentPublicInstance | null) { viewports[side] = value as InstanceType<typeof VirtualViewport> | undefined }
const indexed = shallowRef<RowIndex>()
const preparing = ref(false)
let worker: Worker | undefined
function stopWorker() {
  worker?.terminate()
  worker = undefined
}
function startWorker(type: 'index' | 'search') {
  const { split, original, modified, diff, file } = props
  const task = new Worker(new URL('../workers/compare.worker.ts', import.meta.url), { type: 'module' })
  worker = task
  task.onerror = () => {
    if (worker === task) fallback()
  }
  task.onmessage = ({ data }) => {
    if (worker !== task) return
    if (data.type === 'match') {
      if (data.id === searchId) showMatch(data.match)
    } else {
      indexed.value = data.index
      preparing.value = false
      // Release full strings and row objects. Only keep search state while searching.
      stopWorker()
    }
  }
  task.postMessage({ type, input: { split, original: split ? original : '', modified: split ? modified : '', diff, file } })
}
function fallback() {
  stopWorker()
  indexed.value = undefined
  preparing.value = false
}
watch(() => [props.split, props.original, props.modified, props.diff, props.file], (_, __, cleanup) => {
  indexed.value = undefined
  preparing.value = false
  if ((props.split ? props.original.length + props.modified.length : 0) + props.diff.length < 512_000) return
  cleanup(stopWorker)
  preparing.value = true
  try { startWorker('index') } catch { fallback() }
}, { immediate: true })
const rows = computed(() => {
  if (preparing.value || indexed.value) return []
  return props.split ? compareRows(props.original, props.modified, props.diff) : unifiedRows(props.diff)
})
const rowHeight = computed(() => Math.ceil(settings.diffFontSize * 1.5) + 6)
const sides = computed<Side[]>(() => props.split ? ['left', 'right'] : ['unified'])
const ratio = ref(50), top = ref(0), query = ref(''), noMatch = ref(false), searchInput = ref<HTMLInputElement>()
let activeBlock = -1, activeMatch = -1
const displayRows = computed(() => indexed.value
  ? indexedRows(indexed.value, props.original, props.modified, props.diff)
  : rows.value)

const layout = computed(() => indexed.value?.layout ?? measureRows(rows.value))
const blocks = computed(() => layout.value.blocks)
// Limit overlapping overview buttons. Keyboard navigation still visits every block.
const overviewBlocks = computed(() => {
  const all = blocks.value
  if (all.length <= 512) return all
  const markers: CompareBlock[] = []
  let previous = -1
  for (const block of all) {
    const position = Math.floor(block.start * 512 / displayRows.value.length)
    if (position !== previous) markers.push(block)
    previous = position
  }
  return markers
})
// Read inside the connector component so scrolling never invalidates the whole reader.
const readScrollTop = () => top.value
function reader(side: 'left' | 'right') {
  if (indexed.value) return syntaxReader('', props.file, side, indexed.value[side])
  return syntaxReader(props.split ? (side === 'left' ? props.original : props.modified) : rows.value, props.file, side)
}
const oldSyntax = computed(() => reader('left')), newSyntax = computed(() => reader('right'))
const widths = computed(() => {
  const { left, right } = layout.value
  const unit = settings.diffFontSize
  return { left: left * unit + 70, right: right * unit + 70, unified: Math.max(left, right) * unit + 90 }
})
function text(row: CompareRow, side: Side) { return side === 'left' ? row.left : side === 'right' ? row.right : row.right ?? row.left }
function number(row: CompareRow, side: Side) { return side === 'left' ? row.old : side === 'right' ? row.new : row.right !== undefined ? row.new : row.old }
// Keep nearby rows for back-scrolling without retaining every visited token.
const partCache = new Map<CompareRow, Partial<Record<Side, ReturnType<typeof highlightParts>>>>()
watch([query, () => props.file, () => props.diff, () => props.original, () => props.modified], () => partCache.clear(), { flush: 'sync' })
function parts(row: CompareRow, side: Side) {
  let entry = partCache.get(row)
  if (entry?.[side]) return entry[side]
  if (row.kind === 'meta') return [{ text: row.left || '', kind: 'meta', changed: false, match: false }]
  const value = text(row, side) || ''
  const old = side === 'left' || (side === 'unified' && row.right === undefined)
  const tokens = old ? oldSyntax.value(value, row.old || 1) : newSyntax.value(value, row.new || 1)
  const changed = row.change ?? (row.block !== undefined && row.left !== undefined && row.right !== undefined ? changedRange(value, old ? row.right : row.left) : undefined)
  const result = highlightParts(value, tokens, changed, query.value)
  if (!entry) {
    if (partCache.size >= 512) partCache.delete(partCache.keys().next().value!)
    entry = {}
    partCache.set(row, entry)
  }
  entry[side] = result
  return result
}
let lastScrollLeft = 0
function sync(side: Side) {
  const source = viewports[side]?.element
  if (!source || (source.scrollTop === top.value && source.scrollLeft === lastScrollLeft)) return
  // Update both native positions and both virtual windows in the same event.
  // Deferring to requestAnimationFrame makes the follower visibly one frame late.
  top.value = source.scrollTop
  lastScrollLeft = source.scrollLeft
  for (const other of sides.value) if (other !== side) viewports[other]?.setScrollPosition(source.scrollTop, source.scrollLeft)
}
function scroll(index: number) { for (const side of sides.value) viewports[side]?.scrollToIndex(index, 'center') }
function reveal(index: number) {
  activeBlock = index
  const row = blocks.value[index]?.start
  if (row !== undefined) scroll(row)
}
function navigate(direction: number) { if (blocks.value.length) reveal(activeBlock < 0 ? (direction > 0 ? 0 : blocks.value.length - 1) : (activeBlock + direction + blocks.value.length) % blocks.value.length) }
let searchId = 0
let searchTimer: ReturnType<typeof setTimeout> | undefined
const matchingRows = computed(() => matchIndex(rows.value, query.value))
function find(direction: number) {
  clearTimeout(searchTimer)
  if (!query.value || preparing.value) return
  if (indexed.value && !worker) {
    try { startWorker('search') } catch { fallback() }
  }
  if (worker) {
    worker.postMessage({ type: 'find', id: ++searchId, query: query.value, active: activeMatch, direction })
    return
  }
  showMatch(matchingRows.value(activeMatch, direction))
}
function showMatch(match?: { index: number; row: number }) {
  noMatch.value = !match
  if (!match) return
  activeMatch = match.index
  scroll(match.row)
}
function shortcut(event: KeyboardEvent) {
  if (event.defaultPrevented || event.isComposing) return
  if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === 'f') {
    event.preventDefault()
    event.stopPropagation()
    searchInput.value?.focus()
    return
  }
  if (event.key !== 'ArrowLeft' && event.key !== 'ArrowRight') return
  if (event.metaKey || event.ctrlKey || event.altKey || event.shiftKey) return
  const target = event.target
  if (target instanceof HTMLElement && (target.isContentEditable || target.closest('input, textarea, select'))) return
  if (!blocks.value.length) return
  event.preventDefault()
  event.stopPropagation()
  navigate(event.key === 'ArrowLeft' ? -1 : 1)
}
async function copy() { try { await writeClipboardText(props.diff); ElMessage.success(t('diff.copied')) } catch { ElMessage.error(t('diff.copyFailed')) } }
let stopResize: (() => void) | undefined
function startResize(event: PointerEvent) {
  if (event.button !== 0 || !event.isPrimary) return
  stopResize?.()
  const handle = event.currentTarget as HTMLElement
  const width = handle.parentElement!.getBoundingClientRect().width
  const initialRatio = ratio.value
  const move = (e: PointerEvent) => {
    if (e.pointerId !== event.pointerId) return
    const delta = (e.clientX - event.clientX) / width * 100
    ratio.value = Math.max(20, Math.min(80, initialRatio + delta))
  }
  handle.setPointerCapture(event.pointerId)
  stopResize = () => {
    handle.removeEventListener('pointermove', move)
    handle.removeEventListener('lostpointercapture', stopResize!)
    stopResize = undefined
  }
  handle.addEventListener('pointermove', move)
  handle.addEventListener('lostpointercapture', stopResize)
}
watch([query, displayRows], () => {
  searchId++
  clearTimeout(searchTimer)
  activeMatch = -1
  noMatch.value = false
  if (!query.value && indexed.value) stopWorker()
  if (query.value && !preparing.value) searchTimer = setTimeout(() => find(1), 150)
})
watch(() => props.diff, () => { emit('stats', diffStats(props.diff)); activeBlock = -1 }, { immediate: true })
let anchor: CompareRow | undefined
watch(displayRows, async (current, previous) => {
  const offset = Math.floor(top.value / rowHeight.value)
  anchor = previous?.slice(offset, offset + 1)[0] ?? anchor
  if (preparing.value || !anchor) return
  const row = anchor
  anchor = undefined
  await nextTick()
  if (row.block !== undefined) reveal(row.block)
  else {
    const index = Array.isArray(current) ? current.findIndex(r => r.old === row.old && r.new === row.new) : current.locate(row)
    if (index >= 0) scroll(index)
  }
})
onBeforeUnmount(() => { clearTimeout(searchTimer); stopResize?.() })
</script>
<style scoped>
.text-compare { container-type:inline-size; display:flex; flex:1; flex-direction:column; min-height:0; min-width:0; overflow:hidden; background:var(--app-color-diff-canvas); }
.versions { display:flex; justify-content:space-between; padding:8px 12px; background:var(--md-sys-color-surface-container-low); font-size:12px; }
.reader-tools {
  display:flex;
  flex-wrap:wrap;
  flex-shrink:0;
  align-items:center;
  gap:10px;
  min-height:var(--app-size-panel-header);
  padding:7px 12px;
  background:var(--md-sys-color-surface-container-low);
}
.reader-tools input { flex:1; max-width:320px; min-width:50px; padding:5px 8px; background:var(--md-sys-color-surface-container-lowest); border:1px solid var(--md-sys-color-outline-variant); border-radius:var(--app-radius-sm); color:var(--md-sys-color-on-surface); }
button { cursor:pointer; color:var(--md-sys-color-primary); background:transparent; border:0; }
.panes { position:relative; display:grid; grid-template-columns:minmax(0, 1fr) 10px; flex:1; min-height:0; overflow:hidden; }
.panes.split { grid-template-columns:minmax(0, var(--ratio)) 44px minmax(0, 1fr) 10px; }
.text-lines { font-family:var(--app-font-family-mono); }
.text-row { display:flex; white-space:pre; }
.line-number, .marker { flex:0 0 48px; text-align:right; padding-right:10px; user-select:none; color:var(--md-sys-color-on-surface-variant); background:var(--md-sys-color-surface-container-low); }
.line-number::before, .marker::before { content:attr(data-label); }
.marker { flex-basis:20px; text-align:center; }
code { padding-inline:8px; font:inherit; tab-size:8; color:var(--md-sys-color-on-surface); }
.added { background:var(--app-color-status-added-bg); }
.removed { background:var(--app-color-status-error-bg); }
.changed { background:color-mix(in srgb, var(--md-sys-color-info) 16%, var(--app-color-diff-canvas)); }
.empty { background:var(--md-sys-color-surface-container-low); }
.keyword { color:var(--md-sys-color-primary); font-weight:600; }.string { color:var(--app-color-status-error-text); }.number { color:var(--md-sys-color-info); }.comment { color:var(--app-color-status-added-text); }
.removed .word-change { background:color-mix(in srgb, var(--app-color-status-error-text) 22%, transparent); }
.added .word-change { background:color-mix(in srgb, var(--app-color-status-added-text) 24%, transparent); }
.text-row .search-match { background:var(--app-color-status-modified-bg); color:var(--app-color-status-modified-text); }
.bridge { position:relative; overflow:hidden; background:var(--md-sys-color-surface-container-low); cursor:col-resize; touch-action:none; contain:paint; user-select:none; }
.overview { position:relative; background:var(--md-sys-color-surface-container-low); }.overview button { position:absolute; width:8px; height:4px; padding:0; }
.reader-footer { display:flex; gap:10px; padding:6px 10px; border-top:1px solid var(--md-sys-color-outline-variant); font-size:12px; }.sync-label { margin-left:auto; }
.version-label { font-size:11px; color:var(--md-sys-color-on-surface-variant); white-space:nowrap; margin:0 6px; }
.meta { background:var(--app-color-diff-meta-bg); color:var(--app-color-diff-meta-text); }

.toolbar-space { flex:1; }
.search-group { display:flex; align-items:center; gap:3px; height:var(--app-size-control-sm); padding:0 4px; border:1px solid var(--md-sys-color-outline-variant); border-radius:var(--app-radius-sm); background:var(--md-sys-color-surface-container-lowest); }
.search-group input { border:0; background:transparent; width:160px; max-width:220px; padding:0 5px; height:28px; }
.search-group button { width:var(--app-size-action); padding:0; }
.reader-tools button { height:var(--app-size-action); border-radius:var(--app-radius-xs); }
.reader-tools button:hover:enabled { background:var(--md-sys-state-hover); }
.font-controls { display:flex; align-items:center; border-inline:1px solid var(--md-sys-color-outline-variant); padding:0 6px; font-size:11px; }
.font-controls button { width:var(--app-size-action); padding:0; }
.font-controls span { min-width:32px; text-align:center; }
.copy-button { width:var(--app-size-action); padding:5px; }
.copy-button svg { width:16px; height:16px; fill:none; stroke:currentColor; stroke-width:1.6; stroke-linecap:round; stroke-linejoin:round; }
.version-headings { display:grid; grid-template-columns:1fr 1fr; flex-shrink:0; border-bottom:1px solid var(--md-sys-color-outline-variant); background:var(--md-sys-color-surface-container-low); }
.version-headings span { padding:7px 12px; font-size:11px; color:var(--md-sys-color-on-surface-variant); overflow:hidden; text-overflow:ellipsis; white-space:nowrap; }
.version-headings b { margin-left:6px; font-weight:500; color:var(--md-sys-color-on-surface); }
@container (max-width: 660px) {
  .reader-tools { gap:6px; padding:3px 8px; }
  .version-headings span { padding:4px 8px; }
  .toolbar-space { display:none; }
  .search-group { flex:1; min-width:110px; }
  .search-group input { width:0; min-width:28px; }
  .font-controls { padding:0 2px; }
  .no-match { max-width:60px; overflow:hidden; text-overflow:ellipsis; white-space:nowrap; }
}
</style>
