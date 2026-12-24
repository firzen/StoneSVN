<template>
  <div class="log-view compact-workbench">
    <el-card class="log-card">

      <div v-if="!workspaceStore.currentPath" class="no-workspace">
        <el-empty :description="$t('log.openWorkspaceFirst')">
          <template #image>
            <el-icon class="empty-icon"><Document /></el-icon>
          </template>
          <el-button type="primary" @click="openWorkspace">
            <el-icon><FolderOpened /></el-icon>
            {{ $t('common.open') }}
          </el-button>
        </el-empty>
      </div>

      <div v-else class="log-content">
        <div class="timeline-scope">
          <el-input v-model="pathInput" size="small" clearable :placeholder="$t('log.targetPath')"
            :aria-label="$t('log.targetPath')" :title="logTarget" @keyup.enter="queryLogs" @clear="clearTarget" />
          <el-button size="small" @click="browseFile">{{ $t('common.browse') }}</el-button>
          <el-button v-if="logTarget" size="small" @click="clearTarget">{{ $t('log.wholeProject') }}</el-button>
        </div>
        <div class="log-filters">
          <el-select
            v-model="filters.author"
            :placeholder="$t('log.searchAuthor')"
            class="author-select"
            filterable
            clearable
            :disabled="authorOptions.length === 0"
            size="small"
            value-on-clear=""
            @clear="clearAuthorFilter"
          >
            <el-option
              v-for="option in authorOptions"
              :key="option.value"
              :label="option.label"
              :value="option.value"
            />
          </el-select>
          <el-input
            v-model="filters.keyword"
            :placeholder="$t('log.searchKeyword')"
            clearable
            size="small"
          />
          <el-date-picker
            v-model="dateRange"
            type="daterange"
            value-format="YYYY-MM-DD"
            format="YYYY/MM/DD"
            :start-placeholder="$t('log.dateFrom')"
            :end-placeholder="$t('log.dateTo')"
            range-separator="-"
            popper-class="log-date-range-dropdown"
            placement="bottom-end"
            :fallback-placements="['top-end', 'bottom-start', 'top-start']"
            class="log-date-range"
            clearable
            unlink-panels
            :editable="false"
            size="small"
          />
          <el-button type="primary" size="small" :loading="loading" @click="queryLogs">
            <el-icon><Search /></el-icon>
            {{ $t('log.query') }}
          </el-button>
          <el-button size="small" @click="resetFilters">
            <el-icon><RefreshLeft /></el-icon>
            {{ $t('common.reset') }}
          </el-button>
        </div>

        <el-table
          ref="logTable"
          height="100%"
          @scroll="recordScroll"
          :data="logs"
          v-loading="loading"
          :element-loading-text="$t('log.querying')"
          style="width: 100%"
          @row-click="handleRowClick"
          @row-dblclick="openFileDiff"
          row-key="revision"
          stripe
          highlight-current-row
          class="log-table"
        >
          <el-table-column prop="revision" :label="$t('log.revision')" width="120" sortable align="center" label-class-name="revision-header">
            <template #default="{ row }">
              <el-tag type="primary" size="small" effect="plain">{{ revisionText(row.revision) }}</el-tag>
            </template>
          </el-table-column>
          <el-table-column prop="author" :label="$t('log.author')" width="180">
            <template #default="{ row }">
              <div class="author-cell">
                <el-icon><User /></el-icon>
                <span :title="row.author">{{ row.author }}</span>
              </div>
            </template>
          </el-table-column>
          <el-table-column prop="date" :label="$t('log.date')" width="240" sortable>
            <template #default="{ row }">
              <div class="date-cell">
                <el-icon><Calendar /></el-icon>
                <span>{{ formatDate(row.date) }}</span>
              </div>
            </template>
          </el-table-column>
          <el-table-column prop="message" :label="$t('log.commitMessage')" min-width="220">
            <template #default="{ row }">
              <span class="message-text" :title="row.message">{{ row.message }}</span>
            </template>
          </el-table-column>
          <el-table-column
            :label="fileTimeline ? $t('log.commitDetails') : $t('log.changedFiles')"
            width="150"
            align="center"
            class-name="changed-files-column"
            label-class-name="changed-files-header"
          >
            <template #default="{ row }">
              <el-button v-if="fileTimeline" size="small" text @click.stop="showDetails(row)">{{ $t('log.commitDetails') }}</el-button>
              <el-tag v-else size="small" effect="plain">{{ row.changed_paths?.length || 0 }}</el-tag>
            </template>
          </el-table-column>
          <template #empty>
            <el-empty
              v-if="!loading"
              class="empty-log-result"
              :image-size="56"
              :description="hasActiveFilters ? $t('log.noMatchedLogs') : $t('log.noLogs')"
            >
              <el-button v-if="hasActiveFilters" size="small" @click="resetFilters">
                <el-icon><RefreshLeft /></el-icon>
                {{ $t('log.clearFilters') }}
              </el-button>
            </el-empty>
          </template>
        </el-table>
        <div class="log-pagination">
          <div class="log-query-state">
            <span v-if="logTarget" class="log-target" :title="logTarget">{{ $t('finder.targets') }} {{ logTarget }}</span>
            <span v-if="loading" class="query-status">
              <el-icon class="is-loading"><Loading /></el-icon>
              {{ $t('log.querying') }}
            </span>
            <span v-else>{{ logResultSummary }}</span>
            <el-tag v-if="hasActiveFilters" size="small" effect="plain" type="info">
              {{ $t('log.filtered') }}
            </el-tag>
          </div>
          <div class="log-page-controls">
            <el-button size="small" :disabled="loading || pageIndex === 0" @click="changePage(pageIndex - 1)">
              {{ $t('log.previousPage') }}
            </el-button>
            <span>{{ $t('log.pageNumber', { page: pageIndex + 1 }) }}</span>
            <el-button size="small" :disabled="loading || !hasMore" @click="changePage(pageIndex + 1)">
              {{ $t('log.nextPage') }}
            </el-button>
          </div>
        </div>
      </div>

      <el-dialog
        v-model="dialogVisible"
        :title="$t('log.commitDetails')"
        width="min(960px, calc(100vw - 32px))"
        class="log-dialog"
        destroy-on-close
        :show-close="!exporting"
        :close-on-click-modal="!exporting"
        :close-on-press-escape="!exporting"
        @close="onDialogClose"
      >
        <div v-if="selectedLog" class="log-detail">
          <el-descriptions :column="1" border class="detail-descriptions">
            <el-descriptions-item :label="$t('log.revision')">
              <el-tag type="primary" size="small">{{ revisionText(selectedLog.revision) }}</el-tag>
            </el-descriptions-item>
            <el-descriptions-item :label="$t('log.author')">
              <div class="author-info">
                <el-icon><User /></el-icon>
                <span>{{ selectedLog.author }}</span>
              </div>
            </el-descriptions-item>
            <el-descriptions-item :label="$t('log.date')">
              <div class="date-info">
                <el-icon><Calendar /></el-icon>
                <span>{{ formatDate(selectedLog.date) }}</span>
              </div>
            </el-descriptions-item>
          </el-descriptions>

          <div class="commit-message-section">
            <h4 class="message-title">
              <el-icon><ChatLineSquare /></el-icon>
              {{ $t('log.commitMessage') }}
            </h4>
            <div class="commit-message">
              <pre>{{ selectedLog.message }}</pre>
            </div>
          </div>

          <div class="changed-files-section">
            <h4 class="message-title">
              <el-icon><Document /></el-icon>
              {{ $t('log.changedFiles') }}
            </h4>
            <el-table
              :data="selectedLog.changed_paths || []"
              max-height="260"
              stripe
              class="changed-files-table"
              @row-dblclick="openChangedPathDiff"
            >
              <el-table-column :label="$t('commit.status')" width="96" align="center">
                <template #default="{ row }">
                  <el-tag size="small" :type="getActionTagType(row.action)">
                    {{ getActionLabel(row.action) }}
                  </el-tag>
                </template>
              </el-table-column>
              <el-table-column :label="$t('commit.file')" show-overflow-tooltip>
                <template #default="{ row }">
                  <span class="file-path">{{ row.path }}</span>
                </template>
              </el-table-column>
              <el-table-column :label="$t('common.action')" width="100" align="center" fixed="right">
                <template #default="{ row }">
                  <el-button link type="primary" size="small" :disabled="exporting || !workspaceStore.svnInfo"
                    @click.stop="openChangedPathDiff(row)" @dblclick.stop>
                    {{ $t('common.diff') }}
                  </el-button>
                </template>
              </el-table-column>
            </el-table>
          </div>
        </div>
        
        <template #footer>
          <div class="log-detail-actions">
            <el-button :loading="exporting" :disabled="!canExportRevision" @click="exportRevision">
              {{ $t('log.exportRevision') }}
            </el-button>
            <el-button :disabled="exporting" @click="dialogVisible = false">
              {{ $t('common.close') }}
            </el-button>
          </div>
        </template>
      </el-dialog>
    </el-card>
  </div>
