<template>
  <div ref="workbench" class="diff-view compact-workbench" :class="{ 'diff-focused': focused }">
    <el-card class="diff-card">
      <template #header>
        <div class="card-header">
          <div v-if="fileList.length && !currentHasConflict" class="file-title" :title="currentPath">
            <FileTypeIcon :path="currentPath" :directory="activeEntry?.directory || diffResult?.preview_kind === 'directory'" />
            <span v-if="fileTitle.directory" class="file-directory">{{ fileTitle.directory }}</span>
            <strong>{{ fileTitle.name }}</strong>
            <span v-if="activeEntry" class="change-label" :class="activeEntry.status">{{ t('status.' + activeEntry.status) }}</span>
            <OpenWorkspaceFileButton v-if="diffResult?.can_open" :workspace-path="workspaceStore.currentPath || ''"
              :file="diffResult.path" :directory="diffResult.preview_kind === 'directory'" />
          </div>
          <span v-else class="view-title">
            <el-icon><Connection /></el-icon>
            {{ $t(currentHasConflict ? 'conflicts.title' : 'diff.title') }}
          </span>
          <div class="header-actions" :class="{ navigating: fileList.length }">
            <el-button v-if="fileList.length > 1 && !focused" size="small" :aria-expanded="showFiles"
              :title="t('diff.fileList')" :aria-label="t('diff.fileList')" @click="toggleFiles">
              <span class="material-symbols-rounded app-material-icon" aria-hidden="true">left_panel_open</span>
            </el-button>
            <template v-if="fileList.length > 0">
              <div v-if="fileList.length > 1" class="nav-group">
                <el-button size="small" text :title="t('diff.previous')" :aria-label="t('diff.previous')"
                  :disabled="currentFileIndex <= 0" @click="goToPrevFile"><el-icon><ArrowLeft /></el-icon></el-button>
                <span>{{ currentFileIndex + 1 }} / {{ fileList.length }}</span>
                <el-button size="small" text :title="t('diff.next')" :aria-label="t('diff.next')"
                  :disabled="currentFileIndex >= fileList.length - 1" @click="goToNextFile"><el-icon><ArrowRight /></el-icon></el-button>
              </div>
              <el-button size="small" @click="goBack">
                <el-icon><Back /></el-icon>
                {{ $t(diffSource === 'commit' ? 'diff.backToCommit' : 'common.back') }}
              </el-button>
            </template>
            <template v-else>
              <el-input
                v-model="currentPath"
                :placeholder="$t('diff.filePath')"
                clearable
                class="path-input"
              >
                <template #prefix><FileTypeIcon :path="currentPath" :directory="!!fileStatusMap.get(currentPath)?.directory || (diffResult?.path === currentPath && diffResult?.preview_kind === 'directory')" /></template>
              </el-input>
              <el-button size="small" @click="browseFile">{{ $t('common.browse') }}</el-button>
              <el-button size="small" @click="applyComparison" :loading="loading" type="primary">
                <el-icon><Connection /></el-icon>
                {{ $t('diff.compare') }}
              </el-button>
            </template>
            <el-button size="small" :aria-pressed="focused" :title="focusLabel" :aria-label="focusLabel" @click="focused = !focused">
              <span class="material-symbols-rounded app-material-icon" aria-hidden="true">{{ focused ? 'fullscreen_exit' : 'fullscreen' }}</span>
            </el-button>
          </div>
        </div>
      </template>

      <div class="diff-body">
        <div v-if="showFiles" class="file-sidebar" :style="{ flexBasis: sidebarWidth + 'px' }">
          <div class="sidebar-header">
            <span class="sidebar-title">{{ $t('diff.fileList') }}</span>
            <span class="sidebar-count">{{ fileList.length }}</span>
          </div>
          <VirtualViewport ref="sidebarViewport" class="sidebar-files" :item-count="fileList.length" :row-height="36"
            :reset-key="workspaceStore.currentPath || ''" role="list" :aria-label="$t('diff.fileList')">
            <template #default="{ start, end }">
              <button
                v-for="(file, idx) in fileList.slice(start, end)"
                :key="file"
                type="button"
                class="sidebar-file"
                :aria-pressed="start + idx === currentFileIndex"
                :class="{ active: start + idx === currentFileIndex }"
                @click="switchToFile(start + idx)"
              >
                <span
                  v-if="!entries[start + idx] || diffType === 'working'"
                  class="file-status-dot"
                  :class="'dot-' + (fileStatusMap.get(workingPath(file))?.status_code || 'modified')"
                ></span>
                <span v-else class="change-label" :class="entries[start + idx].status">
                  {{ t('status.' + entries[start + idx].status) }}
                </span>
                <span class="file-name" :title="file">{{ fileDisplayNames[start + idx] || file }}</span>
              </button>
            </template>
          </VirtualViewport>
          <div class="file-resizer" role="separator" aria-orientation="vertical" tabindex="0"
            :aria-label="t('diff.fileList')" :aria-valuemin="160" :aria-valuemax="maxWidth" :aria-valuenow="sidebarWidth"
            @pointerdown="startResize" @keydown.left.prevent="resizeSidebar(sidebarWidth - 8)"
            @keydown.right.prevent="resizeSidebar(sidebarWidth + 8)" />
        </div>

        <div class="diff-main">
          <div v-if="!currentHasConflict" class="diff-options">
            <el-radio-group size="small" v-model="diffType" class="mode-switch" @change="handleDiffTypeChange">
              <el-radio-button v-for="mode in modes" :key="mode.value" :label="mode.value">{{ mode.label }}</el-radio-button>
            </el-radio-group>
            <el-select v-model="diffType" class="mode-select" size="small" :aria-label="t('diff.title')" @change="handleDiffTypeChange">
              <el-option v-for="mode in modes" :key="mode.value" :value="mode.value" :label="mode.label" />
            </el-select>

            <div v-if="diffResult && !loading" class="diff-stats">
              <OpenWorkspaceFileButton v-if="!fileList.length && diffResult.can_open"
                :workspace-path="workspaceStore.currentPath || ''" :file="diffResult.path"
                :directory="diffResult.preview_kind === 'directory'" />
              <template v-if="diffResult.preview_kind === 'text'">
                <span class="added">+{{ diffStats.added }}</span>
                <span class="removed">−{{ diffStats.removed }}</span>
                <BlameButton v-if="workspaceStore.repositoryKind === 'svn' && !currentHasConflict && !['added','unversioned'].includes(fileStatusMap.get(diffResult.path)?.status_code || '')"
                  :file="diffResult.source_path || diffResult.path" :revision="diffResult.compare_old === undefined ? undefined : activeEntry?.status === 'deleted' ? diffResult.old_revision : diffResult.new_revision" />
              </template>
              <template v-if="!currentHasConflict && (diffResult.preview_kind === 'text' || (workspaceStore.repositoryKind === 'svn' && diffResult.preview_kind !== 'directory'))">
                <el-button size="small" :loading="openingExternal" :title="t('diff.snapshotHint')" @click="openExternal">
                  {{ settings.diffTool === 'custom' ? t('diff.openExternal') : t('openIn.vscode') }}
                </el-button>
              </template>
            </div>
            <div v-if="diffType === 'revision'" class="revision-inputs">
              <el-input
                v-model="oldRev"
                :type="workspaceStore.repositoryKind === 'git' ? 'text' : 'number'"
                :min="0"
                :placeholder="$t('diff.oldRevision')"
                size="small" class="rev-input"
              />
              <span class="rev-separator">→</span>
              <el-input
                v-model="newRev"
                :type="workspaceStore.repositoryKind === 'git' ? 'text' : 'number'"
                :min="0"
                :placeholder="$t('diff.newRevision')"
                size="small" class="rev-input"
              />
              <el-button v-if="fileList.length" size="small" :loading="loading" @click="applyComparison">{{ t('diff.compare') }}</el-button>
            </div>
          </div>

          <ConflictInspector v-if="currentHasConflict" :repository-kind="workspaceStore.repositoryKind === 'git' ? 'git' : 'svn'" :workspace="workspaceStore.currentPath!" :file="workingPath(currentPath)" :diff="diffResult?.diff || ''" @mutated="loadDiff" />
          <div v-else-if="metadata && !loading" class="metadata-diff">
            <strong>{{ metadata.label }}</strong>
            <pre v-if="metadata.patch">{{ metadata.patch }}</pre>
          </div>
          <div v-else-if="!diffResult && !loading" class="empty-diff">
            <el-empty :description="$t('diff.selectFileAndCompare')">
              <template #image>
                <el-icon class="empty-icon"><Connection /></el-icon>
              </template>
            </el-empty>
          </div>

          <div v-else-if="loading" class="loading-diff">
            <el-skeleton :rows="20" animated />
          </div>

          <div v-else class="diff-content">
            <FilePreview ref="preview" :signal="navigation.signal" v-if="diffResult" :result="diffResult" :workspace-path="workspaceStore.currentPath || ''" @stats="diffStats = $event" />
          </div>
        </div>
      </div>
    </el-card>
  </div>
