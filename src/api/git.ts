import { invoke } from '@tauri-apps/api/core'
export interface GitFile { path: string; code: string; conflicted: boolean }
export interface GitPending { base: string; parent?: string | null; commit: string; branch: string; remote: string; target: string; files: string[] }
export interface GitSnapshot {
  root: string; branch: string; head: string; remote: string; files: GitFile[]; branches: string[]; author_name: string; author_email: string
  state: { pending: GitPending | null; update: { base: string; incoming: string; stash: string | null; phase: string } | null }
}
export const repositoryKind = (path: string) => invoke<'svn' | 'git'>('repository_kind', { path })
export const gitConfigure = (executable?: string) => invoke<string>('git_configure', { executable: executable || null })
export const gitSnapshot = (path: string) => invoke<GitSnapshot>('git_snapshot', { path })
export const gitSubmit = (path: string, files: string[], message: string) => invoke<string>('git_submit', { path, files, message })
export const gitUpdate = (path: string, action: 'start' | 'continue' | 'abort' | 'finish-reviewed') => invoke<string>('git_update', { path, action })
export const gitDiff = (path: string, file: string) => invoke<string>('git_diff', { path, file })
export const gitHistory = (path: string) => invoke<GitLogEntry[]>('git_history', { path })
export const gitRevert = (path: string, files: string[]) => invoke<string>('git_revert', { path, files })
export const gitResolve = (path: string, files: string[]) => invoke<string>('git_resolve', { path, files })
export const gitBranch = (path: string, name: string, create: boolean) => invoke<string>('git_branch', { path, name, create })
export const gitCreate = (path: string, url?: string) => invoke<string>('git_create', { path, url: url || null })

export const gitConfigureRemote = (path: string, url: string, branch: string) => invoke<string>('git_configure_remote', { path, url, branch })
export const gitConfigureAuthor = (path: string, name: string, email: string) => invoke<string>('git_configure_author', { path, name, email })

export const gitConflictDetails = (workspacePath: string, file: string) => invoke<import('@/types').ConflictDetails>('git_conflict_details', { path: workspacePath, file })
export const gitApplyConflict = (workspacePath: string, file: string, resolution: import('@/types').ConflictResolution) => invoke<string>('git_apply_conflict', { path: workspacePath, file, resolution })

export interface GitLogEntry { oid: string; author: string; date: string; message: string }
export const gitCommitDiff = (path: string, oid: string) => invoke<string>('git_commit_diff', { path, oid })
export const gitRestoreRevision = (path: string, oid: string, file: string) => invoke<string>('git_restore_revision', { path, oid, file })

export const repositoryRoot = (path: string) => invoke<string>('repository_root', { path })

export interface GitRepositorySettings {
  branch: string
  branches: string[]
  remote_name: string
  remote_url: string
  remote_branch: string
  author_name: string
  author_email: string
  token: string
  blocked: boolean
  has_local_changes: boolean
}
export interface GitRepositorySettingsEdit {
  token: string
  remote_url: string | null
  remote_branch: string
  author_name: string
  author_email: string
}
export const gitRepositorySettings = (path: string) => invoke<GitRepositorySettings>('git_repository_settings', { path })
export const gitSaveRepositorySettings = (path: string, edit: GitRepositorySettingsEdit) => invoke<GitRepositorySettings>('git_save_repository_settings', { path, edit })

export interface GitRuntimeInfo { path: string; version: string; source: 'custom' | 'system' | 'managed' }
export const gitRuntimeInfo = () => invoke<GitRuntimeInfo | null>('git_runtime_info')
