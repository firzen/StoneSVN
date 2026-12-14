<template>
  <div class="git-repository-settings" :aria-busy="loading || busy">
    <p v-if="loading" class="inspector-note" role="status">{{ t('properties.loading') }}</p>
    <p v-if="error" class="inspector-error" role="alert">{{ error }} <button type="button" :disabled="loading || busy" @click="load">{{ t('properties.retry') }}</button></p>
    <template v-if="settings">
      <fieldset :disabled="disabled || loading || busy || settings.blocked">
        <section>
          <h3>{{ t('workspace.repository') }}</h3>
          <dl><dt>{{ t('properties.kind') }}</dt><dd>Git</dd><dt>{{ t('git.remoteName') }}</dt><dd>{{ settings.remote_name }}</dd></dl>
          <label class="property-field"><span>{{ t('git.remoteUrl') }}</span><input v-model="form.remoteUrl" :aria-label="t('git.remoteUrl')" spellcheck="false" /></label>
          <label class="property-field"><span>{{ t('git.remoteBranch') }}</span><input v-model="form.remoteBranch" :aria-label="t('git.remoteBranch')" spellcheck="false" /></label>
          <h3 class="subheading">{{ t('git.branch') }}</h3>
          <label class="property-field"><span>{{ t('git.currentBranch') }}</span><div class="inline-control"><select v-model="selectedBranch" :aria-label="t('git.currentBranch')" :disabled="branchBlocked"><option v-if="!settings.branch" value="">HEAD</option><option v-for="branch in settings.branches" :key="branch" :value="branch">{{ branch }}</option></select><button type="button" :disabled="branchBlocked || !selectedBranch || selectedBranch === settings.branch" @click="changeBranch(false)">{{ t('git.switchAction') }}</button></div></label>
          <label class="property-field"><span>{{ t('git.newBranch') }}</span><div class="inline-control"><input v-model="newBranch" :aria-label="t('git.newBranch')" :placeholder="t('git.newBranch')" :disabled="branchBlocked" spellcheck="false" @keydown.enter.prevent="changeBranch(true)" /><button type="button" :disabled="branchBlocked || !newBranch.trim()" @click="changeBranch(true)">{{ t('git.createAction') }}</button></div></label>
          <p class="inspector-note">{{ branchHint }}</p>
          <h3 class="subheading">{{ t('git.authorSection') }}</h3>
          <label class="property-field"><span>{{ t('git.authorName') }}</span><input v-model="form.authorName" :aria-label="t('git.authorName')" autocomplete="off" /></label>
          <label class="property-field"><span>{{ t('git.authorEmail') }}</span><input v-model="form.authorEmail" :aria-label="t('git.authorEmail')" autocomplete="off" spellcheck="false" /></label>
          <p class="inspector-note">{{ t('git.authorScopeHint') }}</p>
        </section>
      </fieldset>
      <p v-if="settings.blocked" class="inspector-note blocked-note" role="status">{{ t('git.settingsBlocked') }}</p>
      <p v-else-if="!settings.branch" class="inspector-note blocked-note" role="status">{{ t('git.settingsDetached') }}</p>
      <div class="property-actions">
        <span>{{ t('git.settingsApplyHint') }}</span>
        <div><button type="button" :disabled="disabled || busy || loading || (!dirty && !staleDraft)" @click="reset">{{ t('common.reset') }}</button><button type="button" class="apply-button" :disabled="disabled || busy || loading || settings.blocked || !settings.branch || staleDraft || !dirty" @click="save">{{ t(busy ? 'properties.saving' : 'properties.apply') }}</button></div>
      </div>
    </template>
  </div>