</template>

<script setup lang="ts">
import BlameButton from '@/components/BlameButton.vue'
import { saveDiffSession, clearDiffSession, readDiffSession } from '@/utils/diffSession'
import { parseRevision } from '@/utils/revision'
import type { Revision } from '@/types'
import { ref, shallowRef, computed, nextTick, watch, onMounted, onBeforeUnmount } from 'vue'
import { useRoute, useRouter, onBeforeRouteLeave } from 'vue-router'
import { open } from '@tauri-apps/plugin-dialog'
import { ElMessage } from 'element-plus/es/components/message/index'
import { useSettings } from '@/composables/useSettings'
import { externalDiffError, openExternalDiff, openSvnBinaryDiff } from '@/api/externalDiff'
import { svnCompareContents, svnFilePreview, svnComparisonPaths, svnComparisonProperties, type ComparisonPath } from '@/api/svn'
import OpenWorkspaceFileButton from '@/components/OpenWorkspaceFileButton.vue'
import { useWorkspaceStore } from '@/stores/workspace'
import { useI18n } from 'vue-i18n'
import { toWorkspaceRelativePath } from '@/utils/workspacePath'
import ConflictInspector from '@/components/ConflictInspector.vue'
import FilePreview from '@/components/FilePreview.vue'
import FileTypeIcon from '@/components/FileTypeIcon.vue'
import VirtualViewport from '@/components/VirtualViewport.vue'
import type { FilePreviewResult, SvnStatus } from '@/types'

