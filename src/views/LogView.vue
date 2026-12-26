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

      <div v-else class="log-content" :class="{ 'branch-log': branch }">
        <div class="timeline-scope">
          <TimelineMerge v-if="workspaceStore.repositoryKind === 'svn' && workspaceStore.svnInfo"
            :key="JSON.stringify([workspaceStore.currentPath, branch])" ref="mergeBar"
            :workspace="workspaceStore.currentPath" :rows="logs" :source="branch" :info="workspaceStore.svnInfo" />
          <template v-if="!branch">
            <el-input v-model="pathInput" size="small" clearable :placeholder="$t('log.targetPath')"
              :aria-label="$t('log.targetPath')" :title="logTarget" @keyup.enter="queryLogs" @clear="clearTarget">
              <template #suffix>
                <button type="button" class="browse-file" :title="$t('dialog.selectFile')" :aria-label="$t('dialog.selectFile')"
                  @click.stop="browseFile" @keyup.enter.stop>
                  <el-icon><FolderOpened /></el-icon>
                </button>
              </template>
            </el-input>
            <el-button v-if="logTarget" size="small" @click="clearTarget">{{ $t('log.wholeProject') }}</el-button>
          </template>
          <el-button size="small" :loading="comparing" :disabled="selection.size !== 2 || loading || workspaceStore.operationBusy"
            @click="compareSelected">{{ t('log.compareSelected') }}</el-button>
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
          @row-dblclick="showDetails"
          row-key="revision"
          :stripe="!branch"
          highlight-current-row
          class="log-table"
        >
          <el-table-column width="46" align="center">
            <template #header>
              <el-checkbox :class="{ 'selection-placeholder': !selection.size }" indeterminate
                :aria-label="t('log.clearSelection')" :title="t('log.clearSelection')"
                :disabled="!selection.size || workspaceStore.operationBusy" @change="clearSelection" />
            </template>
            <template #default="{ row }">
              <input type="checkbox" class="revision-check" :checked="selection.has(row.revision)"
                :aria-label="revisionText(row.revision)" :disabled="workspaceStore.operationBusy"
                @click.stop="toggleRevision(row, $event.shiftKey)" @dblclick.stop />
            </template>
          </el-table-column>
          <el-table-column v-if="branch" width="94" align="center" :label="t('merge.status')">
            <template #default="{ row }">
              <span class="merge-state">
                <el-tag v-if="mergeBar?.merged.has(row.revision)" type="success" size="small">{{ t('merge.merged') }}</el-tag>
                <span v-else-if="mergeBar?.eligible.has(row.revision)" :title="t('merge.eligible')">✓</span>
                <span v-else-if="mergeBar?.checking" class="checking" :aria-label="t('common.loading')">…</span>
                <span v-else>—</span>
              </span>
            </template>
          </el-table-column>
          <el-table-column prop="revision" :label="$t('log.revision')" :width="branch ? 102 : 120" sortable align="center" label-class-name="revision-header">
            <template #default="{ row }">
              <button class="detail-link" type="button" @click.stop="showDetails(row)" @dblclick.stop>
                <span v-if="branch" class="branch-revision">{{ revisionText(row.revision) }}</span>
                <el-tag v-else type="primary" size="small" effect="plain">{{ revisionText(row.revision) }}</el-tag>
              </button>
            </template>
          </el-table-column>
          <el-table-column prop="author" :label="$t('log.author')" :width="branch ? 80 : 180">
            <template #default="{ row }">
              <div class="author-cell">
                <el-icon v-if="!branch"><User /></el-icon>
                <span :title="row.author">{{ row.author }}</span>
              </div>
            </template>
          </el-table-column>
          <el-table-column prop="date" :label="$t('log.date')" :width="branch ? 134 : 240" sortable>
            <template #default="{ row }">
              <div class="date-cell">
                <el-icon v-if="!branch"><Calendar /></el-icon>
                <span :title="formatDate(row.date)">{{ branch ? compactDate(row.date) : formatDate(row.date) }}</span>
              </div>
            </template>
          </el-table-column>
          <el-table-column prop="message" :label="$t('log.commitMessage')" :min-width="branch ? 128 : 220">
            <template v-if="branch" #header>
              <div class="message-line">
                <span class="message-text" :title="t('log.commitMessage')">{{ t('log.commitMessage') }}</span>
                <span class="path-count" :title="t('log.changedFiles')">
                  <span class="count-label">{{ t('log.changedFiles') }}</span>
                  <el-icon class="count-icon" :aria-label="t('log.changedFiles')"><Document /></el-icon>
                </span>
              </div>
            </template>
            <template #default="{ row }">
              <div class="message-line">
                <button type="button" class="message-text detail-link" :title="row.message"
                  @click.stop="showDetails(row)" @dblclick.stop>{{ row.message || '—' }}</button>
                <span v-if="branch" class="path-count" :title="t('log.changedFiles')">{{ row.changed_paths?.length || 0 }}</span>
              </div>
            </template>
          </el-table-column>
          <el-table-column v-if="!branch"
            :label="fileTimeline ? $t('common.diff') : $t('log.changedFiles')"
            width="150"
            align="center"
            class-name="changed-files-column"
            label-class-name="changed-files-header"
          >
            <template #default="{ row }">
              <el-button v-if="fileTimeline" size="small" text @click.stop="openFileDiff(row)" @dblclick.stop>{{ $t('common.diff') }}</el-button>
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
            <span v-if="logTarget && !branch" class="log-target" :title="logTarget">{{ $t('finder.targets') }} {{ logTarget }}</span>
            <span v-if="loading" class="query-status">
              <el-icon class="is-loading"><Loading /></el-icon>
              {{ $t('log.querying') }}
            </span>
            <span v-else>{{ logResultSummary }}</span>
            <span v-if="selection.size" class="selection-count">
              {{ t('commit.selectedCount', { count: selection.size }) }}
              <template v-if="offPage"> · {{ t('log.offPage', { count: offPage }) }}</template>
            </span>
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
        width="min(800px, calc(100vw - 32px))"
        align-center
        class="log-dialog"
        destroy-on-close
        :show-close="!exporting"
        :close-on-click-modal="!exporting"
        :close-on-press-escape="!exporting"
        @close="onDialogClose"
      >
        <template #header="{ titleId }">
          <h2 :id="titleId" class="detail-title">
            {{ $t('log.commitDetails') }}
            <span :title="String(selectedLog?.revision ?? '')">{{ revisionText(selectedLog?.revision) }}</span>
          </h2>
          <div v-if="selectedLog" class="detail-meta">
            <span>{{ selectedLog.author || '—' }}</span>
            <time :datetime="selectedLog.date">{{ formatDate(selectedLog.date) }}</time>
          </div>
        </template>
        <div v-if="selectedLog">
          <p class="detail-message">{{ selectedLog.message || '—' }}</p>
          <h3 id="changed-files-title" class="detail-files-title">
            {{ $t('log.changedFiles') }} <span>({{ detailFiles.length }})</span>
          </h3>
          <table v-if="detailFiles.length" class="detail-files" aria-labelledby="changed-files-title">
            <thead>
              <tr>
                <th scope="col">{{ $t('commit.status') }}</th>
                <th scope="col">{{ $t('commit.file') }}</th>
                <th scope="col">{{ $t('common.action') }}</th>
              </tr>
            </thead>
            <tbody>
              <tr v-for="{ row, directory, name } in detailFiles" :key="row.path" @dblclick="openChangedPathDiff(row)">
                <td>
                  <el-tag size="small" :type="getActionTagType(row.action)">{{ getActionLabel(row.action) }}</el-tag>
                </td>
                <td>
                  <div class="detail-path" :title="row.path">
                    <span v-if="directory" class="detail-directory"><bdi dir="ltr">{{ directory }}</bdi></span>
                    <span class="detail-name"><bdi dir="ltr">{{ name }}</bdi></span>
                  </div>
                </td>
                <td>
                  <el-button link type="primary" size="small" :disabled="exporting || !workspaceStore.svnInfo"
                    :aria-label="t('common.diff') + ' ' + row.path"
                    @click.stop="openChangedPathDiff(row)" @dblclick.stop>
                    {{ $t('common.diff') }}
                  </el-button>
                </td>
              </tr>
            </tbody>
          </table>
          <p v-else>{{ $t('common.noData') }}</p>
        </div>

        <template #footer>
          <div class="log-detail-actions">
            <SvnOperationProgress v-if="exportTask.state.active" :task="exportTask" :protocol="workspaceStore.repositoryKind === 'git' ? 'git' : 'svn'" />
            <el-button v-else :loading="exporting" :disabled="!canExportRevision" @click="exportRevision">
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
import { saveDiffSession, clearDiffSession } from '@/utils/diffSession'
import SvnOperationProgress from '@/components/SvnOperationProgress.vue'
import { operationCancelled, useSvnOperation } from '@/composables/useSvnOperation'
import TimelineMerge from '@/components/TimelineMerge.vue'
import { revisionText, previousCursor } from '@/utils/revision'
import { computed, nextTick, onActivated, onUnmounted, reactive, ref, watch } from 'vue'
import { useWorkspaceStore } from '@/stores/workspace'
import { svnComparisonPaths, svnCurrentUser, svnExportRevision, svnLog, svnPropertyDetails } from '@/api/svn'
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
const mergeBar = ref<InstanceType<typeof TimelineMerge>>()
const branch = computed<string>(previous => {
  if (route.name !== 'log') return previous || ''
  const source = route.query.branch
  return workspaceStore.repositoryKind === 'svn' && route.query.workspace === workspaceStore.currentPath
    && typeof source === 'string' && source.startsWith('^/') ? source : ''
})
// A cached timeline must not load project history when leaving a file or branch.
const logTarget = computed<string | undefined>(previous => {
  if (route.name !== 'log') return previous
  if (branch.value) return branch.value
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
    pathInput.value = logTarget.value || ''
    ElMessage.warning(t('diff.fileOutsideWorkspace'))
    return
  }
  if (!path || path === '.') return clearTarget()
  try {
    const details = await svnPropertyDetails(workspace, path)
    if (route.name !== 'log' || workspace !== workspaceStore.currentPath || input !== pathInput.value) return
    await router.push({ name: 'log', query: { workspace, path, kind: details.directory ? 'dir' : 'file' } })
    if (route.name === 'log' && workspace === workspaceStore.currentPath && input === pathInput.value) {
      pathInput.value = logTarget.value || ''
    }
  } catch (error) {
    if (route.name !== 'log' || workspace !== workspaceStore.currentPath || input !== pathInput.value) return
    pathInput.value = logTarget.value || ''
    ElMessage.error(String(error))
  }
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
const exportTask = useSvnOperation()
const detailFiles = computed(() => {
  const paths = selectedLog.value?.changed_paths ?? []
  const info = workspaceStore.svnInfo
  let prefix = ''
  if (workspaceStore.repositoryKind === 'svn' && info?.url.startsWith(info.repository_root + '/')) {
    try {
      const root = decodeURIComponent(info.url.slice(info.repository_root.length)).replace(/\/+$/, '') + '/'
      // Keep repository paths when a revision spans multiple branches.
      if (paths.every(row => row.path.startsWith(root))) prefix = root
    } catch { /* Keep original paths for malformed URL escapes. */ }
  }
  return paths.map(row => {
    const path = row.path.slice(prefix.length) || row.path
    const split = path.lastIndexOf('/') + 1
    return { row, directory: path.slice(0, split), name: path.slice(split) }
  })
})
const canExportRevision = computed(() => Boolean(workspaceStore.currentPath
  && !branch.value && !workspaceStore.operationBusy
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
  // The workspace watcher loads the first page when the path changes.
  const previous = workspaceStore.currentPath
  if (await openWorkspaceDialog(t('dialog.selectSVNWorkspaceDirectory')) && previous === workspaceStore.currentPath) {
    await reloadLogs()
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
  if (!branch.value && pathInput.value !== (logTarget.value || '')) return void applyPath()
  if (!workspaceStore.currentPath || loading.value) return
  if (filterReloadTimer !== undefined) {
    window.clearTimeout(filterReloadTimer)
    filterReloadTimer = undefined
  }
  void reloadLogs(true, true)
}

function openFileDiff(row: SvnLogEntry) {
  if (!fileTimeline.value || loading.value || exporting.value) return
  clearDiffSession()
  void router.push({ name: 'diff', query: { path: logTarget.value, revision: String(row.revision) } })
}
const checked = ref(new Map<Revision, string>())
const selection = computed(() => {
  if (branch.value && mergeBar.value) return new Set<Revision>(mergeBar.value.selected)
  return new Set(checked.value.keys())
})
const comparing = ref(false)
let comparison: AbortController | undefined
watch([selection, logTarget, () => workspaceStore.currentPath, () => route.name], () => comparison?.abort())
const anchor = ref<Revision>()
const offPage = computed(() => selection.value.size - logs.value.filter(row => selection.value.has(row.revision)).length)
watch(logs, () => { anchor.value = undefined })

function clearSelection() {
  anchor.value = undefined
  checked.value.clear()
  mergeBar.value?.clearSelection()
}

function toggleRevision(row: SvnLogEntry, range: boolean) {
  const rows: SvnLogEntry[] = logTable.value?.store.states.data.value ?? logs.value
  const start = rows.findIndex(item => item.revision === anchor.value)
  const end = rows.findIndex(item => item.revision === row.revision)
  const select = !selection.value.has(row.revision)
  let targets = [row]
  if (range && start >= 0 && end >= 0) {
    targets = rows.slice(Math.min(start, end), Math.max(start, end) + 1)
  } else {
    anchor.value = row.revision
  }
  if (branch.value) {
    mergeBar.value?.selectRevisions(targets.map(item => Number(item.revision)), select)
    return
  }
  for (const item of targets) {
    if (select) checked.value.set(item.revision, item.date)
    else checked.value.delete(item.revision)
  }
}

async function compareSelected() {
  const workspace = workspaceStore.currentPath
  const scope = logTarget.value
  if (!workspace || selection.value.size !== 2 || comparing.value) return
  const pair = [...selection.value]
  pair.sort((a, b) => {
    if (typeof a === 'number' && typeof b === 'number') return a - b
    return Date.parse(checked.value.get(a) || '') - Date.parse(checked.value.get(b) || '')
  })
  const [oldRev, newRev] = pair
  comparing.value = true
  comparison = new AbortController()
  try {
    const entries = await svnComparisonPaths(workspace, scope || '.', oldRev, newRev, comparison.signal)
    if (comparison.signal.aborted) return
    if (route.name !== 'log' || workspace !== workspaceStore.currentPath || scope !== logTarget.value
      || selection.value.size !== 2 || !pair.every(revision => selection.value.has(revision))) return
    if (!entries.length) return ElMessage.info(t('diff.noDiff'))
    const files = entries.map(entry => entry.target)
    saveDiffSession({ source: 'log', files, entries, scope: scope || '.' })
    await router.push({ name: 'diff', query: { path: files[0], oldRev: String(oldRev), newRev: String(newRev) } })
  } catch (error) {
    if (!comparison.signal.aborted) ElMessage.error(String(error))
  } finally {
    comparison = undefined
    comparing.value = false
  }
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
    await exportTask.run(options => svnExportRevision(workspace, log.revision, destination, options))
    ElMessage.success(t('properties.exported', { path: destination }))
  } catch (error) {
    if (operationCancelled(error)) ElMessage.info(t('svnProgress.cancelled'))
    else ElMessage.error(String(error))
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
    saveDiffSession({ source: 'log', files })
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


  saveDiffSession({
    source: 'log',
    files: allFiles.map(f => f.query),
    displayNames: allFiles.map(f => f.display),
  })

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

function compactDate(value: string) {
  const date = new Date(value)
  if (Number.isNaN(date.getTime())) return value
  const pad = (n: number) => String(n).padStart(2, '0')
  return [date.getFullYear(), pad(date.getMonth() + 1), pad(date.getDate())].join('-')
    + ' ' + pad(date.getHours()) + ':' + pad(date.getMinutes())
}

const formatDate = (dateStr: string): string => {
  if (!dateStr) return ''
  const date = new Date(dateStr)
  return date.toLocaleString(locale.value)
}

const projectLogStates = new Map<string, { filters: ReturnType<typeof getDefaultFilters>; logs: SvnLogEntry[]; page: number; cursors: (Revision | undefined)[]; more: boolean; scroll: number }>()
let restoringProjectFilters = false
watch(
  [computed<string | null | undefined>(previous => route.name === 'log' ? workspaceStore.currentPath : previous), logTarget],
  ([path, target], [oldPath, oldTarget]) => {
    checked.value.clear()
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
  comparison?.abort()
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
.branch-log .timeline-scope { padding:8px 14px; background:var(--el-bg-color); border-bottom:1px solid var(--workbench-border); }
.branch-log .log-table { font-variant-numeric:tabular-nums; }
.branch-log .log-table :deep(.cell) { padding-inline:6px; }
.branch-log .message-line {
  /* Element Plus overlays its vertical scrollbar on the last cell. */
  display:grid;
  grid-template-columns:minmax(0, 1fr) 92px;
  align-items:center;
  gap:8px;
  padding-inline-end:12px;
}
.path-count { text-align:center; font-variant-numeric:tabular-nums; }
.branch-log :deep(td) .path-count { color:var(--commit-muted); }
.path-count .count-icon { display:none; }
@container (max-width: 700px) {
  .branch-log .message-line { grid-template-columns:minmax(0, 1fr) 40px; gap:4px; }
  .count-label { display:none; }
  .path-count .count-icon { display:inline-flex; vertical-align:middle; }
}
.branch-log .log-table :deep(.el-table__row:has(.revision-check:checked) > td) { background:var(--workbench-selected); }
.branch-revision { color:var(--commit-accent); font-weight:600; }
.merge-state { display:inline-flex; vertical-align:middle; align-items:center; }
/* Reserve the clear-selection control's height even when no revisions are checked. */
.selection-placeholder { visibility: hidden; }
.revision-check { width:14px; height:14px; vertical-align:middle; cursor:pointer; accent-color:var(--el-color-primary); }
.selection-count { color:var(--el-color-primary); white-space:nowrap; }
.detail-link { max-width:100%; min-width:0; padding:0; border:0; background:none; color:inherit; font:inherit; text-align:left; cursor:pointer; }
.detail-link:hover, .detail-link:hover :deep(.el-tag__content) { text-decoration:underline; }
.checking { color:var(--commit-muted); }
.branch-log .date-cell { color:var(--commit-muted); }
.log-content:not(.branch-log) .timeline-scope { flex-wrap: wrap; }
.timeline-scope > .el-input { flex: 1 1 150px; min-width: 0; width: auto; }
.timeline-scope > .el-button { flex: none; margin-left: 0; }
.browse-file {
  display: inline-grid;
  place-items: center;
  flex: none;
  width: 24px;
  height: 24px;
  margin-right: -4px;
  border: 0;
  border-radius: 4px;
  background: transparent;
  color: var(--commit-muted);
  font-size: 15px;
  cursor: pointer;
  pointer-events: auto;
}
.browse-file:hover, .browse-file:focus-visible {
  background: var(--workbench-hover);
  color: var(--commit-accent);
}
.browse-file .el-icon { margin: 0; }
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

:global(.el-dialog.log-dialog:not(.is-fullscreen)) {
  max-height: 80vh;
  border-radius: var(--app-radius-md);
}

:global(.log-dialog .el-dialog__header.show-close),
:global(.log-dialog .el-dialog__header) {
  padding: 14px 52px 12px 20px;
}

:global(.log-dialog .el-dialog__body) {
  padding: 0 20px 12px;
}

:global(.log-dialog .el-dialog__footer) {
  padding: 10px 20px;
}

.log-detail-actions,
.detail-title,
.detail-meta {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 4px 12px;
}

.log-detail-actions {
  justify-content: space-between;
}

.log-detail-actions .svn-operation-progress {
  flex: 1;
  padding: 0;
  border: 0;
  text-align: start;
}

.detail-title {
  margin: 0;
  font-size: var(--app-font-size-title);
  font-weight: 600;
}

.detail-title span {
  color: var(--el-color-primary);
  font: 500 14px var(--app-font-family-mono);
}

.detail-meta {
  margin-top: 4px;
  color: var(--el-text-color-regular);
  font-size: var(--app-font-size-label);
  font-variant-numeric: tabular-nums;
  overflow-wrap: anywhere;
}

.detail-meta time {
  color: var(--el-text-color-secondary);
}

.detail-message {
  margin: 14px 0 18px;
  white-space: pre-wrap;
  overflow-wrap: anywhere;
  color: var(--el-text-color-primary);
  line-height: 1.55;
}

.detail-files-title {
  margin: 0 0 8px;
  font-size: var(--app-font-size-body);
  font-weight: 600;
}

.detail-files-title span,
.detail-directory {
  color: var(--el-text-color-secondary);
  font-weight: 400;
}

.detail-files {
  width: 100%;
  table-layout: fixed;
  border-spacing: 0;
  font-size: var(--app-font-size-label);
  text-align: left;
}

.detail-files th,
.detail-files td {
  height: 34px;
  padding: 2px 6px;
  border-bottom: 1px solid var(--el-border-color-lighter);
}

.detail-files th {
  position: sticky;
  top: 0;
  z-index: 1;
  height: 28px;
  background: var(--el-fill-color-light);
  font-weight: 500;
}

.detail-files :is(th, td):not(:nth-child(2)) {
  width: 84px;
  text-align: center;
}

.detail-files tbody tr:is(:hover, :focus-within) {
  background: var(--el-fill-color-lighter);
}

.detail-path {
  display: flex;
  font-family: var(--app-font-family-mono);
  color: var(--el-text-color-primary);
}

.detail-path > span {
  direction: rtl;
  text-align: left;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}

.detail-name {
  flex-shrink: 0;
  max-width: 100%;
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
