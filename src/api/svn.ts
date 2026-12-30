import { Channel } from '@tauri-apps/api/core'
import type { SvnProgressEvent } from '@/composables/useSvnProgress'
import { invoke as invokeNative } from '@tauri-apps/api/core'
import { invokeWithConnectionPrompt as invokeSvnWithConnectionPrompt } from './connection'
import type { Revision, UpdateResult, CommandResult, SvnStatus, SvnLogEntry, SvnInfo, SvnAuthUser, DiffResult, FilePreviewResult, BlameLine, StashUnversionedEntry } from '@/types'

const repositoryKinds = new Map<string, 'svn' | 'git'>()
let gitReady: Promise<unknown> | null = null
export function registerRepository(path: string, kind: 'svn' | 'git') { repositoryKinds.set(path, kind) }
export function isGitRepository(path: string): boolean { return repositoryKinds.get(path) === 'git' }
function gitTarget(args: Record<string, unknown>): string | null {
  const path = (args.workspacePath || args.path || args.target) as string | undefined
  return path && isGitRepository(path) ? path : null
}
async function invokeRepository<T>(command: string, args: Record<string, unknown>, interactive: boolean): Promise<T> {
  const path = (command.startsWith('svn_') || command === 'repository_state') ? gitTarget(args) : null
  if (!path) return interactive ? invokeSvnWithConnectionPrompt<T>(command, args) : invokeNative<T>(command, args)
  if (!gitReady) {
    let executable = ''
    try { executable = localStorage.getItem('stonesvn-git-executable') || '' } catch { /* Optional preference. */ }
    gitReady = invokeNative('git_configure', { executable: executable || null }).catch(error => {
      if (String(error).includes('GIT_RUNTIME_REQUIRED') && typeof window !== 'undefined') {
        return new Promise<void>((resolve, reject) => {
          window.dispatchEvent(new CustomEvent('stonesvn-git-runtime-required', { detail: {
            path, resume: () => resolve(), cancel: () => { void invokeNative('git_runtime_cancel').catch(() => {}); reject('STONE_SVN_OPERATION_CANCELLED') },
          } }))
        })
      }
      throw error
    }).catch(error => { gitReady = null; throw error })
  }
  await gitReady
  return invokeNative<T>('git_workspace_command', { command, args })
}
function invoke<T>(command: string, args: Record<string, unknown> = {}): Promise<T> { return invokeRepository(command, args, false) }
function invokeWithConnectionPrompt<T>(command: string, args: Record<string, unknown> = {}): Promise<T> { return invokeRepository(command, args, true) }

export interface SvnRuntimeInfo {
  version: string
  path: string
  source: 'custom' | 'bundled' | 'system'
}

export async function configureSvnExecutable(executable?: string): Promise<SvnRuntimeInfo> {
  return invoke<SvnRuntimeInfo>('configure_svn_executable', {
    executable: executable?.trim() || null,
  })
}

export async function configureSvnServerSecurity(server: string, legacyTls: boolean, trustInvalidCertificates: boolean): Promise<string> {
  return invoke<string>('configure_svn_server_security', { server, legacyTls, trustInvalidCertificates })
}

async function checkConnection(target: string, operation?: SvnOperationOptions): Promise<void> {
  operation?.onReady()
  if (isGitRepository(target)) return
  await invokeWithConnectionPrompt('svn_connection_info', { target, operationId: operation?.operationId })
}

export interface SvnOperationOptions {
  operationId: string
  progress?: Channel<SvnProgressEvent>
  onReady: () => void
}

export async function svnCheckout(
  url: string,
  path: string,
  revision?: Revision,
  operation?: SvnOperationOptions,
  protocol?: 'svn' | 'git',
): Promise<CommandResult> {
  if (protocol === 'git') {
    registerRepository(path, 'git'); operation?.onReady()
    return invoke<CommandResult>('svn_checkout', { url, path, operationId: operation?.operationId })
  }
  await checkConnection(url, operation)
  return invoke<CommandResult>('svn_checkout', { url, path, revision, operationId: operation?.operationId, ...(operation?.progress && { progress: operation.progress }) })
}