const { t } = useI18n()
const route = useRoute()
const router = useRouter()
const workspaceStore = useWorkspaceStore()

const { settings } = useSettings()
const fileList = shallowRef<string[]>([])
const fileIndices = computed(() => new Map(fileList.value.map((path, index) => [path, index])))
const fileDisplayNames = shallowRef<string[]>([])
const currentFileIndex = ref(0)
const diffSource = ref<'commit' | 'log' | null>(null)

const entries = shallowRef<ComparisonPath[]>([])
const scope = ref<string>()
const metadata = ref<{ label: string; patch: string }>()
const activeEntry = computed(() => diffType.value === 'revision' ? entries.value[currentFileIndex.value] : undefined)

function displayPath(target: string) {
  const root = workspaceStore.svnInfo?.repository_root
  if (!root || !target.startsWith(root + '/')) return target
  const path = target.slice(root.length).replace(/@\d+$/, '')
  try { return decodeURIComponent(path) } catch { return path }
}

function workingPath(file: string) {
  if (!file.includes('://')) return file
  const info = workspaceStore.svnInfo
  if (!info) return ''
  const base = scope.value?.startsWith('^/') ? info.repository_root + scope.value.slice(1) : info.url
  try {
    const source = new URL(file)
    const root = new URL(base)
    const path = decodeURIComponent(source.pathname.replace(/@\d+$/, ''))
    const prefix = decodeURIComponent(root.pathname).replace(/\/$/, '') + '/'
    if (source.origin !== root.origin || !path.startsWith(prefix)) return ''
    const relative = path.slice(prefix.length)
    return relative.split('/').some(part => !part || part === '..' || part === '.') ? '' : relative
  } catch { return '' }
}

const fileTitle = computed(() => {
  let path = fileDisplayNames.value[currentFileIndex.value] || currentPath.value
  if (path.includes('://')) {
    try { path = decodeURIComponent(new URL(path).pathname.replace(/@\d+$/, '')) }
    catch { /* Keep the display path when the repository URL is malformed. */ }
  }
  const boundary = Math.max(path.lastIndexOf('/'), path.lastIndexOf('\\')) + 1
  return { directory: path.slice(0, boundary), name: path.slice(boundary) }
})
const focused = ref(false)
const focusLabel = computed(() => t(focused.value ? 'diff.exitFocus' : 'diff.focus'))
const workbench = ref<HTMLElement>()
const availableWidth = ref(1000)
const maxWidth = computed(() => Math.max(160, Math.min(480, Math.floor(availableWidth.value * 0.45))))
const sidebarWidth = computed(() => Math.min(settings.diffSidebarWidth, maxWidth.value))
const compact = computed(() => availableWidth.value < 800)
const compactOpen = ref(false)
const showFiles = computed(() => fileList.value.length > 1 && !focused.value
  && (compact.value ? compactOpen.value : !settings.diffSidebarHidden))

