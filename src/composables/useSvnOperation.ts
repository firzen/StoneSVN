import { onBeforeUnmount, reactive } from 'vue'
import { invoke } from '@tauri-apps/api/core'
import type { SvnOperationOptions } from '@/api/svn'

export const operationCancelled = (error: unknown) => String(error) === 'STONE_SVN_OPERATION_CANCELLED'

export function useSvnOperation() {
  const state = reactive({ active: false, ready: false, cancelling: false, seconds: 0, error: '' })
  let id = ''
  let timer: ReturnType<typeof setInterval> | undefined
  const stopTimer = () => { if (timer) clearInterval(timer); timer = undefined }
  onBeforeUnmount(stopTimer)

  const run = async <T>(work: (options: SvnOperationOptions) => Promise<T>): Promise<T> => {
    if (state.active) throw new Error('Operation already running')
    const operationId = crypto.randomUUID()
    id = operationId
    Object.assign(state, { active: true, ready: false, cancelling: false, seconds: 0, error: '' })
    const started = Date.now()
    timer = setInterval(() => { state.seconds = Math.floor((Date.now() - started) / 1000) }, 1000)
    try {
      await invoke('svn_begin_operation', { operationId })
      return await work({ operationId, onReady: () => { state.ready = true } })
    } finally {
      stopTimer()
      id = ''
      state.active = false
      // A connection failure can happen before the mutation consumes its slot.
      // Cleanup must never mask the actual command result.
      await invoke('svn_finish_operation', { operationId }).catch(() => {})
    }
  }
  const cancel = async () => {
    if (!id || !state.active || !state.ready || state.cancelling) return
    const operationId = id
    state.cancelling = true
    state.error = ''
    try {
      await invoke('svn_cancel_operation', { operationId })
    } catch (error) {
      if (id === operationId) { state.cancelling = false; state.error = String(error) }
    }
  }
  return { state, run, cancel }
}
