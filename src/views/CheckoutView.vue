<template>
  <div class="checkout-view" :class="{ transferring: progress.state.active }">
    <el-card class="checkout-card">
      <template #header>
        <el-tabs v-model="repositoryType" class="repository-tabs">
          <el-tab-pane label="SVN" name="svn" :disabled="workspaceStore.operationBusy && repositoryType !== 'svn'" />
          <el-tab-pane label="Git" name="git" :disabled="workspaceStore.operationBusy && repositoryType !== 'git'" />
        </el-tabs>
      </template>
      <el-form
        v-show="!progress.state.active"
        :model="form"
        :disabled="loading"
        class="checkout-form"
        label-position="top"
        require-asterisk-position="right"
      >
        <el-form-item :label="$t(repositoryType === 'git' ? 'git.cloneUrl' : 'checkout.repositoryUrl')" :required="repositoryType === 'svn'" class="form-item">
          <el-input
            v-model="form.url"
            @keyup.enter="repositoryType === 'svn' ? browse() : doCheckout()"
            :placeholder="repositoryType === 'git' ? 'https://… / git@…' : $t('checkout.repositoryUrlPlaceholder')"
            class="checkout-control"
            clearable
          >
            <template #prefix>
              <el-icon><Link /></el-icon>
            </template>
            <template v-if="repositoryType === 'svn'" #append>
              <el-button @click="browse" :loading="browsing" :disabled="!form.url.trim() || loading">{{ $t('common.browse') }}</el-button>
            </template>
          </el-input>
        </el-form-item>

        <el-dialog v-model="browserVisible" :title="$t('checkout.selectDirectory')" width="640px" append-to-body>
          <div class="repository-browser" v-loading="browsing">
            <el-tree v-if="roots.length" :key="generation" :data="roots" node-key="url"
              lazy :props="{ isLeaf: 'isLeaf' }" :load="loadDirectories" :default-expanded-keys="roots.map(node => node.url)"
              highlight-current :current-node-key="pendingUrl"
              :expand-on-click-node="false" @node-click="selectNode">
              <template #default="{ data, node }">
                <span class="repository-entry" :class="{ 'repository-file': data.isLeaf }" @dblclick.stop="toggleDirectory(node)">
                  <FileTypeIcon :path="data.label" :directory="!data.isLeaf" />
                  <span class="repository-entry-name">{{ data.label }}</span>
                </span>
              </template>
            </el-tree>
            <div class="selected-url">{{ pendingUrl }}</div>
            <div v-if="browseError" role="alert">{{ browseError }}</div>
          </div>
          <template #footer>
            <el-button @click="browserVisible = false">{{ $t('common.cancel') }}</el-button>
            <el-button v-if="browseError" @click="browse" :loading="browsing">{{ $t('common.browse') }}</el-button>
            <el-button type="primary" :disabled="!pendingUrl || browsing" @click="confirmDirectory">{{ $t('common.confirm') }}</el-button>
          </template>
        </el-dialog>
        <el-form-item :label="$t('checkout.targetDirectory')" required class="form-item">
          <el-input
            v-model="form.path"
            :placeholder="$t('checkout.selectTargetDirectory')"
            class="checkout-control"
            clearable
          >
            <template #prefix>
              <el-icon><Folder /></el-icon>
            </template>
            <template #append>
              <el-button @click="selectDirectory">
                <el-icon><FolderOpened /></el-icon>
                {{ $t('common.browse') }}
              </el-button>
            </template>
          </el-input>
        </el-form-item>

        <el-form-item v-if="repositoryType === 'svn'" :label="$t('checkout.revision')" class="form-item">
          <el-input
            v-model.number="form.revision"
            type="number"
            :placeholder="$t('checkout.revisionPlaceholder')"
            class="checkout-control revision-control"
            clearable
          >
            <template #prefix>
              <el-icon><PriceTag /></el-icon>
            </template>
          </el-input>
        </el-form-item>

        <el-form-item class="form-actions">
          <el-button type="primary" @click="doCheckout" :loading="loading" :disabled="!canCheckout" size="large">
            <el-icon><Download /></el-icon>
            {{ $t(repositoryType === 'git' ? form.url.trim() ? 'git.clone' : 'git.init' : 'checkout.startCheckout') }}
          </el-button>
          <el-button @click="resetForm" :disabled="loading" size="large">
            <el-icon><RefreshLeft /></el-icon>
            {{ $t('common.reset') }}
          </el-button>
        </el-form-item>
      </el-form>

      <el-alert v-if="lockedRequest && repositoryType === 'svn'" type="warning" :closable="false" :title="$t('checkout.lockedHint')">
        <el-button :loading="loading" :disabled="loading || workspaceStore.operationBusy" @click="cleanupAndRetry">{{ $t('checkout.cleanupRetry') }}</el-button>
      </el-alert>
      <SvnProgressPanel v-if="progress.state.phase" :state="progress.state" :task="operation" :target="form.path" />
      <SvnOperationProgress v-else :task="operation" :protocol="repositoryType === 'git' ? 'git' : 'svn'" />
      <div v-if="output && !progress.state.active" class="output-area animate-fade-in">
        <div class="output-header">
          <span class="output-title">
            <el-icon><Document /></el-icon>
            {{ $t('checkout.output') }}
          </span>
          <el-tag :type="outputFailed ? 'danger' : 'success'" size="small">
            {{ outputFailed ? $t('common.error') : $t('common.success') }}
          </el-tag>
        </div>
        <el-input
          v-model="output"
          type="textarea"
          :rows="10"
          readonly
          class="output-textarea"
        />
      </div>
    </el-card>
  </div>