</template>
<script setup lang="ts">
import { computed, onBeforeUnmount, reactive, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { ElMessage } from 'element-plus/es/components/message/index'
import { gitBranch, gitRepositorySettings, gitSaveRepositorySettings, type GitRepositorySettings } from '@/api/git'
import { useWorkspaceStore } from '@/stores/workspace'
import { useWorkspace } from '@/composables/useWorkspace'
import { gitRepositorySettingsDrafts as drafts, type GitSettingsValues } from '@/utils/gitRepositorySettingsDrafts'
const props = defineProps<{ workspace: string; disabled?: boolean }>()
const emit = defineEmits<{ busy: [value: boolean]; dirty: [value: boolean]; mutated: [] }>()
const { t } = useI18n()
const store = useWorkspaceStore()
const { refreshStatusAfterMutation } = useWorkspace()
const settings = ref<GitRepositorySettings | null>(null)
const loading = ref(false), busy = ref(false), error = ref(''), staleDraft = ref(false)
const form = reactive<GitSettingsValues>({ remoteUrl: '', remoteBranch: '', authorName: '', authorEmail: '' })
const selectedBranch = ref(''), newBranch = ref('')
let generation = 0, alive = true, hydratedWorkspace = ''
const valuesOf = (value: GitRepositorySettings): GitSettingsValues => ({ remoteUrl: value.remote_url, remoteBranch: value.remote_branch, authorName: value.author_name, authorEmail: value.author_email })
const dirty = computed(() => !!settings.value && (Object.keys(form) as (keyof GitSettingsValues)[]).some(key => form[key] !== valuesOf(settings.value!)[key]))
const branchBlocked = computed(() => !!props.disabled || busy.value || loading.value || !settings.value || settings.value.blocked || settings.value.has_local_changes || dirty.value || staleDraft.value)
const branchHint = computed(() => t(settings.value?.blocked ? 'git.settingsBlocked' : settings.value?.has_local_changes ? 'git.settingsLocalChanges' : dirty.value || staleDraft.value ? 'git.settingsUnsaved' : 'git.branchActionHint'))
function remember() {
  if (loading.value || !settings.value || hydratedWorkspace !== props.workspace) return
  if (dirty.value) drafts.set(props.workspace, { token: drafts.get(props.workspace)?.token || settings.value.token, values: { ...form } })
  else drafts.delete(props.workspace)
  emit('dirty', dirty.value)
}
watch(form, remember, { deep: true, flush: 'sync' })
function hydrate(value: GitRepositorySettings, preserveDraft: boolean) {
  settings.value = value
  const draft = preserveDraft ? drafts.get(props.workspace) : undefined
  Object.assign(form, draft?.values || valuesOf(value))
  selectedBranch.value = value.branch
  staleDraft.value = !!draft && draft.token !== value.token
  if (staleDraft.value) error.value = t('git.settingsChanged')
  hydratedWorkspace = props.workspace
}
async function load() {
  const request = ++generation, workspace = props.workspace
  loading.value = true; error.value = ''; hydratedWorkspace = ''
  try { const result = await gitRepositorySettings(workspace); if (alive && request === generation && props.workspace === workspace) hydrate(result, true) }
  catch (e) { if (alive && request === generation) error.value = String(e) }
  finally { if (alive && request === generation) { loading.value = false; remember() } }
}
function reset() {
  if (!settings.value || busy.value || props.disabled) return
  loading.value = true
  drafts.delete(props.workspace); Object.assign(form, valuesOf(settings.value)); staleDraft.value = false; error.value = ''
  loading.value = false; remember()
}
async function perform(action: () => Promise<GitRepositorySettings>, success: string) {
  if (busy.value || store.operationBusy || props.disabled) return
  const workspace = props.workspace, request = generation
  busy.value = true; store.setOperationBusy(true); emit('busy', true); error.value = ''
  let result: GitRepositorySettings | undefined
  try { result = await action() }
  catch (e) { if (alive && request === generation) error.value = String(e) }
  finally {
    try { if (store.currentPath === workspace && !await refreshStatusAfterMutation()) error.value ||= t('properties.actionRefreshFailed') }
    catch (e) { if (alive && request === generation) error.value = String(e) }
    busy.value = false; store.setOperationBusy(false); emit('busy', false)
  }
  if (!result || !alive || request !== generation || props.workspace !== workspace) return
  loading.value = true; drafts.delete(workspace); hydrate(result, false); loading.value = false; remember()
  newBranch.value = ''
  ElMessage.success(t(success)); emit('mutated')
}
async function save() {
  if (!settings.value || settings.value.blocked || !settings.value.branch || !dirty.value || staleDraft.value || loading.value) return
  const value = { ...form }, original = settings.value, workspace = props.workspace
  await perform(() => gitSaveRepositorySettings(workspace, { token: original.token, remote_url: value.remoteUrl === original.remote_url ? null : value.remoteUrl, remote_branch: value.remoteBranch, author_name: value.authorName, author_email: value.authorEmail }), 'git.settingsApplied')
}
async function changeBranch(create: boolean) {
  if (branchBlocked.value || !settings.value) return
  const name = create ? newBranch.value.trim() : selectedBranch.value, workspace = props.workspace
  if (!name || (!create && name === settings.value.branch)) return
  await perform(async () => { await gitBranch(workspace, name, create); return gitRepositorySettings(workspace) }, create ? 'git.branchCreated' : 'git.branchSwitched')
}
watch(() => props.workspace, load, { immediate: true })
onBeforeUnmount(() => { alive = false; generation++; emit('dirty', false) })
defineExpose({ reload: load })
</script>
<style scoped>
.git-repository-settings { min-width: 0; }
fieldset { padding: 0; margin: 0; border: 0; min-width: 0; }
section { padding: 14px; border-bottom: 1px solid var(--el-border-color-lighter); }
h3 { margin: 0 0 12px; font-size: 12px; font-weight: 600; }
.subheading { margin-top: 18px; }
dl { display: grid; grid-template-columns: 65px minmax(0, 1fr); gap: 7px 10px; margin: 0; line-height: 1.5; }
dt,.property-field > span { color: var(--commit-muted); text-align: right; }
dd { margin: 0; overflow-wrap: anywhere; }
.property-field { display: grid; grid-template-columns: 74px minmax(0, 1fr); gap: 8px; align-items: start; margin: 10px 0; }
.property-field > span { padding-top: 5px; }
input,select,button { font: inherit; color: inherit; background: var(--el-bg-color); border: 1px solid var(--el-border-color); border-radius: 4px; min-height: 28px; }
input,select { width: 100%; min-width: 0; padding: 4px 8px; }
button { padding: 4px 10px; white-space: nowrap; cursor: pointer; }
button:disabled,fieldset:disabled { opacity: .6; cursor: default; }
button:focus-visible,input:focus-visible,select:focus-visible { outline: 2px solid var(--el-color-primary); outline-offset: 2px; }
.inline-control { display: flex; gap: 6px; min-width: 0; }
.inline-control input,.inline-control select { flex: 1; }
.inspector-note { margin: 10px 0 0; color: var(--commit-muted); font-size: 11px; line-height: 1.6; }
.inspector-error { padding: 10px 14px; color: var(--el-color-danger); overflow-wrap: anywhere; }
.blocked-note { padding: 0 14px; }
.property-actions { padding: 12px 14px; position: sticky; bottom: 0; border-top: 1px solid var(--commit-border); background: var(--el-bg-color); }
.property-actions > span { display: block; font-size: 11px; color: var(--commit-muted); line-height: 1.5; margin-bottom: 10px; }
.property-actions > div { display: flex; justify-content: flex-end; gap: 8px; }
.apply-button { background: var(--el-color-primary); border-color: var(--el-color-primary); color: var(--el-color-white); }
</style>
