<template>
  <div class="workspace-view">
    <!-- 未打开工作区时的空状态 -->
    <div v-if="!workspaceStore.currentPath" class="empty-state">
      <aside class="welcome-sidebar">
        <div class="sidebar-section">
          <div class="sidebar-heading">{{ $t('workspace.quickActions') }}</div>
          <button class="sidebar-row active" @click="openWorkspace">
            <el-icon><FolderOpened /></el-icon>
            {{ $t('workspace.openWorkspace') }}
          </button>
          <button class="sidebar-row" @click="doCheckout">
            <el-icon><Download /></el-icon>
            {{ $t('common.checkout') }}
          </button>
        </div>
      </aside>
      <div class="empty-content">
        <div class="welcome-mark"><el-icon><FolderOpened /></el-icon></div>
        <span class="welcome-eyebrow">{{ $t('workspace.svnClient') }}</span>
        <h2>{{ $t('workspace.welcomeTitle') }}</h2>
        <p>{{ $t('workspace.emptyDescription') }}</p>
        <div class="empty-actions">
          <el-button type="primary" @click="openWorkspace">
            <el-icon><FolderOpened /></el-icon>
            {{ $t('workspace.openWorkspace') }}
          </el-button>
          <el-button @click="doCheckout">
            <el-icon><Download /></el-icon>
            {{ $t('common.checkout') }}
          </el-button>
        </div>
      </div>
    </div>

    <!-- 工作区主界面 -->
    <div v-else class="workspace-layout" :style="{ '--list-height': listHeight + '%' }">
      <!-- 文件列表 -->
      <main class="center-panel">
        <!-- 文件状态统计 -->
        <div class="status-summary">
          <div class="status-segments segments" role="group" :aria-label="$t('commit.status')">
            <button type="button" class="status-badge modified" :class="{ active: filter === 'modified' }" :aria-pressed="filter === 'modified'" @click="setFilter('modified')">
              <span class="badge-count">{{ changedFileCount }}</span>
              <span class="badge-label">{{ $t('workspace.statusChanged') }}</span>
            </button>
            <button type="button" class="status-badge unversioned" :class="{ active: filter === 'added' }" :aria-pressed="filter === 'added'" @click="setFilter('added')">
              <span class="badge-count">{{ workspaceStore.unversionedCount }}</span>
              <span class="badge-label">{{ $t('workspace.statusUnversioned') }}</span>
            </button>
            <button type="button" class="status-badge conflicted" :class="{ active: filter === 'conflicted' }" :aria-pressed="filter === 'conflicted'" @click="setFilter('conflicted')">
              <span class="badge-count">{{ workspaceStore.conflictedCount }}</span>
              <span class="badge-label">{{ $t('status.conflicted') }}</span>
            </button>
            <button type="button" class="status-badge missing" :class="{ active: filter === 'missing' }" :aria-pressed="filter === 'missing'" @click="setFilter('missing')">
              <span class="badge-count">{{ workspaceStore.missingCount }}</span>
              <span class="badge-label">{{ $t('status.missing') }}</span>
            </button>
            <button type="button" class="status-badge all" :class="{ active: filter === 'all' }" :aria-pressed="filter === 'all'" @click="setFilter('all')">
              <span class="badge-count">{{ workspaceFiles.length }}</span>
              <span class="badge-label">{{ $t('common.all') }}</span>
            </button>
          </div>
        </div>

        <div v-if="workspaceStore.statusIsStale" class="cached-status-notice" role="status">
          {{ $t('workspace.cachedStatus') }}<span v-if="workspaceStore.isLoading"> · {{ $t('common.loading') }}</span>
        </div>

        <!-- 文件列表 -->
        <div class="file-list" :aria-busy="workspaceStore.isLoading">
          <GlassLoading :active="workspaceStore.isLoading && !workspaceStore.statusIsStale && workspaceFiles.length === 0" :label="$t('common.loading')" />
          <div v-if="workspaceStore.isLoading && !workspaceStore.statusIsStale && workspaceFiles.length === 0" class="loading-files">
            <el-skeleton :rows="6" />
          </div>
          <VirtualViewport v-else-if="filteredFiles.length" ref="fileViewport" class="workspace-files" @scroll="hideFileContextMenu"
            :item-count="filteredFiles.length" :row-height="fileRowHeight"
            :reset-key="`${workspaceStore.currentPath}|${filter}`" role="list" :aria-label="$t('diff.fileList')">
            <template #default="{ start, end }">
              <div
                v-for="(file, index) in filteredFiles.slice(start, end)"
                :key="file.path"
                class="file-item"
                :data-index="start + index"
                role="listitem"
                :aria-posinset="start + index + 1"
                :aria-setsize="filteredFiles.length"
                :class="{ selected: selectedFile === file.path }"
                @click="selectFile(file)"
                @dblclick="openConflictComparison($event, file)"
                @contextmenu.prevent.stop="openFileContextMenu($event, file)"
              >
                <span class="file-status" :class="getStatusClass(conflictLabel(file) ? 'conflicted' : file.status_code)">
                  {{ conflictLabel(file) || getStatusLabel(file.status_code) }}
                </span>
                <button
                  type="button"
                  class="file-path"
                  aria-haspopup="menu"
                  @keydown.shift.f10.prevent="openFileContextMenu($event, file)"
                  @keydown.context-menu.prevent="openFileContextMenu($event, file)"
                  :title="file.path"
                  :aria-label="`${file.path}, ${getStatusLabel(file.status_code)}`"
                  :aria-pressed="selectedFile === file.path"
                  @click.stop="selectFile(file)"
                  @keydown.down.prevent="focusFile(start + index + 1)"
                  @keydown.up.prevent="focusFile(start + index - 1)"
                  @keydown.home.prevent="focusFile(0)"
                  @keydown.end.prevent="focusFile(filteredFiles.length - 1)"
                ><CompactPath :path="file.path" /></button>
                <div class="file-actions" :class="{ 'has-conflict': isConflicted(file) }">
                  <OpenWorkspaceFileButton v-if="!['deleted', 'missing'].includes(file.status_code)"
                    :workspace-path="workspaceStore.currentPath || ''" :file="file.path" :directory="file.directory" />
                  <span @click.stop><SvnConflictActions icon-only :workspace="workspaceStore.currentPath!" :file="file.path" :status="file"
                    :disabled="pendingFileAction !== null" @mutated="refreshStatusAfterMutation" /></span>
                  <el-tooltip v-if="!isConflicted(file)" :content="$t('common.diff')" placement="top" :show-after="150">
                    <span class="file-action-trigger" :title="$t('common.diff')" @click.stop>
                      <el-button text size="small" :aria-label="$t('common.diff')" @click="viewDiff(file.path)">
                        <el-icon><Connection /></el-icon>
                      </el-button>
                    </span>
                  </el-tooltip>
                  <el-tooltip :content="fileActionLabel(file)" placement="top" :show-after="150">
                    <span class="file-action-trigger" :title="fileActionLabel(file)" @click.stop>
                      <el-button text size="small" type="danger" :aria-label="fileActionLabel(file)"
                        :disabled="pendingFileAction !== null || workspaceStore.statusIsStale" @click="handleFileAction(file)">
                        <el-icon><Delete v-if="file.status_code === 'unversioned'" /><RefreshLeft v-else /></el-icon>
                      </el-button>
                    </span>
                  </el-tooltip>
                </div>
              </div>
            </template>
          </VirtualViewport>
          <div v-if="!workspaceStore.isLoading && filteredFiles.length === 0" class="empty-files">
            <el-icon><CircleCheck /></el-icon>
            <span>{{ workspaceFiles.length === 0 ? $t('workspace.noChanges') : $t('workspace.noMatchingFiles') }}</span>
          </div>
        </div>
        <el-dropdown v-if="menuFile" ref="fileMenu" virtual-triggering :virtual-ref="fileAnchor"
          trigger="contextmenu" placement="bottom-start" :show-arrow="false" popper-class="app-context-menu"
          @visible-change="menuVisibility" @command="fileCommand">
          <template #dropdown>
            <el-dropdown-menu>
              <el-dropdown-item :icon="FolderOpened" command="reveal">{{ $t('workspace.openInExplorer') }}</el-dropdown-item>
              <el-dropdown-item :icon="CopyDocument" command="relative">{{ $t('workspace.copyPath') }}</el-dropdown-item>
              <el-dropdown-item :icon="CopyDocument" command="absolute">{{ $t('workspace.copyAbsolutePath') }}</el-dropdown-item>
            </el-dropdown-menu>
          </template>
        </el-dropdown>
      </main>

      <div class="workspace-divider" role="separator" aria-orientation="horizontal" tabindex="0"
        :aria-label="$t('workspace.resizePreview')" :aria-valuenow="listHeight" aria-valuemin="25" aria-valuemax="55"
        @pointerdown="startListResize" @keydown.up.prevent="resizeList(listHeight - 5)" @keydown.down.prevent="resizeList(listHeight + 5)" />
      <aside class="right-panel" :aria-label="$t('diff.title')">
        <div class="panel-header">
          <template v-if="selectedFile && !selectedHasConflict && !isLoadingDiff && diffResult">
            <div class="diff-path-tag" :title="selectedFile">
              <CompactPath :path="selectedFile" />
              <OpenWorkspaceFileButton v-if="diffResult.can_open"
                :workspace-path="workspaceStore.currentPath || ''" :file="diffResult.path"
                :directory="diffResult.preview_kind === 'directory'" />
            </div>
            <ExternalDiffButton v-if="workspaceStore.repositoryKind === 'svn' && ['binary','image'].includes(diffResult.preview_kind)"
              :workspace="workspaceStore.currentPath || ''" :path="diffResult.path" :disabled="workspaceStore.operationBusy" />
            <div v-if="diffResult?.preview_kind === 'text'" class="diff-stats">
              <BlameButton v-if="workspaceStore.repositoryKind === 'svn' && !['added','unversioned'].includes(selectedStatus?.status_code || '')" :file="diffResult.path" />
              <ExternalDiffButton :workspace="workspaceStore.currentPath || ''" :path="diffResult.path" text-preview
                :disabled="workspaceStore.operationBusy" />
              <el-tag type="success" size="small">+{{ diffStats.added }}</el-tag>
              <el-tag type="danger" size="small">-{{ diffStats.removed }}</el-tag>
            </div>
          </template>
          <span v-else class="panel-title">
            <el-icon><Connection /></el-icon>
            {{ $t(selectedHasConflict ? 'status.conflicted' : 'diff.title') }}
          </span>
        </div>
        <div class="panel-content" :aria-busy="isLoadingDiff && !selectedHasConflict">
          <GlassLoading v-if="showDiffLoading && !selectedHasConflict" :active="true" :label="$t('common.loading')" />
          <div v-if="!selectedFile" class="empty-diff">
            <el-icon><Document /></el-icon>
            <span>{{ $t('diff.selectFile') }}</span>
          </div>
          <ConflictPreview v-else-if="selectedHasConflict && selectedFile" :workspace="workspaceStore.currentPath!" :file="selectedFile" :disabled="workspaceStore.operationBusy" @compare="viewDiff(selectedFile)" />
          <div v-else-if="isLoadingDiff" class="loading-diff">
            <el-skeleton v-if="showDiffLoading" :rows="10" />
          </div>
          <div v-else-if="diffResult" class="diff-content">
            <FilePreview :result="diffResult" :workspace-path="workspaceStore.currentPath || ''" compact @stats="diffStats = $event" />
          </div>
          <div v-else class="empty-diff">
            <el-icon><Document /></el-icon>
            <span>{{ $t('diff.noDiff') }}</span>
          </div>
        </div>
      </aside>
    </div>
  </div>
