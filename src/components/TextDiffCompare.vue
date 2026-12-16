<template>
  <section class="text-compare" @keydown="shortcut">
        <div class="reader-tools"><slot name="view-controls" /><span class="toolbar-space"></span><div class="search-group"><span aria-hidden="true">⌕</span>
      <input ref="searchInput" v-model="query" type="search" :placeholder="t('diff.findPlaceholder')" :title="t('diff.findText')" :aria-label="t('diff.findText')" @keydown.enter.prevent="find($event.shiftKey ? -1 : 1)" />
      <span v-if="noMatch" class="no-match">{{ t('diff.noMatch') }}</span>
      <button :title="t('diff.previousMatch')" :aria-label="t('diff.previousMatch')" @click="find(-1)">‹</button><button :title="t('diff.nextMatch')" :aria-label="t('diff.nextMatch')" @click="find(1)">›</button>
      </div>
      <div class="font-controls"><button :aria-label="t('diff.decreaseFontSize')" :disabled="settings.diffFontSize <= 10" @click="updateSettings({ diffFontSize: settings.diffFontSize - 1 })">−</button><span>{{ settings.diffFontSize }}px</span><button :aria-label="t('diff.increaseFontSize')" :disabled="settings.diffFontSize >= 28" @click="updateSettings({ diffFontSize: settings.diffFontSize + 1 })">+</button></div>
      <button class="copy-button" :title="t('diff.copyAll')" :aria-label="t('diff.copyAll')" @click="copy"><svg viewBox="0 0 24 24" aria-hidden="true"><rect x="8" y="8" width="12" height="13" rx="2"/><path d="M15 5V3H4v13h2"/></svg></button>
    </div>
    <div class="version-headings" :style="split ? { gridTemplateColumns: `minmax(0, ${ratio}%) 44px minmax(0, 1fr) 10px` } : undefined"><span>{{ t('diff.oldRevision') }} <b>{{ originalLabel }}</b></span><i v-if="split"></i><span>{{ t('diff.newRevision') }} <b>{{ modifiedLabel }}</b></span></div>
    <div class="panes" :class="{ split }" :style="{ '--ratio': `${ratio}%` }">
      <template v-for="side in sides" :key="side">
        <VirtualViewport :ref="value => setViewport(side, value)" :window-step="12" :item-count="displayRows.length" :row-height="rowHeight" :content-width="widths[side]" class="text-lines" :style="{ fontSize: `${settings.diffFontSize}px` }" @scroll="sync(side)">
          <template #default="{ start, end }">
            <div v-for="(row, offset) in displayRows.slice(start, end)" :key="start + offset" v-memo="[row, side, query, settings.diffFontSize]" class="text-row" :class="[row.kind === 'changed' ? (side === 'left' ? 'removed' : 'added') : row.kind, { empty: text(row, side) === undefined }]" :style="{ height: `${rowHeight}px`, lineHeight: `${rowHeight}px` }">
              <span class="line-number" :data-label="number(row, side)"></span>
              <span v-if="!split" class="marker" :data-label="row.kind === 'removed' ? '-' : row.kind === 'added' ? '+' : ''"></span>
              <code><span v-for="(part, index) in parts(row, side)" :key="index" :class="[part.kind, { 'word-change': part.changed, 'search-match': part.match }]">{{ part.text }}</span></code>
            </div>
          </template>
        </VirtualViewport>
        <div v-if="split && side === 'left'" class="bridge" role="separator" aria-orientation="vertical" tabindex="0" @pointerdown="startResize" @keydown.left.prevent="ratio = Math.max(20, ratio - 2)" @keydown.right.prevent="ratio = Math.min(80, ratio + 2)">
          <svg width="44" height="100%" aria-hidden="true"><path v-for="link in links" :key="link.index" :d="link.path" :class="link.kind" /></svg>
          <button v-for="link in links" :key="link.index" class="jump" :style="{ top: `${link.y}px` }" :aria-label="t('diff.nextChange')" @pointerdown.stop @click="reveal(link.index)">›</button>
        </div>
      </template>
      <div class="overview" v-memo="[blocks, rows.length]"><button v-for="block in blocks" :key="block.index" :class="block.kind" :style="{ top: `${block.start / Math.max(1, rows.length) * 100}%` }" :aria-label="t('diff.nextChange')" @click="reveal(block.index)"></button></div>
    </div>
    <div class="reader-footer"><span>{{ t('diff.changeCount', { count: blocks.length }) }}</span><button :aria-label="t('diff.previousChange')" @click="navigate(-1)">↑</button><button :aria-label="t('diff.nextChange')" @click="navigate(1)">↓</button><span v-if="split" class="sync-label">{{ t('diff.syncScroll') }}</span></div>
  </section>
