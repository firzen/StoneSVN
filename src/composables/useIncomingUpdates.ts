import { computed, reactive } from 'vue'
import { svnIncomingState } from '@/api/svn'
import { useWorkspaceStore } from '@/stores/workspace'
import { useSettings } from '@/composables/useSettings'
import type { Revision, SvnLogEntry } from '@/types'

export const incomingCheckIntervalMs = 30_000
type CheckState = {
  status: 'unchecked' | 'checking' | 'ready' | 'failed' | 'cancelled'
  counts?: Record<string, number>
  snapshot?: string
  partial: boolean
  remote?: Revision
  revision: Revision
  logs: SvnLogEntry[]
  total: number | null
  checkedAt: number
  attemptedAt: number
  blocked: boolean
  error: string | null
  limit: number
}
const states = reactive(new Map<string, CheckState>())
const pending = new Map<string, { promise: Promise<boolean>; interactive: boolean; controller: AbortController }>()

function stateFor(path: string): CheckState {
  if (!states.has(path)) states.set(path, {
    status: 'unchecked', partial: false, revision: 0, logs: [], total: null,
    checkedAt: 0, attemptedAt: 0, blocked: false, error: null, limit: 0,
  })
  return states.get(path)!
}

// A single scoped view shares neither snapshots nor cancellation with the workspace badge.
const selectionKey = '\0selection'
export function useIncomingUpdates(targets?: () => string[]) {
  const store = useWorkspaceStore()
  const { settings } = useSettings()
  const keyFor = (path: string) => targets?.().length ? selectionKey : path
  const state = computed(() => store.currentPath ? stateFor(keyFor(store.currentPath)) : null)

  async function check(path: string, force = false, interactive = false): Promise<boolean> {
    const key = keyFor(path)
    const cached = stateFor(key)
    const existing = pending.get(key)
    if (existing) {
      const success = await existing.promise
      // A manual retry may resolve a certificate problem that a silent check cannot.
      return !existing.controller.signal.aborted && !success && interactive && !existing.interactive ? check(path, true, true) : success
    }
    const limit = settings.logLimit || 50
    if (!force && (cached.blocked || (cached.limit === limit && Date.now() - cached.attemptedAt < incomingCheckIntervalMs))) {
      return cached.status === 'ready'
    }
    cached.status = 'checking'
    cached.remote = undefined
    cached.error = null
    cached.attemptedAt = Date.now()
    cached.limit = limit
    const request = { interactive, controller: new AbortController(), promise: Promise.resolve(false) }
    request.promise = (async () => {
      try {
        const previous = force || cached.partial ? undefined : cached.snapshot
        const result = await svnIncomingState(path, limit, interactive, request.controller.signal, previous, preview => {
          if (pending.get(key) !== request) return
          cached.remote = preview.revision
          if (preview.logs.length) {
            Object.assign(cached, { counts: preview.counts, logs: preview.logs, total: preview.total, snapshot: preview.snapshot, partial: true })
          }
        }, targets?.())
        if (pending.get(key) !== request) return false
        Object.assign(cached, {
          status: 'ready', counts: result.counts, snapshot: result.snapshot, partial: false, revision: result.revision, logs: result.logs, total: result.total,
          checkedAt: Date.now(), blocked: false, error: null,
        })
        return true
      } catch (error) {
        if (pending.get(key) !== request) return false
        cached.status = 'failed'
        cached.error = String(error)
        cached.blocked = /E(?:170001|215004|230001|120171)|authentication|authorization|certificate/i.test(cached.error)
        return false
      } finally {
        if (pending.get(key) === request) {
          cached.attemptedAt = Date.now()
          pending.delete(key)
        }
      }
    })()
    pending.set(key, request)
    return request.promise
  }

  function cancel(path: string) {
    cancelKey(keyFor(path))
  }

  function cancelKey(key: string) {
    const request = pending.get(key)
    if (!request) return
    pending.delete(key)
    request.controller.abort()
    const cached = stateFor(key)
    cached.status = 'cancelled'
    cached.attemptedAt = Date.now()
  }

  const count = computed(() => {
    const current = state.value
    if (current?.total == null) return '—'
    return current.partial ? `${current.total}+` : current.total
  })

  function invalidate(path: string) {
    // Detach an older request so pre-mutation history cannot restore a stale badge.
    clearSelection()
    cancelKey(path)
    states.delete(path)
  }

  function clearSelection() {
    cancelKey(selectionKey)
    states.delete(selectionKey)
  }

  return { state, count, check, cancel, invalidate, clearSelection }
}
