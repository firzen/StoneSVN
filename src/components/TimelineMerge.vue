<template>
  <div class="merge-tools" :class="{ active: source }">
    <el-button v-if="!source" size="small" class="branch-picker" aria-haspopup="dialog"
      :title="t('merge.branch')" :disabled="busy" @click="openPicker">
      <el-icon><GitBranch /></el-icon><span>{{ t('merge.branchButton') }}</span>
    </el-button>
    <template v-else>
      <div class="direction">
        <el-button class="icon-action" text :disabled="busy" :title="t('common.back')" :aria-label="t('common.back')" @click="changeBranch('')">
          <el-icon><ArrowLeft /></el-icon>
        </el-button>
        <button class="source" :title="source" :aria-label="t('merge.branch') + ' · ' + source" :disabled="busy" @click="openPicker">
          <el-icon><GitBranch /></el-icon><span>{{ branchName(source) }}</span><el-icon><ArrowDown /></el-icon>
        </button>
        <span class="direction-arrow">→</span>
        <span class="destination" :title="t('merge.target') + ' · ' + target">{{ branchName(target) }}</span>
        <el-button class="icon-action" text :disabled="busy || reading" :aria-busy="reading"
          :title="t('common.refresh')" :aria-label="t('common.refresh')" @click="loadPlan">
          <el-icon :class="{ 'refresh-pending': reading }"><Refresh /></el-icon>
        </el-button>
      </div>
      <div class="merge-actions">
        <el-input v-model="input" clearable size="small" :disabled="busy" :placeholder="t('merge.revisions')"
          :aria-label="t('merge.revisions')" :aria-invalid="!!problem" />
        <el-button size="small" type="primary" :disabled="busy || !selected.size || !!problem" @click="previewSelected">
          {{ t('merge.selected', { count: selected.size }) }}
        </el-button>
        <el-dropdown trigger="click" :disabled="busy || !eligible.size" @command="previewMenuAction">
          <el-button class="more-action" text :disabled="busy || !eligible.size"
            :title="t('merge.more')" :aria-label="t('merge.more')">
            <el-icon><MoreFilled /></el-icon>
          </el-button>
          <template #dropdown>
            <el-dropdown-menu>
              <el-dropdown-item command="all">{{ t('merge.all', { count: eligible.size }) }}</el-dropdown-item>
            </el-dropdown-menu>
          </template>
        </el-dropdown>
      </div>
      <span v-if="error || problem || historyError" role="alert" class="warning">{{ error || problem || historyError }}</span>
    </template>
    <el-dialog v-model="picker" append-to-body :title="t('merge.branch')" width="min(560px, 94vw)">
      <p>{{ t('merge.target') }} · {{ target }}</p>
      <div class="location">
        <el-input v-model="address" placeholder="^/branches/feature" @keyup.enter="browse(address)" />
        <el-button :loading="listing" @click="browse(address)">{{ t('common.browse') }}</el-button>
      </div>
      <div v-if="recent.length" class="recent">
        <small>{{ t('merge.recent') }}</small>
        <el-button v-for="entry in recent" :key="entry" text size="small" @click="changeBranch(entry)">{{ entry }}</el-button>
      </div>
      <div class="directories">
        <button v-if="folder !== '^/'" @click="browse(folder.slice(0, folder.lastIndexOf('/')) || '^/')">..</button>
        <button v-for="name in directories" :key="name" @click="browse(folder.replace(/\/$/, '') + '/' + name)">▸　{{ name }}</button>
      </div>
      <p v-if="pickerError" class="warning">{{ pickerError }}</p>
      <template #footer>
        <el-button @click="picker = false">{{ t('common.cancel') }}</el-button>
        <el-button type="primary" :disabled="!normalized || normalized === '^/' || listing" @click="changeBranch(normalized)">{{ t('menu.log') }}</el-button>
      </template>
    </el-dialog>
    <Teleport to="body">
      <div v-if="menu" class="menu-layer" @click="menu = null" @contextmenu.prevent="menu = null" @keydown.esc="menu = null">
        <button ref="menuButton" :style="{ left: menu.x + 'px', top: menu.y + 'px' }" @click="preview([menu.revision])">
          {{ t('merge.run') }} r{{ menu.revision }} → {{ target }}…
        </button>
      </div>
    </Teleport>
    <el-dialog v-model="dialog" append-to-body :title="t(done ? 'merge.result' : 'merge.preview')" width="min(680px, 94vw)"
      :close-on-click-modal="false" :close-on-press-escape="!running" :show-close="!running">
      <b>{{ source }} → {{ target }}</b>
      <p v-if="allRevisions && !done && !failure" class="all-scope">{{ t('merge.allScope', { count: revisionCount }) }}</p>
      <p v-if="affectedCount">{{ t('merge.affected', { count: affectedCount }) }}</p>
      <details v-if="allRevisions">
        <summary>{{ t('log.revision') }}</summary>
        <p>{{ summary }}</p>
      </details>
      <p v-else>{{ t('log.revision') }} · {{ summary }}</p>
      <div v-if="notifications.length" class="notifications">
        <div v-for="(row, index) in notifications" :key="index">
          <el-tag :type="row.action === 'conflict' ? 'danger' : 'info'" size="small">{{ t('svnProgress.' + row.action) }}</el-tag>
          <code>{{ row.path }}</code>
        </div>
      </div>
      <details v-if="notifications.length" :open="hasDiagnostics">
        <summary>{{ t('svnProgress.title') }}</summary>
        <pre>{{ output }}</pre>
      </details>
      <pre v-else-if="running || output" v-loading="running">{{ output }}</pre>
      <p v-if="failure" class="warning">{{ failure }}</p>
      <template v-if="missing.length">
        <details>
          <summary>{{ t('merge.missing', { count: missing.length }) }} · {{ missing[0] }}</summary>
          <pre>{{ missing.join('\n') }}</pre>
        </details>
        <p>{{ t(sourceLog.length ? 'merge.sourceOnly' : 'merge.noLog') }}</p>
        <div v-if="sourceLog.length" class="notifications">
          <section v-for="entry in sourceLog" :key="entry.revision">
            <b>r{{ entry.revision }} · {{ entry.message }}</b>
            <div v-for="change in entry.changed_paths" :key="change.path">
              <code>{{ change.action }}　{{ change.path }}</code>
            </div>
          </section>
        </div>
      </template>
      <p v-else>{{ t('merge.local') }}</p>
      <template #footer>
        <div v-if="needsConfirmation" class="conflict-warning">
          <strong role="alert">{{ t('merge.conflictWarning') }}</strong>
          <el-checkbox v-model="confirmed">{{ t('merge.confirmConflict') }}</el-checkbox>
        </div>
        <el-button :disabled="running" @click="dialog = false">{{ t('common.close') }}</el-button>
        <el-button v-if="!done && !failure" :type="needsConfirmation ? 'danger' : 'primary'"
          :loading="running" :disabled="!output.trim() || (needsConfirmation && !confirmed)" @click="execute">
          {{ allRevisions ? t('merge.runAll', { count: revisionCount }) : t('merge.run') }}
        </el-button>
        <template v-if="done && !running">
          <el-button @click="go('workspace')">{{ t('menu.workspace') }}</el-button>
          <el-button v-if="conflict" type="primary" @click="go('diff')">{{ t('update.viewConflicts') }}</el-button>
          <el-button v-else-if="!failure" type="primary" @click="go('commit')">{{ t('menu.commit') }}</el-button>
        </template>
      </template>
    </el-dialog>
  </div>
