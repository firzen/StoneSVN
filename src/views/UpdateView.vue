<template>
  <div class="update-view compact-workbench">
    <Teleport to="#update-page-actions">
      <div class="header-actions" v-if="route.name === 'update'">
        <el-button size="small" :type="primaryAction === 'check' ? 'primary' : 'default'" @click="checkAgain" :loading="loading" :disabled="!workspaceStore.currentPath || updating">
          <el-icon><Refresh /></el-icon>
          {{ $t(checkState === 'unchecked' ? 'update.title' : 'update.recheck') }}
        </el-button>
        <el-button v-if="loading" size="small" @click="workspaceStore.currentPath && incoming.cancel(workspaceStore.currentPath)">{{ $t('common.cancel') }}</el-button>
        <el-button :type="primaryAction === 'update' ? 'primary' : 'default'" size="small" @click="doUpdate()" :loading="updating" :disabled="!workspaceStore.currentPath || workspaceStore.operationBusy || wrongWorkspace || invalidTarget">
          <el-icon><RefreshRight /></el-icon>
          {{ updateLabel }}
        </el-button>
        <el-button v-if="gitRecovery" size="small" :disabled="updating || workspaceStore.operationBusy" @click="doUpdate('abort')">{{ $t('git.abort') }}</el-button>
      </div>
    </Teleport>
    <el-card class="update-card">
      <el-empty v-if="!workspaceStore.currentPath" :description="$t('log.openWorkspaceFirst')" class="empty-workspace" />

      <div v-else class="update-content">
        <OperationScope v-if="externalUpdate && !wrongWorkspace" label="finder.updateScope"
          :workspace="workspaceStore.currentPath" :targets="updateTargets" :directory="route.query.kind === 'dir' || !updateTargets.length" />
        <el-alert v-if="wrongWorkspace" type="warning" :closable="false" :title="$t('settings.explorerSelection')" />
        <SvnProgressPanel v-if="progress.state.phase" :state="progress.state" :task="operation" />
        <SvnOperationProgress v-else :task="operation" :protocol="workspaceStore.repositoryKind === 'git' ? 'git' : 'svn'" />
        <div v-if="updating && !operation.state.active && !progress.state.active" class="update-progress" role="status">{{ $t('common.loading') }}</div>
        <div v-show="!progress.state.active" class="update-navigation">
          <div class="update-tabs" role="tablist" :aria-label="$t('common.update')">
            <button v-for="tab in visibleTabs" :id="`update-tab-${tab.key}`" :key="tab.key" type="button" role="tab"
              :aria-selected="activeTab === tab.key" aria-controls="update-panel" :tabindex="activeTab === tab.key ? 0 : -1"
              :class="{ active: activeTab === tab.key }" @click="activeTab = tab.key" @keydown="navigateTabs($event, tab.key)">
              {{ tab.label }} <span>{{ tab.count }}</span>
            </button>
          </div>
          <div v-if="activeTab === 'incoming' && workspaceStore.repositoryKind === 'svn'" class="revision-options">
            <el-button size="small" text :disabled="updating || workspaceStore.operationBusy" :aria-expanded="manual" @click="toggleManual">
              {{ $t(manual ? 'common.cancel' : 'update.specifyRevision') }}
            </el-button>
            <el-input v-if="manual" size="small" inputmode="numeric" :model-value="targetRevision" :aria-label="$t('log.revision')"
              :placeholder="$t('log.revision')" :disabled="updating || workspaceStore.operationBusy" :aria-invalid="invalidTarget"
              aria-describedby="revision-error" @input="setTarget($event, true)" />
            <span v-if="manual && invalidTarget" id="revision-error" role="alert">{{ $t('update.invalidRevision') }}</span>
          </div>
          <div v-if="activeTab === 'incoming'" class="update-summary" aria-live="polite">
            <span v-if="!updateTargets.length">{{ $t('update.localRevision') }} <strong>{{ revisionText(localRevision) }}</strong></span>
            <span v-if="!updateTargets.length" aria-hidden="true">→</span>
            <span>{{ $t('update.remoteRevision') }} <strong>{{ checkState === 'ready' || (loading && incoming.state.value?.remote) ? revisionText(remoteRevision) : '—' }}</strong></span>
          </div>
        </div>
        <div v-show="!progress.state.active" id="update-panel" ref="panel" class="update-panel" role="tabpanel" :aria-labelledby="`update-tab-${activeTab}`">
          <template v-if="activeTab === 'incoming'">
            <p v-if="incoming.state.value && incoming.state.value.total !== null && incoming.state.value.total > incomingLogs.length" class="panel-hint">{{ $t('update.showingIncoming', { shown: incomingLogs.length, total: incoming.count.value }) }}</p>
            <p v-if="checkState !== 'ready' && incomingLogs.length" class="panel-hint" role="status">{{ incomingMessage }}</p>
            <template v-if="incomingLogs.length">
              <div class="incoming-versions">
                <el-table :data="incomingLogs" :empty-text="incomingMessage" class="update-table version-table" row-key="revision"
                  stripe highlight-current-row :current-row-key="selectedIncoming?.revision" :max-height="tableHeight"
                  @row-click="selectIncomingRevision" :row-style="{ cursor: 'pointer' }">
                  <el-table-column v-if="workspaceStore.repositoryKind === 'svn'" width="44" align="center">
                    <template #header>
                      <el-checkbox :model-value="allIncluded" :indeterminate="!allIncluded && includedCount > 0"
                        :aria-label="$t('update.selectAll')" :disabled="updating || workspaceStore.operationBusy" @change="toggleAll($event === true)" />
                    </template>
                    <template #default="{ row }">
                      <el-checkbox :model-value="revisionIncluded(row.revision)" :aria-label="$t('log.revision') + ' ' + row.revision" :disabled="updating || workspaceStore.operationBusy" @click.stop @change="toggleRevision(row.revision, $event === true)" />
                    </template>
                  </el-table-column>
                  <el-table-column :label="$t('log.revision')" width="90" align="center">
                    <template #default="{ row }"><button type="button" class="revision-link" @click.stop="selectIncomingRevision(row)"><el-tag type="primary" size="small" effect="plain">{{ revisionText(row.revision) }}</el-tag></button></template>
                  </el-table-column>
                  <el-table-column v-if="panelWidth >= 400" prop="author" :label="$t('log.author')" width="108" show-overflow-tooltip>
                    <template #default="{ row }"><span class="version-meta"><el-icon><User /></el-icon>{{ row.author }}</span></template>
                  </el-table-column>
                  <el-table-column :label="$t('log.date')" width="180" v-if="panelWidth >= 670">
                    <template #default="{ row }"><span class="version-meta"><el-icon><Calendar /></el-icon>{{ formatDate(row.date) }}</span></template>
                  </el-table-column>
                  <el-table-column prop="message" :label="$t('log.commitMessage')" min-width="100" show-overflow-tooltip />
                  <el-table-column :label="$t('log.changedFiles')" width="98" v-if="panelWidth >= 510" align="center">
                    <template #default="{ row }"><el-tag size="small" effect="plain">{{ incoming.state.value?.counts?.[row.revision] ?? row.changed_paths?.length ?? 0 }}</el-tag></template>
                  </el-table-column>
                </el-table>
              </div>
              <div v-if="selectedIncoming" class="incoming-files-heading">
                <strong>{{ $t('log.changedFiles') }}</strong>
                <span>{{ revisionText(selectedIncoming.revision) }} · {{ detailMessage || $t('update.changedItems', { count: incomingRows.length }) }}</span>
              </div>
              <UpdateFileList v-if="selectedIncoming && !detailMessage" :key="selectedIncoming.revision" :rows="incomingRows" :page-size="100" :empty-text="$t('common.noData')" @diff="viewIncomingDiff" />
            </template>
            <div v-else class="incoming-empty" role="status">
              <el-icon v-if="checkState === 'ready'"><CircleCheck /></el-icon>
              <span>{{ incomingMessage }}</span>
            </div>
          </template>
          <template v-else>
            <div class="result-summary" role="status" :class="{ 'has-warning': hasUpdateConflicts || updateWarning || updateAborted }">
              <strong><el-icon><InfoFilled v-if="hasUpdateConflicts || updateWarning || updateAborted" /><CircleCheck v-else /></el-icon>{{ $t(updateAborted ? 'git.updateAborted' : hasUpdateConflicts ? 'update.completedConflicts' : updateWarning ? 'update.resultFailed' : 'update.completed') }}</strong>
              <span v-if="!updateTargets.length">{{ revisionText(updateStartRevision) }} → {{ revisionText(updateEndRevision) }}</span>
              <el-button v-if="hasUpdateConflicts" size="small" :type="primaryAction === 'conflicts' ? 'primary' : 'default'" @click="resultList?.showConflicts()">{{ $t('update.viewConflicts') }}</el-button>
              <time v-if="completedAt" :datetime="completedAt">{{ formatDate(completedAt) }}</time>
            </div>
            <el-alert v-if="updateWarning" class="result-warning" :title="$t('update.resultFailed')" :description="updateWarning" type="warning" :closable="false" />
            <UpdateFileList v-if="!updateWarning || updatedRows.length" ref="resultList" key="result" :page-size="100" :rows="updatedRows" :empty-text="updateWarning ? $t('update.resultFailed') : $t('update.noUpdatedFiles')" @diff="openUpdatedRow" />
            <div v-else class="result-unavailable"></div>
            <details v-if="updateOutput" class="execution-details"><summary>{{ $t('update.executionDetails') }}</summary><pre>{{ updateOutput }}</pre></details>
          </template>
        </div>
      </div>
    </el-card>
  </div>