</template>
<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, ref, watch, type ComponentPublicInstance } from 'vue'
import { useI18n } from 'vue-i18n'
import { ElMessage } from 'element-plus/es/components/message/index'
import VirtualViewport from './VirtualViewport.vue'
import { compareRows, unifiedRows, changedRange, syntaxReader, type CompareRow } from '@/utils/textCompare'
import { indexDiff } from '@/utils/diffDocument'
import { writeClipboardText } from '@/utils/clipboard'
import { useSettings } from '@/composables/useSettings'
const props = defineProps<{ original: string; modified: string; file: string; originalLabel: string; modifiedLabel: string; split: boolean; diff: string }>()
const emit = defineEmits<{ stats: [value: { added: number; removed: number }] }>()
const { t } = useI18n(), { settings, updateSettings } = useSettings()
type Side = 'left' | 'right' | 'unified'
const viewports: Partial<Record<Side, InstanceType<typeof VirtualViewport>>> = {}
function setViewport(side: Side, value: Element | ComponentPublicInstance | null) { viewports[side] = value as InstanceType<typeof VirtualViewport> | undefined }
const rows = computed(() => compareRows(props.original, props.modified, props.diff))
const rowHeight = computed(() => Math.ceil(settings.diffFontSize * 1.5) + 6)
const sides = computed<Side[]>(() => props.split ? ['left', 'right'] : ['unified'])
const ratio = ref(50), top = ref(0), query = ref(''), noMatch = ref(false), searchInput = ref<HTMLInputElement>()
let activeBlock = -1, activeMatch = -1
const displayRows = computed(() => props.split ? rows.value : unified.value)
const unified = computed(() => {
  const ranges = new Map<string, [number, number]>()
  for (const row of rows.value) if (row.kind === 'changed' && row.left !== undefined && row.right !== undefined) {
    ranges.set(`L${row.old}`, changedRange(row.left, row.right)); ranges.set(`R${row.new}`, changedRange(row.right, row.left))
  }
  return unifiedRows(props.diff).map(row => ({ ...row, change: ranges.get(row.kind === 'removed' ? `L${row.old}` : `R${row.new}`) }))
})