</template>

<script setup lang="ts">
import CompactPath from '@/components/CompactPath.vue'
import BlameButton from '@/components/BlameButton.vue'
import ExternalDiffButton from '@/components/ExternalDiffButton.vue'
import ConflictPreview from '@/components/ConflictPreview.vue'
import RevertImpactTree from '@/components/RevertImpactTree.vue'
import SvnConflictActions from '@/components/SvnConflictActions.vue'
import { h, getCurrentInstance, ref, computed, nextTick, onBeforeUnmount, watch } from 'vue'
import { CopyDocument, FolderOpened } from '@/components/icons/materialIcons'
import { useRowMenu } from '@/composables/useRowMenu'
import { useRouter } from 'vue-router'
import { useWorkspaceStore } from '@/stores/workspace'
import { deleteUnversioned, revealWorkspaceFile, svnRevert, svnRevertPreview, svnFilePreview } from '@/api/svn'
import { useI18n } from 'vue-i18n'
import { ElMessage } from 'element-plus/es/components/message/index'
import { ElMessageBox } from 'element-plus/es/components/message-box/index'
import { getStatusClass, getStatusLabelKey, isConflicted, prioritizeConflicts } from '@/composables/useSvnStatus'
import { useWorkspace } from '@/composables/useWorkspace'
import VirtualViewport from '@/components/VirtualViewport.vue'
import FilePreview from '@/components/FilePreview.vue'
import OpenWorkspaceFileButton from '@/components/OpenWorkspaceFileButton.vue'
import GlassLoading from '@/components/GlassLoading.vue'
import { writeClipboardText } from '@/utils/clipboard'
import type { SvnStatus, FilePreviewResult } from '@/types'