</template>

<script setup lang="ts">
import { revisionText, previousCursor } from '@/utils/revision'
import { computed, nextTick, onActivated, onUnmounted, reactive, ref, watch } from 'vue'
import { useWorkspaceStore } from '@/stores/workspace'
import { svnCurrentUser, svnExportRevision, svnLog, svnPropertyDetails } from '@/api/svn'
import type { Revision, SvnLogEntry, SvnLogPath } from '@/types'
import { useI18n } from 'vue-i18n'
import { useWorkspace } from '@/composables/useWorkspace'
import { useRoute, useRouter } from 'vue-router'
import { toWorkspaceRelativePath } from '@/utils/workspacePath'
import { open, save as selectExportPath } from '@tauri-apps/plugin-dialog'
import { ElMessage, type TableInstance } from 'element-plus'

const { t, locale } = useI18n()
const router = useRouter()
const route = useRoute()
const logTarget = computed(() => {
  if (route.name !== 'log') return undefined
  if (typeof route.query.path === 'string') {
    if (route.query.workspace && route.query.workspace !== workspaceStore.currentPath) return undefined
    return route.query.path === '.' ? undefined : route.query.path || undefined
  }
  if (route.query.finderWorkspace !== workspaceStore.currentPath) return undefined
  const targets = route.query.targets
  const target = Array.isArray(targets) && targets.length === 1 ? targets[0] : targets
  return typeof target === 'string' && target.length ? target : undefined
})
const workspaceStore = useWorkspaceStore()
const { openWorkspace: openWorkspaceDialog } = useWorkspace()