</template>

<script setup lang="ts">
import { computed, ref, reactive, watch } from 'vue'
import FileTypeIcon from '@/components/FileTypeIcon.vue'
import { ElTree } from 'element-plus/es/components/tree/index'
import type { LoadFunction } from 'element-plus/es/components/tree/src/tree.type'
import { useRouter, onBeforeRouteLeave } from 'vue-router'
import SvnProgressPanel from '@/components/SvnProgressPanel.vue'
import { useSvnProgress } from '@/composables/useSvnProgress'
import SvnOperationProgress from '@/components/SvnOperationProgress.vue'
import { useSvnOperation, operationCancelled } from '@/composables/useSvnOperation'
import { useWorkspace } from '@/composables/useWorkspace'
import { useWorkspaceStore } from '@/stores/workspace'
import { svnCheckout, svnBrowseEntries, svnCleanup } from '@/api/svn'
import { open } from '@tauri-apps/plugin-dialog'
import { useI18n } from 'vue-i18n'

const { t } = useI18n()
const router = useRouter()
const operation = useSvnOperation()
const progress = useSvnProgress()
const repositoryType = ref<'svn' | 'git'>('svn')
const workspaceStore = useWorkspaceStore()
const { loadWorkspace } = useWorkspace()

const form = reactive({
  url: '',
  path: '',
  revision: undefined as number | undefined
})

interface DirectoryNode { url: string; label: string; isLeaf: boolean }
const roots = ref<DirectoryNode[]>([])
let initialDirectories: DirectoryNode[] = []
const pendingUrl = ref('')
const browserVisible = ref(false)
const confirmDirectory = () => {
  const url = pendingUrl.value
  if (!url) return
  form.url = url
  browserVisible.value = false
}
const browsing = ref(false)
const browseError = ref('')
const generation = ref(0)
watch(() => [form.url, form.revision], () => {
  generation.value++
  roots.value = []
  pendingUrl.value = ''
  browsing.value = false
  browseError.value = ''
}, { flush: 'sync' })

