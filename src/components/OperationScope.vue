<template>
  <div class="operation-scope" role="status">
    <strong>{{ $t(label) }}</strong>
    <div class="paths" tabindex="0">
      <div v-for="path in paths" :key="path">{{ path }}</div>
    </div>
    <span>{{ directory ? $t('finder.recursive') : $t('finder.files', targets.length) }}</span>
  </div>
</template>

<script setup lang="ts">
import { computed } from 'vue'

const props = defineProps<{ label: string; workspace: string; targets: string[]; directory: boolean }>()
const paths = computed(() => {
  const separator = props.workspace.includes('\\') ? '\\' : '/'
  const root = props.workspace.replace(/[\\/]$/, '')
  return props.targets.length
    ? props.targets.map(target => root + separator + target.split('/').join(separator))
    : [props.workspace]
})
</script>

<style scoped>
.operation-scope {
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 7px 14px;
  border-bottom: 1px solid var(--el-border-color-lighter);
  font-size: 12px;
  flex: none;
}
.paths { flex: 1; min-width: 0; max-height: 5em; overflow: auto; overflow-wrap: anywhere; }
.paths:focus-visible { outline: 2px solid var(--el-color-primary); }
.operation-scope span { color: var(--el-text-color-regular); }
</style>
