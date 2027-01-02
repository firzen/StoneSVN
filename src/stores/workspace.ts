import { defineStore } from 'pinia'
import { ref, shallowRef, computed } from 'vue'
import type { SvnStatus, SvnInfo } from '@/types'
import { invalidateWorkspaceSnapshot } from '@/utils/workspaceSnapshot'
import type { GitignorePattern } from '@/utils/gitignore'
import { sameStatusSnapshot } from '@/utils/statusSnapshot'

const LAST_WORKSPACE_KEY = 'orcasvn-last-workspace'
const RECENT_WORKSPACES_KEY = 'orcasvn-recent-workspaces'
const ORGANIZATION_KEY = 'stonesvn-workspace-organization-v1'
const PROJECT_SUMMARIES_KEY = 'orcasvn-project-summaries'
type ProjectSummary = { count: number; scannedAt: number }

function readProjectSummaries(): Record<string, ProjectSummary> {
  try {
    const stored = JSON.parse(localStorage.getItem(PROJECT_SUMMARIES_KEY) || '{}')
    if (!stored || typeof stored !== 'object' || Array.isArray(stored)) return {}
    return Object.fromEntries(Object.entries(stored).filter((entry): entry is [string, ProjectSummary] => {
      const value = entry[1] as ProjectSummary | null
      return !!value && Number.isInteger(value.count) && value.count >= 0
        && Number.isFinite(value.scannedAt) && value.scannedAt > 0
    }))
  } catch { return {} }
}

function readRecentWorkspaces(): string[] {
  try {
    const stored = JSON.parse(localStorage.getItem(RECENT_WORKSPACES_KEY) || '[]')
    if (Array.isArray(stored)) {
      return [...new Set(stored.filter((path): path is string => typeof path === 'string' && path.length > 0))]
    }
  } catch {
    // Ignore malformed data from older/manual installations.
  }
  return []
}

interface WorkspaceGroup { id: string; name: string; collapsed: boolean }
interface WorkspaceOrganization {
  groups: WorkspaceGroup[]
  names: Record<string, string>
  membership: Record<string, string>
  ungroupedCollapsed: boolean
}
function readOrganization(): WorkspaceOrganization {
  const result: WorkspaceOrganization = { groups: [], names: {}, membership: {}, ungroupedCollapsed: false }
  try {
    const saved = JSON.parse(localStorage.getItem(ORGANIZATION_KEY) || '{}')
    const ids = new Set<string>()
    if (Array.isArray(saved.groups)) for (const group of saved.groups) {
      if (!group || typeof group.id !== 'string' || !group.id || ids.has(group.id)
        || typeof group.name !== 'string' || !group.name.trim()) continue
      ids.add(group.id)
      result.groups.push({ id: group.id, name: group.name.trim(), collapsed: group.collapsed === true })
    }
    for (const key of ['names', 'membership'] as const) {
      if (saved[key] && typeof saved[key] === 'object' && !Array.isArray(saved[key])) {
        result[key] = Object.fromEntries(Object.entries(saved[key]).filter((entry): entry is [string, string] =>
          typeof entry[1] === 'string' && (key === 'names' ? !!entry[1].trim() : ids.has(entry[1]))))
      }
    }
    result.ungroupedCollapsed = saved.ungroupedCollapsed === true
  } catch { /* Older installations start with all working copies ungrouped. */ }
  return result
}