let observer: ResizeObserver | undefined
onMounted(() => {
  if (!workbench.value) return
  observer = new ResizeObserver(([entry]) => { availableWidth.value = entry.contentRect.width })
  observer.observe(workbench.value)
})
onBeforeUnmount(() => observer?.disconnect())
function toggleFiles() {
  if (compact.value) compactOpen.value = !compactOpen.value
  else settings.diffSidebarHidden = !settings.diffSidebarHidden
}
function resizeSidebar(width: number) {
  settings.diffSidebarWidth = Math.max(160, Math.min(maxWidth.value, Math.round(width)))
}
function startResize(event: PointerEvent) {
  if (event.button !== 0) return
  const handle = event.currentTarget as HTMLElement
  const initialWidth = sidebarWidth.value
  handle.setPointerCapture(event.pointerId)
  const move = (next: PointerEvent) => resizeSidebar(initialWidth + next.clientX - event.clientX)
  handle.addEventListener('pointermove', move)
  handle.addEventListener('lostpointercapture', () => handle.removeEventListener('pointermove', move), { once: true })
}

const diffStats = ref({ added: 0, removed: 0 })
const sidebarViewport = ref<InstanceType<typeof VirtualViewport> | null>(null)

const currentPath = ref('')
const diffType = ref<'working' | 'revision' | 'change'>('working')
const oldRev = ref<Revision>()
const newRev = ref<Revision>()
const changeRev = ref<Revision>()
const modes = computed(() => {
  const options = [
    { value: 'working', label: t('diff.workingCopy') },
    { value: 'revision', label: t('diff.betweenRevisions') },
  ]
  if (changeRev.value) {
    const label = workspaceStore.repositoryKind === 'git'
      ? t('git.commitId') + ' ' + String(changeRev.value).slice(0, 12)
      : t('diff.changeRevision', { revision: changeRev.value })
    options.push({ value: 'change', label })
  }
  return options
})
const loading = ref(false)
const diffResult = ref<FilePreviewResult | null>(null)
const preview = ref<InstanceType<typeof FilePreview>>()
let navigation = new AbortController()
let lastNavigation = 0
let switchTimer: ReturnType<typeof setTimeout> | undefined
let requestGeneration = 0
function invalidate() {
  clearTimeout(switchTimer)
  navigation.abort()
  navigation = new AbortController()
  return ++requestGeneration
}

const fileStatusMap = computed(() => {
  const map = new Map<string, SvnStatus>()
  for (const s of workspaceStore.statusList) {
    map.set(s.path, s)
  }
  return map
})

const currentHasConflict = computed(() => {
  if (diffType.value !== 'working') return false
  const file = fileStatusMap.value.get(workingPath(currentPath.value))
  return !!file && (file.status_code === 'conflicted' || file.prop_status === 'conflicted' || !!file.tree_conflicted)
})

watch([currentFileIndex, showFiles, () => fileList.value.length], async () => {
  await nextTick()
  sidebarViewport.value?.scrollToIndex(currentFileIndex.value)
}, { flush: 'post' })

const resolveCurrentFilePath = (): string | null => {
  const file = currentPath.value || route.query.path as string
  if (!file || !workspaceStore.currentPath) return null

  const relativePath = toWorkspaceRelativePath(file, workspaceStore.currentPath)
  if (relativePath === null) {
    ElMessage.warning(t('diff.fileOutsideWorkspace'))
    return null
  }
  if (!relativePath) return null

  currentPath.value = relativePath
  return relativePath
}

const browseFile = async () => {
  if (!workspaceStore.currentPath) return

  const selected = await open({
    directory: false,
    multiple: false,
    defaultPath: workspaceStore.currentPath,
    title: t('dialog.selectFile'),
  })

  if (!selected) return

  const selectedPath = Array.isArray(selected) ? selected[0] : selected
  const relativePath = toWorkspaceRelativePath(selectedPath, workspaceStore.currentPath)
  if (relativePath === null || !relativePath) {
    ElMessage.warning(t('diff.fileOutsideWorkspace'))
    return
  }
  currentPath.value = relativePath
}

