export function parseRevisions(text: string): number[] | null {
  if (!text.trim()) return []
  const revisions = new Set<number>()
  let count = 0
  for (const token of text.split(',')) {
    const match = /^r?(\d+)(?:\s*-\s*r?(\d+))?$/i.exec(token.trim())
    if (!match) return null
    const start = Number(match[1]), end = Number(match[2] ?? match[1])
    count += end - start + 1
    if (!Number.isSafeInteger(end) || start < 1 || start > end || count > 10000) return null
    for (let revision = start; revision <= end; revision++) revisions.add(revision)
  }
  return [...revisions].sort((a, b) => a - b)
}

export function formatRevisions(revisions: number[]): string {
  const ranges: string[] = []
  for (let i = 0; i < revisions.length; i++) {
    const first = revisions[i]
    while (revisions[i + 1] === revisions[i] + 1) i++
    ranges.push(first === revisions[i] ? String(first) : first + '-' + revisions[i])
  }
  return ranges.join(',')
}

// SVN prints text, property and tree notifications in separate columns.
// Keep the original output available for diagnostics and skipped paths.
export function mergeNotifications(output: string) {
  const labels: Record<string, string> = {
    A: 'added', D: 'deleted', U: 'updated', G: 'merged', C: 'conflict', R: 'replaced', E: 'existing',
  }
  return output.split(/\r?\n/).flatMap(line => {
    const row = /^([ADUGCRE ][UGC ] [C ]) (.+)$/.exec(line)
    if (!row || !row[1].trim()) return []
    const code = row[1].includes('C') ? 'C' : row[1].trim()[0]
    return [{ path: row[2], action: labels[code] }]
  })
}

// Short-lived display data only. Neither preview nor execution trusts this cache.
type DisplayPlan = import('../api/svn').MergePlan
const recentPlans = new Map<string, { time: number; plan: DisplayPlan }>()
export function cachedMergePlan(key: string) {
  const entry = recentPlans.get(key)
  if (entry && Date.now() - entry.time < 30000) return entry.plan
  recentPlans.delete(key)
}
export function rememberMergePlan(key: string, plan?: DisplayPlan) {
  recentPlans.delete(key)
  if (!plan || plan.eligible.length > 50000) return
  if (recentPlans.size >= 12) recentPlans.delete(recentPlans.keys().next().value!)
  recentPlans.set(key, { time: Date.now(), plan })
}

export function mergeCommitMessage(header: string, entries: { revision: number | string; message: string }[]): string {
  const messages = [...entries]
    .sort((a, b) => Number(a.revision) - Number(b.revision))
    .map(entry => entry.message)
    .filter(message => message.trim())
  return messages.length ? header + '\n\n' + messages.join('\n-----\n') : header
}
