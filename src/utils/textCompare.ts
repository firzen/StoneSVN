export interface CompareRow { old?: number; new?: number; left?: string; right?: string; kind: 'context' | 'added' | 'removed' | 'changed' | 'meta'; block?: number; change?: [number, number] }
export interface CompareBlock { index: number; start: number; end: number; oldCount: number; newCount: number; kind: CompareRow['kind'] }
export function compareRows(original: string, modified: string, patch: string): CompareRow[] {
  const lines = (text: string) => text ? text.replace(/\r\n/g, '\n').replace(/\n$/, '').split('\n') : []
  const old = lines(original), next = lines(modified), rows: CompareRow[] = []
  let a = 0, b = 0, block = 0
  const context = () => { rows.push({ old: a + 1, new: b + 1, left: old[a++], right: next[b++], kind: 'context' }) }
  const patchLines = patch.split('\n')
  for (let i = 0; i < patchLines.length; i++) {
    const hunk = /^@@ -(\d+)(?:,(\d+))? \+(\d+)(?:,(\d+))? @@/.exec(patchLines[i])
    if (!hunk) continue
    const start = Number(hunk[1]) - (hunk[2] === '0' ? 0 : 1)
    while (a < start && a < old.length && b < next.length) context()
    let removed = 0, added = 0
    const flush = () => {
      if (!removed && !added) return
      for (let j = 0; j < Math.max(removed, added); j++) rows.push({
        old: j < removed ? a + j + 1 : undefined, new: j < added ? b + j + 1 : undefined,
        left: j < removed ? old[a + j] : undefined, right: j < added ? next[b + j] : undefined,
        kind: removed && added ? 'changed' : removed ? 'removed' : 'added', block,
      })
      a += removed; b += added; block++; removed = 0; added = 0
    }
    let oldRemaining = hunk[2] === undefined ? 1 : Number(hunk[2]), newRemaining = hunk[4] === undefined ? 1 : Number(hunk[4])
    while (i + 1 < patchLines.length && (oldRemaining || newRemaining)) {
      const line = patchLines[++i]
      if (line.startsWith('\\')) continue
      if (line.startsWith('-')) { removed++; oldRemaining-- }
      else if (line.startsWith('+')) { added++; newRemaining-- }
      else if (line.startsWith(' ')) { flush(); context(); oldRemaining--; newRemaining-- }
      else break
    }
    flush()
  }
  while (a < old.length || b < next.length) {
    if (a < old.length && b < next.length) context()
    else { rows.push({ old: a < old.length ? a + 1 : undefined, new: b < next.length ? b + 1 : undefined, left: old[a], right: next[b], kind: a < old.length ? 'removed' : 'added', block }); a++; b++ }
  }
  return rows
}
export function changedRange(text: string, other: string): [number, number] {
  let start = 0, end = text.length, otherEnd = other.length
  while (start < end && start < otherEnd && text[start] === other[start]) start++
  while (end > start && otherEnd > start && text[end - 1] === other[otherEnd - 1]) { end--; otherEnd-- }
  return [start, end]
}
export interface SyntaxToken { text: string; kind: string; start: number }
// Tokens remain text nodes, never HTML. Carry block-comment state across lines.
// A sparse index of comment transitions lets a jump to any line preserve
// multiline syntax without retaining tokens for the entire file.
export function syntaxReader(text: string | CompareRow[], file: string, side: 'left' | 'right' = 'right', transitions: number[] = []) {
  const extension = file.replace(/@(?:\d+|HEAD)$/, '').split('.').pop()?.toLowerCase()
  const supported = /^(js|jsx|ts|tsx|php|py|rs|html|vue|css|scss|json|c|cpp|h|java|sh|sql)$/.test(extension || '')
  const pattern = /(\/\/.*|\/\*[\s\S]*?\*\/|\/\*.*|(?:#|--).*|"(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])*'|`(?:\\.|[^`\\])*`|\b(?:if|else|return|function|const|let|var|class|public|private|static|async|await|new|import|from|export|true|false|null|undefined|def|fn|use|for|while|match|SELECT|FROM|WHERE)\b|\b\d+(?:\.\d+)?\b)/g
  function scan(line: string, comment: boolean, tokens?: SyntaxToken[]) {
    let offset = 0
    const last = tokens ? -1 : line.lastIndexOf('/*')
    while (offset < line.length) {
      if (comment) {
        const close = line.indexOf('*/', offset)
        const end = close < 0 ? line.length : close + 2
        tokens?.push({ text: line.slice(offset, end), kind: 'comment', start: offset })
        if (close < 0) return true
        comment = false
        offset = end
        continue
      }
      // Indexing only needs to know whether a comment crosses the newline.
      // Closed comments cannot change that state, even in a quoted string.
      if (!tokens) {
        if (last < offset || line.indexOf('*/', last + 2) >= 0) return false
      }
      pattern.lastIndex = offset
      const match = pattern.exec(line)
      if (!match) {
        tokens?.push({ text: line.slice(offset), kind: '', start: offset })
        break
      }
      if (match.index > offset) tokens?.push({ text: line.slice(offset, match.index), kind: '', start: offset })
      const value = match[0]
      comment = value.startsWith('/*') && value.indexOf('*/', 2) < 0
      if (tokens) {
        const kind = /^(\/\/|\/\*|#|--)/.test(value) ? 'comment' : /^["'`]/.test(value) ? 'string' : /^\d/.test(value) ? 'number' : 'keyword'
        tokens.push({ text: value, kind, start: match.index })
      }
      offset = pattern.lastIndex
    }
    return comment
  }
  if (supported && Array.isArray(text)) {
    // Omitted lines between hunks cannot establish comment state.
    let inside = false, previous = -1
    for (const row of text) {
      const number = side === 'left' ? row.old : row.new
      if (number === undefined) continue
      if (inside && number !== previous + 1) {
        transitions.push(previous)
        inside = false
      }
      const line = row[side]!
      if (line.includes(inside ? '*/' : '/*') && scan(line, inside) !== inside) {
        transitions.push(number)
        inside = !inside
      }
      previous = number
    }
  } else if (supported && typeof text === 'string' && text.includes('/*')) {
    let inside = false, start = 0, number = 1
    while (start < text.length) {
      const newline = text.indexOf('\n', start)
      const line = text.slice(start, newline < 0 ? text.length : newline)
      if (line.includes(inside ? '*/' : '/*') && scan(line, inside) !== inside) {
        transitions.push(number)
        inside = !inside
      }
      if (newline < 0) break
      start = newline + 1
      number++
    }
  }
  return (line: string, number: number) => {
    if (!supported) return [{ text: line, start: 0, kind: '' }]
    let lo = 0, hi = transitions.length
    while (lo < hi) {
      const mid = (lo + hi) >>> 1
      if (transitions[mid] < number) lo = mid + 1
      else hi = mid
    }
    const tokens: SyntaxToken[] = []
    scan(line, lo % 2 === 1, tokens)
    return tokens
  }
}

// Keep the unified view faithful to SVN's patch, including file/hunk/property headers.
export function unifiedRows(patch: string): CompareRow[] {
  let old = 0, next = 0, block = -1, changing = false, inHunk = false, oldRemaining = 0, newRemaining = 0
  const rows: CompareRow[] = patch.replace(/\r\n/g, '\n').replace(/\n$/, '').split('\n').filter(() => patch.length > 0).map(line => {
    const hunk = /^@@ -(\d+)(?:,(\d+))? \+(\d+)(?:,(\d+))? @@/.exec(line)
    if (hunk) { old = Number(hunk[1]); next = Number(hunk[3]); oldRemaining = Number(hunk[2] ?? 1); newRemaining = Number(hunk[4] ?? 1); inHunk = true; changing = false }
    if (!inHunk || hunk || line.startsWith('\\')) return { left: line, kind: 'meta' }
    if (line[0] === '-' || line[0] === '+') {
      if (!changing) { block++; changing = true }
      if (line[0] === '-') oldRemaining--; else newRemaining--
      if (!oldRemaining && !newRemaining) inHunk = false
      return line[0] === '-' ? { old: old++, left: line.slice(1), kind: 'removed', block } : { new: next++, right: line.slice(1), kind: 'added', block }
    }
    changing = false
    if (line.startsWith(' ')) { oldRemaining--; newRemaining--; if (!oldRemaining && !newRemaining) inHunk = false; return { old: old++, new: next++, left: line.slice(1), right: line.slice(1), kind: 'context' } }
    inHunk = false
    return { left: line, kind: 'meta' }
  })

  // Pair replacements within a block, ignoring no-newline markers.
  let removed: CompareRow[] = [], blockIndex = -1, pair = 0
  for (const row of rows) {
    if (row.block === undefined) continue
    if (row.block !== blockIndex) {
      blockIndex = row.block
      removed = []
      pair = 0
    }
    if (row.kind === 'removed') removed.push(row)
    else if (pair < removed.length) {
      const oldRow = removed[pair++]
      const [start, end] = changedRange(oldRow.left!, row.right!)
      oldRow.change = [start, end]
      row.change = [start, end + row.right!.length - oldRow.left!.length]
    }
  }
  return rows
}

// Syntax tokens and non-overlapping search hits are already ordered. Walk
// both once, including hits spanning multiple syntax tokens.
export function highlightParts(value: string, tokens: SyntaxToken[], change: [number, number] | undefined, query: string) {
  const from = change?.[0] ?? 0, to = change?.[1] ?? 0
  let hit = query ? value.indexOf(query) : -1
  if (hit === -1 && from === to) return tokens.map(token => ({ text: token.text, kind: token.kind, changed: false, match: false }))
  const result: { text: string; kind: string; changed: boolean; match: boolean }[] = []
  for (const token of tokens) {
    const limit = token.start + token.text.length
    let start = token.start
    while (start < limit) {
      if (hit >= 0 && start >= hit + query.length) hit = value.indexOf(query, hit + query.length)
      const match = hit >= 0 && start >= hit
      const changed = start >= from && start < to
      let end = limit
      if (hit >= 0) end = Math.min(end, match ? hit + query.length : hit)
      if (start < from) end = Math.min(end, from)
      else if (changed) end = Math.min(end, to)
      result.push({ text: value.slice(start, end), kind: token.kind, changed, match })
      start = end
    }
  }
  return result
}

// Stop at the requested hit. Only reverse wraparound needs the last hit.
export function matchIndex(rows: CompareRow[], query: string) {
  const hits: number[] = []
  let cursor = 0
  return (active: number, direction: number) => {
    if (!query) return
    const target = active < 0 ? (direction > 0 ? 0 : -1) : active + direction
    while (cursor < rows.length && (target < 0 || hits.length <= target)) {
      const row = rows[cursor]
      if (row.left?.includes(query) || (row.right !== row.left && row.right?.includes(query))) hits.push(cursor)
      cursor++
    }
    if (!hits.length) return
    const index = (target + hits.length) % hits.length
    return { index, row: hits[index] }
  }
}

function columnsIn(line: string | undefined) {
  if (!line) return 0
  let width = line.length
  for (let i = line.indexOf('\t'); i !== -1; i = line.indexOf('\t', i + 1)) width += 7
  return width
}
export function measureRows(rows: CompareRow[]) {
  let left = 0, right = 0
  const result: CompareBlock[] = []
  rows.forEach((row, i) => {
    const width = columnsIn(row.left)
    left = Math.max(left, width)
    right = Math.max(right, row.left === row.right ? width : columnsIn(row.right))
    if (row.block === undefined) return
    let block = result[result.length - 1]
    if (!block || block.index !== row.block) { block = { index: row.block, start: i, end: i, oldCount: 0, newCount: 0, kind: row.kind }; result.push(block) }
    if (block.kind !== row.kind) block.kind = 'changed'
    block.end = i + 1; block.oldCount += Number(row.left !== undefined); block.newCount += Number(row.right !== undefined)
  })
  return { blocks: result, left, right }
}