const pathInput = ref('')
const fileTimeline = computed(() => Boolean(logTarget.value && route.query.kind === 'file'))
const clearTarget = () => {
  pathInput.value = ''
  if (logTarget.value) void router.push({ name: 'log' })
}
async function browseFile() {
  const workspace = workspaceStore.currentPath
  if (!workspace) return
  const selected = await open({ directory: false, multiple: false, defaultPath: workspace, title: t('dialog.selectFile') })
  if (typeof selected !== 'string' || workspace !== workspaceStore.currentPath || route.name !== 'log') return
  pathInput.value = selected
  await applyPath()
}
async function applyPath() {
  const workspace = workspaceStore.currentPath
  if (!workspace) return
  const input = pathInput.value
  const path = toWorkspaceRelativePath(input, workspace)
  if (path === null || path.split('/').includes('..')) {
    ElMessage.warning(t('diff.fileOutsideWorkspace'))
    return
  }
  if (!path || path === '.') return clearTarget()
  try {
    const details = await svnPropertyDetails(workspace, path)
    if (route.name !== 'log' || workspace !== workspaceStore.currentPath || input !== pathInput.value) return
    await router.push({ name: 'log', query: { workspace, path, kind: details.directory ? 'dir' : 'file' } })
  } catch (error) { ElMessage.error(String(error)) }
}
const logs = ref<SvnLogEntry[]>([])
const loading = ref(false)
const hasMore = ref(true)
const logTable = ref<TableInstance>()
let scrollTop = 0
const recordScroll = (position: { scrollTop: number }) => {
  scrollTop = position.scrollTop
}
const restoreScroll = (top: number) => {
  scrollTop = top
  logTable.value?.setScrollTop(top)
}
let requestGeneration = 0
let authorRequestGeneration = 0
const pageIndex = ref(0)
const pageCursors = ref<(Revision | undefined)[]>([undefined])
const FILTER_RELOAD_DELAY_MS = 250
let filterReloadTimer: number | undefined
const dialogVisible = ref(false)
const selectedLog = ref<SvnLogEntry | null>(null)
const exporting = ref(false)
const canExportRevision = computed(() => Boolean(workspaceStore.currentPath
  && !workspaceStore.operationBusy
  && selectedLog.value?.changed_paths?.some(path => path.action !== 'D')))
const LOG_CACHE_TTL_MS = 5 * 60 * 1000
const LOG_CACHE_KEY_VERSION = 'v4'
const DEFAULT_LOG_PAGE_SIZE = 20
const MAX_CACHE_SIZE = 50
type LogCacheEntry = {
  entries: SvnLogEntry[]
  cachedAt: number
}
const logPageCache = new Map<string, LogCacheEntry>()
const logCacheVersion = ref(0)
const currentAuthor = ref('')

const getDefaultFilters = () => ({
  author: '',
  keyword: '',
  dateFrom: '',
  dateTo: '',
})