</template>

<script setup lang="ts">
import OperationScope from '@/components/OperationScope.vue'
import SvnProgressPanel from '@/components/SvnProgressPanel.vue'
import { useSvnProgress } from '@/composables/useSvnProgress'
import SvnOperationProgress from '@/components/SvnOperationProgress.vue'
import { useSvnOperation, operationCancelled } from '@/composables/useSvnOperation'
import { computed, onActivated, onDeactivated, ref, shallowRef, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { useI18n } from 'vue-i18n'
import { ElMessageBox } from 'element-plus/es/components/message-box/index'
import { ElMessage } from 'element-plus/es/components/message/index'
import { svnFilePreview, svnIncomingPaths, svnUpdate } from '@/api/svn'
import { useWorkspaceStore } from '@/stores/workspace'
import { useWorkspace } from '@/composables/useWorkspace'
import { useIncomingUpdates } from '@/composables/useIncomingUpdates'
import { isConflicted } from '@/composables/useSvnStatus'
import { revisionText } from '@/utils/revision'
import type { Revision, SvnLogEntry, UpdatedFile } from '@/types'
import UpdateFileList from '@/components/UpdateFileList.vue'

const router = useRouter()
const route = useRoute()
const externalUpdate = computed(() => route.name === 'update' && !!route.query.finderWorkspace)
const wrongWorkspace = computed(() => externalUpdate.value && route.query.finderWorkspace !== workspaceStore.currentPath)
const updateTargets = computed(() => {
  if (!externalUpdate.value || wrongWorkspace.value) return []
  const targets = route.query.targets
  return (Array.isArray(targets) ? targets : [targets]).filter((target): target is string => typeof target === 'string' && target.length > 0)
})
const operation = useSvnOperation()
const progress = useSvnProgress()
const { t, locale } = useI18n()
const workspaceStore = useWorkspaceStore()
const { refreshStatusAfterMutation } = useWorkspace()
const incoming = useIncomingUpdates(() => updateTargets.value)

const panel = ref<HTMLElement>()
const panelWidth = ref(1000)
const tableHeight = ref(296)
watch(panel, (element, _, cleanup) => {
  if (!element) return
  const observer = new ResizeObserver(([entry]) => {
    panelWidth.value = entry.contentRect.width
    tableHeight.value = Math.max(100, Math.min(296, Math.floor(entry.contentRect.height * 0.45)))
  })
  observer.observe(element)
  cleanup(() => observer.disconnect())
})
const incomingLogs = computed(() => incoming.state.value?.logs || [])
const remoteRevision = computed(() => incoming.state.value?.remote || incoming.state.value?.revision || 0)
const checkState = computed(() => incoming.state.value?.status || 'unchecked')
const loading = computed(() => checkState.value === 'checking')
const updating = ref(false)
// undefined follows HEAD, an empty string explicitly selects nothing.
const targetRevision = ref<string>()
const manual = ref(false)
const requestedRevision = computed(() => {
  if (workspaceStore.repositoryKind !== 'svn' || targetRevision.value === undefined) return undefined
  const value = targetRevision.value.trim()
  return /^\d+$/.test(value) && Number.isSafeInteger(Number(value)) ? Number(value) : null
})
const invalidTarget = computed(() => requestedRevision.value === null)
const updateLabel = computed(() => {
  if (workspaceStore.repositoryKind !== 'svn') return t(gitRecovery.value ? 'git.continue' : 'common.update')
  if (invalidTarget.value) return t('common.update')
  return requestedRevision.value === undefined ? t('update.latest') : t('update.toRevision', { revision: requestedRevision.value })
})
const gitRecovery = computed(() => workspaceStore.repositoryKind === 'git' ? workspaceStore.gitState?.update : null)
const updatedFiles = ref<UpdatedFile[]>([])
const updateCompleted = ref(false)
const updateAborted = ref(false)
const updateWarning = ref('')
const activeTab = ref('incoming')
const completedAt = ref('')
const updateStartRevision = ref<Revision>(0)
const updateEndRevision = ref<Revision>(0)
const updateOutput = ref('')
const workspaceConflicts = computed(() => workspaceStore.statusList.filter(file => {
  if (!isConflicted(file)) return false
  const path = file.path.replace(/\\/g, '/')
  return !updateTargets.value.length || updateTargets.value.some(target => path === target || path.startsWith(target + '/'))
}))
const hasUpdateConflicts = computed(() => updatedFiles.value.some(file => file.action === 'C') || workspaceConflicts.value.length > 0)
const visibleTabs = computed(() => [
  { key: 'incoming', label: t('update.incomingTitle'), count: incoming.count.value },
  ...(updateCompleted.value ? [{ key: 'result', label: t('update.updatedTitle'), count: updateWarning.value ? '—' : updatedFiles.value.length }] : []),
])
const selectedIncomingRevision = ref<Revision | null>(null)
const selectedIncoming = computed(() => {
  const match = incomingLogs.value.find(log => log.revision === selectedIncomingRevision.value)
  if (match || manual.value) return match || null
  return incomingLogs.value[0] || null
})
const selectIncomingRevision = (entry: SvnLogEntry) => { selectedIncomingRevision.value = entry.revision }
function revisionIncluded(revision: Revision) {
  const target = requestedRevision.value
  return typeof revision === 'number' && (target === undefined || (target !== null && revision <= target))
}
const includedCount = computed(() => incomingLogs.value.filter(log => revisionIncluded(log.revision)).length)
const allIncluded = computed(() => incomingLogs.value.length > 0 && includedCount.value === incomingLogs.value.length)
function setTarget(value?: string, editing = false) {
  manual.value = editing
  targetRevision.value = value
  selectedIncomingRevision.value = requestedRevision.value ?? null
}
let previousTarget: string | undefined
function toggleManual() {
  if (manual.value) return setTarget(previousTarget)
  previousTarget = targetRevision.value
  setTarget(targetRevision.value || String(remoteRevision.value || ''), true)
}
function toggleAll(checked: boolean) {
  setTarget(checked ? undefined : '')
}
function toggleRevision(revision: Revision, checked: boolean) {
  if (typeof revision !== 'number') return
  if (checked) return setTarget(String(revision))
  // SVN updates a continuous range. Remove this revision and all newer ones.
  const earlier = incomingLogs.value.map(log => log.revision)
    .filter((value): value is number => typeof value === 'number' && value < revision)
  setTarget(earlier.length ? String(Math.max(...earlier)) : '')
}

const actionStatus = (action: string) => ({ A: 'added', M: 'modified', D: 'deleted', R: 'replaced', C: 'conflicted' } as Record<string, string>)[action] || 'unknown'
const detailPaths = shallowRef<SvnLogEntry['changed_paths']>([])
const detailStatus = ref<'ready' | 'loading' | 'failed'>('ready')
const detailMessage = computed(() => detailStatus.value === 'loading' ? t('common.loading')
  : detailStatus.value === 'failed' ? t('update.detailFailed') : '')
const showDetails = ref(false)
watch([() => showDetails.value && activeTab.value === 'incoming' && incoming.state.value?.snapshot,
  () => selectedIncoming.value?.revision] as const, async ([snapshot, revision], _, onCleanup) => {
  detailPaths.value = []
  detailStatus.value = 'ready'
  if (!snapshot || revision == null) return
  let current = true
  onCleanup(() => { current = false })
  detailStatus.value = 'loading'
  const paths = await svnIncomingPaths(snapshot, revision).catch(() => null)
  if (!current) return
  detailStatus.value = paths ? 'ready' : 'failed'
  detailPaths.value = paths || []
})
const incomingPaths = computed(() => incoming.state.value?.snapshot ? detailPaths.value : selectedIncoming.value?.changed_paths || [])
const incomingRows = computed(() => incomingPaths.value.map(file => ({ path: file.path, status: actionStatus(file.action) })))
const viewIncomingDiff = (row: { path: string }) => {
  const entry = selectedIncoming.value
  if (entry && workspaceStore.repositoryKind === 'git') { router.push({ name: 'diff', query: { path: row.path, revision: String(entry.revision) } }); return }
  const repositoryRoot = workspaceStore.svnInfo?.repository_root?.replace(/\/$/, '')
  if (!entry || !repositoryRoot) return
  const file = incomingPaths.value.find(file => file.path === row.path)
  if (!file) return
  const pegRevision = file.action === 'D' ? typeof entry.revision === 'number' ? Math.max(0, entry.revision - 1) : entry.revision : entry.revision
  const repositoryPath = row.path.startsWith('/') ? row.path : `/${row.path}`
  router.push({ name: 'diff', query: { path: `${repositoryRoot}${repositoryPath}@${pegRevision}`, revision: String(entry.revision) } })
}
const updatedRows = computed(() => {
  const rows = new Map(updatedFiles.value.map(file => [file.path, { path: file.path,
    status: actionStatus(file.action), directory: file.directory }]))
  for (const file of workspaceConflicts.value) rows.set(file.path, { path: file.path, status: 'conflicted', directory: file.directory })
  return [...rows.values()]
})
const openUpdatedRow = (row: { path: string; status: string }) => {
  const file = updatedFiles.value.find(file => file.path === row.path)
  if (row.status === 'conflicted') router.push({ name: 'diff', query: { path: row.path } })
  else if (file) viewUpdatedDiff(file)
}
const navigateTabs = (event: KeyboardEvent, key: string) => {
  const tabs = visibleTabs.value
  const index = tabs.findIndex(tab => tab.key === key)
  let next = index
  if (event.key === 'ArrowRight') next = (index + 1) % tabs.length
  else if (event.key === 'ArrowLeft') next = (index + tabs.length - 1) % tabs.length
  else if (event.key === 'Home') next = 0
  else if (event.key === 'End') next = tabs.length - 1
  else return
  event.preventDefault()
  activeTab.value = tabs[next].key
  document.getElementById(`update-tab-${activeTab.value}`)?.focus()
}
const resultList = ref<InstanceType<typeof UpdateFileList> | null>(null)
const primaryAction = computed(() => {
  if (gitRecovery.value || updating.value) return 'update'
  if (activeTab.value === 'result' && hasUpdateConflicts.value) return 'conflicts'
  return (checkState.value === 'ready' || (loading.value && incoming.state.value?.partial)) && incomingLogs.value.length ? 'update' : 'check'
})
const checkAgain = () => {
  activeTab.value = 'incoming'
  return loadUpdateState(true)
}
const incomingMessage = computed(() => {
  if (checkState.value === 'cancelled') return t('update.checkCancelled')
  if (checkState.value === 'checking' && incoming.state.value?.partial) return t('update.counting')
  if (checkState.value === 'checking' && incoming.state.value?.remote) return t('update.fetchingIncoming')
  if (checkState.value === 'failed') return t('update.checkFailed')
  if (checkState.value === 'checking') return t('common.loading')
  if (checkState.value === 'unchecked') return t('update.notChecked')
  return t(incomingLogs.value.length ? 'update.incomingHint' : 'update.noIncoming')
})
let isActive = false
const localRevision = computed(() => workspaceStore.svnInfo?.revision || 0)
const formatDate = (date: string) => date ? new Date(date).toLocaleString(locale.value) : ''

const loadUpdateState = async (force = false, localAlreadyRefreshed = false) => {
  const path = workspaceStore.currentPath
  if (!path || (!force && (!isActive || updating.value || workspaceStore.isLoading))) return
  if (force && !localAlreadyRefreshed && !await refreshStatusAfterMutation()) return
  if (workspaceStore.currentPath !== path) return
  const success = await incoming.check(path, force, force && !localAlreadyRefreshed)
  if (force && !localAlreadyRefreshed && isActive && workspaceStore.currentPath === path) {
    workspaceStore.setError(success ? null : incoming.state.value?.error || null)
    if (!success && incoming.state.value?.error) ElMessage.error(`${t('common.error')}：${incoming.state.value.error}`)
  }
}

const clearUpdateResult = () => {
  updatedFiles.value = []
  updateCompleted.value = false
  updateAborted.value = false
  updateWarning.value = ''
  activeTab.value = 'incoming'
  completedAt.value = ''
  updateOutput.value = ''
  updateStartRevision.value = 0
  updateEndRevision.value = 0
}

const doUpdate = async (action?: 'abort') => {
  if (!workspaceStore.currentPath || workspaceStore.operationBusy || wrongWorkspace.value) return
  const target = requestedRevision.value
  if (target === null) return
  const requestedPath = workspaceStore.currentPath
  incoming.invalidate(requestedPath)
  const startRevision = localRevision.value
  updating.value = true
  workspaceStore.setOperationBusy(true)
  try {
    let recoveryAction: string = action || (gitRecovery.value ? 'continue' : 'start')
    if (!action && gitRecovery.value && ['restore-applying', 'restore-review'].includes(gitRecovery.value.phase)) {
      try { await ElMessageBox.confirm(`${t('git.reviewRecovery')}\n${gitRecovery.value.stash || ''}`, t('git.continue'), { type: 'warning', confirmButtonText: t('common.confirm'), cancelButtonText: t('common.cancel') }) } catch { return }
      if (workspaceStore.currentPath !== requestedPath) return
      recoveryAction = 'finish-reviewed'
    }
    clearUpdateResult()
    const targets = workspaceStore.repositoryKind === 'svn' ? updateTargets.value : []
    progress.clear()
    const channel = workspaceStore.repositoryKind === 'svn' ? progress.start() : undefined
    const result = await operation.run(options =>
      svnUpdate(requestedPath, target, { ...options, progress: channel }, recoveryAction, targets.length ? targets : undefined))
    if (workspaceStore.currentPath !== requestedPath) return
    setTarget()
    updateStartRevision.value = startRevision
    updatedFiles.value = result.files
    if (isActive && workspaceStore.repositoryKind === 'svn') {
      const first = result.files.find(file => !file.directory && file.action !== 'C')
      if (first) {
        void svnFilePreview(requestedPath, first.target, first.old_revision, first.new_revision, true)
          .catch(() => { /* Opening the file retries interactively. */ })
      }
    }
    updateAborted.value = action === 'abort'
    updateCompleted.value = true
    activeTab.value = 'result'
    completedAt.value = new Date().toISOString()
    updateOutput.value = result.output || ''
    updateEndRevision.value = 0
    updateWarning.value = result.warning || ''
    incoming.invalidate(requestedPath)
    if (channel) progress.state.phase = 'refreshing'
    const refreshed = await refreshStatusAfterMutation()
    if (workspaceStore.currentPath !== requestedPath) return
    progress.clear()
    updateEndRevision.value = refreshed ? localRevision.value : 0
    // Remote history may be slow. It must not hold the completed mutation busy,
    // and the fresh local scan must not be repeated by this background request.
    if (refreshed) void loadUpdateState(true, true)
    if (hasUpdateConflicts.value || updateWarning.value) ElMessage.warning(t(hasUpdateConflicts.value ? 'update.completedConflicts' : 'update.resultFailed'))
    else ElMessage.success(t(updateAborted.value ? 'git.updateAborted' : 'update.completed'))
  } catch (err) {
    if (workspaceStore.currentPath !== requestedPath) return
    progress.finish(operationCancelled(err) ? 'cancelled' : 'failed')
    const message = operationCancelled(err) ? t('operation.cancelled') : `${t('common.error')}：${err}`
    if (operationCancelled(err)) ElMessage.warning(message)
    else ElMessage.error(message)
    let refreshError = ''
    try {
      await refreshStatusAfterMutation()
      refreshError = workspaceStore.error || ''
    } catch (error) { refreshError = String(error) }
    if (workspaceStore.currentPath === requestedPath) workspaceStore.setError(refreshError ? `${message}\n${refreshError}` : message)
  } finally {
    workspaceStore.setOperationBusy(false)
    updating.value = false
  }
}

const viewUpdatedDiff = (file: UpdatedFile) => {
  router.push({ name: 'diff', query: {
    path: file.path, target: file.target,
    oldRev: String(file.old_revision), newRev: String(file.new_revision),
  } })
}

// The cached page survives repeated shell requests, including the same path.
watch([() => route.name === 'update' ? route.query.finderWorkspace : undefined,
  () => route.name === 'update' ? route.query.request : undefined], ([workspace], [previous]) => {
  if (!workspace && !previous) return
  incoming.clearSelection()
  if (updating.value) return
  clearUpdateResult()
  progress.clear()
  setTarget()
  if (isActive && route.name === 'update') void loadUpdateState()
})

onActivated(() => {
  showDetails.value = true
  isActive = true
  void loadUpdateState()
})
onDeactivated(() => { showDetails.value = false; isActive = false })

watch(
  () => workspaceStore.currentPath,
  (path) => {
    clearUpdateResult()
    progress.clear()
    setTarget()
    if (isActive && path) {
      loadUpdateState()
    }
  }
)
</script>

<style scoped>
.revision-link { display: inline-flex; padding: 0; border: 0; background: transparent; cursor: pointer; }

.update-view { height: 100%; min-height: 460px !important; width: 100%; }
.update-card { min-width: 0; min-height: 460px !important; height: 100%; }
.update-card :deep(> .el-card__body) { display: flex; flex-direction: column; overflow: hidden; }
.header-actions { display: flex; align-items: center; gap: 8px; direction: ltr; }
.header-actions .el-button + .el-button { margin-left: 0; }
.update-content { display: flex; flex: 1; min-height: 0; flex-direction: column; }
.update-navigation { display: flex; align-items: center; flex-wrap: wrap; justify-content: space-between; gap: 0 12px; padding: 0 12px; border-bottom: 1px solid var(--workbench-border); }
.update-summary { display: flex; align-items: center; flex-wrap: wrap; gap: 6px 10px; margin-left: auto; padding: 8px 0; color: var(--commit-muted); font-size: 11px; }
.update-summary > span { white-space: nowrap; }
.update-summary strong { margin-left: 4px; color: var(--commit-text); font-weight: 500; }
.update-tabs { display: flex; min-width: 0; max-width: 100%; overflow-x: auto; }
.update-tabs button { white-space: nowrap; background: transparent; border: 0; border-bottom: 2px solid transparent; padding: 7px 12px; color: var(--commit-muted); font: inherit; cursor: pointer; }
.update-tabs button.active { border-bottom-color: var(--commit-accent); color: var(--commit-accent); }
.update-tabs button span { margin-left: 6px; font-variant-numeric: tabular-nums; }
.update-tabs button:focus-visible { outline: 2px solid var(--commit-accent); outline-offset: -3px; }
.update-panel { display: flex; flex: 1; min-height: 0; flex-direction: column; }
.panel-hint { margin: 0; padding: 6px 12px; color: var(--commit-muted); }
.incoming-versions { flex: 0 1 auto; min-height: 0; overflow: hidden; }
.version-meta { display: inline-flex; align-items: center; gap: 6px; white-space: nowrap; }
.incoming-files-heading { display: flex; align-items: baseline; flex-wrap: wrap; gap: 8px 16px; padding: 6px 12px; border-top: 1px solid var(--workbench-border); border-bottom: 1px solid var(--workbench-border); background: var(--workbench-toolbar); }
.incoming-files-heading span, .incoming-empty { color: var(--commit-muted); }
.incoming-empty { display: flex; flex: 1; align-items: center; justify-content: center; gap: 8px; padding: 32px 14px; }
.incoming-empty .el-icon { font-size: 18px; }
.revision-link:focus-visible { outline: 2px solid var(--commit-accent); outline-offset: 2px; }
.result-summary { display: flex; align-items: center; flex-wrap: wrap; gap: 6px 14px; padding: 10px 12px 4px; font-variant-numeric: tabular-nums; }
.result-summary strong { display: inline-flex; align-items: center; gap: 6px; color: var(--commit-text); font-size: 13px; }
.result-summary .el-icon { color: var(--el-color-success); font-size: 16px; }
.result-summary.has-warning .el-icon { color: var(--el-color-warning); }
.result-summary span { color: var(--commit-muted); }
.result-summary time { margin-left: auto; color: var(--commit-muted); font-size: 11px; }
.result-unavailable { flex: 1; }
.result-warning { flex-shrink: 0; }
.execution-details { flex-shrink: 0; border-top: 1px solid var(--workbench-border); padding: 6px 12px; }
.execution-details summary { cursor: pointer; color: var(--commit-muted); }
.execution-details pre { max-height: 140px; overflow: auto; white-space: pre-wrap; overflow-wrap: anywhere; }
.update-progress { display: flex; align-items: center; gap: 8px; padding: 6px 12px; color: var(--commit-accent); }
.revision-options { display: flex; align-items: center; gap: 6px; flex-wrap: wrap; padding: 4px 0; }
.revision-options .el-input { width: 104px; }
.revision-options [role="alert"] { color: var(--el-color-danger); font-size: 12px; }
.version-table :deep(.el-checkbox) { height: 22px; vertical-align: middle; }
.version-table :deep(.current-row > td:first-child) { box-shadow: inset 3px 0 var(--commit-accent); }
@media (max-width: 600px) { .update-navigation { gap: 0 8px; } .update-tabs button { padding: 7px 8px; } }
</style>