const blocks = computed(() => {
  const result: { index: number; start: number; end: number; oldCount: number; newCount: number; kind: string }[] = []
  rows.value.forEach((row, i) => {
    if (row.block === undefined) return
    let block = result[result.length - 1]
    if (!block || block.index !== row.block) { block = { index: row.block, start: i, end: i, oldCount: 0, newCount: 0, kind: row.kind }; result.push(block) }
    block.end = i + 1; block.oldCount += Number(row.left !== undefined); block.newCount += Number(row.right !== undefined)
  })
  return result
})
const noLinks: never[] = []
const links = computed(() => {
  const first = top.value / rowHeight.value, last = first + (viewports.left?.element?.clientHeight || 600) / rowHeight.value
  const all = blocks.value
  let low = 0, high = all.length
  while (low < high) { const mid = (low + high) >>> 1; if (all[mid].end < first) low = mid + 1; else high = mid }
  const visible = []
  for (let i = low; i < all.length && all[i].start <= last; i++) {
    const b = all[i], a = b.start * rowHeight.value - top.value, oldEnd = a + b.oldCount * rowHeight.value, newEnd = a + b.newCount * rowHeight.value
    visible.push({ index: b.index, kind: b.kind, path: `M0 ${a} L44 ${a} L44 ${newEnd} C22 ${newEnd} 22 ${oldEnd} 0 ${oldEnd} Z`, y: Math.max(0, a + Math.max(b.oldCount, b.newCount) * rowHeight.value / 2 - 9) })
  }
  return visible.length ? visible : noLinks
})
const oldSyntax = computed(() => syntaxReader(props.original, props.file)), newSyntax = computed(() => syntaxReader(props.modified, props.file))
const columns = computed(() => {
  let left = 0, right = 0
  for (const row of rows.value) { left = Math.max(left, (row.left || '').replace(/\t/g, '        ').length); right = Math.max(right, (row.right || '').replace(/\t/g, '        ').length) }
  return { left, right }
})
const widths = computed(() => {
  const { left, right } = columns.value
  const unit = settings.diffFontSize
  return { left: left * unit + 70, right: right * unit + 70, unified: Math.max(left, right) * unit + 90 }
})
function text(row: CompareRow, side: Side) { return side === 'left' ? row.left : side === 'right' ? row.right : row.right ?? row.left }
function number(row: CompareRow, side: Side) { return side === 'left' ? row.old : side === 'right' ? row.new : row.right !== undefined ? row.new : row.old }
let partCache = new WeakMap<CompareRow, Map<string, { text: string; kind: string; changed: boolean; match: boolean }[]>>()
watch([query, () => props.file, () => props.original, () => props.modified], () => { partCache = new WeakMap() }, { flush: 'sync' })
function parts(row: CompareRow, side: Side) {
  const cached = partCache.get(row)?.get(side)
  if (cached) return cached
  if (row.kind === 'meta') return [{ text: row.left || '', kind: 'meta', changed: false, match: false }]

  const value = text(row, side) || ''
  const old = side === 'left' || (side === 'unified' && row.right === undefined)
  const tokens = old ? oldSyntax.value(value, row.old || 1) : newSyntax.value(value, row.new || 1)
  const changed = row.change ?? (row.block !== undefined && row.left !== undefined && row.right !== undefined ? changedRange(value, old ? row.right : row.left) : [0, 0])
  const matchRanges: number[] = []
  if (query.value) { let i = value.indexOf(query.value); while (i >= 0) { matchRanges.push(i); i = value.indexOf(query.value, i + Math.max(1, query.value.length)) } }
  const result = !matchRanges.length && changed[0] === changed[1]
    ? tokens.map(token => ({ ...token, changed: false, match: false }))
    : tokens.flatMap(token => {
    const cuts = [...new Set([token.start, token.start + token.text.length, ...changed, ...matchRanges.flatMap(i => [i, i + query.value.length])].filter(i => i >= token.start && i <= token.start + token.text.length))].sort((a, b) => a - b)
    return cuts.slice(1).filter((end, i) => end > cuts[i]).map((end, i) => { const start = cuts[i]; return { text: value.slice(start, end), kind: token.kind, changed: start >= changed[0] && start < changed[1], match: matchRanges.some(m => start >= m && start < m + query.value.length) } })
  })
  if (!partCache.has(row)) partCache.set(row, new Map())
  partCache.get(row)!.set(side, result)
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
function reveal(index: number) { activeBlock = index; const row = displayRows.value.findIndex(row => row.block === index); if (row >= 0) scroll(row) }
function navigate(direction: number) { if (blocks.value.length) reveal(activeBlock < 0 ? (direction > 0 ? 0 : blocks.value.length - 1) : (activeBlock + direction + blocks.value.length) % blocks.value.length) }
const matchingRows = computed(() => {
  const needle = query.value
  const indices: number[] = []
  if (needle) displayRows.value.forEach((row, i) => {
    if (row.left?.includes(needle) || (row.right !== row.left && row.right?.includes(needle))) indices.push(i)
  })
  return indices
})
function find(direction: number) {
  if (!query.value) return
  const matches = matchingRows.value
  noMatch.value = !matches.length
  if (!matches.length) return
  activeMatch = activeMatch < 0 ? (direction > 0 ? 0 : matches.length - 1) : (activeMatch + direction + matches.length) % matches.length
  scroll(matches[activeMatch])
}
function shortcut(event: KeyboardEvent) { if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === 'f') { event.preventDefault(); event.stopPropagation(); searchInput.value?.focus() } }
async function copy() { try { await writeClipboardText(props.diff); ElMessage.success(t('diff.copied')) } catch { ElMessage.error(t('diff.copyFailed')) } }
let stopResize: (() => void) | undefined
function startResize(event: PointerEvent) {
  const container = (event.currentTarget as HTMLElement).parentElement!
  const move = (e: PointerEvent) => { const bounds = container.getBoundingClientRect(); ratio.value = Math.max(20, Math.min(80, (e.clientX - bounds.left) / bounds.width * 100)) }
  stopResize?.(); stopResize = () => { window.removeEventListener('pointermove', move); window.removeEventListener('pointerup', stopResize!) }
  window.addEventListener('pointermove', move); window.addEventListener('pointerup', stopResize, { once: true })
}
watch(query, () => { activeMatch = -1; noMatch.value = false; find(1) })
watch(() => props.diff, () => { const stats = indexDiff(props.diff); emit('stats', { added: stats.added, removed: stats.removed }); activeBlock = -1 }, { immediate: true })
watch(displayRows, async (current, previous) => { const row = previous?.[Math.floor(top.value / rowHeight.value)]; await nextTick(); if (row?.block !== undefined) reveal(row.block); else if (row) { const index = current.findIndex(r => r.old === row.old && r.new === row.new); if (index >= 0) scroll(index) } })
onBeforeUnmount(() => { stopResize?.() })
</script>
<style scoped>
.text-compare { display:flex; flex:1; flex-direction:column; min-height:0; min-width:0; overflow:hidden; background:var(--app-color-diff-canvas); }
.versions { display:flex; justify-content:space-between; padding:8px 12px; background:var(--md-sys-color-surface-container-low); font-size:12px; }
.reader-tools { display:flex; flex-wrap:wrap; flex-shrink:0; align-items:center; gap:5px; padding:5px 8px; border-block:1px solid var(--md-sys-color-outline-variant); }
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
.bridge { position:relative; overflow:hidden; background:var(--md-sys-color-surface-container-low); cursor:col-resize; touch-action:none; }
.bridge svg { position:absolute; inset:0; pointer-events:none; }.bridge path { stroke-width:1; }.bridge .added { fill:var(--app-color-status-added-bg); stroke:var(--app-color-status-added-text); }.bridge .removed { fill:var(--app-color-status-error-bg); stroke:var(--app-color-status-error-text); }.bridge .changed { fill:color-mix(in srgb, var(--md-sys-color-info) 16%, var(--app-color-diff-canvas)); stroke:var(--md-sys-color-info); }
.jump { position:absolute; left:13px; width:18px; height:18px; padding:0; border:1px solid var(--md-sys-color-outline); border-radius:50%; background:var(--md-sys-color-surface); }
.overview { position:relative; background:var(--md-sys-color-surface-container-low); }.overview button { position:absolute; width:8px; height:4px; padding:0; }
.reader-footer { display:flex; gap:10px; padding:6px 10px; border-top:1px solid var(--md-sys-color-outline-variant); font-size:12px; }.sync-label { margin-left:auto; }
.version-label { font-size:11px; color:var(--md-sys-color-on-surface-variant); white-space:nowrap; margin:0 6px; }
.meta { background:var(--app-color-diff-meta-bg); color:var(--app-color-diff-meta-text); }

