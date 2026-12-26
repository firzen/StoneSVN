<template>
  <el-dialog v-model="visible" :title="t('svnActions.relocateTitle')" width="min(540px, 92vw)"
    append-to-body :close-on-click-modal="false" :close-on-press-escape="!submitting" :show-close="!submitting">
    <dl class="relocate-info">
      <dt>{{ t('workspace.workingCopy') }}</dt>
      <dd>{{ workspace }}</dd>
      <dt>{{ t('svnActions.currentUrl') }}</dt>
      <dd>{{ currentUrl }}</dd>
    </dl>
    <label for="relocate-url">{{ t('svnActions.newUrl') }}</label>
    <el-input id="relocate-url" v-model="newUrl" :disabled="submitting" spellcheck="false" @keyup.enter="relocateTarget" />
    <p v-if="!validUrl(newUrl)" class="relocate-error" role="alert">{{ t('svnActions.invalidUrl') }}</p>
    <p class="relocate-hint">{{ t('svnActions.relocateHint') }}</p>
    <template #footer>
      <el-button :disabled="submitting" @click="visible = false">{{ t('common.cancel') }}</el-button>
      <el-button type="primary" :disabled="!canSubmit" :loading="submitting" @click="relocateTarget">
        {{ t('svnActions.confirmRelocate') }}
      </el-button>
    </template>
  </el-dialog>
</template>

<script setup lang="ts">
import { computed, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { ElMessage } from 'element-plus/es/components/message/index'
import { svnInfo, svnRelocate } from '@/api/svn'
import { useWorkspaceStore } from '@/stores/workspace'
import { useWorkspace } from '@/composables/useWorkspace'
import { invalidateWorkspaceSnapshot } from '@/utils/workspaceSnapshot'
import { invalidateSvnInfoMetadata } from '@/utils/svnInfoCache'

const { t } = useI18n()
const store = useWorkspaceStore()
const { refreshStatusAfterMutation } = useWorkspace()
const visible = ref(false)
const submitting = ref(false)
const workspace = ref('')
const currentUrl = ref('')
const newUrl = ref('')
const canSubmit = computed(() => visible.value && !store.operationBusy && !store.isLoading &&
  newUrl.value.trim() !== currentUrl.value && validUrl(newUrl.value))

function validUrl(value: string) {
  const input = value.trim()
  if (!/^(?:https?|svn|svn\+ssh|file):\/\//i.test(input) || /[?#\s]/.test(input)) return false
  try {
    const url = new URL(input)
    return url.protocol === 'file:' || !!url.hostname
  } catch { return false }
}

async function open(path: string) {
  if (!path || visible.value || store.operationBusy || store.isLoading) return
  store.setOperationBusy(true)
  try {
    const { url } = await svnInfo(path)
    if (!url) throw new Error(t('workspace.svnUrlUnavailable'))
    workspace.value = path
    currentUrl.value = newUrl.value = url
    visible.value = true
  } catch (err) {
    ElMessage.error(String(err))
  } finally {
    store.setOperationBusy(false)
  }
}
defineExpose({ open })

async function relocateTarget() {
  if (!canSubmit.value) return
  const target = workspace.value
  submitting.value = true
  store.setOperationBusy(true)
  try {
    const result = await svnRelocate(target, newUrl.value.trim())
    if (!result.success) throw new Error(result.error || result.output)
    visible.value = false
    ElMessage.success(t('svnActions.relocated'))
  } catch (err) {
    ElMessage.error(String(err))
  } finally {
    try {
      // A saved child may be the active project even when its parent was right-clicked.
      const paths = new Set([target, ...store.recentWorkspaces])
      if (store.currentPath) paths.add(store.currentPath)
      for (const path of paths) {
        if (path !== target && !path.startsWith(target + '/') && !path.startsWith(target + '\\')) continue
        invalidateSvnInfoMetadata(path)
        invalidateWorkspaceSnapshot(path)
        if (path === store.currentPath && !await refreshStatusAfterMutation()) {
          ElMessage.error(t('properties.actionRefreshFailed'))
        }
      }
    } catch (err) {
      ElMessage.error(String(err))
    } finally {
      submitting.value = false
      store.setOperationBusy(false)
    }
  }
}
</script>

<style scoped>
.relocate-info { margin: 0; }
.relocate-info dd { margin: 4px 0 16px; overflow-wrap: anywhere; color: var(--el-text-color-primary); }
.relocate-error { color: var(--el-color-danger); margin: 6px 0; }
.relocate-hint { color: var(--el-text-color-secondary); margin: 12px 0 0; line-height: 1.5; }
label { display: block; margin-bottom: 6px; }
</style>