const filters = reactive({
  ...getDefaultFilters(),
})
const hasActiveFilters = computed(() => {
  return Boolean(filters.author.trim() || filters.keyword.trim() || filters.dateFrom || filters.dateTo)
})
const logResultSummary = computed(() => {
  const key = hasActiveFilters.value ? 'log.matchedCount' : 'log.loadedCount'
  return t(key, { count: logs.value.length })
})

const dateRange = computed<string[]>({
  get: () => filters.dateFrom && filters.dateTo ? [filters.dateFrom, filters.dateTo] : [],
  set: (value: string[]) => {
    filters.dateFrom = value?.[0] || ''
    filters.dateTo = value?.[1] || ''
  },
})

const cloneLogEntry = (entry: SvnLogEntry): SvnLogEntry => ({
  ...entry,
  changed_paths: [...(entry.changed_paths || [])],
})

const sortLogEntries = (entries: SvnLogEntry[]) => {
  return [...entries].sort((a, b) => {
    if (typeof a.revision === 'string' || typeof b.revision === 'string') return 0
    const revisionOrder = b.revision - a.revision
    if (revisionOrder !== 0) return revisionOrder
    return Date.parse(b.date || '') - Date.parse(a.date || '')
  })
}

const normalizeLogEntries = (entries: SvnLogEntry[]) => {
  const seenRevisions = new Set<Revision>()
  const uniqueEntries = entries.filter(entry => {
    if (seenRevisions.has(entry.revision)) return false
    seenRevisions.add(entry.revision)
    return true
  })
  return sortLogEntries(uniqueEntries.map(cloneLogEntry))
}

const getLogCacheKey = (path: string, limit: number | undefined, startRev?: Revision, endRev?: Revision, keyword?: string, author?: string, dateFrom?: string, dateTo?: string) => {
  return `${LOG_CACHE_KEY_VERSION}|${path}|${limit}|${startRev ?? ''}|${endRev ?? ''}|${keyword ?? ''}|${author ?? ''}|${dateFrom ?? ''}|${dateTo ?? ''}`
}

const getCachedLogPage = (path: string, limit: number | undefined, startRev?: Revision, endRev?: Revision, keyword?: string, author?: string, dateFrom?: string, dateTo?: string) => {
  const key = getLogCacheKey(path, limit, startRev, endRev, keyword, author, dateFrom, dateTo)
  const cached = logPageCache.get(key)
  if (!cached) return null
  if (Date.now() - cached.cachedAt > LOG_CACHE_TTL_MS) {
    logPageCache.delete(key)
    return null
  }
  return normalizeLogEntries(cached.entries)
}

const setCachedLogPage = (
  path: string,
  limit: number | undefined,
  entries: SvnLogEntry[],
  startRev?: Revision,
  endRev?: Revision,
  keyword?: string,
  author?: string,
  dateFrom?: string,
  dateTo?: string
) => {
  // 缓存达到上限时淘汰最旧的条目
  if (logPageCache.size >= MAX_CACHE_SIZE) {
    let oldestKey: string | undefined
    let oldestTime = Infinity
    for (const [k, v] of logPageCache) {
      if (v.cachedAt < oldestTime) {
        oldestTime = v.cachedAt
        oldestKey = k
      }
    }
    if (oldestKey) logPageCache.delete(oldestKey)
  }

  const key = getLogCacheKey(path, limit, startRev, endRev, keyword, author, dateFrom, dateTo)
  logPageCache.set(key, {
    entries: normalizeLogEntries(entries),
    cachedAt: Date.now(),
  })
  logCacheVersion.value += 1
}

const clearLogCacheForPath = (path: string) => {
  const prefix = `${LOG_CACHE_KEY_VERSION}|${path}|`
  let changed = false
  for (const key of logPageCache.keys()) {
    if (key.startsWith(prefix)) {
      logPageCache.delete(key)
      changed = true
    }
  }
  if (changed) logCacheVersion.value += 1
}

const getCachedAuthorsForPath = (path: string | null) => {
  if (!path) return []
  logCacheVersion.value

  const prefix = `${LOG_CACHE_KEY_VERSION}|${path}|`
  const authors = new Set<string>()
  for (const [key, cached] of logPageCache.entries()) {
    if (!key.startsWith(prefix)) continue
    cached.entries.forEach(entry => {
      if (entry.author) authors.add(entry.author)
    })
  }
  return [...authors]
}