const openingExternal = ref(false)
const externalFailed = ref(false)
async function openExternal() {
  const result = diffResult.value
  const workspace = workspaceStore.currentPath
  if (openingExternal.value || !workspace || !result || result.preview_kind === 'directory' || currentHasConflict.value) return
  const generation = requestGeneration
  openingExternal.value = true
  try {
    if (result.preview_kind !== 'text') {
      if (workspaceStore.repositoryKind === 'svn') await openSvnBinaryDiff(settings, workspace, result)
      return
    }
    const contents = preview.value?.contents ?? await svnCompareContents(workspace, result.source_path || result.path, result.compare_old, result.compare_new, navigation.signal)
    if (generation !== requestGeneration || workspace !== workspaceStore.currentPath) return
    await openExternalDiff(settings, result.path, contents)
    if (generation === requestGeneration) externalFailed.value = false
  } catch (error) {
    if (generation !== requestGeneration) return
    externalFailed.value = true
    ElMessage.error(externalDiffError(error, t))
  } finally {
    if (generation === requestGeneration) openingExternal.value = false
  }
}

const loadDiff = async () => {
  const generation = invalidate()
  metadata.value = undefined
  openingExternal.value = false
  loading.value = true
  diffResult.value = null

  try {
    const file = resolveCurrentFilePath()
    if (!file || !workspaceStore.currentPath) return
    const old = diffType.value === 'revision' ? oldRev.value : diffType.value === 'change' ? changeRev.value : undefined
    const new_ = diffType.value === 'revision' ? newRev.value : undefined
    if (diffType.value === 'revision' && (old === undefined || new_ === undefined)) {
      ElMessage.warning(t('diff.invalidRevision'))
      return
    }
    const target = diffType.value === 'working' ? workingPath(file)
      : diffType.value === 'revision' && file === route.query.path && typeof route.query.target === 'string'
        ? route.query.target : file
    if (!target) return ElMessage.warning(t('diff.fileOutsideWorkspace'))
    const entry = activeEntry.value
    if (entry && (entry.directory || entry.properties_only) && old !== undefined && new_ !== undefined) {
      const label = entry.directory ? t('stash.directory') : t('properties.title')
      const patch = entry.properties_only || entry.status === 'modified'
        ? await svnComparisonProperties(workspaceStore.currentPath, target, old, new_, navigation.signal) : ''
      if (generation === requestGeneration) metadata.value = { label: label + ' · ' + t('status.' + entry.status), patch }
      return
    }
    const result = await svnFilePreview(workspaceStore.currentPath, target, old, new_, false, navigation.signal)
    if (generation !== requestGeneration) return
    diffResult.value = { ...result, path: diffType.value === 'working' ? target : file, source_path: target }
    if (!externalFailed.value && settings.diffTool !== 'builtin' && result.preview_kind === 'text' && !currentHasConflict.value) {
      void openExternal()
    }
  } catch (err) {
    if (generation === requestGeneration) {
      diffResult.value = null
      ElMessage.error(`${t('common.error')}：${err}`)
    }
  } finally {
    if (generation === requestGeneration) loading.value = false
  }
}

function handleDiffTypeChange() {
  if (diffType.value === 'revision' && (oldRev.value === undefined || newRev.value === undefined)) {
    invalidate()
    diffResult.value = null
    metadata.value = undefined
    loading.value = false
    return
  }
  void applyComparison()
}

