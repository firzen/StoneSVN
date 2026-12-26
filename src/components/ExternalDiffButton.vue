<template>
  <button type="button" class="external-diff" :title="label" :aria-label="label"
    :disabled="disabled || busy" @click.stop="compare" @dblclick.stop>
    <span class="material-symbols-rounded app-material-icon" aria-hidden="true">difference</span>
  </button>
</template>

<script setup lang="ts">
import { computed, onBeforeUnmount, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { ElMessage } from 'element-plus'
import { externalDiffError, openExternalDiff } from '@/api/externalDiff'
import { svnCompareContents, svnFilePreview } from '@/api/svn'
import { useSettings } from '@/composables/useSettings'

const props = defineProps<{ workspace: string; path: string; disabled?: boolean; textPreview?: boolean }>()
const { t } = useI18n()
const { settings } = useSettings()
const busy = ref(false)
const label = computed(() => settings.diffTool === 'custom' ? t('diff.openExternal') : t('diff.openExternal') + ' · VS Code')
let disposed = false
onBeforeUnmount(() => { disposed = true })

async function compare() {
  const { workspace, path } = props
  if (!workspace || busy.value || props.disabled) return
  const current = () => !disposed && workspace === props.workspace && path === props.path
  busy.value = true
  try {
    if (!props.textPreview) {
      const result = await svnFilePreview(workspace, path)
      if (!current()) return
      if (result.preview_kind !== 'text') {
        ElMessage.info(t('diff.binaryHint'))
        return
      }
    }
    const contents = await svnCompareContents(workspace, path)
    if (current()) await openExternalDiff(settings, path, contents)
  } catch (error) {
    if (current()) ElMessage.error(externalDiffError(error, t))
  } finally { busy.value = false }
}
</script>

<style scoped>
.external-diff {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 24px;
  height: 24px;
  flex: none;
  padding: 0;
  border: 0;
  border-radius: 4px;
  background: transparent;
  color: var(--el-color-primary);
  font-size: 16px;
  cursor: pointer;
}
.external-diff:hover { background: var(--md-sys-state-hover); }
.external-diff:disabled { opacity: .5; cursor: default; }
</style>