const knownAuthors = computed(() => {
  const authors = new Set<string>()
  logs.value.forEach(entry => {
    if (entry.author) authors.add(entry.author)
  })
  getCachedAuthorsForPath(workspaceStore.currentPath).forEach(author => authors.add(author))
  return [...authors]
})

const authorOptions = computed(() => {
  const self = currentAuthor.value
  const otherAuthors = knownAuthors.value
    .filter(author => author && author !== self)
    .sort((a, b) => a.localeCompare(b, locale.value))

  return [
    ...(self ? [{ label: self, value: self }] : []),
    ...otherAuthors.map(author => ({ label: author, value: author })),
  ]
})

const loadCurrentAuthor = async (path: string) => {
  const generation = ++authorRequestGeneration
  try {
    const authUser = await svnCurrentUser(path)
    if (generation === authorRequestGeneration && path === workspaceStore.currentPath) {
      currentAuthor.value = authUser?.username || ''
    }
  } catch {
    if (generation === authorRequestGeneration && path === workspaceStore.currentPath) {
      currentAuthor.value = ''
    }
  }
}

const openWorkspace = async () => {
  const success = await openWorkspaceDialog(t('dialog.selectSVNWorkspaceDirectory'))
  if (success) {
    reloadLogs()
  }
}

const fetchLogPage = async (index: number, refreshCache = false) => {
  const requestedPath = workspaceStore.currentPath
  if (!requestedPath) return
  const generation = ++requestGeneration
  const startRev = pageCursors.value[index]
  const endRev = startRev === undefined ? undefined : 1
  // One extra match determines whether there is another page, including filters.
  const limit = DEFAULT_LOG_PAGE_SIZE + 1
  const kw = filters.keyword.trim() || undefined
  const author = filters.author.trim() || undefined
  const df = filters.dateFrom || undefined
  const dt = filters.dateTo || undefined
  loading.value = true
  try {
    const target = logTarget.value
    const cached = refreshCache || target ? null : getCachedLogPage(requestedPath, limit, startRev, endRev, kw, author, df, dt)
    const batch = cached || normalizeLogEntries(await (target ? svnLog(requestedPath, limit, startRev, endRev, kw, author, df, dt, target) : svnLog(requestedPath, limit, startRev, endRev, kw, author, df, dt)))
    if (generation !== requestGeneration || requestedPath !== workspaceStore.currentPath || target !== logTarget.value) return
    if (!cached && !target) setCachedLogPage(requestedPath, limit, batch, startRev, endRev, kw, author, df, dt)
    logs.value = batch.slice(0, DEFAULT_LOG_PAGE_SIZE)
    hasMore.value = batch.length > DEFAULT_LOG_PAGE_SIZE
    pageIndex.value = index
    if (hasMore.value) pageCursors.value[index + 1] = previousCursor(logs.value[logs.value.length - 1].revision)
    await nextTick()
    restoreScroll(0)
  } catch (err) {
    if (generation === requestGeneration) workspaceStore.setError(String(err))
  } finally {
    if (generation === requestGeneration) loading.value = false
  }
}

const reloadLogs = async (refreshCache = false, restart = false) => {
  if (!restart && !refreshCache && loading.value) return
  if (refreshCache && workspaceStore.currentPath) clearLogCacheForPath(workspaceStore.currentPath)
  pageIndex.value = 0
  pageCursors.value = [undefined]
  logs.value = []
  hasMore.value = false
  await fetchLogPage(0, refreshCache)
}

const changePage = (index: number) => {
  if (loading.value || filterReloadTimer !== undefined || index < 0 || index >= pageCursors.value.length) return
  void fetchLogPage(index)
}

const scheduleFilterReload = () => {
  if (restoringProjectFilters) return
  if (!workspaceStore.currentPath) return
  if (filterReloadTimer !== undefined) {
    window.clearTimeout(filterReloadTimer)
  }
  filterReloadTimer = window.setTimeout(() => {
    filterReloadTimer = undefined
    void reloadLogs(true, true)
  }, FILTER_RELOAD_DELAY_MS)
}

const queryLogs = () => {
  if (pathInput.value !== (logTarget.value || '')) return void applyPath()
  if (!workspaceStore.currentPath || loading.value) return
  if (filterReloadTimer !== undefined) {
    window.clearTimeout(filterReloadTimer)
    filterReloadTimer = undefined
  }
  void reloadLogs(true, true)
}

