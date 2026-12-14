import type { Revision } from '@/types'
export function revisionText(revision: Revision | null | undefined): string {
  return typeof revision === 'string' ? revision.slice(0, 12) || '—' : revision ? `r${revision}` : '—'
}
export function previousCursor(revision: Revision): Revision { return typeof revision === 'number' ? revision - 1 : revision }
export function parseRevision(value: unknown, git: boolean): Revision | undefined {
  if (typeof value !== 'string' || !value) return undefined
  if (git) return /^[a-f0-9]{7,64}$/i.test(value) ? value : undefined
  const revision = Number(value)
  return Number.isInteger(revision) && revision >= 0 ? revision : undefined
}
