<template>
  <div v-if="task.state.active" class="svn-operation-progress">
    <span role="status" aria-live="polite">{{ $t(task.state.cancelling ? protocol === 'git' ? 'operation.gitCancelling' : 'operation.cancelling' : task.state.ready ? protocol === 'git' ? 'operation.gitRunning' : 'operation.running' : 'operation.preparing') }}</span>
    <span class="elapsed" aria-hidden="true">{{ task.state.seconds }}s</span>
    <el-button size="small" :disabled="!task.state.ready || task.state.cancelling || cancelDisabled" @click="task.cancel">{{ $t('common.cancel') }}</el-button>
    <span v-if="task.state.seconds >= 10" class="operation-hint">{{ $t('operation.slow') }}</span>
    <span v-if="task.state.error" role="alert">{{ task.state.error }}</span>
  </div>
</template>
<script setup lang="ts">
import type { useSvnOperation } from '@/composables/useSvnOperation'
defineProps<{ task: ReturnType<typeof useSvnOperation>; protocol?: 'svn' | 'git'; cancelDisabled?: boolean }>()
</script>
<style scoped>
.svn-operation-progress { flex-shrink: 0; display: flex; flex-wrap: wrap; align-items: center; gap: 8px; padding: 8px 14px; color: var(--el-text-color-regular); border-bottom: 1px solid var(--el-border-color-light); }
.elapsed { font-variant-numeric: tabular-nums; }
.operation-hint { flex-basis: 100%; font-size: 12px; color: var(--el-text-color-secondary); }
</style>
