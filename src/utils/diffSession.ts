import type { ComparisonPath } from '@/api/svn'

interface DiffSession {
  source: 'log' | 'commit' | null
  files: string[]
  displayNames?: string[]
  entries?: ComparisonPath[]
  scope?: string
}

const key = 'orca_diff_files'
let current: DiffSession | undefined

export function clearDiffSession() {
  current = undefined
  try { sessionStorage.removeItem(key) } catch { /* Storage may be disabled. */ }
}

export function saveDiffSession(session: DiffSession) {
  clearDiffSession()
  current = session
  // Small lists can survive a webview reload. Never serialize large repository trees.
  if (session.files.length > 500) return
  try {
    const data = JSON.stringify(session)
    if (data.length <= 128_000) sessionStorage.setItem(key, data)
  } catch { /* The in-memory list remains available even at quota. */ }
}

export function readDiffSession(): DiffSession | undefined {
  if (current) return current
  const data = sessionStorage.getItem(key)
  return data ? JSON.parse(data) : undefined
}
