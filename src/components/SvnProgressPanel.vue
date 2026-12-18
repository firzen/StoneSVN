<template>
  <section class="file-progress" :aria-label="$t('svnProgress.title')">
    <strong role="status">{{ $t('svnProgress.' + state.phase) }}</strong>
    <el-progress v-if="state.active" :percentage="100" :indeterminate="true" :show-text="false"
      :aria-label="$t('svnProgress.title')" />
    <div v-if="state.total" class="progress-counts">
      <strong>{{ $t('svnProgress.records', { count: state.total }) }}</strong>
      <span v-for="(count, action) in state.counts" :key="action">
        {{ $t('svnProgress.' + action) }} {{ count }}
      </span>
    </div>
    <div v-if="latest" class="progress-path" :title="latest.path">
      {{ $t('svnProgress.latest') }} {{ latest.path }}
    </div>
    <VirtualViewport v-if="state.items.length" ref="viewport" class="progress-list"
      :item-count="state.items.length" :row-height="26" :reset-key="state.attempt" @scroll.passive="onScroll">
      <template #default="{ start, end }">
        <div v-for="(item, index) in state.items.slice(start, end)" :key="start + index" class="progress-row">
          <span :data-action="item.action">{{ $t('svnProgress.' + item.action) }}</span>
          <span class="progress-path" :title="item.path">{{ item.path }}</span>
        </div>
      </template>
    </VirtualViewport>
    <el-button v-if="!following && state.items.length" size="small" @click="follow">
      {{ $t('svnProgress.follow') }}
    </el-button>
  </section>
</template>

<script setup lang="ts">
import { computed, nextTick, ref, watch } from 'vue'
import VirtualViewport from './VirtualViewport.vue'
import type { useSvnProgress } from '@/composables/useSvnProgress'

const props = defineProps<{ state: ReturnType<typeof useSvnProgress>['state'] }>()
const viewport = ref<InstanceType<typeof VirtualViewport>>()
const following = ref(true)
const latest = computed(() => props.state.items[props.state.items.length - 1])

function follow() {
  following.value = true
  viewport.value?.scrollToIndex(props.state.items.length - 1)
}

function onScroll(event: Event) {
  const element = event.currentTarget as HTMLElement
  following.value = element.scrollHeight - element.scrollTop - element.clientHeight <= 2
}

watch(() => props.state.attempt, () => { following.value = true })
watch(() => props.state.total, async () => {
  await nextTick()
  if (following.value) follow()
})
</script>

<style scoped>
.file-progress { display: grid; gap: 6px; padding: 8px 14px; min-width: 0; flex-shrink: 0; }
.progress-counts { display: flex; flex-wrap: wrap; gap: 4px 12px; }
.progress-list { height: clamp(72px, 20vh, 200px); border: 1px solid var(--el-border-color); }
.progress-row { height: 26px; display: grid; grid-template-columns: max-content minmax(0, 1fr); align-items: center; gap: 10px; padding: 0 8px; }
.progress-path { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
[data-action="added"] { color: var(--el-color-success); }
[data-action="deleted"], [data-action="conflict"] { color: var(--el-color-danger); }
[data-action="updated"], [data-action="merged"], [data-action="replaced"] { color: var(--el-color-primary); }
[data-action="restored"] { color: var(--el-color-warning); }
.file-progress > .el-button { justify-self: end; }
</style>
