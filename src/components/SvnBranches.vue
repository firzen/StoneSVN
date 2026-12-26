<template>
  <el-dialog v-model="visible" append-to-body :title="t('svnTools.title')" width="min(640px, 94vw)"
    :close-on-click-modal="false" :close-on-press-escape="!running" :show-close="!running" @close="request++">
    <section class="branch-form">
      <div class="source">{{ workspace }}<br>{{ source }}</div>
      <template v-if="!done">
        <el-radio-group v-model="mode" :disabled="running" @change="resetTarget">
          <el-radio-button v-for="item in modes" :key="item" :value="item" :label="item">{{ t('svnTools.' + item) }}</el-radio-button>
        </el-radio-group>
        <div class="path">
          <el-input v-model="address" :disabled="running" :aria-label="t('svnTools.target')" placeholder="^/branches/feature" @keyup.enter="browse(target)" />
          <el-button :loading="listing" :disabled="running || !target" @click="browse(target)">{{ t('common.browse') }}</el-button>
        </div>
        <div class="location">
          <el-button text size="small" :disabled="running" @click="browse('^/')">^/</el-button>
          <el-button v-if="folder !== '^/'" text size="small" :disabled="running" @click="browse(parent)">↑</el-button>
          <span>{{ folder }}</span>
        </div>
        <div class="directories" v-loading="listing">
          <button v-for="name in children" :key="name" :disabled="running || listing" @click="browse(join(folder, name))">
            <el-icon><Folder /></el-icon>{{ name }}
          </button>
          <small v-if="!children.length && !listing">{{ t('common.noData') }}</small>
        </div>
        <template v-if="mode !== 'switch'">
          <label>{{ t('svnTools.name') }}<el-input v-model="name" :disabled="running" /></label>
          <label>{{ t('log.revision') }}<el-input v-model="revision" placeholder="HEAD" :disabled="running" /></label>
          <label>{{ t('log.commitMessage') }}<el-input type="textarea" v-model="message" :disabled="running" /></label>
          <el-checkbox v-if="mode === 'branch'" v-model="alsoSwitch" :disabled="running">{{ t('svnTools.also') }}</el-checkbox>
          <small>{{ t('svnTools.remote') }}</small>
        </template>
        <strong>{{ t('svnTools.target') }} · {{ destination || '—' }}</strong>
      </template>
      <template v-else>
        <strong>{{ done }} · {{ destination }}</strong>
        <pre v-if="output">{{ output }}</pre>
        <div v-if="files.length" class="files">
          <div v-for="file in files" :key="file.path" :class="{ conflict: file.action === 'C' }">{{ file.action }}　{{ file.path }}</div>
        </div>
      </template>
      <p v-if="error" role="alert">{{ error }}</p>
    </section>
    <template #footer>
      <el-button :disabled="running" @click="visible = false">{{ t(done ? 'common.close' : 'common.cancel') }}</el-button>
      <el-button v-if="!done && mode === 'switch' && workspace === store.currentPath" :disabled="!valid || running" @click="merge">{{ t('merge.preview') }}</el-button>
      <el-button v-if="!done" type="primary" :loading="running" :disabled="!valid || store.operationBusy || store.isLoading" @click="submit">{{ t('svnTools.' + mode) }}</el-button>
    </template>
  </el-dialog>
</template>

<script setup lang="ts">
import { computed, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRouter } from 'vue-router'
import { ElMessageBox } from 'element-plus'
import { mergeDirectories, svnCreateBranch, svnInfo, svnSwitch } from '@/api/svn'
import { useWorkspaceStore } from '@/stores/workspace'
import { useWorkspace } from '@/composables/useWorkspace'
import { useIncomingUpdates } from '@/composables/useIncomingUpdates'
import { invalidateSvnInfoMetadata } from '@/utils/svnInfoCache'
import { invalidateWorkspaceSnapshot } from '@/utils/workspaceSnapshot'
import type { UpdatedFile } from '@/types'

