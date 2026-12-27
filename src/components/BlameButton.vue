<template>
  <el-button size="small" :disabled="store.operationBusy || !store.currentPath" @click.stop="open">{{ t('svnTools.blame') }}</el-button>
  <el-dialog v-model="visible" append-to-body destroy-on-close width="min(1080px, 94vw)" top="8vh"
    :title="t('svnTools.blame') + ' · ' + (revision ? 'r' + revision : 'BASE')" @close="cancel">
    <div class="file" :title="file">{{ file }}</div>
    <p v-if="busy" role="status">{{ t('common.loading') }}</p>
    <p v-else-if="failure" role="alert">{{ failure }}</p>
    <p v-else-if="!rows.length">{{ t('common.noData') }}</p>
    <VirtualViewport v-else class="annotations" :item-count="rows.length" :row-height="26" :content-width="width">
      <template #default="{ start, end }">
        <div v-for="(row, offset) in rows.slice(start, end)" :key="start + offset" class="source-row"
          :class="{ linked: hovered === row.revision }" @mouseenter="hover(row)" @mouseleave="leave">
          <template v-if="!offset || rows[start + offset - 1]?.revision !== row.revision">
            <button :title="t('diff.title')" @focus="hover(row)" @blur="leave" @click="inspect(row)">r{{ row.revision }}</button>
            <span class="author" :title="row.author">{{ row.author }}</span>
          </template>
          <span v-else class="continuation" />
          <span class="number">{{ start + offset + 1 }}</span>
          <code v-if="highlighted[start + offset] !== undefined" v-html="highlighted[start + offset]" />
          <code v-else>{{ row.line }}</code>
        </div>
      </template>
    </VirtualViewport>
    <div class="summary" aria-live="polite" v-if="current">
      <strong>r{{ current.revision }} · {{ current.author }}</strong>
      {{ current.date ? new Date(current.date).toLocaleString() : '' }}
      <div>{{ messages[current.revision] }}</div>
    </div>
  </el-dialog>
</template>

<script setup lang="ts">
import { computed, ref, shallowRef, watch, onMounted, onBeforeUnmount } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRouter } from 'vue-router'
import { svnBlame, svnLog } from '@/api/svn'
import { useWorkspaceStore } from '@/stores/workspace'
import type { BlameLine, Revision } from '@/types'
import VirtualViewport from './VirtualViewport.vue'
import { sourceLanguage } from '@/utils/sourceLanguage'

const emit = defineEmits<{ inspect: [] }>()
const props = defineProps<{ file: string; revision?: Revision }>()
const { t } = useI18n()
const store = useWorkspaceStore()
const router = useRouter()
const visible = ref(false), busy = ref(false), failure = ref('')
const rows = shallowRef<BlameLine[]>([])
const current = shallowRef<BlameLine>()
const hovered = ref<number>()
const messages = ref<Record<number, string>>({})
const revision = computed(() => typeof props.revision === 'number' ? props.revision : undefined)
const width = computed(() => rows.value.reduce((max, row) => Math.max(max, 320 + row.line.length * 14), 0))
const highlighted = shallowRef<string[]>([])
let themeObserver: MutationObserver | undefined
let highlighting = 0
async function highlight() {
  const request = ++highlighting
  highlighted.value = []
  if (!rows.value.length) return
  const text = rows.value.map(row => row.line).join('\n')
  try {
    const monaco = await import('monaco-editor/editor/editor.api')
    await Promise.all([
      import('monaco-editor/languages/definitions/typescript/register'),
      import('monaco-editor/languages/definitions/javascript/register'),
      import('monaco-editor/languages/definitions/php/register'),
      import('monaco-editor/languages/definitions/python/register'),
      import('monaco-editor/languages/definitions/rust/register'),
      import('monaco-editor/languages/definitions/html/register'),
      import('monaco-editor/languages/definitions/css/register'),
    ])
    if (request !== highlighting) return
    const language = sourceLanguage(props.file)
    const dark = document.documentElement.classList.contains('dark') || document.documentElement.dataset.theme === 'dark'
    monaco.editor.setTheme(dark ? 'vs-dark' : 'vs')
    // Colorize the complete file so multiline comments and strings retain state.
    // Monaco escapes source text before generating these token spans.
    const html = await monaco.editor.colorize(text, language, { tabSize: 4 })
    if (request === highlighting) highlighted.value = html.split('<br/>')
  } catch { /* Keep the escaped plain-text fallback if tokenization fails. */ }
}
watch(rows, highlight)
onMounted(() => {
  themeObserver = new MutationObserver(() => { if (visible.value) void highlight() })
  themeObserver.observe(document.documentElement, { attributes: true, attributeFilter: ['class', 'data-theme'] })
})
onBeforeUnmount(() => { themeObserver?.disconnect(); highlighting++ })
let generation = 0
let timer: ReturnType<typeof setTimeout>
function leave() { clearTimeout(timer); hovered.value = undefined }
function cancel() { generation++; busy.value = false; leave(); visible.value = false; rows.value = []; current.value = undefined }
watch([() => store.currentPath, () => props.file, revision], cancel)
onBeforeUnmount(cancel)
async function open() {
  if (!store.currentPath || busy.value) return
  const id = ++generation
  messages.value = {}
  failure.value = ''
  visible.value = busy.value = true
  try {
    const result = await svnBlame(store.currentPath, props.file, revision.value)
    if (generation === id) rows.value = result
  } catch (error) {
    if (generation === id) failure.value = String(error)
  } finally { if (generation === id) busy.value = false }
}
function hover(row: BlameLine) {
  leave()
  const id = generation, rev = row.revision, path = store.currentPath
  current.value = row
  hovered.value = rev
  if (!path || rev in messages.value) return
  timer = setTimeout(async () => {
    messages.value[rev] = t('common.loading')
    try {
      const log = await svnLog(path, 1, rev, rev, undefined, undefined, undefined, undefined, '^/')
      if (id === generation) messages.value[rev] = log[0]?.message || ''
    } catch (error) { if (id === generation) messages.value[rev] = String(error) }
  }, 320)
}
function inspect(row: BlameLine) {
  cancel()
  emit('inspect')
  void router.push({ name: 'diff', query: { path: props.file, revision: String(row.revision) } })
}
</script>

<style scoped>
.file, .author { white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
.file { margin-bottom: 10px; }
.annotations { height: 56vh; border: 1px solid var(--el-border-color); }
.source-row { display: grid; grid-template-columns: 85px 150px 66px auto; align-items: center; height: 26px; font: 13px monospace; }
.source-row.linked { background: var(--el-color-primary-light-9); }
.continuation { grid-column: span 2; }
.source-row button { border: 0; background: none; color: var(--el-color-primary); cursor: pointer; font: inherit; }
.source-row button:hover { text-decoration: underline; }
.number { color: var(--el-text-color-secondary); border-right: 1px solid var(--el-border-color); text-align: right; padding-right: 12px; }
code { white-space: pre; padding-left: 12px; tab-size: 4; }
.summary { margin-top: 12px; max-height: 10vh; overflow: auto; white-space: pre-wrap; overflow-wrap: anywhere; }
</style>
