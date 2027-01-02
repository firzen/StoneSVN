import { createGlobalFilterBatch, type GitignorePattern } from '../utils/gitignore'

const filterBatch = createGlobalFilterBatch()

self.onmessage = (event: MessageEvent<{ id: number; paths: string[]; patterns: GitignorePattern[] }>) => {
  const { id, paths, patterns } = event.data
  const visible = filterBatch(paths, patterns)
  self.postMessage({ id, visible })
}
