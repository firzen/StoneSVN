import { buildRowIndex, type RowInput } from '../utils/rowIndex'
import { compareRows, unifiedRows, matchIndex, type CompareRow } from '../utils/textCompare'

type Request = { type: 'index' | 'search'; input: RowInput }
  | { type: 'find'; id: number; query: string; active: number; direction: number }
let rows: CompareRow[] = []
let query = ''
let find = matchIndex(rows, query)
self.onmessage = (event: MessageEvent<Request>) => {
  const request = event.data
  if (request.type === 'find') {
    if (query !== request.query) {
      query = request.query
      find = matchIndex(rows, query)
    }
    self.postMessage({ type: 'match', id: request.id, match: find(request.active, request.direction) })
    return
  }
  const input = request.input
  if (request.type === 'search') {
    rows = input.split ? compareRows(input.original, input.modified, input.diff) : unifiedRows(input.diff)
    return
  }
  const { index } = buildRowIndex(input)
  self.postMessage({ type: 'index', index }, { transfer: [index.data.buffer, index.a.buffer, index.b.buffer] })
}