const { t } = useI18n()
const messageContext = getCurrentInstance()?.appContext
const router = useRouter()
const workspaceStore = useWorkspaceStore()
const { openWorkspace: openWorkspaceDialog, refreshStatusAfterMutation } = useWorkspace()

const projectViewStates = new Map<string, { filter: 'all' | 'modified' | 'added' | 'conflicted' | 'missing'; selected: string | null; scroll: number }>()
const filter = ref<'all' | 'modified' | 'added' | 'conflicted' | 'missing'>('all')
const selectedFile = ref<string | null>(null)
const listHeight = ref(38)
function resizeList(percent: number) {
  listHeight.value = Math.max(25, Math.min(55, Math.round(percent)))
}
function startListResize(event: PointerEvent) {
  const grip = event.currentTarget as HTMLElement
  const bounds = grip.parentElement!.getBoundingClientRect()
  grip.setPointerCapture(event.pointerId)
  grip.onpointermove = next => resizeList(100 * (next.clientY - bounds.top) / bounds.height)
  grip.onlostpointercapture = () => { grip.onpointermove = null }
}
const isLoadingDiff = ref(false)
const showDiffLoading = ref(false)
let diffLoadingTimer: ReturnType<typeof setTimeout> | undefined
watch(isLoadingDiff, (loading) => {
  clearTimeout(diffLoadingTimer)
  showDiffLoading.value = false
  if (loading) diffLoadingTimer = setTimeout(() => { showDiffLoading.value = true }, 120)
}, { flush: 'sync' })
const selectedStatus = computed(() => workspaceStore.statusList.find(file => file.path === selectedFile.value))
const selectedHasConflict = computed(() => !!selectedStatus.value && (selectedStatus.value.status_code === 'conflicted' || selectedStatus.value.prop_status === 'conflicted'))
function conflictLabel(file: SvnStatus) {
  const types = []
  if (file.text_conflicted || file.status_code === 'conflicted' && !file.tree_conflicted) types.push(t('conflicts.text'))
  if (file.prop_status === 'conflicted') types.push(t('conflicts.property'))
  if (file.tree_conflicted) types.push(t('conflicts.tree'))
  return types.join(' / ')
}
const diffResult = ref<FilePreviewResult | null>(null)
let diffRequestGeneration = 0
let pendingDiff: { workspacePath: string; path: string; generation: number } | null = null
let diffRequestRunning = false
let previewRequest: AbortController | undefined
let fileActionWorkspaceGeneration = 0
const pendingFileAction = ref<string | null>(null)
const fileViewport = ref<InstanceType<typeof VirtualViewport> | null>(null)
const fileRowHeight = 40
const diffStats = ref({ added: 0, removed: 0 })