</template>

<script setup lang="ts">
import { computed, ref, onMounted, nextTick, watch, shallowRef } from 'vue'
import { GitBranch, MoreFilled } from '@/components/icons/materialIcons'
import { useRouter } from 'vue-router'
import { useI18n } from 'vue-i18n'
import { mergeDirectories, mergePlan, mergedHistory, svnMerge, type MergePlan } from '@/api/svn'
import { useWorkspaceStore } from '@/stores/workspace'
import { useWorkspace } from '@/composables/useWorkspace'
import { formatRevisions, parseRevisions, mergeNotifications, cachedMergePlan, rememberMergePlan } from '@/utils/merge'
import type { SvnInfo, SvnLogEntry } from '@/types'

const props = defineProps<{ workspace: string; source: string; info: SvnInfo; rows: SvnLogEntry[] }>()
const { t } = useI18n()
const router = useRouter()
const store = useWorkspaceStore()
const { refreshStatusAfterMutation } = useWorkspace()
const target = computed(() => '^' + ((plan.value?.target || props.info.url).slice(props.info.repository_root.length) || '/'))
const recentKey = 'stonesvn-merge-recent:' + props.info.repository_root
const recent = ref<string[]>([])
try {
  const values = JSON.parse(localStorage.getItem(recentKey) || '[]')
  if (Array.isArray(values)) recent.value = values.filter(v => typeof v === 'string' && v.startsWith('^/')).slice(0, 5)
} catch { /* History is optional. */ }
const picker = ref(false), listing = ref(false), pickerError = ref('')
const address = ref(''), folder = ref('^/'), directories = ref<string[]>([])
function relative(value: string) {
  const root = props.info.repository_root + '/'
  return value.startsWith(root) ? '^/' + value.slice(root.length) : value
}
const normalized = computed(() => relative(address.value.trim()).replace(/^\^$/, '^/').replace(/(.{3,})\/$/, '$1'))
function openPicker() {
  picker.value = true
  void browse(props.source || '^/')
}
let request = 0
async function browse(value: string) {
  const id = ++request
  address.value = value
  const path = normalized.value
  listing.value = true
  pickerError.value = ''
  try {
    const names = await mergeDirectories(props.workspace, path)
    if (request === id) { folder.value = path; directories.value = names }
  } catch (e) { if (id === request) pickerError.value = String(e) }
  finally { if (id === request) listing.value = false }
}
function changeBranch(source: string) {
  picker.value = false
  void router.push({ name: 'log', query: source && source !== target.value ? { branch: source, workspace: props.workspace } : {} })
}