export async function svnUpdate(path: string, revision?: Revision, operation?: SvnOperationOptions, action?: string, targets?: string[]): Promise<UpdateResult> {
  if (operation) {
    await checkConnection(path, operation)
    return invoke<UpdateResult>('svn_update', { path, revision, action, targets, operationId: operation.operationId, ...(operation.progress && { progress: operation.progress }) })
  }
  return invokeWithConnectionPrompt<UpdateResult>('svn_update', { path, revision, targets })
}

export async function svnCommit(
  path: string,
  message: string,
  files?: string[],
  filterRules?: string[],
  operation?: SvnOperationOptions,
): Promise<CommandResult> {
  await checkConnection(path, operation)
  return invoke<CommandResult>('svn_commit', { path, message, files, filterRules, operationId: operation?.operationId })
}

export async function svnStatus(path: string, force = false): Promise<SvnStatus[]> {
  return invoke<SvnStatus[]>('svn_status', { path, force })
}

export async function svnLog(
  path: string,
  limit?: number,
  startRev?: Revision,
  endRev?: Revision,
  keyword?: string,
  author?: string,
  dateFrom?: string,
  dateTo?: string,
  target?: string,
  options?: { signal?: AbortSignal; messagesOnly?: boolean }
): Promise<SvnLogEntry[]> {
  return cancellableRead<SvnLogEntry[]>('svn_log', { path, limit, startRev, endRev, keyword, author, dateFrom, dateTo, target, messagesOnly: options?.messagesOnly }, options?.signal)
}

export async function svnCurrentUser(path: string): Promise<SvnAuthUser | null> {
  return invoke<SvnAuthUser | null>('svn_current_user', { path })
}

export async function svnInfo(path: string): Promise<SvnInfo> {
  return invoke<SvnInfo>('svn_info', { path })
}

export async function svnLocalRevision(path: string): Promise<Revision> {
  return invoke<Revision>('svn_local_revision', { path })
}

export async function svnIncomingLogs(path: string, limit?: number): Promise<SvnLogEntry[]> {
  return invokeWithConnectionPrompt<SvnLogEntry[]>('svn_incoming_logs', { path, limit })
}

export interface IncomingState { revision: Revision; logs: SvnLogEntry[]; total: number; snapshot?: string; counts?: Record<string, number> }

export function svnIncomingState(path: string, limit: number, interactive: boolean, signal: AbortSignal,
  previous: string | undefined, preview: (state: IncomingState) => void, targets?: string[]): Promise<IncomingState> {
  const args = isGitRepository(path) ? { path, limit } : { path, limit, previous, targets, progress: new Channel<IncomingState>(preview) }
  return cancellableRead<IncomingState>('svn_incoming_state', args, signal, interactive)
}

export function svnIncomingPaths(snapshot: string, revision: Revision) {
  return invokeNative<SvnLogEntry['changed_paths'] | null>('svn_incoming_paths', { snapshot, revision })
}

export async function svnRemoteInfo(path: string): Promise<SvnInfo> {
  return invokeWithConnectionPrompt<SvnInfo>('svn_remote_info', { path })
}

// Keep cancellation scoped to one navigation, including connection retries.
async function cancellableRead<T>(command: string, args: Record<string, unknown>, signal?: AbortSignal, interactive = true) {
  if (!signal) return invokeRepository<T>(command, args, interactive)
  const operationId = crypto.randomUUID()
  const cancel = () => { void invokeNative('svn_cancel_operation', { operationId }).catch(() => {}) }
  await invokeNative('svn_begin_operation', { operationId })
  try {
    if (signal.aborted) throw new Error('STONE_SVN_OPERATION_CANCELLED')
    signal.addEventListener('abort', cancel, { once: true })
    return await invokeRepository<T>(command, { ...args, operationId }, interactive)
  } finally {
    signal.removeEventListener('abort', cancel)
    await invokeNative('svn_finish_operation', { operationId }).catch(() => {})
  }
}