async function applyComparison() {
  const workspace = workspaceStore.currentPath
  const path = currentPath.value
  if (!workspace || !path) return
  const query: Record<string, string> = { path }
  if (path === route.query.path && typeof route.query.target === 'string') query.target = route.query.target
  if (changeRev.value !== undefined) query.revision = String(changeRev.value)
  if (diffType.value === 'working') query.mode = 'working'
  if (diffType.value === 'revision') {
    const git = workspaceStore.repositoryKind === 'git'
    const old = parseRevision(String(oldRev.value), git)
    const next = parseRevision(String(newRev.value), git)
    if (old === undefined || next === undefined) return ElMessage.warning(t('diff.enterBothRevisions'))
    query.oldRev = String(old)
    query.newRev = String(next)
    if (scope.value && (query.oldRev !== route.query.oldRev || query.newRev !== route.query.newRev)) {
      const generation = invalidate()
      loading.value = true
      openingExternal.value = false
      const restoreRange = () => {
        oldRev.value = parseRevision(route.query.oldRev, git)
        newRev.value = parseRevision(route.query.newRev, git)
        if (route.query.mode === 'working') diffType.value = 'working'
      }
      try {
        const changes = await svnComparisonPaths(workspace, scope.value, old, next, navigation.signal)
        if (generation !== requestGeneration || workspace !== workspaceStore.currentPath) return
        if (!changes.length) {
          restoreRange()
          ElMessage.info(t('diff.noDiff'))
          return
        }
        const previous = displayPath(path)
        const files = changes.map(entry => entry.target)
        const displayNames = files.map(displayPath)
        const index = Math.max(0, displayNames.indexOf(previous))
        saveDiffSession({
          source: diffSource.value, files, entries: changes, scope: scope.value,
        })
        entries.value = changes
        fileList.value = files
        fileDisplayNames.value = displayNames
        currentFileIndex.value = index
        query.path = files[index]
      } catch (error) {
        if (generation === requestGeneration) {
          restoreRange()
          ElMessage.error(String(error))
        }
        return
      } finally {
        if (generation === requestGeneration) loading.value = false
      }
    }
  }
  if (router.resolve({ query }).fullPath === route.fullPath) await loadDiff()
  else await router.replace({ query })
}

const switchToFile = (index: number) => {
  if (index < 0 || index >= fileList.value.length) return
  const query = { ...route.query, path: fileList.value[index], target: undefined }
  void router.replace({ query })
}

const goToPrevFile = () => switchToFile(currentFileIndex.value - 1)
const goToNextFile = () => switchToFile(currentFileIndex.value + 1)

const goBack = () => {
  clearDiffSession()
  const previous = router.options.history.state.back
  if (diffSource.value === 'commit' && (typeof previous !== 'string' || router.resolve(previous).name !== 'commit')) {
    // A reloaded or directly restored comparison may no longer have commit history.
    let directory = ''
    let shell
    try {
      const draft = JSON.parse(sessionStorage.getItem('orca_commit_form') || '{}')
      if (draft.workspace === workspaceStore.currentPath && typeof draft.scope === 'string') {
        directory = draft.scope
        if (draft.shell?.finder === '1' && draft.shell.finderWorkspace === draft.workspace) shell = draft.shell
      }
    } catch { /* Invalid draft metadata must not block returning. */ }
    void router.replace({ name: 'commit', query: shell ?? (directory ? { directory } : {}) })
  } else if (typeof previous === 'string') {
    router.back()
  } else {
    void router.replace({ name: 'workspace' })
  }
}

const handleEscape = (event: KeyboardEvent) => {
  if (event.key !== 'Escape' || event.defaultPrevented || event.isComposing || event.repeat) return
  event.preventDefault()
  if (focused.value) focused.value = false
  else goBack()
}
onMounted(() => window.addEventListener('keydown', handleEscape))
onBeforeUnmount(() => {
  window.removeEventListener('keydown', handleEscape)
  invalidate()
})

function restoreFiles() {
  try {
    const parsed = readDiffSession()
    if (!parsed) return
    if (parsed.files?.length) {
      const files = parsed.files.filter((file: unknown): file is string => typeof file === 'string')
      const routePath = typeof route.query.path === 'string' ? route.query.path : ''
      const routeIndex = files.indexOf(routePath)
      if (routeIndex < 0) {
        clearDiffSession()
        return
      }

      fileList.value = files
      fileDisplayNames.value = Array.isArray(parsed.displayNames)
        ? parsed.displayNames.filter((name: unknown): name is string => typeof name === 'string')
        : []
      if (Array.isArray(parsed.entries) && parsed.entries.length === files.length
        && parsed.entries.every((entry: ComparisonPath, i: number) => entry?.target === files[i])) {
        entries.value = parsed.entries
        scope.value = parsed.scope
        fileDisplayNames.value = files.map(displayPath)
      }
      currentFileIndex.value = routeIndex
      diffSource.value = parsed.source === 'commit' || parsed.source === 'log' ? parsed.source : null
    }
  } catch {
    clearDiffSession()
  }
}
restoreFiles()

onBeforeRouteLeave((to) => {
  clearDiffSession()
  if (diffSource.value === 'commit' && to.name !== 'commit') {
    sessionStorage.removeItem('orca_commit_form')
  }
  if (diffSource.value === 'log' && to.name !== 'log') {
    sessionStorage.removeItem('orca_log_selection')
  }
})