function openFileDiff(row: SvnLogEntry) {
  if (!fileTimeline.value || loading.value || exporting.value) return
  sessionStorage.removeItem('orca_diff_files')
  void router.push({ name: 'diff', query: { path: logTarget.value, revision: String(row.revision) } })
}
function handleRowClick(row: SvnLogEntry) {
  if (!fileTimeline.value) showDetails(row)
}
const showDetails = (row: SvnLogEntry) => {
  selectedLog.value = row
  dialogVisible.value = true
}

let preserveLogSelection = false

async function exportRevision() {
  const log = selectedLog.value
  const workspace = workspaceStore.currentPath
  if (!log || !workspace || exporting.value || !canExportRevision.value) return
  const name = workspace.split(/[\\/]/).filter(Boolean).pop() || 'export'
  exporting.value = true
  workspaceStore.setOperationBusy(true)
  try {
    const destination = await selectExportPath({
      title: t('properties.exportDirectory'),
      defaultPath: `${name}-${revisionText(log.revision)}`,
    })
    if (!destination || workspaceStore.currentPath !== workspace) return
    await svnExportRevision(workspace, log.revision, destination)
    ElMessage.success(t('properties.exported', { path: destination }))
  } catch (error) {
    ElMessage.error(String(error))
  } finally {
    exporting.value = false
    workspaceStore.setOperationBusy(false)
  }
}

const openChangedPathDiff = (row: SvnLogPath) => {
  if (exporting.value || !selectedLog.value || !workspaceStore.svnInfo) return

  preserveLogSelection = true
  sessionStorage.setItem('orca_log_selection', String(selectedLog.value.revision))

  if (workspaceStore.repositoryKind === 'git') {
    const files = selectedLog.value.changed_paths.map(file => file.path)
    sessionStorage.setItem('orca_diff_files', JSON.stringify({ source: 'log', files, displayNames: files, current: row.path, index: files.indexOf(row.path) }))
    dialogVisible.value = false
    router.push({ name: 'diff', query: { path: row.path, revision: String(selectedLog.value.revision) } })
    return
  }
  const repositoryRoot = workspaceStore.svnInfo.repository_root.replace(/\/+$/, '')
  const revision = selectedLog.value.revision
  const currentRepoPath = row.path.startsWith('/') ? row.path : `/${row.path}`
  const currentPegRev = row.action === 'D' ? typeof revision === 'number' ? Math.max(0, revision - 1) : revision : revision

  const allFiles = (selectedLog.value.changed_paths || []).map(p => {
    const repoPath = p.path.startsWith('/') ? p.path : `/${p.path}`
    const pegRev = p.action === 'D' ? typeof revision === 'number' ? Math.max(0, revision - 1) : revision : revision
    return {
      display: repoPath,
      query: `${repositoryRoot}${repoPath}@${pegRev}`,
    }
  })

  const currentIndex = allFiles.findIndex(f => f.query === `${repositoryRoot}${currentRepoPath}@${currentPegRev}`)

  sessionStorage.setItem('orca_diff_files', JSON.stringify({
    source: 'log',
    files: allFiles.map(f => f.query),
    displayNames: allFiles.map(f => f.display),
    current: `${repositoryRoot}${currentRepoPath}@${currentPegRev}`,
    index: Math.max(0, currentIndex),
  }))

  dialogVisible.value = false
  router.push({
    name: 'diff',
    query: {
      path: `${repositoryRoot}${currentRepoPath}@${currentPegRev}`,
      revision: String(revision),
    },
  })
}

const onDialogClose = () => {
  if (!preserveLogSelection) {
    sessionStorage.removeItem('orca_log_selection')
  }
}

const resetFilters = () => {
  Object.assign(filters, getDefaultFilters())
}

const clearAuthorFilter = () => {
  filters.author = ''
}

const getActionLabel = (action: string) => {
  const key = `log.action${action || 'Unknown'}`
  const translated = t(key)
  return translated === key ? action || t('common.noData') : translated
}

const getActionTagType = (action: string) => {
  switch (action) {
    case 'A': return 'success'
    case 'D': return 'danger'
    case 'M': return 'warning'
    case 'R': return 'primary'
    default: return 'info'
  }
}

const formatDate = (dateStr: string): string => {
  if (!dateStr) return ''
  const date = new Date(dateStr)
  return date.toLocaleString(locale.value)
}