// The workspace lists content changes. Keep property-only changes in the
// shared SVN snapshot for commit/revert, but do not show them as empty files.
const workspaceFiles = computed(() => prioritizeConflicts(workspaceStore.statusList.filter(file =>
  !['normal', 'none', ''].includes(file.status_code) || file.prop_status === 'conflicted')))
const changedFileCount = computed(() => workspaceFiles.value.filter(file =>
  ['modified', 'added', 'deleted', 'replaced'].includes(file.status_code)).length)

const filteredFiles = computed(() => {
  if (filter.value === 'all') return workspaceFiles.value
  return workspaceFiles.value.filter(f => {
    if (filter.value === 'modified') return ['modified', 'added', 'deleted', 'replaced'].includes(f.status_code)
    if (filter.value === 'added') return f.status_code === 'unversioned'
    if (filter.value === 'conflicted') return f.status_code === 'conflicted' || f.prop_status === 'conflicted'
    if (filter.value === 'missing') return f.status_code === 'missing'
    return true
  })
})

const focusFile = async (index: number) => {
  const file = filteredFiles.value[index]
  if (!file) return
  void selectFile(file)
  fileViewport.value?.scrollToIndex(index)
  await nextTick()
  fileViewport.value?.element?.querySelector<HTMLButtonElement>(`.file-item[data-index="${index}"] .file-path`)?.focus()
}

const setFilter = (f: typeof filter.value) => {
  filter.value = f
}

const selectFile = async (file: SvnStatus) => {
  hideFileContextMenu()
  if (selectedFile.value === file.path && isLoadingDiff.value) return
  selectedFile.value = file.path
  if (file.status_code === 'conflicted' || file.prop_status === 'conflicted') {
    previewRequest?.abort()
    diffRequestGeneration += 1
    pendingDiff = null
    diffResult.value = null
    isLoadingDiff.value = false
    return
  }
  await loadDiff(file.path)
}

const loadDiff = async (path: string) => {
  const workspacePath = workspaceStore.currentPath
  if (!workspacePath) return
  const generation = ++diffRequestGeneration
  isLoadingDiff.value = true
  diffResult.value = null
  pendingDiff = { workspacePath, path, generation }
  if (diffRequestRunning) {
    previewRequest?.abort()
    return
  }
  diffRequestRunning = true
  try {
    // One active request plus the latest selection avoids starting SVN for
    // intermediate files when navigating rapidly with the mouse or keyboard.
    while (pendingDiff) {
      const request = pendingDiff
      pendingDiff = null
      const isCurrent = () => request.generation === diffRequestGeneration
        && workspaceStore.currentPath === request.workspacePath
        && selectedFile.value === request.path
      try {
        previewRequest = new AbortController()
        const result = await svnFilePreview(request.workspacePath, request.path, undefined, undefined, false, previewRequest.signal)
        if (isCurrent()) diffResult.value = result
      } catch {
        if (isCurrent()) diffResult.value = null
      } finally {
        previewRequest = undefined
        if (isCurrent()) isLoadingDiff.value = false
      }
    }
  } finally {
    diffRequestRunning = false
  }
}

const getStatusLabel = (code: string) => {
  return t(getStatusLabelKey(code))
}

const openWorkspace = () => openWorkspaceDialog(t('dialog.selectSVNWorkspaceDirectory'))

const doCheckout = () => router.push({ name: 'checkout' })

const openConflictComparison = (event: MouseEvent, file: SvnStatus) => {
  if (!isConflicted(file) || (event.target instanceof Element && event.target.closest('.file-actions'))) return
  viewDiff(file.path)
}

const viewDiff = (path: string) => {
  if (workspaceStore.operationBusy) return
  hideFileContextMenu()
  router.push({ name: 'diff', query: { path } })
}

const { menu: fileMenu, target: menuFile, anchor: fileAnchor, open: showFileMenu,
  visibility: menuVisibility, command: fileCommand, clear: hideFileContextMenu } =
  useRowMenu<SvnStatus>((command, file) => {
    if (command === 'reveal') void revealSelectedFile(file)
    else if (command === 'relative' || command === 'absolute') void copySelectedFilePath(file, command)
  })

const openFileContextMenu = (event: MouseEvent | KeyboardEvent, file: SvnStatus) => {
  void selectFile(file)
  void showFileMenu(event, file)
}