watch(
  () => [route.query.path, route.query.revision, route.query.oldRev, route.query.newRev, route.query.target, route.query.mode] as const,
  ([path, revision, oldRevision, newRevision], previous) => {
    if (!path) return

    currentPath.value = path as string

    const idx = fileIndices.value.get(path as string) ?? -1
    if (idx >= 0) currentFileIndex.value = idx

    const parsedRevision = parseRevision(revision, workspaceStore.repositoryKind === 'git')
    changeRev.value = parsedRevision
    if (route.query.mode === 'working') {
      diffType.value = 'working'
    } else if (typeof oldRevision === 'string' && typeof newRevision === 'string') {
      diffType.value = 'revision'
      oldRev.value = parseRevision(oldRevision, workspaceStore.repositoryKind === 'git')
      newRev.value = parseRevision(newRevision, workspaceStore.repositoryKind === 'git')
    } else if (parsedRevision !== undefined && (typeof parsedRevision === 'string' || parsedRevision > 0)) {
      diffType.value = 'change'
    } else {
      diffType.value = 'working'
    }
    const now = Date.now()
    const rapid = now - lastNavigation < 200
    lastNavigation = now
    if (rapid && previous?.[0] && previous[0] !== path) {
      invalidate()
      loading.value = true
      diffResult.value = null
      metadata.value = undefined
      switchTimer = setTimeout(loadDiff, 100)
    } else void loadDiff()
  },
  { immediate: true }
)
</script>

<style scoped>
.diff-view {
  container-type: inline-size;
  height: 100%;
}

.diff-card {
  height: 100%;
  border-radius: var(--app-radius-lg);
}

:deep(.diff-card > .el-card__body) {
  display: flex;
  flex-direction: column;
  height: auto;
  flex: 1;
  overflow: hidden;
  min-height: 0;
}

.view-title {
  font-size: 12px;
  flex-shrink: 0;
  display: inline-flex;
  align-items: center;
  gap: var(--app-spacing-sm);
  font-weight: 700;
}

.card-header {
  flex-direction: row;
  min-width: 0;
  gap: 16px;
  display: flex;
  justify-content: space-between;
  align-items: center;
}

.card-header .header-actions {
  width: auto;
  margin-top: 0;
  flex-wrap: nowrap;
  flex: 1;
  min-width: 0;
  justify-content: flex-end;
  display: flex;
  align-items: center;
  gap: var(--app-spacing-sm);
}

.path-input {
  width: min(420px, 100%);
  min-width: 0;
}

.path-input :deep(.el-input-group__prepend) {
  border-radius: var(--app-radius-md) 0 0 var(--app-radius-md);
}

.path-input :deep(.el-input-group__append) {
  border-radius: 0 var(--app-radius-md) var(--app-radius-md) 0;
}

.diff-options {
  margin-bottom: 8px;
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: var(--app-spacing-md);
}

.mode-switch :deep(.el-radio-button__inner) {
  font-weight: 600;
}

.revision-inputs {
  display: flex;
  align-items: center;
  gap: var(--app-spacing-sm);
}

.rev-input {
  width: 120px;
}

.rev-separator {
  color: var(--el-text-color-secondary);
  font-weight: 600;
}

.empty-diff,
.loading-diff {
  padding: var(--app-spacing-xl) 0;
  flex: 1;
  display: flex;
  align-items: center;
  justify-content: center;
}

.empty-icon {
  font-size: 64px;
  color: var(--el-text-color-placeholder);
}

.diff-content {
  display: flex;
  flex: 1;
  min-height: 0;
  flex-direction: column;
  margin-top: 0;
}

.file-title {
  flex: 1;
  display: flex;
  align-items: center;
  min-width: 0;
  white-space: nowrap;
  font-size: 13px;
}
.file-title > :first-child { flex: none; margin-right: 6px; }
.file-directory, .file-title strong {
  overflow: hidden;
  text-overflow: ellipsis;
}
.file-directory { color: var(--el-text-color-secondary); flex: 0 100 auto; }
.file-title strong { flex: 0 0 auto; max-width: 75%; }
.card-header .header-actions.navigating { flex: none; }
.diff-stats {
  display: flex;
  align-items: center;
  gap: 10px;
  margin-left: auto;
  font-size: 12px;
  font-weight: 600;
  font-variant-numeric: tabular-nums;
}
.added { color: var(--app-color-status-added-text); }
.removed { color: var(--app-color-status-error-text); }