export function svnComparisonProperties(workspacePath: string, file: string, oldRev: Revision, newRev: Revision, signal?: AbortSignal) {
  return cancellableRead<string>('svn_comparison_properties', { workspacePath, file, oldRev, newRev }, signal)
}

export interface ComparisonPath {
  target: string
  status: 'added' | 'deleted' | 'modified' | 'replaced'
  directory: boolean
  properties_only: boolean
}

export function svnComparisonPaths(workspacePath: string, scope: string, oldRev: Revision, newRev: Revision, signal?: AbortSignal) {
  return cancellableRead<ComparisonPath[]>('svn_comparison_paths', { workspacePath, scope, oldRev, newRev }, signal)
}

export async function svnDiff(
  workspacePath: string,
  file: string,
  oldRev?: Revision,
  newRev?: Revision
): Promise<DiffResult> {
  return invokeWithConnectionPrompt<DiffResult>('svn_diff', { workspacePath, file, oldRev, newRev })
}

export async function svnApplyPatch(
  workspacePath: string,
  patch: string,
  reverse = false
): Promise<CommandResult> {
  return invoke<CommandResult>('svn_apply_patch', { workspacePath, patch, reverse })
}

// Only pegged URLs with fixed revisions are independent of working-copy edits.
// Share pending reads and retain a few small patches for back/forward navigation.
const historicalPreviews = new Map<string, { request: Promise<FilePreviewResult>; silent: boolean }>()

export async function svnFilePreview(
  workspacePath: string,
  file: string,
  oldRev?: Revision,
  newRev?: Revision,
  silent = false,
  signal?: AbortSignal,
): Promise<FilePreviewResult> {
  const args = { workspacePath, file, oldRev, newRev }
  const read = async () => {
    const result = await cancellableRead<FilePreviewResult>('svn_file_preview', args, signal, !silent)
    return { ...result, compare_old: oldRev, compare_new: newRev }
  }
  if (isGitRepository(workspacePath) || typeof oldRev !== 'number' ||
      (newRev !== undefined && typeof newRev !== 'number') || !file.includes('://') || !/@\d+$/.test(file)) return read()

  const key = JSON.stringify(args)
  const cached = historicalPreviews.get(key)
  if (cached) {
    // A failed background read must still allow the normal connection prompt.
    if (cached.silent && !silent) return cached.request.catch(() => svnFilePreview(workspacePath, file, oldRev, newRev))
    return cached.request
  }
  // Never lend a cancellable request to another navigation.
  if (signal) {
    const value = await read()
    if (value.diff.length <= 1_000_000) {
      if (historicalPreviews.size >= 8) historicalPreviews.delete(historicalPreviews.keys().next().value!)
      historicalPreviews.set(key, { request: Promise.resolve(value), silent })
    }
    return value
  }
  const request = read()
  if (historicalPreviews.size >= 8) historicalPreviews.delete(historicalPreviews.keys().next().value!)
  historicalPreviews.set(key, { request, silent })
  const discard = () => {
    if (historicalPreviews.get(key)?.request === request) historicalPreviews.delete(key)
  }
  request.then(result => { if (result.diff.length > 1_000_000) discard() }, discard)
  return request
}

export async function openWorkspaceFile(path: string, file: string): Promise<void> {
  return invoke<void>('open_workspace_file', { path, file })
}

export async function svnBlame(workspacePath: string, file: string, revision?: number): Promise<BlameLine[]> {
  return invokeWithConnectionPrompt<BlameLine[]>('svn_blame', { workspacePath, file, revision })
}