const browse = async () => {
  browserVisible.value = true
  const request = ++generation.value
  browsing.value = true
  browseError.value = ''
  pendingUrl.value = ''
  roots.value = []
  try {
    const url = form.url.trim().replace(/\/+$/, '')
    const urls = await svnBrowseEntries(url, form.revision || undefined)
    if (request !== generation.value) return
    initialDirectories = urls.map(entry => ({ url: entry.url, label: entry.name, isLeaf: !entry.is_directory }))
    roots.value = [{ url, label: t('checkout.wholeProject'), isLeaf: false }]
    pendingUrl.value = url
  } catch (error) {
    if (request === generation.value) browseError.value = String(error)
  } finally {
    if (request === generation.value) browsing.value = false
  }
}
const toggleDirectory = (node: Parameters<LoadFunction>[0]) => {
  if (node.data.isLeaf) return
  if (node.expanded) node.collapse()
  else node.expand()
}
const selectNode = (node: DirectoryNode) => { if (!node.isLeaf) pendingUrl.value = node.url }
const loadDirectories: LoadFunction = async (node, resolve, reject) => {
  if (node.level === 0) { resolve(roots.value); return }
  if (node.data.url === roots.value[0]?.url) { resolve(initialDirectories); return }
  const request = generation.value
  try {
    const urls = await svnBrowseEntries(node.data.url, form.revision || undefined)
    if (request !== generation.value) { resolve([]); return }
    resolve(urls.map(entry => ({ url: entry.url, label: entry.name, isLeaf: !entry.is_directory })))
  } catch (error) {
    if (request === generation.value) browseError.value = String(error)
    reject()
  }
}
const loading = ref(false)
const output = ref('')
const outputFailed = ref(false)
type CheckoutRequest = { url: string; path: string; revision: number | undefined; protocol: 'svn' | 'git' }
const lockedRequest = ref<CheckoutRequest | null>(null)
const isWorkingCopyLocked = (error: unknown) => /\bE(?:155004|155037)\b/.test(String(error))
watch(() => [form.url, form.path, form.revision, repositoryType.value], () => { lockedRequest.value = null }, { flush: 'sync' })
onBeforeRouteLeave(() => !loading.value)

const selectDirectory = async () => {
  const selected = await open({
    directory: true,
    multiple: false,
    title: t('dialog.selectTargetDirectory')
  })

  if (selected) {
    form.path = Array.isArray(selected) ? selected[0] : selected
  }
}

const canCheckout = computed(() =>
  Boolean(form.path.trim()) && (repositoryType.value === 'git' || Boolean(form.url.trim())) &&
  !loading.value && !browsing.value && !workspaceStore.operationBusy,
)

const doCheckout = async () => {
  if (!canCheckout.value) return
  const request: CheckoutRequest = { url: form.url.trim(), path: form.path, revision: form.revision || undefined, protocol: repositoryType.value }
  await runCheckout(request)
}

const cleanupAndRetry = async () => {
  if (!lockedRequest.value || loading.value || workspaceStore.operationBusy) return
  await runCheckout({ ...lockedRequest.value }, true)
}

const runCheckout = async (request: CheckoutRequest, cleanup = false) => {
  loading.value = true
  workspaceStore.setOperationBusy(true)
  progress.clear()
  output.value = ''
  outputFailed.value = false
  let completed = false
  let cleaning = cleanup
  lockedRequest.value = null
  try {
    if (cleanup) {
      const result = await svnCleanup(request.path)
      if (!result.success) throw new Error(result.error || result.output)
      cleaning = false
    }
    const channel = request.protocol === 'svn' ? progress.start() : undefined
    const result = await operation.run(options => svnCheckout(request.url, request.path, request.protocol === 'git' ? undefined : request.revision, { ...options, progress: channel }, request.protocol === 'git' ? 'git' : undefined))
    if (!result.success) throw new Error(result.error || result.output)
    output.value = result.output
    if (channel) progress.state.phase = 'loadingWorkspace'
    completed = await loadWorkspace(request.path)
    progress.finish(completed ? 'completed' : 'failed')
    if (!completed) outputFailed.value = true
  } catch (err) {
    progress.finish(operationCancelled(err) ? 'cancelled' : 'failed')
    if (request.protocol === 'svn' && (cleaning || isWorkingCopyLocked(err))) lockedRequest.value = request
    outputFailed.value = true
    output.value = operationCancelled(err) ? t('operation.cancelled') : `${t('common.error')}：${err}`
  } finally {
    workspaceStore.setOperationBusy(false)
    loading.value = false
  }
  if (completed) await router.push({ name: 'workspace' })
}

const resetForm = () => {
  if (loading.value) return
  lockedRequest.value = null
  outputFailed.value = false
  form.url = ''
  form.path = ''
  form.revision = undefined
  progress.clear()
  output.value = ''
}
</script>