const reading = ref(false), running = ref(false), error = ref('')
const busy = computed(() => running.value || store.operationBusy)
const cacheKey = JSON.stringify([props.workspace, props.info.url, props.info.revision, props.source])
const cached = cachedMergePlan(cacheKey)
const plan = shallowRef<MergePlan | undefined>(cached)
const eligible = computed(() => new Set(plan.value?.eligible))
const merged = shallowRef(new Set<number>())
const historyLoading = ref(false)
const historyError = ref('')
// A page consisting entirely of eligible revisions needs no second query.
const needsHistory = computed(() => !!plan.value && plan.value !== cached && props.rows.some(row =>
  typeof row.revision === 'number' && !eligible.value.has(row.revision)))
let historyPlan: MergePlan | undefined
watch([plan, needsHistory], async ([current, needed], [previous]) => {
  if (current !== previous) {
    merged.value = new Set()
    historyLoading.value = false
    historyError.value = ''
  }
  if (!current || !needed || historyPlan === current) return
  historyPlan = current
  historyLoading.value = true
  try {
    const revisions = await mergedHistory(props.workspace, props.source, current.head)
    if (plan.value === current) merged.value = new Set(revisions)
  } catch (e) {
    if (plan.value === current) historyError.value = String(e)
  } finally {
    if (plan.value === current) historyLoading.value = false
  }
}, { immediate: true })
function branchName(path: string) {
  const short = path.replace(/^\^\/branches\//, '')
  return short === 'trunk' ? path : short.replace(/^\^\/trunk$/, 'trunk')
}
const input = ref('')
const parsed = computed(() => parseRevisions(input.value))
const selected = computed(() => new Set(parsed.value?.filter(r => eligible.value.has(r))))
const problem = computed(() => !plan.value ? '' : !parsed.value ? t('merge.range')
  : parsed.value.filter(r => !eligible.value.has(r)).length
    ? t('merge.unavailable', { revisions: formatRevisions(parsed.value.filter(r => !eligible.value.has(r))) }) : '')
function toggle(revision: number) {
  const next = new Set(parsed.value ?? [])
  if (!next.delete(revision)) next.add(revision)
  input.value = formatRevisions([...next].sort((a, b) => a - b))
}
const menu = ref<{ revision: number; x: number; y: number } | null>(null)
const menuButton = ref<HTMLButtonElement>()
function openMenu(revision: number, event: MouseEvent) {
  if (!eligible.value.has(revision) || busy.value) return
  event.preventDefault()
  menu.value = { revision, x: Math.min(event.clientX, window.innerWidth - 260), y: Math.min(event.clientY, window.innerHeight - 48) }
  void nextTick(() => menuButton.value?.focus())
}
const checking = computed(() => reading.value || historyLoading.value)
defineExpose({ eligible, merged, selected, toggle, openMenu, checking })
function reason(e: unknown) {
  const key = String(e).match(/MERGE_(DIRTY|STALE|SOURCE|RANGE)/)?.[1]
  return key ? t('merge.' + key.toLowerCase()) : String(e)
}
let requestPlan = 0
async function loadPlan() {
  const id = ++requestPlan
  error.value = ''
  reading.value = true
  try {
    const fresh = await mergePlan(props.workspace, props.source)
    if (id !== requestPlan) return
    plan.value = fresh
    rememberMergePlan(cacheKey, fresh)
    recent.value = [props.source, ...recent.value.filter(path => path !== props.source)].slice(0, 5)
    try { localStorage.setItem(recentKey, JSON.stringify(recent.value)) } catch { /* Optional history. */ }
  }
  catch (e) {
    if (id !== requestPlan) return
    rememberMergePlan(cacheKey)
    plan.value = undefined
    error.value = reason(e)
  }
  finally { if (id === requestPlan) reading.value = false }
}
onMounted(() => { if (props.source) void loadPlan() })

const dialog = ref(false), done = ref(false), output = ref(''), failure = ref(''), summary = ref('')
const missing = ref<string[]>([])
const sourceLog = ref<SvnLogEntry[]>([])
const notifications = computed(() => mergeNotifications(output.value))
const allRevisions = ref(false), revisionCount = ref(0), confirmed = ref(false)
const affectedCount = computed(() => new Set(notifications.value.map(row => row.path)).size)
const needsConfirmation = computed(() => !done.value && !failure.value && (
  notifications.value.some(row => row.action === 'conflict')
  || /^\s*(?:Text|Property|Tree) conflicts:\s*[1-9]/im.test(output.value)
))
const hasDiagnostics = computed(() => output.value.split(/\r?\n/).some(line =>
  line.trim() && !line.startsWith('---') && !mergeNotifications(line).length))
const conflict = computed(() => store.statusList.find(s => s.status_code === 'conflicted' || s.prop_status === 'conflicted' || s.tree_conflicted))
let review: { plan: MergePlan; revisions: number[] | null } | undefined
function previewMenuAction(command: string) {
  if (command === 'all' && eligible.value.size) return preview(null)
}
function previewSelected() {
  if (problem.value || !selected.value.size) return
  return preview([...selected.value])
}
async function preview(revisions: number[] | null) {
  if (busy.value || !plan.value) return
  // A background refresh must not replace the plan returned by this preview.
  requestPlan++
  reading.value = false
  review = undefined
  confirmed.value = false
  allRevisions.value = revisions === null
  revisionCount.value = (revisions ?? plan.value.eligible).length
  missing.value = []
  sourceLog.value = []
  summary.value = formatRevisions(revisions ?? plan.value.eligible)
  done.value = false
  dialog.value = running.value = true
  failure.value = output.value = ''
  try {
    const result = await svnMerge(props.workspace, plan.value, revisions, true)
    plan.value = result.plan
    rememberMergePlan(cacheKey, result.plan)
    revisionCount.value = (revisions ?? result.plan.eligible).length
    summary.value = formatRevisions(revisions ?? result.plan.eligible)
    const unavailable = revisions?.filter(r => !eligible.value.has(r))
    if (unavailable?.length) {
      failure.value = t('merge.unavailable', { revisions: formatRevisions(unavailable) })
    } else if (result.missing?.length) {
      missing.value = result.missing
      sourceLog.value = result.source_log
      failure.value = 'E195016 · ' + t('merge.incomplete')
    } else if (!result.output.trim()) {
      failure.value = t('merge.empty')
    } else {
      review = { plan: result.plan, revisions }
      output.value = result.output
    }
  } catch (e) { failure.value = reason(e) }
  finally { running.value = false }
}
async function execute() {
  if (needsConfirmation.value && !confirmed.value) return
  if (!review || busy.value || done.value || failure.value || store.currentPath !== props.workspace) return
  const workspace = props.workspace
  running.value = true
  store.setOperationBusy(true)
  output.value = ''
  try {
    const result = await svnMerge(workspace, review.plan, review.revisions, false)
    output.value = result.output
    input.value = ''
    store.mergeMessages[workspace] = 'Merge r' + summary.value + ' from ' + props.source + ' into ' + target.value
  } catch (e) { failure.value = reason(e) }
  finally {
    try {
      if (!await refreshStatusAfterMutation()) failure.value ||= t('merge.stale')
    } catch (e) {
      failure.value ||= String(e)
    } finally {
      running.value = false
      done.value = true
      store.setOperationBusy(false)
      plan.value = undefined
      rememberMergePlan(cacheKey)
      void loadPlan()
    }
  }
}
function go(name: string) {
  dialog.value = false
  void router.push({ name, query: name === 'diff' ? { path: conflict.value?.path } : name === 'commit' ? { directory: '.' } : {} })
}
</script>

<style scoped>
.recent { display:flex; flex-wrap:wrap; align-items:center; gap:4px; padding-top:10px; overflow:auto }
.menu-layer { position:fixed; inset:0; z-index:3000 }
.menu-layer button { position:absolute; width:250px; padding:10px; color:var(--el-text-color-primary); background:var(--el-bg-color-overlay); border:1px solid var(--el-border-color); border-radius:6px; box-shadow:var(--el-box-shadow-light); white-space:nowrap; overflow:hidden; text-overflow:ellipsis; cursor:pointer }
.merge-tools, .location, .direction, .merge-actions {
  display:flex;
  align-items:center;
  gap:8px;
  min-width:0;
}
.merge-tools:not(.active) { flex:0 0 auto; }
.merge-tools:not(.active)::after { content:''; height:16px; border-right:1px solid var(--workbench-border); }
.branch-picker .el-icon { font-size:15px; }
.merge-tools.active {
  flex:1;
  display:grid;
  grid-template-columns:minmax(0, 1fr) clamp(294px, 41%, 410px);
  column-gap:16px;
}
.direction { gap:6px; }
.direction .icon-action { flex:none; width:28px; padding:0; color:var(--commit-muted); }
.direction .el-icon { flex:none; font-size:15px; }
.direction-arrow { color:var(--commit-muted); font-size:15px; }
.source {
  display:flex;
  align-items:center;
  gap:6px;
  min-width:0;
  height:28px;
  padding:0 6px;
  border:0;
  border-radius:4px;
  background:transparent;
  font:inherit;
  font-weight:600;
  color:var(--commit-accent);
  cursor:pointer;
}
.source:hover, .source:focus-visible { background:var(--workbench-hover); }
.source:disabled { opacity:.6; cursor:default; }
.source .el-icon:last-child { font-size:11px; }
.source span, .destination {
  white-space:nowrap;
  overflow:hidden;
  text-overflow:ellipsis;
  min-width:0;
}
.destination { font-weight:500; color:var(--commit-text); }
.merge-actions .el-input { min-width:0; flex:1; }
.merge-actions > .el-button { min-width:112px; flex:none; }
.merge-actions .more-action { width:28px; padding:0; font-size:17px; }
.all-scope { margin:8px 0; font-weight:600; }
.conflict-warning {
  display:flex;
  flex-direction:column;
  align-items:flex-start;
  text-align:left;
  padding:10px 12px;
  margin-bottom:12px;
  background:var(--el-color-danger-light-9);
  color:var(--el-color-danger);
  border-left:3px solid currentColor;
}
.conflict-warning .el-checkbox { height:auto; margin-top:8px; white-space:normal; }
.merge-tools .el-button { margin:0; }
.merge-actions { font-variant-numeric:tabular-nums; }
.merge-tools > .warning { grid-column:1 / -1; }
@container (max-width: 720px) {
  .merge-tools.active { grid-template-columns:minmax(0,1fr); gap:6px; }
}
@media (prefers-reduced-motion: no-preference) {
  .refresh-pending { animation:refresh-spin 1s linear 250ms infinite; }
  @keyframes refresh-spin { to { transform:rotate(360deg); } }
}
.notifications { max-height:30vh; overflow:auto; margin:12px 0 }
.notifications > div { display:grid; grid-template-columns:110px 1fr; justify-items:start; padding:6px; border-bottom:1px solid var(--el-border-color-lighter) }
code { overflow-wrap:anywhere; min-width:0 }
summary { cursor:pointer; color:var(--el-color-primary) }
.directories { margin-top:12px; max-height:40vh; overflow:auto }
.directories button { display:block; text-align:left; color:inherit; background:none; border:none; width:100%; padding:8px; cursor:pointer }
.directories button:hover { background:var(--el-fill-color-light) }
.warning { color:var(--el-color-danger); overflow-wrap:anywhere; max-height:70px; overflow:auto }
pre { background:var(--el-fill-color-light); padding:14px; white-space:pre-wrap; min-height:80px; max-height:35vh; overflow:auto }
p,b,pre { overflow-wrap:anywhere }
</style>