export const useWorkspaceStore = defineStore('workspace', () => {
  const organization = ref(readOrganization())
  const currentPath = ref<string | null>(null)
  const repositoryKind = ref<'svn' | 'git' | 'detecting'>('svn')
  const gitState = ref<import('@/api/git').GitSnapshot['state'] | null>(null)
  const recentWorkspaces = ref<string[]>(readRecentWorkspaces())
  const svnInfo = ref<SvnInfo | null>(null)
  const mergeMessages = ref<Record<string, string>>({})
  const statusList = shallowRef<SvnStatus[]>([])
  const isLoading = ref(false)
  const statusIsStale = ref(false)
  const error = ref<string | null>(null)
  const gitignorePatterns = ref<GitignorePattern[]>([])
  const operationBusy = ref(false)
  const projectSummaries = ref<Record<string, ProjectSummary>>(readProjectSummaries())
  const commitDrafts = ref<Record<string, { message: string; files: string[]; search: string; filter: 'all' | 'committable' | 'unversioned'; scroll?: number; collapsed?: string[]; activeRow?: string }>>({})

  const hasChanges = computed(() => {
    return statusList.value.some(s => s.status_code !== 'normal' && s.status_code !== '')
  })

  const modifiedCount = computed(() => {
    return statusList.value.filter(s => s.status_code === 'modified').length
  })

  const changedCount = computed(() => {
    const changedStatuses = new Set(['modified', 'added', 'deleted', 'replaced'])
    return statusList.value.filter(s => changedStatuses.has(s.status_code) || s.prop_status === 'modified').length
  })

  const addedCount = computed(() => {
    return statusList.value.filter(s => s.status_code === 'added').length
  })

  const deletedCount = computed(() => {
    return statusList.value.filter(s => s.status_code === 'deleted').length
  })

  const unversionedCount = computed(() => {
    return statusList.value.filter(s => s.status_code === 'unversioned').length
  })

  const conflictedCount = computed(() => {
    return new Set(statusList.value.filter(s => s.status_code === 'conflicted' || s.prop_status === 'conflicted').map(s => s.path)).size
  })

  const missingCount = computed(() => {
    return statusList.value.filter(s => s.status_code === 'missing').length
  })

  function saveOrganization() {
    localStorage.setItem(ORGANIZATION_KEY, JSON.stringify(organization.value))
  }
  function workspaceName(path: string) {
    return organization.value.names[path] || path.split(/[\\/]/).filter(Boolean).pop() || path
  }
  function projectGroup(path: string) { return organization.value.membership[path] || '' }
  function groupPaths(id: string) { return recentWorkspaces.value.filter(path => projectGroup(path) === id) }
  function setWorkspaceName(path: string, name: string) {
    if (name.trim()) organization.value.names[path] = name.trim()
    else delete organization.value.names[path]
    saveOrganization()
  }
  function saveGroup(name: string, id?: string) {
    const trimmed = name.trim()
    if (!trimmed || organization.value.groups.some(group => group.id !== id && group.name === trimmed)) return false
    const group = organization.value.groups.find(group => group.id === id)
    if (group) group.name = trimmed
    else organization.value.groups.push({ id: crypto.randomUUID(), name: trimmed, collapsed: false })
    saveOrganization()
    return true
  }
  function removeGroup(id: string) {
    organization.value.groups = organization.value.groups.filter(group => group.id !== id)
    for (const path of Object.keys(organization.value.membership)) {
      if (projectGroup(path) === id) delete organization.value.membership[path]
    }
    saveOrganization()
  }
  function moveGroup(id: string, offset: number) {
    const groups = organization.value.groups
    const index = groups.findIndex(group => group.id === id)
    if (index < 0 || !groups[index + offset]) return
    const [group] = groups.splice(index, 1)
    groups.splice(index + offset, 0, group)
    saveOrganization()
  }
  function toggleGroup(id: string) {
    const group = organization.value.groups.find(group => group.id === id)
    if (group) group.collapsed = !group.collapsed
    else if (!id) organization.value.ungroupedCollapsed = !organization.value.ungroupedCollapsed
    saveOrganization()
  }
  function assignGroup(path: string, id: string) {
    if (!recentWorkspaces.value.includes(path) || (id && !organization.value.groups.some(group => group.id === id))) return
    if (id) organization.value.membership[path] = id
    else delete organization.value.membership[path]
    saveOrganization()
  }

  function rememberWorkspace(path: string) {
    if (!recentWorkspaces.value.includes(path)) recentWorkspaces.value.push(path)
    localStorage.setItem(RECENT_WORKSPACES_KEY, JSON.stringify(recentWorkspaces.value))
    localStorage.setItem(LAST_WORKSPACE_KEY, path)
  }

  function setCurrentPath(path: string, remember = true) {
    currentPath.value = path
    if (remember) rememberWorkspace(path)
  }

  function getLastWorkspacePath() {
    return localStorage.getItem(LAST_WORKSPACE_KEY)
  }

  function setStatusList(list: SvnStatus[]) {
    if (!sameStatusSnapshot(statusList.value, list)) statusList.value = list
  }

  function setSvnInfo(info: SvnInfo | null) {
    svnInfo.value = info
  }

  function setStatusIsStale(value: boolean, filterOnly = false) {
    statusIsStale.value = value
    if (!value && currentPath.value) {
      if (!filterOnly && mergeMessages.value[currentPath.value] && !statusList.value.some(file =>
        file.path === '.' && ['modified', 'conflicted'].includes(file.prop_status))) {
        delete mergeMessages.value[currentPath.value]
      }
      projectSummaries.value[currentPath.value] = {
        count: statusList.value.filter(file => !['normal', 'none', ''].includes(file.status_code)
          || ['modified', 'conflicted'].includes(file.prop_status)).length,
        scannedAt: filterOnly ? projectSummaries.value[currentPath.value]?.scannedAt ?? 0 : Date.now(),
      }
      saveProjectSummaries()
    }
  }

  function saveProjectSummaries() {
    try { localStorage.setItem(PROJECT_SUMMARIES_KEY, JSON.stringify(projectSummaries.value)) }
    catch { /* A cached count must not fail a successful SVN scan. */ }
  }

  function setOperationBusy(value: boolean) { operationBusy.value = value }

  function moveProject(path: string, target: string) {
    const paths = [...recentWorkspaces.value]
    const from = paths.indexOf(path), to = paths.indexOf(target)
    if (projectGroup(path) !== projectGroup(target) || from < 0 || to < 0 || from === to) return
    paths.splice(from, 1)
    paths.splice(to, 0, path)
    recentWorkspaces.value = paths
    localStorage.setItem(RECENT_WORKSPACES_KEY, JSON.stringify(paths))
  }

  function setLoading(value: boolean) {
    isLoading.value = value
  }

  function setError(value: string | null) {
    error.value = value
  }

  function setGitignorePatterns(patterns: GitignorePattern[]) {
    gitignorePatterns.value = patterns
  }

  function clearWorkspace() {
    localStorage.removeItem(LAST_WORKSPACE_KEY)
    currentPath.value = null
    repositoryKind.value = 'svn'
    gitState.value = null
    svnInfo.value = null
    statusList.value = []
    statusIsStale.value = false
    error.value = null
    gitignorePatterns.value = []
  }

  function removeRecentWorkspace(path: string) {
    invalidateWorkspaceSnapshot(path)
    recentWorkspaces.value = recentWorkspaces.value.filter(item => item !== path)
    delete organization.value.names[path]
    delete organization.value.membership[path]
    saveOrganization()
    delete projectSummaries.value[path]
    saveProjectSummaries()
    localStorage.setItem(RECENT_WORKSPACES_KEY, JSON.stringify(recentWorkspaces.value))
    if (currentPath.value === path) clearWorkspace()
  }

  return {
    organization, workspaceName, projectGroup, groupPaths, setWorkspaceName, saveGroup, removeGroup, moveGroup, toggleGroup, assignGroup,
    currentPath,
    repositoryKind,
    gitState,
    recentWorkspaces,
    projectSummaries,
    commitDrafts,
    operationBusy,
    setOperationBusy,
    moveProject,
    svnInfo,
    statusList,
    mergeMessages,
    isLoading,
    statusIsStale,
    setStatusIsStale,
    error,
    hasChanges,
    modifiedCount,
    changedCount,
    addedCount,
    deletedCount,
    unversionedCount,
    conflictedCount,
    missingCount,
    gitignorePatterns,
    setCurrentPath,
    rememberWorkspace,
    removeRecentWorkspace,
    getLastWorkspacePath,
    setStatusList,
    setSvnInfo,
    setLoading,
    setError,
    setGitignorePatterns,
    clearWorkspace,
  }
})