.reader-tools { min-height:46px; gap:8px; padding:7px 12px; background:var(--md-sys-color-surface-container-low); flex-wrap:wrap; }
.toolbar-space { flex:1; }
.search-group { display:flex; align-items:center; gap:3px; height:30px; padding:0 6px; border:1px solid var(--md-sys-color-outline-variant); border-radius:5px; background:var(--md-sys-color-surface-container-lowest); }
.search-group input { border:0; background:transparent; width:160px; max-width:220px; padding:0 5px; height:28px; }
.search-group button { width:22px; padding:0; }
.reader-tools button { height:28px; border-radius:4px; }
.reader-tools button:hover:enabled { background:var(--md-sys-state-hover); }
.font-controls { display:flex; align-items:center; border-inline:1px solid var(--md-sys-color-outline-variant); padding:0 6px; font-size:11px; }
.font-controls button { width:24px; padding:0; }
.font-controls span { min-width:32px; text-align:center; }
.copy-button { width:28px; padding:5px; }
.copy-button svg { width:16px; height:16px; fill:none; stroke:currentColor; stroke-width:1.6; stroke-linecap:round; stroke-linejoin:round; }
.version-headings { display:grid; grid-template-columns:1fr 1fr; flex-shrink:0; border-bottom:1px solid var(--md-sys-color-outline-variant); background:var(--md-sys-color-surface-container-low); }
.version-headings span { padding:7px 12px; font-size:11px; color:var(--md-sys-color-on-surface-variant); overflow:hidden; text-overflow:ellipsis; white-space:nowrap; }
.version-headings b { margin-left:6px; font-weight:500; color:var(--md-sys-color-on-surface); }
@media (max-width:600px) { .toolbar-space { display:none; } .search-group { flex:1; min-width:120px; } .search-group input { width:60px; min-width:30px; } }
</style>