<style scoped>
.checkout-view.transferring { height: 100%; }
.transferring .checkout-card :deep(> .el-card__body) { display: flex; flex-direction: column; min-height: 0; }
.checkout-card .file-progress { border: 1px solid var(--md-sys-color-outline-variant); border-radius: 6px; }
.repository-tabs :deep(.el-tabs__header) { margin: 0; }
.repository-tabs :deep(.el-tabs__nav-wrap::after) { display: none; }
.repository-tabs :deep(.el-tabs__content) { display: none; }
.repository-tabs :deep(.el-tabs__item) { min-width: 84px; height: 40px; font-size: 14px; }
.svn-checkout-panel { min-width: 0; }
.checkout-form :deep(.el-form-item__content) { min-width: 0; }

.checkout-view {
  max-width: 800px;
  margin: 0 auto;
  background: var(--md-sys-color-surface);
}

.checkout-card {
  border-radius: var(--app-radius-lg);
  background: var(--md-sys-color-surface);
}

.card-header {
  display: flex;
  justify-content: space-between;
  align-items: center;
}

.card-title {
  display: inline-flex;
  align-items: center;
  gap: var(--app-spacing-sm);
  font-weight: 700;
}

.checkout-form {
  margin-top: 0;
  width: min(680px, 100%);
}

.checkout-form :deep(.el-form-item__label) {
  position: relative;
  display: block;
  overflow: hidden;
  padding-right: 0;
  line-height: 22px;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.checkout-form :deep(.el-form-item.is-required .el-form-item__label::before) {
  display: none;
}

.checkout-form :deep(.el-form-item.is-required .el-form-item__label::after) {
  content: "*";
  margin-left: 5px;
  color: var(--el-color-danger);
}

.form-item {
  margin-bottom: var(--app-spacing-lg);
}

.checkout-control {
  width: 100%;
  min-width: 0;
}

.repository-browser {
  min-height: 120px;
}

.repository-browser :deep(.el-tree) {
  max-height: 360px;
  overflow: auto;
  margin-bottom: 12px;
}

.repository-entry {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  min-width: 0;
  flex: 1;
  font-size: 12px;
}

.repository-entry-name {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.repository-browser :deep(.el-tree-node__content) {
  height: 30px;
  font-size: 12px;
}

.repository-browser :deep(.el-tree-node__content:hover) {
  background: var(--el-fill-color-light);
}

.repository-browser :deep(.el-tree-node.is-current > .el-tree-node__content) {
  background: var(--el-color-primary-light-8);
  color: var(--el-color-primary);
  box-shadow: inset 3px 0 var(--el-color-primary);
}

.selected-url {
  overflow-wrap: anywhere;
}

.revision-control {
  width: 240px;
}

.form-actions {
  margin-bottom: 0;
  margin-top: var(--app-spacing-lg);
}

.output-area {
  margin-top: var(--app-spacing-lg);
  border: 1px solid var(--md-sys-color-outline-variant);
  border-radius: var(--app-radius-md);
  overflow: hidden;
}

.output-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: var(--app-spacing) var(--app-spacing-md);
  background: var(--el-fill-color-light);
  border-bottom: 1px solid var(--md-sys-color-outline-variant);
}

.output-title {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  font-weight: 600;
  font-size: var(--app-font-size-label);
  color: var(--el-text-color-regular);
}

.output-textarea {
  font-family: var(--app-font-family-mono);
}

:deep(.output-textarea .el-textarea__inner) {
  border: none;
  border-radius: 0;
  padding: var(--app-spacing-md);
}

@media (max-width: 640px) {
  .checkout-view {
    padding: 0 var(--app-spacing);
  }
  
  .checkout-form :deep(.el-form-item) {
    flex-direction: column;
  }
  
  .checkout-form :deep(.el-form-item__label) {
    text-align: left;
    padding-bottom: 4px;
    width: 100% !important;
  }

  .checkout-control,
  .revision-control {
    width: 100%;
  }
  
  .form-actions {
    display: flex;
    flex-direction: column;
  }
  
  .form-actions .el-button {
    width: 100%;
  }
}
</style>