const isAbsolutePath = (path: string) => {
  return /^[A-Za-z]:[\\/]/.test(path) || path.startsWith('\\\\') || path.startsWith('/')
}

const joinWorkspacePath = (workspacePath: string, filePath: string) => {
  if (isAbsolutePath(filePath)) return filePath
  const separator = workspacePath.includes('\\') ? '\\' : '/'
  const base = workspacePath.replace(/[\\/]+$/, '')
  const relative = filePath.replace(/^[\\/]+/, '')
  return `${base}${separator}${relative}`
}

const copySelectedFilePath = async (file: SvnStatus, mode: 'relative' | 'absolute') => {
  if (!file || !workspaceStore.currentPath) return

  const path = mode === 'absolute'
    ? joinWorkspacePath(workspaceStore.currentPath, file.path)
    : file.path

  try {
    await writeClipboardText(path)
    ElMessage.success(t('workspace.pathCopied'))
  } catch {
    ElMessage.error(t('workspace.copyFailed'))
  }
}

const revealSelectedFile = async (file: SvnStatus) => {
  if (!file || !workspaceStore.currentPath) return

  try {
    await revealWorkspaceFile(workspaceStore.currentPath, file.path)
  } catch (err) {
    ElMessage.error(`${t('common.error')}：${err}`)
  }
}

watch(() => workspaceStore.currentPath, (path, previousPath) => {
  if (previousPath) projectViewStates.set(previousPath, { filter: filter.value, selected: selectedFile.value, scroll: fileViewport.value?.element?.scrollTop || 0 })
  filter.value = path ? projectViewStates.get(path)?.filter || 'all' : 'all'
  fileActionWorkspaceGeneration += 1
  previewRequest?.abort()
  diffRequestGeneration += 1
  pendingDiff = null
  selectedFile.value = null
  diffResult.value = null
  isLoadingDiff.value = false
  hideFileContextMenu()
}, { flush: 'sync' })

watch(() => workspaceStore.statusIsStale, async (stale) => {
  if (stale || !workspaceStore.currentPath) return
  const path = workspaceStore.currentPath
  const state = projectViewStates.get(path)
  if (!state) return
  projectViewStates.delete(path)
  const file = workspaceStore.statusList.find(file => file.path === state.selected)
  if (file) void selectFile(file)
  await nextTick()
  if (workspaceStore.currentPath === path && fileViewport.value?.element) fileViewport.value.element.scrollTop = state.scroll
})

onBeforeUnmount(() => {
  previewRequest?.abort()
  diffRequestGeneration += 1
  pendingDiff = null
  clearTimeout(diffLoadingTimer)
  fileActionWorkspaceGeneration += 1
})

const fileActionLabel = (file: SvnStatus) => t(file.status_code === 'unversioned' ? 'common.delete' : 'common.revert')

const handleFileAction = async (file: SvnStatus) => {
  hideFileContextMenu()
  const workspacePath = workspaceStore.currentPath
  if (!workspacePath || pendingFileAction.value !== null || workspaceStore.statusIsStale || workspaceStore.operationBusy) return
  const path = file.path
  const statusCode = file.status_code
  const propStatus = file.prop_status
  const isUnversioned = statusCode === 'unversioned'
  const generation = fileActionWorkspaceGeneration
  const isCurrent = () => generation === fileActionWorkspaceGeneration && workspaceStore.currentPath === workspacePath
  pendingFileAction.value = path
  let ownsBusy = false
  let revertPreview: SvnStatus[] | undefined
  try {
    if (!isUnversioned) {
      revertPreview = await svnRevertPreview(workspacePath, path)
      if (!isCurrent() || workspaceStore.statusIsStale) return
      if (!revertPreview.length) return
    }
    try {
      await ElMessageBox.confirm(
        h('div', [
          h('p', t(isUnversioned ? 'workspace.deleteUnversionedConfirm' : workspaceStore.repositoryKind === 'git' ? 'git.revertConfirm' : file.directory ? 'svnActions.revertDirectoryHint' : 'workspace.revertFileConfirm')),
          h('code', { class: 'workspace-file-confirm__path' }, joinWorkspacePath(workspacePath, path)),
          ...(revertPreview ? [h(RevertImpactTree, { entries: revertPreview, root: path })] : []),
        ]),
        t(isUnversioned ? 'common.delete' : 'common.revert'),
        {
          type: 'warning',
          customClass: isUnversioned ? 'workspace-file-confirm' : 'workspace-file-confirm svn-revert-confirm',
          confirmButtonText: t(isUnversioned ? 'common.delete' : 'common.revert'),
          confirmButtonType: 'danger',
          cancelButtonText: t('common.cancel'),
          closeOnClickModal: false,
          autofocus: false,
          distinguishCancelAndClose: true,
        },
        messageContext,
      )
    } catch (action) {
      if (action === 'cancel' || action === 'close') return
      throw action
    }
    if (!isCurrent() || workspaceStore.statusIsStale || workspaceStore.operationBusy) return
    // A background refresh can remove the target or change its SVN state while
    // the dialog is open. Such a target requires a new confirmation.
    const currentFile = workspaceStore.statusList.find(entry => entry.path === path)
    if (!currentFile || currentFile.status_code !== statusCode || currentFile.prop_status !== propStatus) return
    workspaceStore.setOperationBusy(true); ownsBusy = true
    if (isUnversioned) await deleteUnversioned(workspacePath, [path])
    else await svnRevert(workspacePath, [path], revertPreview)
    if (!isCurrent()) return
    await refreshStatusAfterMutation()
    if (isCurrent() && selectedFile.value === path) {
      previewRequest?.abort()
      pendingDiff = null
      diffRequestGeneration += 1
      selectedFile.value = null
      diffResult.value = null
      isLoadingDiff.value = false
    }
  } catch (err) {
    if (isCurrent()) workspaceStore.setError(String(err))
  } finally {
    if (ownsBusy) workspaceStore.setOperationBusy(false)
    pendingFileAction.value = null
  }
}