const projectLogStates = new Map<string, { filters: ReturnType<typeof getDefaultFilters>; logs: SvnLogEntry[]; page: number; cursors: (Revision | undefined)[]; more: boolean; scroll: number }>()
let restoringProjectFilters = false
watch(
  [() => workspaceStore.currentPath, logTarget],
  ([path, target], [oldPath, oldTarget]) => {
    pathInput.value = target || ''
    if (oldPath && !oldTarget) projectLogStates.set(oldPath, { filters: { ...filters }, logs: [...logs.value], page: pageIndex.value, cursors: [...pageCursors.value], more: hasMore.value, scroll: scrollTop })
    requestGeneration += 1
    authorRequestGeneration += 1
    if (filterReloadTimer !== undefined) window.clearTimeout(filterReloadTimer)
    filterReloadTimer = undefined
    loading.value = false
    dialogVisible.value = false
    selectedLog.value = null
    currentAuthor.value = ''
    const saved = path && !target ? projectLogStates.get(path) : undefined
    restoringProjectFilters = true
    Object.assign(filters, saved?.filters || getDefaultFilters())
    logs.value = saved?.logs || []
    pageIndex.value = saved?.page || 0
    pageCursors.value = saved?.cursors || [undefined]
    hasMore.value = saved?.more ?? true
    void nextTick(() => {
      restoringProjectFilters = false
      if (workspaceStore.currentPath === path && logTarget.value === target) restoreScroll(saved?.scroll || 0)
    })
    if (path) {
      loadCurrentAuthor(path)
      if (!saved?.logs.length) void reloadLogs(false, true)
    }
  },
  { immediate: true }
)

watch(
  () => [filters.author, filters.keyword, filters.dateFrom, filters.dateTo] as const,
  scheduleFilterReload
)

onActivated(() => {
  const saved = sessionStorage.getItem('orca_log_selection')
  if (saved && !dialogVisible.value) {
    const revision = workspaceStore.repositoryKind === 'git' ? saved : Number(saved)
    if (typeof revision === 'string' || !isNaN(revision)) {
      const log = logs.value.find(l => l.revision === revision)
      if (log) {
        selectedLog.value = log
        dialogVisible.value = true
      }
    }
    sessionStorage.removeItem('orca_log_selection')
  }
  preserveLogSelection = false
})

onUnmounted(() => {
  sessionStorage.removeItem('orca_log_selection')
  if (filterReloadTimer !== undefined) {
    window.clearTimeout(filterReloadTimer)
  }
})

</script>

<style scoped>
.log-view {
  height: 100%;
}

.log-card {
  height: 100%;
  border-radius: var(--app-radius-lg);
}