.diff-body {
  display: flex;
  flex: 1;
  min-height: 0;
  gap: 0;
}

.file-sidebar {
  position: relative;
  flex: 0 0 auto;
  min-width: 0;
  border-right: 1px solid var(--md-sys-color-outline-variant);
  display: flex;
  flex-direction: column;
  background: var(--md-sys-color-surface-container);
}

.file-resizer {
  position: absolute;
  top: 0;
  bottom: 0;
  right: -3px;
  width: 6px;
  cursor: col-resize;
  touch-action: none;
  z-index: 2;
}
.file-resizer:hover, .file-resizer:focus-visible { background: var(--md-sys-color-primary); }
.header-actions .el-button[aria-expanded="true"] { color: var(--el-color-primary); }
.header-actions .app-material-icon { font-size: 17px; }
.sidebar-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 8px 12px;
  border-bottom: 1px solid var(--md-sys-color-outline-variant);
  font-size: var(--app-font-size-xs);
  font-weight: 600;
  color: var(--el-text-color-secondary);
}

.sidebar-count {
  font-size: var(--app-font-size-2xs);
  color: var(--el-text-color-placeholder);
}

.sidebar-files {
  flex: 1;
  min-width: 0;
  overflow: auto;
}

.sidebar-file {
  width: 100%;
  height: 36px;
  border: 0;
  background: transparent;
  text-align: left;
  display: flex;
  align-items: center;
  min-width: 0;
  gap: 8px;
  padding: 6px 12px;
  cursor: pointer;
  font-size: var(--app-font-size-sm);
  font-family: var(--app-font-family-mono);
  border-bottom: 1px solid var(--md-sys-color-outline-variant);
  transition: background var(--app-transition-fast);
}

.sidebar-file:hover {
  background: var(--md-sys-color-surface-container-high);
}

.sidebar-file.active {
  background: var(--md-sys-color-primary-container);
  color: var(--md-sys-color-on-primary-container);
}

.metadata-diff { overflow: auto; padding: 14px; }
.metadata-diff pre { white-space: pre-wrap; overflow-wrap: anywhere; }
.change-label { flex: none; font-size: 11px; color: var(--app-color-status-modified-text); }
.file-title .change-label { margin-left: 8px; }
.change-label.added { color: var(--app-color-status-added-text); }
.change-label.deleted { color: var(--app-color-status-error-text); }
.file-status-dot {
  width: 8px;
  height: 8px;
  border-radius: 50%;
  flex-shrink: 0;
}

.dot-modified { background: var(--app-color-status-modified-text); }
.dot-added { background: var(--app-color-status-added-text); }
.dot-deleted { background: var(--app-color-status-error-text); }
.dot-unversioned { background: var(--app-color-status-unversioned-text); }
.dot-replaced { background: var(--app-color-status-modified-text); }

.file-name {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.diff-main {
  container-name: comparison;
  container-type: inline-size;
  padding: 10px 14px;
  min-height: 0;
  flex: 1;
  min-width: 0;
  display: flex;
  flex-direction: column;
}

.header-actions > .el-button { flex-shrink: 0; margin-left: 0; }
.mode-switch :deep(.el-radio-button__inner) { min-height: 28px; height: 28px; padding: 6px 10px; line-height: 14px; font-size: 12px; }

.nav-group {
  display: flex;
  align-items: center;
  white-space: nowrap;
  font-size: 12px;
  font-variant-numeric: tabular-nums;
  color: var(--el-text-color-secondary);
}

.theme-dark .sidebar-file.active {
  background: var(--md-sys-color-primary-container);
}

@container (max-width: 760px) {
  .file-directory { display: none; }
  .file-title strong { max-width: calc(100% - 48px); }
  .card-header, .header-actions { gap: 6px; }
  .path-input { flex: 1; width: auto; }
  .diff-main { padding: 6px 8px; }
  .diff-options { gap: 6px; margin-bottom: 3px; }
  .diff-main { padding-block: 3px; }
}
.mode-select { display: none; }
@container comparison (max-width: 620px) {
  .mode-switch { display: none; }
  .mode-select { display: block; width: min(200px, 45%); }
  .diff-stats { gap: 6px; }
}
.revision-inputs { min-width: 0; }
.rev-input { min-width: 0; }
</style>