</script>

<style scoped>
.workspace-view {
  height: 100%;
}

/* 空状态 */
.empty-state {
  display: flex;
  align-items: center;
  justify-content: center;
  height: 100%;
  padding: 24px;
}

.empty-content {
  text-align: center;
  max-width: 480px;
}

.empty-icon {
  display: grid;
  place-items: center;
  width: 80px;
  height: 80px;
  margin: 0 auto 24px;
  border-radius: var(--app-radius-md);
  background: linear-gradient(135deg, var(--md-sys-color-primary-container), var(--md-sys-color-secondary-container));
  color: var(--md-sys-color-primary);
  font-size: 36px;
}

.empty-content h2 {
  margin: 0 0 8px;
  font-size: 24px;
  font-weight: 700;
  color: var(--el-text-color-primary);
}

.empty-content p {
  margin: 0 0 24px;
  color: var(--el-text-color-secondary);
}

.empty-actions {
  display: flex;
  justify-content: center;
  gap: 12px;
}

/* 工作区布局 */
.workspace-layout {
  display: flex;
  height: 100%;
  overflow: hidden;
}

/* 面板通用样式 */
.center-panel,
.right-panel {
  display: flex;
  flex-direction: column;
  border-right: 1px solid var(--md-sys-color-outline-variant);
}

.center-panel {
  flex: 1;
  min-width: 0;
  background: var(--md-sys-color-surface);
  position: relative;
}

.right-panel {
  width: 400px;
  flex-shrink: 0;
  border-right: none;
  background: var(--md-sys-color-surface-dim);
}

.panel-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  min-height: var(--app-size-panel-header);
  gap: 8px;
  padding: 6px 12px;
  background: var(--md-sys-color-surface-container-lowest);
  border-bottom: 1px solid var(--md-sys-color-outline-variant);
  flex-shrink: 0;
}

.panel-title {
  display: flex;
  align-items: center;
  gap: 6px;
  font-size: var(--app-font-size-sm);
  font-weight: 600;
  color: var(--el-text-color-primary);
}

.panel-title .el-icon {
  font-size: var(--app-font-size-body);
}

.panel-content {
  position: relative;
  flex: 1;
  min-height: 0;
  overflow: hidden;
  padding: 0;
}

/* Shared selection surface keeps status filters distinct from file labels. */
.status-summary {
  display: flex;
  padding: 7px 12px;
  align-items: center;
  min-height: var(--app-size-panel-header);
  background: var(--md-sys-color-surface-container-lowest);
  border-bottom: 1px solid var(--md-sys-color-outline-variant);
  flex-shrink: 0;
}
.status-segments { flex-wrap: wrap; }
.status-badge { gap: 5px; }
.status-badge.active .badge-label { color: inherit; }

.badge-count {
  font-weight: 700;
}

.badge-label {
  color: var(--el-text-color-secondary);
}

.status-badge.modified .badge-count {
  color: var(--app-color-status-modified-text);
}

.status-badge.unversioned .badge-count {
  color: var(--app-color-status-unversioned-text);
}

.status-badge.deleted .badge-count {
  color: var(--app-color-status-error-text);
}

.status-badge.conflicted .badge-count,
.status-badge.missing .badge-count {
  color: var(--app-color-status-error-text);
}

.cached-status-notice {
  padding: 8px 12px;
  color: var(--md-sys-color-on-surface-variant);
  background: var(--md-sys-color-surface-container);
  font-size: var(--app-font-size-sm);
  border-bottom: 1px solid var(--md-sys-color-outline-variant);
}

/* 文件列表 */
.file-list {
  position: relative;
  display: flex;
  flex-direction: column;
  flex: 1;
  min-height: 0;
  overflow: hidden;
}

.loading-files {
  padding: 16px 12px;
}

.file-item {
  display: flex;
  align-items: center;
  height: var(--virtual-row-height);
  gap: 10px;
  padding: 0 12px;
  border-bottom: 1px solid color-mix(in srgb, var(--md-sys-color-outline-variant) 48%, transparent);
  cursor: pointer;
  transition: background var(--app-transition-control);
}

.file-item:hover {
  background: var(--el-fill-color-lighter);
}

.file-item.selected {
  background: var(--md-sys-color-primary-container);
}

.file-status {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  min-width: 20px;
  height: 20px;
  padding: 0 6px;
  border-radius: var(--app-radius-row);
  font-size: var(--app-font-size-2xs);
  font-weight: 700;
  text-transform: uppercase;
}