const { t } = useI18n()
const router = useRouter()
const store = useWorkspaceStore()
const incoming = useIncomingUpdates()
const { refreshStatusAfterMutation } = useWorkspace()
const modes = ['switch', 'branch', 'tag'] as const
const mode = ref<typeof modes[number]>('switch')
const visible = ref(false), running = ref(false), listing = ref(false), alsoSwitch = ref(false)
const source = ref(''), root = ref(''), workspace = ref(''), address = ref(''), folder = ref('^/')
const children = ref<string[]>([]), files = ref<UpdatedFile[]>([])
const name = ref(''), message = ref(''), revision = ref(''), error = ref(''), done = ref(''), output = ref('')
const parent = computed(() => folder.value.slice(0, folder.value.lastIndexOf('/')).replace(/^\^$/, '^/'))
const join = (base: string, child: string) => base.replace(/\/$/, '') + '/' + child
const target = computed(() => {
  let input = address.value.trim().replace(/\/$/, '')
  if (input === root.value) input = '^'
  if (input.startsWith(root.value + '/')) {
    try { input = '^' + decodeURIComponent(input.slice(root.value.length)) } catch { return '' }
  }
  if (input === '^') return '^/'
  return input.startsWith('^/') && input.slice(2).split('/').every(validName) ? input : ''
})
function validName(value: string) {
  return !!value && value !== '.' && value !== '..' && !/[\\/?#\x00-\x1f]/.test(value)
}
const destination = computed(() => !target.value ? '' : mode.value === 'switch' ? target.value
  : validName(name.value.trim()) ? join(target.value, name.value.trim()) : '')
const valid = computed(() => !!source.value && !!destination.value && destination.value !== '^/' && !listing.value &&
  (mode.value === 'switch' || (!!message.value.trim() && (!revision.value.trim() || (/^[1-9]\d*$/.test(revision.value.trim()) && Number.isSafeInteger(Number(revision.value)))))))
let request = 0
async function browse(path: string, allowMissing = false) {
  if (!path || running.value) return
  const id = ++request
  address.value = folder.value = path
  children.value = []
  error.value = ''
  listing.value = true
  try {
    const result = await mergeDirectories(workspace.value, path)
    if (id === request) children.value = result
  } catch (e) {
    if (id === request && !(allowMissing && /W160013|E160013|W170000/.test(String(e)))) error.value = String(e)
  }
  finally { if (id === request) listing.value = false }
}
function resetTarget() {
  name.value = message.value = revision.value = ''
  alsoSwitch.value = false
  let base = '^/'
  if (source.value.startsWith(root.value + '/')) {
    try {
      const relative = decodeURIComponent(source.value.slice(root.value.length + 1))
      const layout = relative.match(/^(.*?)(?:trunk|(?:branches|tags)\/[^/]+)$/)
      if (layout && (!layout[1] || layout[1].endsWith('/'))) base += layout[1].replace(/\/$/, '')
    } catch { /* Fall back to the repository root. */ }
  }
  if (mode.value === 'switch') return browse(base)
  return browse(join(base, mode.value === 'branch' ? 'branches' : 'tags'), true)
}
async function open(path: string) {
  if (store.operationBusy || visible.value || running.value) return
  workspace.value = path
  address.value = name.value = message.value = revision.value = ''
  children.value = []
  mode.value = 'switch'
  files.value = []
  done.value = output.value = error.value = source.value = root.value = ''
  visible.value = running.value = true
  try {
    const info = await svnInfo(path)
    source.value = info.url
    root.value = info.repository_root.replace(/\/$/, '')
  } catch (e) { error.value = String(e) }
  finally { running.value = false }
  if (source.value) await resetTarget()
}
defineExpose({ open })
function merge() {
  visible.value = false
  void router.push({ name: 'log', query: { workspace: workspace.value, branch: target.value } })
}
async function refresh(path: string) {
  const paths = new Set([path, ...store.recentWorkspaces])
  if (store.currentPath) paths.add(store.currentPath)
  for (const key of paths) {
    if (key !== path && !key.startsWith(path + '/') && !key.startsWith(path + '\\') && !path.startsWith(key + '/') && !path.startsWith(key + '\\')) continue
    invalidateSvnInfoMetadata(key)
    invalidateWorkspaceSnapshot(key)
    incoming.invalidate(key)
    if (key === store.currentPath && !await refreshStatusAfterMutation()) error.value += ' ' + t('properties.actionRefreshFailed')
  }
}
async function submit() {
  if (!valid.value || !source.value || running.value || store.operationBusy || done.value) return
  const path = workspace.value, dest = destination.value
  const creating = mode.value !== 'switch'
  const switching = !creating || (mode.value === 'branch' && alsoSwitch.value)
  running.value = true
  error.value = ''
  let attemptedSwitch = false
  try {
    const action = t('svnTools.' + mode.value)
    const detail = source.value + (creating ? ' @ ' + (revision.value.trim() || 'HEAD') : '') + ' → ' + dest
    await ElMessageBox.confirm(detail, action, { confirmButtonText: action, cancelButtonText: t('common.cancel') })
    if (store.operationBusy || store.isLoading || !visible.value) return
    store.setOperationBusy(true)
    try {
      if (creating) {
        output.value = await svnCreateBranch(path, source.value, dest, Number(revision.value) || undefined, message.value.trim())
        done.value = t('svnTools.created')
      }
      if (switching) {
        attemptedSwitch = true
        const result = await svnSwitch(path, source.value, dest)
        files.value = result.files
        done.value = t('svnTools.switched')
        output.value += result.output
        error.value = result.warning || ''
      }
    } finally {
      try { if (attemptedSwitch) await refresh(path) }
      finally { store.setOperationBusy(false) }
    }
  } catch (e) {
    if (e === 'cancel' || e === 'close') return
    const code = String(e).match(/BRANCH_(EXISTS|SAME|CHANGED|INPUT)|MERGE_DIRTY/)?.[0]
    error.value = code ? t('svnTools.' + code) : String(e)
  } finally { running.value = false }
}
</script>

<style scoped>
.branch-form { display: grid; grid-template-columns: minmax(0, 1fr); gap: 10px; overflow-wrap: anywhere; }
.source, small { color: var(--el-text-color-secondary); }
.path, .location, .directories button { display: flex; align-items: center; gap: 8px; }
.location { font-family: var(--app-font-family-mono); }
.location .el-button { margin: 0; }
.directories, .files, pre { max-height: 24vh; overflow: auto; margin: 0; white-space: pre-wrap; }
.directories { min-height: 48px; max-height: 17vh; padding: 5px; border: 1px solid var(--el-border-color); border-radius: var(--app-radius-xs); }
.directories button { width: 100%; min-height: var(--app-size-control-sm); padding: 3px 6px; border-radius: var(--app-radius-row); background: transparent; border: 0; color: inherit; cursor: pointer; }
.directories button:hover { background: var(--el-fill-color-light); }
label { display: grid; grid-template-columns: minmax(96px, 24%) minmax(0, 1fr); gap: 8px; align-items: center; }
.conflict, [role=alert] { color: var(--el-color-danger); margin: 0; }
</style>
