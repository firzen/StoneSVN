<template>
  <section v-if="result.preview_kind === 'text'" class="text-preview">
    <div v-if="view === 'split' && contentsLoading" class="compare-message" role="status">{{ t('diff.preparing') }}</div>
    <div v-else-if="view === 'split' && contentsError" class="compare-message" role="alert">{{ contentsError }} <el-button size="small" @click="loadContents">{{ t('diff.compare') }}</el-button></div>
    <DiffViewer :split="view === 'split' && !!contents" :text="result.diff" @stats="$emit('stats', $event)" :original="contents?.original ?? ''" :modified="contents?.modified ?? ''" :file="result.path" :original-label="result.compare_old !== undefined ? revisionLabel(result.old_revision) : 'BASE'" :modified-label="result.compare_old !== undefined ? revisionLabel(result.new_revision) : t('diff.workingCopyLabel')"><template #view-controls>    <div class="view-controls" role="group" :aria-label="t('diff.title')">
      <button v-for="mode in (['unified', 'split'] as const)" :key="mode" :aria-pressed="view === mode" :class="{ active: view === mode }" @click="view = mode">{{ t(`diff.${mode}View`) }}</button>

    </div>
</template></DiffViewer>
  </section>
  <div v-else-if="result.preview_kind === 'image' && !imageFailed" class="image-preview">
    <img :src="result.image_data || ''" :alt="result.path" @error="imageFailed = true" />
  </div>
  <div v-else class="file-preview-message">
    <p>{{ $t(result.preview_kind === 'directory' ? 'diff.directoryHint' : 'diff.binaryHint') }}</p>
    <el-button v-if="result.can_open" :loading="opening" @click="openFile">
      {{ $t(result.preview_kind === 'directory' ? 'diff.openDirectory' : 'diff.openInOtherApp') }}
    </el-button>
  </div>
</template>

<script setup lang="ts">
import { defineAsyncComponent, onBeforeUnmount, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { ElMessage } from 'element-plus/es/components/message/index'
import { useSettings } from '@/composables/useSettings'
const DiffViewer = defineAsyncComponent(() => import('./DiffViewer.vue'))
import { openWorkspaceFile, svnCompareContents } from '@/api/svn'
import type { FilePreviewResult } from '@/types'

const props = defineProps<{ result: FilePreviewResult; workspacePath: string; compact?: boolean; signal?: AbortSignal }>()
const emit = defineEmits<{ stats: [stats: { added: number; removed: number }] }>()
const { t } = useI18n()
const { settings } = useSettings()
function revisionLabel(revision: string | number) { return typeof revision === 'number' ? `r${revision}` : revision.slice(0, 12) }
const view = ref(settings.diffView)
watch(() => settings.diffView, value => { view.value = value })
const contents = ref<{ original: string; modified: string } | null>(null)
const contentsLoading = ref(false), contentsError = ref('')
defineExpose({ contents })
let generation = 0
async function loadContents() {
  const id = ++generation
  contentsLoading.value = true; contentsError.value = ''
  const result = props.result
  try {
    const value = await svnCompareContents(props.workspacePath, result.source_path || result.path,
      result.compare_old, result.compare_new, props.signal)
    if (id === generation) contents.value = value
  } catch (error) { if (id === generation) contentsError.value = String(error) }
  finally { if (id === generation) contentsLoading.value = false }
}
watch([() => props.result, () => props.workspacePath], () => {
  generation++; contents.value = null; contentsError.value = ''; contentsLoading.value = false
  if (props.result.preview_kind !== 'text') emit('stats', { added: 0, removed: 0 })
  if (props.result.preview_kind === 'text' && view.value === 'split') void loadContents()
}, { immediate: true })
watch(view, mode => {
  if (mode === 'split' && props.result.preview_kind === 'text' && !contents.value && !contentsLoading.value) void loadContents()
})
onBeforeUnmount(() => { generation++ })
const imageFailed = ref(false)
const opening = ref(false)
watch(() => props.result, () => {
  imageFailed.value = false

}, { immediate: true })
async function openFile() {
  opening.value = true
  try {
    await openWorkspaceFile(props.workspacePath, props.result.path)
  } catch (error) {
    ElMessage.error(`${t('common.error')}：${error}`)
  } finally {
    opening.value = false
  }
}
</script>

<style scoped>
.text-preview { display:flex; flex:1; flex-direction:column; min-height:0; min-width:0; overflow:hidden; }
.view-controls { display:flex; align-items:center; gap:2px; padding:2px; border:1px solid var(--md-sys-color-outline-variant); border-radius:6px; flex-shrink:0; background:var(--md-sys-color-surface-container-low); }
.view-controls button { border:0; padding:5px 10px; cursor:pointer; border-radius:var(--app-radius-sm); color:var(--md-sys-color-on-surface-variant); background:transparent; }
.view-controls button.active { color:var(--md-sys-color-primary); background:var(--md-sys-color-surface); }
.compare-message { padding:16px; overflow-wrap:anywhere; }

.image-preview { display: flex; flex: 1; min-height: 0; overflow: auto; align-items: flex-start; justify-content: center; padding: 16px; }
.image-preview img { display: block; max-width: 100%; height: auto; object-fit: contain; }
.file-preview-message { display: flex; flex: 1; flex-direction: column; align-items: center; justify-content: center; gap: 12px; padding: 24px; text-align: center; color: var(--md-sys-color-on-surface-variant); }
.file-preview-message p { margin: 0; }
</style>
