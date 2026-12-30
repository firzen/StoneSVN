import { h, onUnmounted, watch } from 'vue'
import { useRouter } from 'vue-router'
import { useI18n } from 'vue-i18n'
import { ElMessageBox } from 'element-plus/es/components/message-box/index'
import { ElMessage } from 'element-plus/es/components/message/index'
import { invoke } from '@tauri-apps/api/core'
import { listen, type UnlistenFn } from '@tauri-apps/api/event'
import { svnAdd, svnCleanup, svnRevert, svnRevertPreview } from '@/api/svn'
import { useWorkspaceStore } from '@/stores/workspace'
import { propertyTree } from './usePropertyTree'
import { useSettings } from './useSettings'
import { useWorkspace } from './useWorkspace'

interface ExplorerAction {
  view: 'workspace' | 'checkout' | 'update' | 'commit' | 'log' | 'properties' | 'diff' | 'revert' | 'add' | 'cleanup'
  path: string
  files: string[]
  directory: string | null
}

export function useExplorer() {
  const router = useRouter()
  const { t } = useI18n()
  const store = useWorkspaceStore()
  const { settings } = useSettings()
  const { loadWorkspace, refreshStatus, refreshStatusAfterMutation } = useWorkspace()
  let disposed = false
  let draining = false
  let pending = false
  let deferred: ExplorerAction | null = null
  let stop: UnlistenFn | undefined
  let sequence = 0

  async function mutate(view: 'add' | 'revert' | 'cleanup', path: string, files: string[]) {
    const targets = files.length ? files : ['.']
    if (view === 'add') {
      const unversioned = new Set(store.statusList.filter(entry => entry.status_code === 'unversioned')
        .map(entry => entry.path.replace(/\\/g, '/')))
      if (targets.some(file => !unversioned.has(file))) {
        ElMessage.warning(t('settings.explorerAdd'))
        return
      }
    }
    const previews = []
    if (view === 'revert') {
      for (const file of targets) previews.push(await svnRevertPreview(path, file))
      if (previews.some(entries => !entries.length)) {
        ElMessage.warning(t('settings.explorerRevert'))
        return
      }
    }
    const affected = view === 'revert' ? previews.flat().map(entry => entry.path) : targets
    const accepted = await ElMessageBox.confirm(h('div', [
      h('strong', path),
      view === 'revert' ? h('p', t('svnActions.revertDirectoryHint')) : null,
      h('pre', { style: 'overflow:auto;max-height:40vh;white-space:pre-wrap;overflow-wrap:anywhere' }, affected.join('\n')),
    ]), t(`common.${view}`), {
      type: 'warning', confirmButtonText: t(`common.${view}`), cancelButtonText: t('common.cancel'),
      autofocus: false,
    }).then(() => true, () => false)
    if (!accepted || disposed || store.operationBusy || store.isLoading) return
    if (view !== 'cleanup' && (store.currentPath !== path || store.statusIsStale)) return
    store.setOperationBusy(true)
    try {
      if (view === 'cleanup') await svnCleanup(files.length ? `${path}/${files[0]}` : path)
      if (view === 'add') await svnAdd(path, files, settings.gitignoreEnabled ? settings.filterRules.split('\n') : [])
      if (view === 'revert') {
        for (const [index, file] of targets.entries()) await svnRevert(path, [file], previews[index])
      }
      ElMessage.success(t('common.success'))
    } finally {
      store.setOperationBusy(false)
      if (store.currentPath === path) await refreshStatusAfterMutation()
    }
  }

  async function open({ view, path, files, directory }: ExplorerAction) {
    const request = String(++sequence)
    if (view === 'checkout') {
      await router.push({ name: view, query: { destination: path, request } })
      return
    }
    // Cleanup must work even when a locked working copy cannot load.
    if (view === 'cleanup') {
      await mutate(view, path, files)
      return
    }
    const loaded = store.currentPath === path ? await refreshStatus() : await loadWorkspace(path)
    if (!loaded) {
      if (store.error) ElMessage.error(store.error)
      return
    }
    if (disposed || store.currentPath !== path || store.operationBusy || store.repositoryKind !== 'svn' && view !== 'workspace') return
    if (view === 'revert' || view === 'add') {
      await mutate(view, path, files)
      return
    }
    if (view === 'properties') {
      const file = files[0] || '.'
      const expanded = propertyTree.project(path).expanded
      expanded.add('.')
      const parts = file.split('/')
      for (let i = 1; i < parts.length; i++) expanded.add(parts.slice(0, i).join('/'))
      propertyTree.select(path, file)
      void propertyTree.open(path)
    }
    const query = view === 'commit'
      ? { finder: '1', finderWorkspace: path, directory: directory || (!files.length ? '.' : undefined), files, request }
      : view === 'update' || view === 'log'
        ? { targets: files, finderWorkspace: path, kind: directory || !files.length ? 'dir' : 'file', request }
        : view === 'diff' ? { path: files[0], mode: 'working', request } : {}
    await router.push({ name: view, query })
  }

  // Events are wakeups. Drain the native queue after cold start and after each busy period.
  async function drain() {
    pending = true
    if (draining || disposed) return false
    draining = true
    let handled = false
    try {
      while (!disposed && !store.operationBusy && !store.isLoading) {
        pending = false
        let action: ExplorerAction | null
        try {
          action = deferred ?? await invoke<ExplorerAction | null>('take_explorer_action')
        } catch (error) {
          if (error !== 'invalid-selection') {
            ElMessage.error(String(error))
            break
          }
          ElMessage.warning(t('settings.explorerSelection'))
          handled = true
          continue
        }
        if (!action && !pending) break
        if (!action) continue
        handled = true
        pending = true
        if (store.operationBusy || store.isLoading || disposed) {
          deferred = action
          break
        }
        deferred = null
        try { await open(action) } catch (error) { ElMessage.error(String(error)) }
      }
    } finally {
      draining = false
    }
    return handled
  }

  watch(() => store.operationBusy || store.isLoading, busy => {
    if (!busy && pending) void drain()
  })
  onUnmounted(() => { disposed = true; stop?.() })
  return async () => {
    stop = await listen('explorer-action', () => { void drain() })
    if (disposed) { stop(); return false }
    return drain()
  }
}
