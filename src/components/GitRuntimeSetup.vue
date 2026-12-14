<template>
  <div class="git-runtime-setup" :aria-busy="busy">
    <p>{{ t('git.runtimeRequired') }}</p>
    <el-input v-model="executable" :placeholder="t('git.executable')" :aria-label="t('git.executable')" :disabled="busy" />
    <el-button :disabled="busy" @click="check">{{ t('git.retryRuntime') }}</el-button>
    <template v-if="source">
      <p class="source">{{ source.url }}<br />SHA256: {{ source.sha256 }}</p>
      <el-button :disabled="busy" @click="install()">{{ t('git.downloadRuntime') }}</el-button>
      <el-button :disabled="busy" @click="importOffline">{{ t('git.importRuntime') }}</el-button>
    </template>
    <p v-if="busy" role="status">{{ t('git.installingRuntime') }} <el-button @click="invoke('git_runtime_cancel')">{{ t('common.cancel') }}</el-button></p>
    <el-alert v-if="error" :title="error" type="error" :closable="false" />
  </div>
</template>
<script setup lang="ts">
import { onMounted, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { open } from '@tauri-apps/plugin-dialog'
import { invoke } from '@tauri-apps/api/core'
import { gitConfigure } from '@/api/git'
const { t } = useI18n()
const emit = defineEmits<{ ready: [] }>()
const executable = ref(localStorage.getItem('stonesvn-git-executable') || '')
const source = ref<{ url: string; sha256: string; version: string } | null>(null)
const busy = ref(false)
const error = ref('')
async function check() {
  if (busy.value) return
  busy.value = true; error.value = ''
  try { await gitConfigure(executable.value); localStorage.setItem('stonesvn-git-executable', executable.value); emit('ready') }
  catch (e) { error.value = String(e).includes('GIT_RUNTIME_REQUIRED') ? t('git.runtimeRequired') : String(e) }
  finally { busy.value = false }
}
async function install(offline?: string) {
  if (busy.value) return
  busy.value = true; error.value = ''
  try { await invoke('git_runtime_install', { offline: offline || null }); emit('ready') }
  catch (e) { error.value = String(e).includes('GIT_RUNTIME_REQUIRED') ? t('git.runtimeRequired') : String(e) }
  finally { busy.value = false }
}
async function importOffline() { const selected = await open({ multiple: false, filters: [{ name: 'Git runtime', extensions: ['gz'] }] }); if (typeof selected === 'string') await install(selected) }
onMounted(async () => { try { source.value = await invoke('git_runtime_source') } catch (e) { error.value = String(e).includes('GIT_RUNTIME_REQUIRED') ? t('git.runtimeRequired') : String(e) } })
</script>
<style scoped>
.git-runtime-setup { display: flex; flex-wrap: wrap; gap: 10px; align-items: center; }
.git-runtime-setup p,.git-runtime-setup .el-alert { width: 100%; }
.source { font-family: monospace; overflow-wrap: anywhere; font-size: 12px; }
</style>