export async function svnExportRevision(path: string, revision: Revision, destination: string, operation?: SvnOperationOptions): Promise<void> {
  operation?.onReady()
  return invokeWithConnectionPrompt<void>('svn_export_revision', { path, revision, destination, operationId: operation?.operationId })
}

export async function svnExport(path: string, file: string, destination: string): Promise<CommandResult> {
  return invokeWithConnectionPrompt<CommandResult>('svn_export', { path, file, destination })
}

export async function svnAdd(path: string, files: string[], filterRules?: string[]): Promise<CommandResult> {
  return invoke<CommandResult>('svn_add', { path, files, filterRules })
}

export async function svnCancelAdd(path: string, file: string): Promise<CommandResult> {
  return invoke<CommandResult>('svn_cancel_add', { path, file })
}

export async function svnDelete(path: string, files: string[]): Promise<CommandResult> {
  return invoke<CommandResult>('svn_delete', { path, files })
}

export async function svnRestoreFileRevision(path: string, file: string, revision: Revision): Promise<CommandResult> {
  return invokeWithConnectionPrompt<CommandResult>('svn_restore_file_revision', { path, file, revision })
}

export async function svnRevertPreview(path: string, file: string): Promise<SvnStatus[]> {
  return invoke<SvnStatus[]>('svn_revert_preview', { path, file })
}

export async function svnRevert(path: string, files: string[], preview?: SvnStatus[]): Promise<CommandResult> {
  return invoke<CommandResult>('svn_revert', { path, files, preview })
}

export async function deleteUnversioned(path: string, files: string[]): Promise<CommandResult> {
  return invoke<CommandResult>('delete_unversioned', { path, files })
}

export async function readUnversionedFiles(path: string, files: string[]): Promise<StashUnversionedEntry[]> {
  return invoke<StashUnversionedEntry[]>('read_unversioned_files', { path, files })
}

export async function restoreUnversionedFiles(
  path: string,
  files: StashUnversionedEntry[],
  dryRun = false
): Promise<void> {
  return invoke<void>('restore_unversioned_files', { path, files, dryRun })
}

export async function svnResolve(
  path: string,
  files: string[],
  strategy: string
): Promise<CommandResult> {
  return invoke<CommandResult>('svn_resolve', { path, files, strategy })
}

export async function svnMove(path: string, source: string, destination: string): Promise<CommandResult> {
  return invoke<CommandResult>('svn_move', { path, source, destination })
}

export async function svnRelocate(path: string, url: string): Promise<CommandResult> {
  await checkConnection(url)
  return invoke<CommandResult>('svn_relocate', { path, url })
}

export async function svnCleanup(path: string): Promise<CommandResult> {
  return invoke<CommandResult>('svn_cleanup', { path })
}

export async function svnSwitch(path: string, source: string, target: string): Promise<UpdateResult> {
  await checkConnection(path)
  return invoke<UpdateResult>('svn_switch', { path, source, target })
}

export async function svnCreateBranch(path: string, source: string, target: string, revision: number | undefined, message: string) {
  await checkConnection(path)
  return invoke<string>('svn_create_branch', { path, source, target, revision, message })
}

export interface MergePlan {
  source: string
  target: string
  head: number
  base: number
  eligible: number[]
}

export function mergedHistory(path: string, source: string, head: number) {
  return invokeWithConnectionPrompt<number[]>('svn_merged_history', { path, source, head })
}

export function mergeDirectories(path: string, source: string) {
  return invokeWithConnectionPrompt<string[]>('svn_merge_directories', { path, source })
}

export function mergePlan(path: string, source: string) {
  return invokeWithConnectionPrompt<MergePlan>('svn_merge_plan', { path, source })
}

export async function svnMerge(path: string, plan: MergePlan, selected: number[] | null, preview: boolean) {
  await checkConnection(path)
  return invoke<{ plan: MergePlan; output: string; missing: string[]; source_log: SvnLogEntry[] }>('svn_merge', { path, plan, selected, preview })
}

export type OpenWorkspaceTarget = 'explorer' | 'vscode' | 'terminal'

