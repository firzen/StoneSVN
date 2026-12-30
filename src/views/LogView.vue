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

      <div v-else ref="timeline" class="log-content" :class="{ 'branch-log': branch, stacked }">
        <div class="timeline-scope" :class="{ 'has-target': logTarget && !branch }">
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
            <BlameButton v-if="fileTimeline && logTarget && workspaceStore.repositoryKind === 'svn'" :file="logTarget" />
            <el-button v-if="logTarget" size="small" @click="clearTarget">{{ $t('log.wholeProject') }}</el-button>
          </template>
          <el-button size="small" :loading="comparing" :disabled="selection.size !== 2 || loading || workspaceStore.operationBusy"
            :aria-label="t('log.compareSelected')" :title="t('log.compareSelected')" @click="compareSelected">
            {{ stacked ? t('common.diff') : t('log.compareSelected') }}
          </el-button>
        </div>
        <div class="log-filters" :class="{ compact: compactFilters }">
          <el-select
            v-show="!compactFilters || moreFilters"
            v-model="filters.author"
            :aria-label="$t('log.searchAuthor')"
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
            :aria-label="$t('log.searchKeyword')"
            @keyup.enter="queryLogs"
            :placeholder="$t('log.searchKeyword')"
            clearable
            size="small"
          />
          <div v-show="!compactFilters || moreFilters" class="date-field">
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
          </div>
          <div class="filter-actions">
            <el-button v-if="compactFilters" size="small" :aria-expanded="moreFilters" :type="extraCount ? 'primary' : 'default'"
              plain @click="moreFilters = !moreFilters">{{ $t('log.moreFilters') }}{{ extraCount ? ' (' + extraCount + ')' : '' }}</el-button>
            <el-button type="primary" size="small" :loading="loading" @click="queryLogs">
              <el-icon v-if="!loading"><Search /></el-icon><span>{{ $t('log.query') }}</span>
            </el-button>
            <el-button size="small" @click="resetFilters">
              <el-icon><RefreshLeft /></el-icon><span>{{ $t('common.reset') }}</span>
            </el-button>
          </div>
        </div>

        <el-table
          ref="logTable"
          height="100%"
          @scroll="recordScroll"
          :data="logs"
          v-loading="loading && !logs.length"
          :element-loading-text="$t('log.querying')"
          style="width: 100%"
          @row-dblclick="showDetails"
          @row-click="clickRevision"
          @row-contextmenu="openRevisionMenu"
          :row-class-name="revisionRowClass"
          row-key="revision"
          :stripe="!branch"
          highlight-current-row
          class="log-table"
        >
          <el-table-column width="36" align="center">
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
          <el-table-column v-if="branch && !stacked" width="104" align="center" :label="t('merge.status')">
            <template #default="{ row }">
              <span class="merge-state">
                <el-tag v-if="mergeBar?.merged.has(row.revision)" type="success" size="small">{{ t('merge.merged') }}</el-tag>
                <span v-else-if="mergeBar?.eligible.has(row.revision)" :title="t('merge.eligible')">✓</span>
                <span v-else-if="mergeBar?.checking" class="checking" :aria-label="t('common.loading')">…</span>
                <span v-else>—</span>
              </span>
            </template>
          </el-table-column>
          <el-table-column prop="revision" :label="$t('log.revision')" :width="stacked ? 96 : spacious ? 116 : 102" sortable align="center" label-class-name="revision-header">
            <template #default="{ row }">
              <button class="detail-link revision-link" type="button" :title="String(row.revision)" @click.stop="clickDetails(row, $event)" @dblclick.stop>
                {{ !spacious && typeof row.revision === 'string' ? row.revision.slice(0, 8) : revisionText(row.revision) }}
              </button>
              <div v-if="branch && stacked" class="merge-label">
                <span v-if="mergeBar?.merged.has(row.revision)">{{ t('merge.merged') }}</span>
                <span v-else-if="mergeBar?.eligible.has(row.revision)" :title="t('merge.eligible')">✓</span>
                <span v-else>{{ mergeBar?.checking ? '…' : '—' }}</span>
              </div>
            </template>
          </el-table-column>
          <el-table-column v-if="!stacked" prop="author" :label="$t('log.author')" :width="spacious ? 160 : 108">
            <template #default="{ row }">
              <div class="author-cell">
                <el-icon v-if="spacious"><User /></el-icon>
                <span :title="row.author">{{ row.author }}</span>
              </div>
            </template>
          </el-table-column>
          <el-table-column prop="date" :label="$t('log.date')" :width="stacked ? 100 : spacious ? 204 : 144" sortable>
            <template #default="{ row }">
              <div class="date-cell">
                <el-icon v-if="spacious"><Calendar /></el-icon>
                <time :datetime="row.date" :title="formatDate(row.date)">{{ spacious ? formatDate(row.date) : compactDate(row.date) }}</time>
              </div>
            </template>
          </el-table-column>
          <el-table-column prop="message" :label="$t('log.commitMessage')" min-width="100">
            <template #default="{ row }">
              <button type="button" class="message-text detail-link" :title="row.message"
                @click.stop="clickDetails(row, $event)" @dblclick.stop>{{ row.message || '—' }}</button>
              <div v-if="stacked" class="row-author" :title="row.author">{{ row.author || '—' }}</div>
            </template>
          </el-table-column>
          <el-table-column :width="fileTimeline ? 76 : spacious ? 120 : 56" align="center" class-name="changed-files-column">
            <template #header>
              <span v-if="fileTimeline">{{ t('common.diff') }}</span>
              <span v-else-if="spacious">{{ t('log.changedFiles') }}</span>
              <el-icon v-else :title="t('log.changedFiles')" :aria-label="t('log.changedFiles')"><Document /></el-icon>
            </template>
            <template #default="{ row }">
              <el-button v-if="fileTimeline" size="small" text @click.stop="openFileDiff(row)" @dblclick.stop>{{ $t('common.diff') }}</el-button>
              <span v-else class="path-count" :title="t('log.changedFiles')">{{ row.changed_paths?.length || 0 }}</span>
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
        <el-dropdown v-if="menuTarget" ref="revisionMenu" virtual-triggering :virtual-ref="menuAnchor" trigger="contextmenu"
          placement="bottom-start" popper-class="app-context-menu" :show-arrow="false" @visible-change="menuVisibility" @command="menuCommand">
          <template #dropdown><el-dropdown-menu>
            <el-dropdown-item command="diff" :disabled="selection.size !== 2 || loading || comparing || workspaceStore.operationBusy">{{ t('common.diff') }}</el-dropdown-item>
          </el-dropdown-menu></template>
        </el-dropdown>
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
          <el-button v-if="loading" text size="small" @click="cancelLogQuery">{{ $t('common.cancel') }}</el-button>
          <el-button v-if="hasMore" text size="small" class="load-more" :disabled="loading" @click="loadMore">
            {{ $t('log.loadMore') }}
          </el-button>
        </div>
      </div>

      <el-dialog
        v-model="dialogVisible"
        width="clamp(600px, 74vw, 1040px)"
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
            <BlameButton v-if="fileTimeline && logTarget && workspaceStore.repositoryKind === 'svn'" :file="logTarget" :revision="selectedLog.revision" @inspect="dialogVisible = false" />
            <span>{{ selectedLog.author || '—' }}</span>
            <time :datetime="selectedLog.date">{{ formatDate(selectedLog.date) }}</time>
          </div>
        </template>
        <div v-if="selectedLog">
          <p class="detail-message">{{ selectedLog.message || '—' }}</p>
          <h3 id="changed-files-title" class="detail-files-title">
            {{ $t('log.changedFiles') }} <span>({{ selectedLog.changed_paths.length }})</span>
          </h3>
          <div v-if="selectedLog.changed_paths.length > detailPageSize" class="detail-pages">
            <el-button size="small" text :disabled="!detailOffset" @click="detailOffset -= detailPageSize">{{ t('update.previousPage') }}</el-button>
            <span aria-live="polite">{{ detailOffset + 1 }}–{{ detailOffset + detailFiles.length }} / {{ selectedLog.changed_paths.length }}</span>
            <el-button size="small" text :disabled="detailOffset + detailPageSize >= selectedLog.changed_paths.length" @click="detailOffset += detailPageSize">{{ t('update.nextPage') }}</el-button>
          </div>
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
import { useRowMenu } from '@/composables/useRowMenu'
import BlameButton from '@/components/BlameButton.vue'
import { saveDiffSession, clearDiffSession } from '@/utils/diffSession'
import SvnOperationProgress from '@/components/SvnOperationProgress.vue'
import { operationCancelled, useSvnOperation } from '@/composables/useSvnOperation'
import TimelineMerge from '@/components/TimelineMerge.vue'
import { revisionText, previousCursor } from '@/utils/revision'
import { computed, nextTick, onActivated, onDeactivated, onUnmounted, reactive, ref, watch } from 'vue'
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
const hasMore = ref(false)
let appendFailed = false
const logTable = ref<TableInstance>()
// The resizable project sidebar changes the available width independently of the window.
const timeline = ref<HTMLElement>()
const timelineWidth = ref(0)
const stacked = computed(() => timelineWidth.value < (branch.value ? 760 : 680))
const spacious = computed(() => timelineWidth.value >= (branch.value ? 1040 : 960))
watch(timeline, (element, _, cleanup) => {
  if (!element) return
  const observer = new ResizeObserver(([entry]) => {
    if (entry.contentRect.width > 0) timelineWidth.value = entry.contentRect.width
  })
  observer.observe(element)
  cleanup(() => observer.disconnect())
}, { flush: 'post' })
let scrollTop = 0
const recordScroll = (position: { scrollTop: number }) => {
  const down = position.scrollTop > scrollTop
  scrollTop = position.scrollTop
  if (down) checkViewport(100)
}
const restoreScroll = (top: number) => {
  scrollTop = top
  logTable.value?.setScrollTop(top)
}
let requestGeneration = 0
let authorRequestGeneration = 0
// Measure the actual scroll area, excluding the table header and filters.
const scrollArea = () => logTable.value?.$el?.querySelector('.el-table__body-wrapper .el-scrollbar__wrap') as HTMLElement | undefined
function checkViewport(threshold = 1) {
  const area = scrollArea()
  if (!area?.clientHeight || appendFailed || route.name !== 'log') return
  if (area.scrollHeight - area.clientHeight - area.scrollTop <= threshold) void loadMore()
}
watch(logTable, (_, __, cleanup) => {
  const area = scrollArea()
  if (!area) return
  const observer = new ResizeObserver(() => checkViewport())
  observer.observe(area)
  cleanup(() => observer.disconnect())
}, { flush: 'post' })
const FILTER_RELOAD_DELAY_MS = 250
let filterReloadTimer: number | undefined
const dialogVisible = ref(false)
const selectedLog = ref<SvnLogEntry | null>(null)
const exporting = ref(false)
const exportTask = useSvnOperation()
const detailPageSize = 100
const detailOffset = ref(0)
const detailPrefix = computed(() => {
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
  return prefix
})
const detailFiles = computed(() => {
  const paths = selectedLog.value?.changed_paths ?? []
  const prefix = detailPrefix.value
  return paths.slice(detailOffset.value, detailOffset.value + detailPageSize).map(row => {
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
const compactFilters = computed(() => timelineWidth.value <= 760)
const moreFilters = ref(false)
const extraCount = computed(() => Number(!!filters.author) + Number(!!(filters.dateFrom || filters.dateTo)))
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

let logRequest: AbortController | undefined
function cancelLogQuery() {
  requestGeneration++
  logRequest?.abort()
  logRequest = undefined
  loading.value = false
  appendFailed = true
  if (filterReloadTimer !== undefined) window.clearTimeout(filterReloadTimer)
  filterReloadTimer = undefined
}

const fetchLogPage = async (startRev?: Revision, refreshCache = false) => {
  const requestedPath = workspaceStore.currentPath
  if (!requestedPath) return
  logRequest?.abort()
  const request = logRequest = new AbortController()
  const generation = ++requestGeneration
  const append = startRev !== undefined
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
    const batch = cached || normalizeLogEntries(await svnLog(requestedPath, limit, startRev, endRev, kw, author, df, dt, target || undefined, { signal: request.signal }))
    if (generation !== requestGeneration || requestedPath !== workspaceStore.currentPath || target !== logTarget.value) return
    if (!cached && !target) setCachedLogPage(requestedPath, limit, batch, startRev, endRev, kw, author, df, dt)
    const rows = batch.slice(0, DEFAULT_LOG_PAGE_SIZE)
    const existing = new Set(logs.value.map(row => row.revision))
    const fresh = rows.filter(row => !existing.has(row.revision))
    hasMore.value = batch.length > DEFAULT_LOG_PAGE_SIZE && fresh.length > 0
    logs.value.push(...fresh)
    appendFailed = false
    await nextTick()
    if (!append && generation === requestGeneration) restoreScroll(0)
  } catch (err) {
    if (generation === requestGeneration) {
      appendFailed = append
      workspaceStore.setError(String(err))
    }
  } finally {
    if (generation === requestGeneration) {
      logRequest = undefined
      loading.value = false
      void nextTick(() => checkViewport())
    }
  }
}

const reloadLogs = async (refreshCache = false, restart = false) => {
  if (!restart && !refreshCache && loading.value) return
  if (refreshCache && workspaceStore.currentPath) clearLogCacheForPath(workspaceStore.currentPath)
  appendFailed = false
  logs.value = []
  hasMore.value = false
  await fetchLogPage(undefined, refreshCache)
}

function loadMore() {
  if (loading.value || !hasMore.value || filterReloadTimer !== undefined || !logs.value.length) return
  return fetchLogPage(previousCursor(logs.value[logs.value.length - 1].revision))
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

function revisionRowClass({ row }: { row: SvnLogEntry }) {
  return selection.value.has(row.revision) ? 'revision-selected' : ''
}
function clickRevision(row: SvnLogEntry, _column: unknown, event: MouseEvent) {
  if (workspaceStore.operationBusy) return
  if (event.metaKey || event.ctrlKey) toggleRevision(row, event.shiftKey)
}
function clickDetails(row: SvnLogEntry, event: MouseEvent) {
  if (event.metaKey || event.ctrlKey) clickRevision(row, undefined, event)
  else showDetails(row)
}
const { menu: revisionMenu, target: menuTarget, anchor: menuAnchor, open: openMenu,
  visibility: menuVisibility, command: menuCommand, clear: clearMenu } = useRowMenu<SvnLogEntry>(action => {
  if (action === 'diff') void compareSelected()
})
function openRevisionMenu(row: SvnLogEntry, _column: unknown, event: MouseEvent) {
  event.preventDefault()
  if (workspaceStore.operationBusy) return
  if (!selection.value.has(row.revision)) {
    clearSelection()
    toggleRevision(row, false)
  }
  void openMenu(event, row)
}
watch([logTarget, () => workspaceStore.currentPath, () => route.name], clearMenu)

async function compareSelected() {
  const workspace = workspaceStore.currentPath
  const scope = logTarget.value
  if (!workspace || selection.value.size !== 2 || comparing.value || loading.value || workspaceStore.operationBusy) return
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
  detailOffset.value = 0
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

const projectLogStates = new Map<string, { filters: ReturnType<typeof getDefaultFilters>; logs: SvnLogEntry[]; more: boolean; scroll: number }>()
let restoringProjectFilters = false
watch(
  [computed<string | null | undefined>(previous => route.name === 'log' ? workspaceStore.currentPath : previous), logTarget],
  ([path, target], [oldPath, oldTarget]) => {
    checked.value.clear()
    pathInput.value = target || ''
    if (oldPath && !oldTarget) projectLogStates.set(oldPath, { filters: { ...filters }, logs: [...logs.value], more: hasMore.value, scroll: scrollTop })
    cancelLogQuery()
    authorRequestGeneration += 1
    dialogVisible.value = false
    selectedLog.value = null
    currentAuthor.value = ''
    const saved = path && !target ? projectLogStates.get(path) : undefined
    restoringProjectFilters = true
    Object.assign(filters, saved?.filters || getDefaultFilters())
    logs.value = saved?.logs || []
    appendFailed = false
    hasMore.value = saved?.more ?? false
    void nextTick(() => {
      restoringProjectFilters = false
      if (workspaceStore.currentPath === path && logTarget.value === target) {
        restoreScroll(saved?.scroll || 0)
        checkViewport()
      }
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

// The cached view must query HEAD again after returning from another page.
let activatedOnce = false
const refresh = () => reloadLogs(true, true)
defineExpose({ refresh })

onActivated(() => {
  if (activatedOnce) void refresh()
  activatedOnce = true
  void nextTick(() => checkViewport())
  const saved = sessionStorage.getItem('orca_log_selection')
  if (saved && !dialogVisible.value) {
    const revision = workspaceStore.repositoryKind === 'git' ? saved : Number(saved)
    if (typeof revision === 'string' || !isNaN(revision)) {
      const log = logs.value.find(l => l.revision === revision)
      if (log) {
        detailOffset.value = 0
        selectedLog.value = log
        dialogVisible.value = true
      }
    }
    sessionStorage.removeItem('orca_log_selection')
  }
  preserveLogSelection = false
})

onDeactivated(cancelLogQuery)
onUnmounted(() => {
  cancelLogQuery()
  comparison?.abort()
  sessionStorage.removeItem('orca_log_selection')
})

</script>

<style scoped>
.detail-pages { display: flex; gap: 8px; align-items: center; justify-content: center; }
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

.timeline-scope, .log-filters {
  display: flex;
  align-items: center;
  gap: 6px;
  padding: 6px 12px;
  background: var(--workbench-toolbar);
}
.timeline-scope { flex-wrap: wrap; padding-bottom: 0; }
.timeline-scope > .el-input { flex: 1 1 160px; min-width: 0; width: auto; }
.timeline-scope > .el-button { flex: none; margin-left: 0; }
.log-filters {
  display: grid;
  grid-template-columns: minmax(110px, 1fr) minmax(130px, 2fr) minmax(236px, 1.4fr) auto;
  border-bottom: 1px solid var(--workbench-border);
}
.log-filters > * { min-width: 0; }
.date-field :deep(.el-date-editor.el-range-editor) { width: 100%; min-width: 0; box-sizing: border-box; }
.date-field :deep(.el-range-input) { min-width: 0; }
.branch-log .timeline-scope {
  display: grid;
  grid-template-columns: minmax(0, 1fr) clamp(294px, 36%, 410px) auto;
  column-gap: 8px;
  row-gap: 4px;
}
.branch-log .timeline-scope > .el-button { grid-column: 3; grid-row: 1; }
@container (max-width: 860px) {
  .branch-log .timeline-scope { grid-template-columns: minmax(0, 1fr) auto; }
  .branch-log .timeline-scope > .el-button { grid-column: 2; grid-row: 2; }
}
.log-table :deep(.el-table__header .el-checkbox) { height: 22px; }
.log-table :deep(th.el-table__cell) { padding-block: 3px; }
.filter-actions { display: flex; gap: 6px; justify-content: flex-end; }
.filter-actions .el-button { margin-left: 0; }
.log-table { font-variant-numeric: tabular-nums; border-radius: 0; overflow: hidden; }
.log-table :deep(.cell) { padding-inline: 8px; white-space: nowrap; }
.log-table :deep(.el-table__row:has(.revision-check:checked) > td) { background: var(--workbench-selected); }
.log-table :deep(.changed-files-column .cell) { padding-inline: 4px 10px; }
.log-table :deep(.changed-files-column .el-icon) { vertical-align: middle; font-size: 15px; }
.log-table :deep(.changed-files-column .el-button) { padding: 0 4px; height: 23px; min-height: 23px; }
.path-count, .row-author, .merge-label { color: var(--commit-muted); }
.merge-state { display: inline-flex; vertical-align: middle; align-items: center; }
.log-table :deep(.revision-selected) { --el-table-tr-bg-color: var(--el-color-primary-light-9); }
.selection-placeholder { visibility: hidden; }
.revision-check { width:14px; height:14px; vertical-align:middle; cursor:pointer; accent-color:var(--el-color-primary); }
.selection-count { color:var(--el-color-primary); white-space:nowrap; }
.detail-link { max-width:100%; min-width:0; padding:0; border:0; background:none; color:inherit; font:inherit; text-align:left; cursor:pointer; }
.detail-link:hover, .detail-link:hover :deep(.el-tag__content) { text-decoration:underline; }
.checking { color:var(--commit-muted); }
.log-table .revision-link {
  display: block;
  margin: auto;
  color: var(--commit-accent);
  font: 600 12px/20px var(--app-font-family-mono);
}
.revision-link, .row-author, .merge-label, .date-cell time {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.stacked .log-table :deep(.cell) { padding-inline: 5px; line-height: 18px; }
.stacked .date-cell time { white-space: normal; }
.stacked .date-cell { line-height: 18px; }
.stacked .row-author, .merge-label { font-size: 11px; line-height: 17px; }
.stacked .message-text { font-weight: 500; }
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

.date-field :deep(.el-range-input) {
  color: var(--el-text-color-primary);
}

.date-field :deep(.el-range-input::placeholder) {
  color: var(--el-text-color-placeholder);
}

.date-field :deep(.el-range-separator),
.date-field :deep(.el-range__icon),
.date-field :deep(.el-range__close-icon) {
  color: var(--el-text-color-secondary);
}

.log-query-state {
  display: flex;
  flex: 1 1 0;
  align-items: center;
  min-width: 0;
  flex-wrap: wrap;
  gap: var(--app-spacing-sm);

  color: var(--el-text-color-secondary);
  font-size: var(--app-font-size-sm);
}

.log-target {
  max-width: min(20cqw, 360px);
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

.log-pagination {
  padding: 5px 12px;
  border-top: 1px solid var(--workbench-border);
  font-variant-numeric: tabular-nums;
  display: flex;
  justify-content: space-between;
  align-items: center;
  flex-wrap: wrap;
  gap: 6px;
}

.load-more { margin-left: auto; }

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
  width: 100%;
  display: block;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

:global(.el-dialog.log-dialog:not(.is-fullscreen)) {
  max-height: min(80vh, calc(100vh - var(--el-dialog-margin-top, 15vh) - 16px));
}

:global(.log-dialog .el-dialog__header.show-close),
:global(.log-dialog .el-dialog__header) {
  padding: 10px 48px 10px 16px;
}

:global(.log-dialog .el-dialog__body) {
  padding: 12px 16px;
}

:global(.log-dialog .el-dialog__footer) {
  padding: 10px 16px;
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
  margin: 0 0 14px;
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

@container (max-width: 760px) {
  .timeline-scope, .log-filters, .log-pagination { padding-inline: 8px; }
  .log-filters.compact { grid-template-columns: minmax(0, 1fr) auto; }
  .log-filters.compact > .el-input { grid-area: 1 / 1; }
  .log-filters.compact .filter-actions { grid-area: 1 / 2; }
  .log-filters.compact .date-field { grid-area: 2 / 2; min-width: 220px; }
  .log-filters.compact .author-select { grid-area: 2 / 1; }
  .log-target { display: none; }
  .log-query-state { gap: 2px 6px; }
}
@container (max-width: 490px) {
  .timeline-scope.has-target > .el-input { flex-basis: 100%; order: -1; }
  .timeline-scope > .el-button:last-child { margin-left: auto; }
  .filter-actions .el-button { padding-inline: 7px; }
  .log-pagination { gap: 4px; }
  .timeline-scope > .el-button { padding-inline: 7px; }
  .log-table :deep(.el-table__header .cell) { font-size: 11px; }
  .log-table :deep(.el-table__header .caret-wrapper) { margin-left: 1px; }
  .log-table :deep(.changed-files-column .cell) { padding-inline: 2px 6px; }
}
@media (max-height: 680px) {
  .timeline-scope, .log-filters { row-gap: 4px; padding-top: 4px; }
  .log-filters, .log-pagination { padding-bottom: 4px; }
  .log-pagination { padding-top: 4px; }
  .detail-message { margin-bottom: 8px; }
}
</style>
