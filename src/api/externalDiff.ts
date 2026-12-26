import { invoke } from '@tauri-apps/api/core'
import type { FilePreviewResult } from '@/types'
import { invokeWithConnectionPrompt } from './connection'
import type { AppSettings } from '@/composables/useSettings'

export function chooseDiffTool() {
  return invoke<string | null>('choose_diff_tool')
}

export function diffToolPath() {
  return invoke<string>('diff_tool_path')
}

function snapshotName(path: string) {
  const historical = path.includes('://')
  let name = path.split(/[\\/]/).pop() || 'comparison.txt'
  if (historical) {
    name = name.replace(/@\d+$/, '')
    try { name = decodeURIComponent(name) } catch { /* Keep the original label. */ }
  }
  return name.replace(/[\\/:*?"<>|\x00-\x1f]/g, '_')
}

export function openExternalDiff(settings: AppSettings, path: string, contents: { original: string; modified: string }) {
  return invoke<void>('open_external_diff', {
    custom: settings.diffTool === 'custom',
    template: settings.diffArguments,
    filename: snapshotName(path),
    original: contents.original,
    modified: contents.modified,
  })
}

export function externalDiffError(error: unknown, t: (key: string, values: Record<string, string>) => string) {
  const code = String(error)
  if (code === 'DIFF_ARGUMENTS') return t('diff.invalidArguments', { left: '{left}', right: '{right}' })
  if (code === 'DIFF_CACHE_FULL') return t('diff.cacheFull', {})
  if (code === 'DIFF_EXECUTABLE') return t('diff.invalidTool', {})
  return t('diff.toolError', { error: code })
}

export function openSvnBinaryDiff(settings: AppSettings, workspace: string, result: FilePreviewResult) {
  const file = result.source_path || result.path
  return invokeWithConnectionPrompt<void>('open_svn_binary_diff', {
    custom: settings.diffTool === 'custom', template: settings.diffArguments,
    filename: snapshotName(file),
    comparison: { workspace, file, oldRev: result.compare_old, newRev: result.compare_new },
  })
}