.file-status.status-modified,
.file-status.status-replaced {
  background: var(--app-color-status-modified-bg);
  color: var(--app-color-status-modified-text);
}

.file-status.status-added {
  background: var(--app-color-status-added-bg);
  color: var(--app-color-status-added-text);
}

.file-status.status-deleted,
.file-status.status-missing,
.file-status.status-conflicted,
.file-status.status-obstructed {
  background: var(--app-color-status-error-bg);
  color: var(--app-color-status-error-text);
}

.file-status.status-unversioned {
  background: var(--app-color-status-unversioned-bg);
  color: var(--app-color-status-unversioned-text);
}

.file-path {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  padding: 0;
  border: 0;
  background: transparent;
  color: inherit;
  text-align: left;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-size: var(--app-font-size-label);
  font-family: var(--app-font-family);
  cursor: pointer;
}

.file-actions {
  display: flex;
  gap: 2px;
  align-items: center;
  transition: opacity var(--app-transition-control);
}

/* Reserve the space so revealing commands never shifts the filename. */
@media (hover: hover) and (pointer: fine) {
  .file-item:not(:hover, :focus-within, .selected) .file-actions:not(.has-conflict) {
    opacity: 0;
    pointer-events: none;
  }
}

.file-actions :deep(.el-button) {
  width: var(--app-size-action);
  height: var(--app-size-action);
  margin: 0;
  padding: 0;
  border: 1px solid transparent;
  background: transparent;
}

.file-actions :deep(.el-button:hover) {
  border-color: var(--md-sys-color-outline-variant);
  background: var(--el-fill-color);
}

.file-actions :deep(.el-button.el-button--danger:hover) {
  color: var(--md-sys-color-on-error);
  border-color: var(--md-sys-color-error);
  background: var(--md-sys-color-error);
}

.file-actions :deep(.conflict-resolve-button) {
  box-sizing: border-box;
  min-width: var(--app-size-action);
  background: var(--el-color-warning-light-9);
  border-color: var(--el-color-warning-light-5);
  color: var(--el-color-warning-dark-2);
}

.file-actions :deep(.conflict-resolve-button .el-icon) { font-size: 16px; }

.file-actions :deep(.conflict-resolve-button:hover),
.file-actions :deep(.conflict-resolve-button:focus-visible) {
  background: var(--el-color-warning-light-8);
  border-color: var(--el-color-warning);
}

.file-action-trigger {
  display: inline-flex;
}


.empty-files {
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 8px;
  padding: 40px;
  color: var(--el-text-color-secondary);
}

.empty-files .el-icon {
  font-size: 32px;
}

/* 差异预览 */
.empty-diff,
.loading-diff {
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 8px;
  height: 100%;
  color: var(--el-text-color-secondary);
}

.empty-diff .el-icon {
  font-size: 48px;
}

.diff-content {
  min-height: 0;
  display: flex;
  flex-direction: column;
  height: 100%;
}

.diff-stats {
  display: flex;
  gap: 6px;
  align-items: center;
  flex-shrink: 0;
}

.diff-path-tag {
  display: flex;
  align-items: center;
  min-width: 0;
  font-size: var(--app-font-size-sm);
  color: var(--el-text-color-primary);
}

</style>

<style scoped>
/* Fork-like workspace layout overrides */
.empty-state {
  display: grid;
  grid-template-columns: 210px 1fr;
  align-items: stretch;
  justify-content: stretch;
  padding: 0;
  background: var(--md-sys-color-surface-container-lowest);
}

.welcome-sidebar {
  width: 210px;
  background: var(--md-sys-color-surface-container-low);
  border-right: 1px solid var(--md-sys-color-outline-variant);
  color: var(--md-sys-color-on-surface-variant);
}

.empty-content {
  align-self: start;
  max-width: 680px;
  margin: var(--app-spacing-xl);
  min-width: 0;
  padding: 48px;
  border: 1px solid var(--md-sys-color-outline-variant);
  border-radius: var(--app-radius-xs);
  background: var(--md-sys-color-surface-container-low);
  text-align: left;
}

.welcome-mark {
  display: grid;
  place-items: center;
  width: 60px;
  height: 60px;
  margin-bottom: 28px;
  border-radius: var(--app-radius-md);
  color: var(--md-sys-color-on-primary-container);
  background: var(--md-sys-color-primary-container);
  font-size: var(--app-font-size-display);
}

.welcome-eyebrow {
  display: block;
  margin-bottom: 10px;
  color: var(--md-sys-color-primary);
  font-size: var(--app-font-size-sm);
  font-weight: 700;
  letter-spacing: .06em;
}

.empty-content h2 {
  margin-bottom: 12px;
  font-size: clamp(24px, 3vw, var(--app-font-size-display));
  font-weight: var(--app-font-weight-bold);
  letter-spacing: -.025em;
}

.empty-content p {
  margin-bottom: 28px;
  color: var(--md-sys-color-on-surface-variant);
  font-size: var(--app-font-size-body);
  line-height: var(--app-line-height-relaxed);
}

