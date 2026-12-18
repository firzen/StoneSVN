<template>
  <section class="file-progress compact-workbench" :class="{ running: state.active }" :aria-label="$t('svnProgress.title')">
    <div class="progress-toolbar">
      <strong role="status" :class="{ failed: state.phase === 'failed' }">
        {{ $t(task.state.cancelling && task.state.active ? 'operation.cancelling' : 'svnProgress.' + state.phase) }}
      </strong>
      <span class="elapsed">{{ elapsed }}</span>
      <el-button v-if="task.state.active" size="small" :disabled="!task.state.ready || task.state.cancelling || state.phase === 'finalizing'" @click="task.cancel">
        {{ $t('common.cancel') }}
      </el-button>
    </div>
    <div v-if="state.active" class="activity" aria-hidden="true"></div>
    <div v-if="target" class="target" :title="target">{{ $t('checkout.targetDirectory') }} · {{ target }}</div>
    <div v-if="task.state.error" class="failed hint" role="alert">{{ task.state.error }}</div>
    <div v-if="state.total" class="progress-counts">
      <strong>{{ $t('svnProgress.records', { count: state.total }) }}</strong>
      <span v-for="(count, action) in state.counts" :key="action" :data-action="action">
        {{ $t('svnProgress.' + action) }} {{ count }}
      </span>
    </div>
    <VirtualViewport v-if="state.items.length" ref="viewport" class="progress-list"
      :aria-label="$t('svnProgress.title')" :item-count="rows.length" :row-height="30" @scroll.passive="onScroll">
      <template #default="{ start, end }">
        <div v-for="(item, index) in rows.slice(start, end)" :key="start + index"
          class="progress-row" :class="{ latest: item === latest }" :title="item.path">
          <span class="action" :data-action="item.action">{{ $t('svnProgress.' + item.action) }}</span>
          <span class="filename">{{ item.path.slice(item.path.lastIndexOf('/') + 1) }}</span>
          <span class="directory"><bdi dir="ltr">{{ item.path.slice(0, item.path.lastIndexOf('/') + 1) }}</bdi></span>
        </div>
      </template>
    </VirtualViewport>
    <div v-if="paused" class="resume">
      <span class="target" :title="latest?.path">{{ $t('svnProgress.latest') }} · {{ latest?.path }}</span>
      <el-button size="small" @click="follow"><el-icon><ArrowDown /></el-icon>{{ $t('svnProgress.follow') }}</el-button>
    </div>
    <div v-if="task.state.active && task.state.seconds >= 10" class="hint">{{ $t('operation.slow') }}</div>
  </section>
</template>

<script setup lang="ts">
import { computed, nextTick, ref, shallowRef, watch } from 'vue'
import { ArrowDown } from './icons/materialIcons'
import VirtualViewport from './VirtualViewport.vue'
import type { useSvnProgress } from '@/composables/useSvnProgress'
import type { useSvnOperation } from '@/composables/useSvnOperation'

type ProgressState = ReturnType<typeof useSvnProgress>['state']
const props = defineProps<{ state: ProgressState; task: ReturnType<typeof useSvnOperation>; target?: string }>()
const viewport = ref<InstanceType<typeof VirtualViewport>>()
// Each batch replaces the bounded array. Hold the visible batch while reviewing older rows.
const paused = shallowRef<ProgressState['items']>()
const rows = computed(() => paused.value ?? props.state.items)
const latest = computed(() => props.state.items[props.state.items.length - 1])
const elapsed = computed(() => {
  const seconds = props.task.state.seconds
  return [Math.floor(seconds / 60), seconds % 60].map(value => String(value).padStart(2, '0')).join(':')
})

async function follow() {
  paused.value = undefined
  await nextTick()
  if (!paused.value) viewport.value?.scrollToIndex(rows.value.length - 1)
}

function onScroll(event: Event) {
  const element = event.currentTarget as HTMLElement
  const atBottom = element.scrollHeight - element.scrollTop - element.clientHeight <= 2
  if (atBottom && paused.value) void follow()
  else if (!atBottom && !paused.value) paused.value = props.state.items
}

watch(() => props.state.attempt, () => { paused.value = undefined })
watch(() => props.state.total, () => {
  if (!paused.value) void follow()
}, { immediate: true })
</script>

<style scoped>
.file-progress {
  display: flex;
  flex-direction: column;
  min-width: 0;
  overflow: hidden;
  font-variant-numeric: tabular-nums;
  border-bottom: 1px solid var(--workbench-border);
}
.running { flex: 1; min-height: 180px; }
.progress-toolbar, .progress-counts, .resume {
  display: flex;
  align-items: center;
  gap: 8px 14px;
  padding: 7px 14px;
}
.progress-toolbar, .resume { background: var(--workbench-toolbar); }
.progress-toolbar strong { font-size: 13px; }
.elapsed { margin-left: auto; color: var(--commit-muted); }
.activity { height: 2px; flex: none; background: var(--workbench-selected); overflow: hidden; }
.activity::before {
  content: '';
  display: block;
  width: 35%;
  height: 100%;
  background: var(--commit-accent);
  animation: transfer 1.8s ease-in-out infinite alternate;
}
@keyframes transfer { to { transform: translateX(186%); } }
@media (prefers-reduced-motion: reduce) { .activity::before { width: 100%; animation: none; } }
.progress-counts { flex-wrap: wrap; border-bottom: 1px solid var(--workbench-border); }
.progress-counts strong { margin-right: 4px; }
.target, .directory, .hint { color: var(--commit-muted); }
.file-progress > .target, .hint { padding: 7px 14px; }
.hint, .resume { border-top: 1px solid var(--workbench-border); }
.resume .target { flex: 1; }
.progress-list { scrollbar-gutter: stable; }
.progress-list:focus-visible { outline: 2px solid var(--commit-accent); outline-offset: -2px; }
.file-progress:not(.running) .progress-list { flex: none; height: min(16vh, 120px); }
.progress-row {
  display: flex;
  align-items: center;
  height: 30px;
  padding: 0 14px;
  gap: 10px;
}
.progress-row:nth-child(even) { background: var(--commit-stripe); }
.progress-row.latest { background: var(--workbench-selected); }
.progress-row:hover { background: var(--workbench-hover); }
.action { flex: 0 0 7em; font-weight: 500; }
.filename, .directory, .target { overflow: hidden; white-space: nowrap; text-overflow: ellipsis; }
.filename { flex: 0 0 auto; max-width: 55%; }
.directory { margin-left: auto; direction: rtl; text-align: right; unicode-bidi: isolate; }
[data-action="added"], [data-action="restored"] { color: var(--app-color-status-added-text); }
[data-action="deleted"], [data-action="conflict"], .failed { color: var(--app-color-status-error-text); }
[data-action="updated"] { color: var(--commit-accent); }
[data-action="merged"], [data-action="replaced"] { color: var(--app-color-status-unversioned-text); }
[data-action="conflict"] { font-weight: 700; }
</style>