:deep(.log-card > .el-card__body) {
  display: flex;
  flex-direction: column;
  height: 100%;
  min-height: 0;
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

.header-actions {
  align-items: center;
  display: flex;
  gap: var(--app-spacing-sm);
}

.loaded-count {
  color: var(--el-text-color-secondary);
  font-size: var(--app-font-size-xs);
}

.no-workspace {
  flex: 1;
  display: flex;
  align-items: center;
  justify-content: center;
  padding: var(--app-spacing-xl) 0;
}

.empty-icon {
  font-size: 64px;
  color: var(--el-text-color-placeholder);
}

.log-content {
  flex: 1;
  min-height: 0;
  display: grid;
  grid-template-rows: auto auto minmax(0, 1fr) auto;
  grid-template-columns: minmax(0, 1fr);
  container-type: inline-size;
}

.timeline-scope {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 8px 14px 0;
  background: var(--workbench-toolbar);
}
.timeline-scope > .el-input { min-width: 0; }
.timeline-scope > .el-button { margin-left: 0; }
.log-filters {
  display: grid;
  gap: var(--app-spacing-sm);
}

.author-select {
  width: 100%;
}

.author-select :deep(.el-select__wrapper) {
  height: 28px;
  min-height: 28px;
}

.author-select :deep(.el-select__wrapper.is-focused),
.author-select :deep(.el-select__wrapper.is-focus) {
  box-shadow: 0 0 0 2px var(--md-sys-color-primary) inset;
}

.author-select :deep(.el-select__input),
.author-select :deep(.el-select__input:focus),
.author-select :deep(.el-select__input:focus-visible) {
  border: 0;
  outline: none;
  box-shadow: none;
}

.log-date-range :deep(.el-range-input) {
  color: var(--el-text-color-primary);
}

.log-date-range :deep(.el-range-input::placeholder) {
  color: var(--el-text-color-placeholder);
}

.log-date-range :deep(.el-range-separator),
.log-date-range :deep(.el-range__icon),
.log-date-range :deep(.el-range__close-icon) {
  color: var(--el-text-color-secondary);
}

.log-query-state {
  display: flex;
  align-items: center;
  min-width: 0;
  flex-wrap: wrap;
  gap: var(--app-spacing-sm);

  color: var(--el-text-color-secondary);
  font-size: var(--app-font-size-sm);
}

.log-target {
  max-width: 100%;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.query-status {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  color: var(--md-sys-color-primary);
  font-weight: 600;
}

.log-table {
  border-radius: var(--app-radius-md);
  overflow: hidden;
}

.log-table :deep(.revision-header .cell),
.log-table :deep(.changed-files-column .cell),
.log-table :deep(.changed-files-header .cell) {
  white-space: nowrap;
}

.log-pagination {
  display: flex;
  justify-content: space-between;
  align-items: center;
  flex-wrap: wrap;
  gap: 6px;
}

.log-page-controls {
  display: flex;
  margin-left: auto;
  white-space: nowrap;
  align-items: center;
  gap: 12px;
  color: var(--el-text-color-secondary);
  font-size: var(--app-font-size-xs);
  text-align: center;
}

.empty-log-result {
  padding: 8px 0;
}

:global(.theme-dark .log-query-state),
:global(.dark .log-query-state) {
  color: var(--md-sys-color-on-surface-variant);
}

:global(.theme-dark .query-status),
:global(.dark .query-status) {
  color: var(--md-sys-color-on-primary-container);
}

:global(.theme-dark .log-table),
:global(.dark .log-table) {
  --el-table-border-color: rgba(115, 115, 115, .12);
  border: 1px solid rgba(115, 115, 115, .1);
}

:global(.theme-dark .log-table .el-table__inner-wrapper::before),
:global(.theme-dark .log-table .el-table__inner-wrapper::after),
:global(.dark .log-table .el-table__inner-wrapper::before),
:global(.dark .log-table .el-table__inner-wrapper::after) {
  background-color: rgba(115, 115, 115, .1);
}

:global(.theme-dark .empty-log-result),
:global(.dark .empty-log-result) {
  color: var(--md-sys-color-on-surface-variant);
}

.author-cell,
.date-cell {
  display: flex;
  align-items: center;
  gap: 6px;
  color: var(--el-text-color-regular);
}

.author-cell .el-icon,
.date-cell .el-icon {
  flex-shrink: 0;
  font-size: var(--app-font-size-body);
  color: var(--el-text-color-secondary);
}

.date-cell {
  white-space: nowrap;
}

.author-cell span {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.message-text {
  display: block;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.log-detail-actions {
  display: flex;
  justify-content: space-between;
}

.log-dialog {
  border-radius: var(--app-radius-xl);
}

.log-detail {
  display: flex;
  flex-direction: column;
  gap: var(--app-spacing-lg);
}

.detail-descriptions {
  border-radius: var(--app-radius-md);
  overflow: hidden;
}

.author-info,
.date-info {
  display: flex;
  align-items: center;
  gap: 6px;
}

.author-info span,
.date-info span {
  min-width: 0;
  overflow-wrap: anywhere;
}

.author-info .el-icon,
.date-info .el-icon {
  flex-shrink: 0;
}

.author-info .el-icon,
.date-info .el-icon {
  font-size: var(--app-font-size-body);
  color: var(--el-text-color-secondary);
}

.commit-message-section {
  margin-top: var(--app-spacing-sm);
}

.changed-files-section {
  margin-top: var(--app-spacing-sm);
}

.message-title {
  display: flex;
  align-items: center;
  gap: var(--app-spacing-sm);
  margin-bottom: var(--app-spacing);
  font-size: 15px;
  font-weight: 700;
  color: var(--el-text-color-primary);
}

.message-title .el-icon {
  font-size: var(--app-font-size-title);
  color: var(--md-sys-color-primary);
}

.commit-message {
  background: var(--el-fill-color-light);
  border: 1px solid var(--md-sys-color-outline-variant);
  border-radius: var(--app-radius-md);
  padding: var(--app-spacing-md);
  overflow: auto;
}

.commit-message pre {
  margin: 0;
  font-family: inherit;
  font-size: var(--app-font-size-body);
  line-height: 1.6;
  white-space: pre-wrap;
  word-break: break-all;
  color: var(--el-text-color-primary);
}

.changed-files-table {
  border-radius: var(--app-radius-md);
  overflow: hidden;
}

.changed-files-table :deep(.el-table__row) {
  cursor: pointer;
}

.file-path {
  font-family: var(--app-font-family-mono);
  font-size: var(--app-font-size-label);
}

@media (max-width: 860px) {
  .card-header {
    flex-direction: column;
    align-items: flex-start;
    gap: var(--app-spacing-sm);
  }
  
  .header-actions {
    width: 100%;
  }
}
</style>
