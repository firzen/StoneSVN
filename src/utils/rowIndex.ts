import { compareRows, measureRows, syntaxReader, unifiedRows, type CompareRow } from './textCompare'

const kinds = ['context', 'added', 'removed', 'changed', 'meta'] as const
const stride = 6

// Keep source strings in the reader. Transfer numeric offsets instead of cloning
// every row and both copies of every unchanged line across the worker boundary.
function lineOffsets(text: string) {
  const starts = [0]
  for (let i = text.indexOf('\n'); i >= 0; i = text.indexOf('\n', i + 1)) starts.push(i + 1)
  starts.push(text.length)
  return Uint32Array.from(starts)
}

export interface RowInput { split: boolean; original: string; modified: string; diff: string; file: string }
export function buildRowIndex({ split, original, modified, diff, file }: RowInput) {
  const rows = split ? compareRows(original, modified, diff) : unifiedRows(diff)
  const data = new Uint32Array(rows.length * stride)
  rows.forEach((row, i) => {
    const at = i * stride
    data[at] = row.old ?? 0
    data[at + 1] = row.new ?? 0
    data[at + 2] = kinds.indexOf(row.kind)
    data[at + 3] = (row.block ?? -1) + 1
    data[at + 4] = (row.change?.[0] ?? -1) + 1
    data[at + 5] = row.change?.[1] ?? 0
  })
  const left: number[] = [], right: number[] = []
  syntaxReader(split ? original : rows, file, 'left', left)
  syntaxReader(split ? modified : rows, file, 'right', right)
  const index = { data, split, left, right, layout: measureRows(rows),
    a: lineOffsets(split ? original : diff), b: lineOffsets(modified) }
  return { index, rows }
}
export type RowIndex = ReturnType<typeof buildRowIndex>['index']

function line(text: string, offsets: Uint32Array, number: number, skip = 0) {
  const start = offsets[number - 1]
  let end = offsets[number]
  if (text[end - 1] === '\n') {
    end--
    if (text[end - 1] === '\r') end--
  }
  return text.slice(start + skip, end)
}

export function indexedRows(index: RowIndex, original: string, modified: string, diff: string) {
  const { data, split, a, b } = index
  const length = data.length / stride
  const nearby = new Map<number, CompareRow>()
  function read(i: number): CompareRow {
    const cached = nearby.get(i)
    if (cached) return cached
    const at = i * stride
    const old = data[at] || undefined, next = data[at + 1] || undefined
    const kind = kinds[data[at + 2]]
    const row: CompareRow = { old, new: next, kind }
    if (data[at + 3]) row.block = data[at + 3] - 1
    if (data[at + 4]) row.change = [data[at + 4] - 1, data[at + 5]]
    if (split) {
      if (old) row.left = line(original, a, old)
      if (next) row.right = line(modified, b, next)
    } else {
      const value = line(diff, a, i + 1, kind === 'meta' ? 0 : 1)
      if (kind !== 'added') row.left = value
      if (kind === 'added' || kind === 'context') row.right = value
    }
    if (nearby.size >= 512) nearby.delete(nearby.keys().next().value!)
    nearby.set(i, row)
    return row
  }
  return {
    length,
    slice(start: number, end: number) {
      const result = []
      for (let i = start; i < Math.min(end, length); i++) result.push(read(i))
      return result
    },
    locate(row: CompareRow) {
      for (let at = 0; at < data.length; at += stride) {
        if (data[at] === (row.old ?? 0) && data[at + 1] === (row.new ?? 0)) return at / stride
      }
      return -1
    },
  }
}