export async function openWorkspaceTarget(
  path: string,
  target: OpenWorkspaceTarget
): Promise<void> {
  return invoke<void>('open_workspace_target', { path, target })
}

export async function revealWorkspaceFile(path: string, file: string): Promise<void> {
  return invoke<void>('reveal_workspace_file', { path, file })
}

export async function launchWorkspacePath(): Promise<string | null> {
  return invoke<string | null>('launch_workspace_path')
}

export async function svnPropertyDetails(path: string, file: string): Promise<import('@/types').PropertyDetails> {
  return invoke('svn_property_details', { path, file })
}

export async function svnSetProperty(path: string, file: string, name: string, value: string | null): Promise<void> {
  return invoke('svn_set_property', { path, file, name, value })
}

export async function workspaceChildren(path: string, directory: string): Promise<import('@/types').WorkspaceChild[]> {
  return invoke('workspace_children', { path, directory })
}

export async function workspaceSearch(path: string, query: string): Promise<import('@/types').WorkspaceChild[]> {
  return invoke('workspace_search', { path, query })
}

export async function svnConflictDetails(workspacePath: string, file: string) {
  return invoke<import('@/types').ConflictDetails>('svn_conflict_details', { workspacePath, file })
}
export async function svnApplyConflict(workspacePath: string, file: string, resolution: import('@/types').ConflictResolution) {
  return invoke<string>('svn_apply_conflict', { workspacePath, file, resolution })
}

export interface RepositoryEntry { url: string; name: string; is_directory: boolean }

export async function svnBrowseEntries(url: string, revision?: Revision): Promise<RepositoryEntry[]> {
  return invokeWithConnectionPrompt<RepositoryEntry[]>('svn_browse_entries', { url, revision })
}

export async function repositoryState(path: string): Promise<import('./git').GitSnapshot['state'] | null> {
  return isGitRepository(path) ? invoke('repository_state', { path }) : null
}

export const prepareGitStash = (path: string, selection: { path: string; ranges: [number, number][] }[]) =>
  invoke<{ patch: string; token: string }>('svn_stash_prepare', { path, selection })
export const applyGitStash = (path: string, patch: string, index: { patch: string; token: string }, reverse = false) =>
  invoke<CommandResult>('svn_stash_apply', { path, patch, index, reverse })

export async function workspaceIgnored(path: string): Promise<string[]> {
  return invoke('workspace_ignored', { path })
}

type CompareContents = { original: string; modified: string }
const historicalContents = new Map<string, CompareContents>()
const pendingComparisons = new WeakMap<AbortSignal, Map<string, Promise<CompareContents>>>()
const sharedReads = new Map<string, Promise<CompareContents>>()
export function svnCompareContents(workspacePath: string, file: string, oldRev?: Revision, newRev?: Revision, signal?: AbortSignal) {
  const args = { workspacePath, file, oldRev, newRev }
  const key = JSON.stringify(args)
  const cached = historicalContents.get(key)
  if (cached) return Promise.resolve(cached)
  // Only share pending work within the same cancellation scope.
  const reads = signal ? pendingComparisons.get(signal) ?? new Map<string, Promise<CompareContents>>() : sharedReads
  if (signal) pendingComparisons.set(signal, reads)
  const pending = reads.get(key)
  if (pending) return pending
  const request = cancellableRead<CompareContents>('svn_compare_contents', args, signal)
    .then(pair => {
      if (!isGitRepository(workspacePath) && typeof oldRev === 'number' && file.includes('://') && /@\d+$/.test(file)
          && (newRev === undefined || typeof newRev === 'number') && pair.original.length + pair.modified.length <= 2_000_000) {
        if (historicalContents.size >= 4) historicalContents.delete(historicalContents.keys().next().value!)
        historicalContents.set(key, pair)
      }
      return pair
    }).finally(() => reads.delete(key))
  reads.set(key, request)
  return request
}