.empty-actions {
  justify-content: flex-start;
}

.empty-actions :deep(.el-button + .el-button) {
  margin-left: 0;
}

.workspace-layout {
  gap: 0;
  padding: 0;
  background: var(--md-sys-color-surface-container-lowest);
}

.sidebar-row:hover {
  background: var(--md-sys-state-hover);
}

.sidebar-section {
  padding: 8px 6px 3px;
}

.sidebar-heading {
  padding: 3px 7px;
  color: var(--md-sys-color-on-surface-variant);
  font-size: 9px;
  font-weight: 700;
  letter-spacing: .06em;
}

.sidebar-row {
  display: flex;
  align-items: center;
  width: 100%;
  height: 25px;
  gap: 6px;
  padding: 0 8px;
  border: 0;
  border-radius: var(--app-radius-sm);
  background: transparent;
  color: var(--md-sys-color-on-surface-variant);
  font-size: var(--app-font-size-label);
  text-align: left;
}

.sidebar-row.active {
  color: var(--md-sys-color-on-primary-container);
  background: var(--md-sys-color-primary-container);
}

.center-panel,
.right-panel {
  overflow: hidden;
  border: 0;
  border-radius: 0;
  background: var(--md-sys-color-surface-container-lowest);
}

.center-panel {
  flex: 0 0 42%;
  width: 42%;
  min-width: 0;
  border-right: 1px solid var(--md-sys-color-outline-variant);
}

.right-panel {
  flex: 1 1 auto;
  width: auto;
  min-width: 0;
  background: var(--app-color-diff-surface);
}

.panel-title {
  color: var(--md-sys-color-on-surface);
  font-size: var(--app-font-size-body);
  font-weight: var(--app-font-weight-bold);
}

.file-item.selected {
  color: var(--md-sys-color-on-primary-container);
  background: var(--md-sys-color-primary-container);
}

:global(.theme-dark .workspace-layout),
:global(.dark .workspace-layout) {
  background: var(--md-sys-color-surface-dim);
}

:global(.theme-dark .center-panel),
:global(.theme-dark .right-panel),
:global(.dark .center-panel),
:global(.dark .right-panel) {
  background: var(--md-sys-color-surface-container-lowest) !important;
}

:global(.theme-dark .right-panel),
:global(.dark .right-panel) {
  border-left-color: rgba(115, 115, 115, .18) !important;
}

:global(.theme-dark .panel-header),
:global(.dark .panel-header) {
  background: var(--md-sys-color-surface-container) !important;
  border-color: rgba(115, 115, 115, .16) !important;
}

:global(.theme-dark .panel-title),
:global(.dark .panel-title) {
  color: var(--md-sys-color-on-surface) !important;
}

:global(.theme-dark .file-list),
:global(.dark .file-list) {
  background: var(--md-sys-color-surface-container-lowest);
}

:global(.theme-dark .file-item),
:global(.dark .file-item) {
  color: var(--md-sys-color-on-surface-variant) !important;
  background: var(--md-sys-color-surface-container-lowest) !important;
  border-bottom-color: color-mix(in srgb, var(--md-sys-color-outline-variant) 48%, transparent) !important;
}

:global(.theme-dark .file-item:hover),
:global(.dark .file-item:hover) {
  color: var(--md-sys-color-on-surface) !important;
  background: var(--md-sys-color-surface-container-high) !important;
}

:global(.theme-dark .file-item.selected),
:global(.dark .file-item.selected) {
  color: var(--md-sys-color-on-primary-container) !important;
  background: var(--md-sys-color-primary-container) !important;
}

:global(.theme-dark .empty-diff),
:global(.theme-dark .empty-files),
:global(.dark .empty-diff),
:global(.dark .empty-files) {
  color: var(--md-sys-color-on-surface-variant);
}

:global(.theme-dark .empty-diff .el-icon),
:global(.theme-dark .empty-files .el-icon),
:global(.dark .empty-diff .el-icon),
:global(.dark .empty-files .el-icon) {
  color: var(--md-sys-color-outline);
}

.workspace-divider { display: none; }
@media (max-width: 860px) {
  .workspace-divider {
    display: block; flex: 0 0 6px; cursor: row-resize; touch-action: none;
    background: var(--el-fill-color-light);
  }
  .workspace-divider::after { content: ''; display: block; margin: 2px auto; width: 36px; height: 2px; background: var(--el-text-color-secondary); }
  .workspace-divider:hover, .workspace-divider:focus-visible { background: var(--el-color-primary-light-7); }
  .empty-state {
    grid-template-columns: 1fr;
  }
  .welcome-sidebar {
    display: none;
  }
  .workspace-layout {
    flex-direction: column;
    overflow-y: auto;
  }
  .center-panel {
    flex: 0 0 var(--list-height);
    min-height: 0;
    width: 100%;
    border-right: 0;
    border-bottom: 1px solid var(--md-sys-color-outline-variant);
  }
  .right-panel {
    flex: 1 1 0;
    min-height: 0;
    width: 100%;
  }
}

@media (max-width: 650px) {
  .empty-content {
    margin: var(--app-spacing-md);
    padding: var(--app-spacing-lg);
  }
}
</style>
