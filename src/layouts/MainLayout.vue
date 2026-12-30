<template>
  <div class="fork-shell">
    <header class="fork-toolbar">
      <div class="toolbar-brand">
        <button class="brand-button" aria-label="StoneSVN" :disabled="workspaceStore.operationBusy" @click="navigateTo('workspace')">
          <span class="brand-mark">
            <img src="/stone.svg" alt="" aria-hidden="true" />
          </span>
          <span class="brand-name">StoneSVN</span>
        </button>
      </div>
      <nav class="toolbar-actions" :aria-label="$t('workspace.application')">
        <button class="tool-button" :class="{ active: routeName === 'workspace' }" :aria-current="routeName === 'workspace' ? 'page' : undefined" :title="workspaceTitle" :aria-label="workspaceTitle" :disabled="workspaceStore.operationBusy" @click="navigateTo('workspace')">
          <el-icon><FolderOpened /></el-icon><span>{{ $t('menu.workspace') }}</span>
          <span v-if="workspaceStore.conflictedCount > 0" class="incoming-badge conflict-badge" aria-hidden="true">{{ workspaceStore.conflictedCount > 99 ? '99+' : workspaceStore.conflictedCount }}</span>
        </button>
        <button class="tool-button" :class="{ active: routeName === 'log' }" :aria-current="routeName === 'log' ? 'page' : undefined" :title="$t('menu.log')" :disabled="workspaceStore.operationBusy" @click="navigateTo('log')">
          <el-icon><GitBranch /></el-icon><span>{{ $t('menu.log') }}</span>
        </button>
        <button class="tool-button" :class="{ active: routeName === 'properties' }" :aria-current="routeName === 'properties' ? 'page' : undefined" :title="$t('properties.title')" :disabled="workspaceStore.operationBusy" @click="navigateTo('properties')">
          <el-icon><PropertyIcon /></el-icon><span>{{ $t('properties.title') }}</span>
        </button>
        <span class="toolbar-divider" aria-hidden="true"></span>
        <button class="tool-button" :class="{ active: routeName === 'update' }" :aria-current="routeName === 'update' ? 'page' : undefined" :title="incomingTitle" :aria-label="incomingTitle" :disabled="workspaceStore.operationBusy" @click="navigateTo('update')">
          <el-icon><RefreshRight /></el-icon><span>{{ $t('menu.update') }}</span>
          <span v-if="incomingTotal > 0" class="incoming-badge" aria-hidden="true">{{ incomingTotal > 99 ? '99+' : incoming.count.value }}</span>
        </button>
        <button class="tool-button" :class="{ active: routeName === 'commit' }" :aria-current="routeName === 'commit' ? 'page' : undefined" :title="$t('menu.commit')" :disabled="workspaceStore.operationBusy" @click="navigateTo('commit')">
          <el-icon><Upload /></el-icon><span>{{ $t('menu.commit') }}</span>
        </button>
        <button class="tool-button" :class="{ active: routeName === 'stash' }" :aria-current="routeName === 'stash' ? 'page' : undefined" :title="$t('menu.stash')" :disabled="workspaceStore.operationBusy" @click="navigateTo('stash')">
          <el-icon><Archive /></el-icon><span>{{ $t('menu.stash') }}</span>
        </button>
        <span class="toolbar-divider" aria-hidden="true"></span>
        <button
          class="tool-button"
          :class="{ 'is-refreshing': workspaceStore.isLoading }"
          :aria-busy="workspaceStore.isLoading"
          :aria-label="$t('menu.refresh')"
          :title="$t('menu.refresh')"
          @click="refreshCurrentView"
          :disabled="workspaceStore.isLoading || workspaceStore.operationBusy"
        >
          <el-icon><Refresh /></el-icon>
          <span>{{ $t('menu.refresh') }}</span>
        </button>
        <el-dropdown
          trigger="click"
          popper-class="toolbar-dropdown"
          :disabled="!workspaceStore.currentPath"
          @command="openCurrentWorkspaceIn"
        >
          <button
            class="open-in-trigger"
            :disabled="!workspaceStore.currentPath"
            :aria-label="$t('menu.openIn')"
            :title="$t('menu.openIn')"
          >
            <el-icon class="open-in-app-icon"><OpenIn /></el-icon>
            <span class="open-in-label">{{ $t('menu.openIn') }}</span>
          </button>
          <template #dropdown>
            <el-dropdown-menu>
              <el-dropdown-item command="explorer" :class="{ 'is-current-target': selectedOpenTarget === 'explorer' }">
                <el-icon><component :is="openTargetIcons.explorer" /></el-icon>
                {{ $t('openIn.explorer') }}
              </el-dropdown-item>
              <el-dropdown-item command="vscode" :class="{ 'is-current-target': selectedOpenTarget === 'vscode' }">
                <el-icon><component :is="openTargetIcons.vscode" /></el-icon>
                {{ $t('openIn.vscode') }}
              </el-dropdown-item>
              <el-dropdown-item command="terminal" :class="{ 'is-current-target': selectedOpenTarget === 'terminal' }">
                <el-icon><component :is="openTargetIcons.terminal" /></el-icon>
                {{ $t('openIn.terminal') }}
              </el-dropdown-item>
            </el-dropdown-menu>
          </template>
        </el-dropdown>
      </nav>
      <div class="toolbar-group toolbar-group-right">
        <button class="tool-button" :class="{ active: routeName === 'settings' }" :title="$t('menu.settings')" :disabled="workspaceStore.operationBusy" @click="navigateTo('settings')">
          <el-icon><Setting /></el-icon><span>{{ $t('menu.settings') }}</span>
        </button>
        <LanguageSwitcher class="toolbar-language" />
      </div>
    </header>

    <el-dialog :model-value="!!gitSetupPath" :title="$t('git.retryRuntime')" width="560px" append-to-body @close="cancelGitRuntime">
      <GitRuntimeSetup @ready="resumeGitWorkspace" />
    </el-dialog>
    <el-dialog
      v-model="updateDialogOpen"
      :title="$t('appUpdate.dialogTitle')"
      :width="releaseNotes ? 'min(640px, 90vw)' : 'min(420px, 90vw)'"
      append-to-body
    >
      <p>{{ $t('appUpdate.dialogVersions', { current: appVersion, latest: latestVersion }) }}</p>
      <section v-if="releaseNotes" aria-labelledby="update-release-notes-title">
        <h3 id="update-release-notes-title">{{ $t('appUpdate.releaseNotes') }}</h3>
        <div class="update-release-notes" tabindex="0">{{ releaseNotes }}</div>
      </section>
      <template #footer>
        <el-button @click="updateDialogOpen = false">{{ $t('appUpdate.later') }}</el-button>
        <el-button type="primary" @click="downloadUpdate">{{ $t('appUpdate.download') }}</el-button>
      </template>
    </el-dialog>
    <SvnBranches ref="branchesDialog" />
    <SvnRelocateAction ref="relocateDialog" />
    <el-dialog v-model="moveDialogOpen" :title="$t('workspace.moveToGroup')" width="360px">
      <p class="move-project-name">{{ movePath ? workspaceStore.workspaceName(movePath) : '' }}</p>
      <el-select v-model="moveGroupId" :aria-label="$t('workspace.moveToGroup')" style="width: 100%">
        <el-option :label="$t('workspace.ungrouped')" value="" />
        <el-option v-for="group in workspaceStore.organization.groups" :key="group.id" :label="group.name" :value="group.id" />
      </el-select>
      <template #footer><el-button @click="moveDialogOpen = false">{{ $t('common.cancel') }}</el-button><el-button type="primary" @click="confirmMove">{{ $t('common.save') }}</el-button></template>
    </el-dialog>
    <main class="fork-content">
      <aside class="shell-sidebar" :aria-label="$t('workspace.projects')" :style="{ width: `${sidebarWidth}px` }">
        <div class="project-search-row">
          <el-input v-model="projectSearch" class="project-search" clearable :placeholder="$t('workspace.searchProjects')" :aria-label="$t('workspace.searchProjects')" />
          <button class="group-action project-create-group" :title="$t('workspace.newGroup')" :aria-label="$t('workspace.newGroup')" @click="editGroup()"><el-icon><FolderAdd /></el-icon></button>
        </div>
        <div class="project-list">
          <section v-for="group in visibleGroups" :key="group.id" class="project-group">
            <div class="group-heading">
              <button class="group-toggle" :aria-expanded="!!projectSearch.trim() || !group.collapsed" :title="group.name" @click="workspaceStore.toggleGroup(group.id)"><span aria-hidden="true">{{ projectSearch.trim() || !group.collapsed ? '▾' : '▸' }}</span><strong>{{ group.name }}</strong><span>{{ group.paths.length }}</span></button>
              <el-dropdown v-if="group.id" trigger="click" @command="handleGroupCommand(group.id, $event)"><button class="group-action" :aria-label="$t('workspace.groupActions')">⋯</button><template #dropdown><el-dropdown-menu>
                <el-dropdown-item command="rename">{{ $t('workspace.renameGroup') }}</el-dropdown-item>
                <el-dropdown-item command="up" :disabled="group.id === workspaceStore.organization.groups[0]?.id">{{ $t('workspace.moveUp') }}</el-dropdown-item>
                <el-dropdown-item command="down" :disabled="group.id === workspaceStore.organization.groups.slice(-1)[0]?.id">{{ $t('workspace.moveDown') }}</el-dropdown-item>
                <el-dropdown-item divided class="menu-danger" command="remove">{{ $t('workspace.deleteGroup') }}</el-dropdown-item>
              </el-dropdown-menu></template></el-dropdown>
            </div>
            <div v-show="projectSearch.trim() || !group.collapsed" class="project-entries">
              <el-dropdown v-for="path in group.paths" :key="path" trigger="contextmenu"
                :ref="(el: unknown) => registerProjectMenu(path, el)" popper-class="app-context-menu" :show-arrow="false"
                placement="bottom-start" max-height="calc(100vh - 32px)" :popper-options="projectMenuOptions"
                @command="handleProjectCommand(path, $event)">
                <button class="project-item" @contextmenu.capture="prepareProjectMenu(path, $event)" @keydown.capture="menuPoint = null" :class="{ active: path === workspaceStore.currentPath }" :aria-pressed="path === workspaceStore.currentPath" :title="projectTitle(path)" :disabled="workspaceStore.operationBusy" draggable="true" @dragstart="draggedProject = path" @dragend="draggedProject = null" @dragover.prevent @drop.prevent="dropProject(path)" @click="switchProject(path)">
                  <el-icon><Folder /></el-icon>
                  <span class="project-copy"><strong>{{ workspaceStore.workspaceName(path) }}</strong><small>{{ path }}</small></span>
                  <span v-if="workspaceStore.projectSummaries[path]" class="project-count" :title="$t('workspace.lastScanned')">{{ workspaceStore.projectSummaries[path].count }}</span>
                </button>
                <template #dropdown>
                  <el-dropdown-menu>
                    <el-dropdown-item :icon="FolderOpenedIcon" command="open">{{ $t('openIn.explorer') }}</el-dropdown-item>
                    <el-dropdown-item :icon="CopyDocument" command="copy">{{ $t('workspace.copyPath') }}</el-dropdown-item>
                    <el-dropdown-item v-if="menuSvnPath === path" :icon="Link" command="copy-svn-url">{{ $t('workspace.copySvnUrl') }}</el-dropdown-item>
                    <el-dropdown-item v-if="menuSvnPath === path" :icon="GitBranch" command="branches" :disabled="workspaceStore.operationBusy || workspaceStore.isLoading">{{ $t('svnTools.title') }}</el-dropdown-item>
                    <el-dropdown-item v-if="menuSvnPath === path" :icon="SwapHoriz" command="relocate" :disabled="workspaceStore.operationBusy || workspaceStore.isLoading">{{ $t('svnActions.relocate') }}</el-dropdown-item>
                    <el-dropdown-item divided :icon="Edit" command="rename">{{ $t('workspace.editDisplayName') }}</el-dropdown-item>
                    <el-dropdown-item :icon="DriveFileMove" command="move">{{ $t('workspace.moveToGroup') }}</el-dropdown-item>
                    <el-dropdown-item :icon="ArrowUp" command="up" :disabled="path === workspaceStore.groupPaths(group.id)[0]">{{ $t('workspace.moveUp') }}</el-dropdown-item>
                    <el-dropdown-item :icon="ArrowDown" command="down" :disabled="path === workspaceStore.groupPaths(group.id).slice(-1)[0]">{{ $t('workspace.moveDown') }}</el-dropdown-item>
                    <el-dropdown-item divided class="menu-danger" :icon="Minus" command="remove" :disabled="workspaceStore.operationBusy || workspaceStore.isLoading">{{ $t('workspace.removeWorkspace') }}</el-dropdown-item>
                  </el-dropdown-menu>
                </template>
              </el-dropdown>
            <p v-if="!group.paths.length" class="project-empty">{{ $t('workspace.emptyGroup') }}</p>
            </div>
          </section>
          <p v-if="projectSearch.trim() && !visibleGroups.length" class="project-empty">{{ $t('workspace.noMatchingProjects') }}</p>
          <p v-if="!workspaceStore.recentWorkspaces.length && !projectSearch.trim()" class="project-empty">{{ $t('workspace.noWorkspace') }}</p>
        </div>
        <div class="project-add-actions">
          <button class="project-add" :disabled="workspaceStore.operationBusy" @click="addProject"><el-icon><Plus /></el-icon><span>{{ $t('workspace.addWorkingCopy') }}</span></button>
          <button class="project-add" :aria-current="routeName === 'checkout' ? 'page' : undefined" :disabled="workspaceStore.operationBusy" @click="navigateTo('checkout')"><el-icon><Download /></el-icon><span>{{ $t('workspace.addRemoteCopy') }}</span></button>
        </div>
        <div class="sidebar-resizer" role="separator" aria-orientation="vertical" :aria-label="$t('workspace.resizeProjects')" :aria-valuenow="sidebarWidth" :aria-valuemin="200" :aria-valuemax="360" tabindex="0" @pointerdown="startSidebarResize" @keydown.left.prevent="resizeSidebar(sidebarWidth - 8)" @keydown.right.prevent="resizeSidebar(sidebarWidth + 8)"></div>
      </aside>

      <section class="route-workbench">
        <header class="route-header">
          <div class="route-title">
            <span class="route-accent"></span>
            <strong :title="repositoryName">{{ repositoryName }}</strong>
            <span class="route-page">/ {{ currentRouteTitle }}</span>
          </div>
          <div class="route-header-tools">
            <div id="property-page-actions" v-show="routeName === 'properties'" class="route-header-actions"></div>
            <div id="update-page-actions" v-show="routeName === 'update'" class="route-header-actions"></div>
            <span v-if="routeName !== 'update'" class="route-repository">{{ workspaceStore.operationBusy ? $t('workspace.operationRunning') : repositoryRevision }}</span>
          </div>
        </header>
        <div class="workspace-feedback">
          <el-alert v-if="workspaceStore.error" :title="workspaceStore.error" type="error" show-icon :closable="false" />
        </div>
        <div class="route-content">
          <router-view v-if="workspaceStore.repositoryKind !== 'detecting'" v-slot="{ Component, route }">
            <keep-alive :include="cachedViews">
              <component :is="Component" :key="route.path" ref="routeView" />
            </keep-alive>
          </router-view>
        </div>
      </section>
    </main>

    <footer class="fork-status">
      <span>{{ workspaceStore.currentPath || $t('workspace.noWorkspace') }}</span>
      <div>
        <span v-if="workspaceStore.hasChanges">{{ $t('workspace.changeCount', { count: workspaceStore.statusList.length }) }}</span>
        <span v-if="workspaceStore.svnInfo">{{ revisionText(workspaceStore.svnInfo.revision) }}</span>
        <button
          v-if="updateState === 'available'"
          type="button"
          class="version-update"
          :title="$t('appUpdate.viewRelease')"
          @click="openReleasePage"
        >
          v{{ appVersion }}
          <span class="update-dot" aria-hidden="true"></span>
          {{ $t('appUpdate.available', { version: latestVersion }) }}
        </button>
        <span v-else>v{{ appVersion }}</span>
      </div>
    </footer>
  </div>
</template>

<script setup lang="ts">
import { revisionText } from '@/utils/revision'
import GitRuntimeSetup from '@/components/GitRuntimeSetup.vue'
import { computed, onMounted, onUnmounted, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { useI18n } from 'vue-i18n'
import { ElMessageBox } from 'element-plus/es/components/message-box/index'
import { ElMessage } from 'element-plus/es/components/message/index'
import { useExplorer } from '@/composables/useExplorer'
import { useSettings } from '@/composables/useSettings'
import { invoke } from '@tauri-apps/api/core'
import { listen, type UnlistenFn } from '@tauri-apps/api/event'
import { repositoryKind } from '@/api/git'
import SvnBranches from '@/components/SvnBranches.vue'
import SvnRelocateAction from '@/components/SvnRelocateAction.vue'
import { launchWorkspacePath, openWorkspaceTarget, svnInfo, type OpenWorkspaceTarget } from '@/api/svn'
import { useWorkspaceStore } from '@/stores/workspace'
import { writeClipboardText } from '@/utils/clipboard'
import { useWorkspace } from '@/composables/useWorkspace'
import { useUpdateCheck } from '@/composables/useUpdateCheck'
import { useIncomingUpdates, incomingCheckIntervalMs } from '@/composables/useIncomingUpdates'
import LanguageSwitcher from '@/components/LanguageSwitcher.vue'
import {
  Archive,
  ArrowDown,
  ArrowUp,
  CopyDocument,
  DriveFileMove,
  Edit,
  Link,
  Minus,
  SwapHoriz,
  FolderAdd,
  GitBranch,
  Properties as PropertyIcon,
  Code,
  OpenIn,
  FolderOpened as FolderOpenedIcon,
  Terminal,
} from '@/components/icons/materialIcons'

const router = useRouter()
const route = useRoute()
const { t } = useI18n()
const workspaceStore = useWorkspaceStore()
const { loadWorkspace, openWorkspace, refreshStatus, refreshStatusIfStale, restoreLastWorkspace } = useWorkspace()
const {
  currentVersion: appVersion,
  state: updateState,
  latestVersion,
  releaseNotes,
  checkAndShowUpdate,
  updateDialogOpen,
  openReleasePage,
} = useUpdateCheck()
async function downloadUpdate() {
  try {
    await openReleasePage()
    updateDialogOpen.value = false
  } catch (error) {
    ElMessage.error(String(error))
  }
}

const gitSetupPath = ref('')
const gitChallenge = ref<{ resume: () => void; cancel: () => void } | null>(null)
const requestGitRuntime = (event: Event) => { const detail = (event as CustomEvent<{ path: string; resume: () => void; cancel: () => void }>).detail; gitChallenge.value = detail; gitSetupPath.value = detail.path }
const resumeGitWorkspace = () => { const challenge = gitChallenge.value; gitChallenge.value = null; gitSetupPath.value = ''; challenge?.resume() }
const cancelGitRuntime = () => { const challenge = gitChallenge.value; gitChallenge.value = null; gitSetupPath.value = ''; challenge?.cancel() }
const routeView = ref<{ refresh?: () => void | Promise<void> } | null>(null)
const incoming = useIncomingUpdates()
const workspaceTitle = computed(() => workspaceStore.conflictedCount > 0
  ? t('conflicts.badgeHint', { count: workspaceStore.conflictedCount }) : t('menu.workspace'))
const incomingTotal = computed(() => incoming.state.value?.total || 0)
const incomingTitle = computed(() => {
  const state = incoming.state.value
  if (state?.status === 'failed') return state.total !== null
    ? t('update.badgeFailed', { count: incoming.count.value }) : t('update.checkFailed')
  return incomingTotal.value > 0 ? t('update.badgeHint', { count: incoming.count.value }) : t('menu.update')
})
const refreshCurrentView = async () => {
  const path = workspaceStore.currentPath
  try {
    if (routeName.value === 'properties') await routeView.value?.refresh?.()
    else if (routeName.value === 'log') await Promise.all([refreshStatus(), routeView.value?.refresh?.()])
    else await refreshStatus()
  } finally {
    if (routeName.value === 'properties' && path && workspaceStore.currentPath === path) void incoming.check(path, true, true)
  }
}
const checkIncomingSilently = () => {
  if (document.hidden || !workspaceStore.currentPath || workspaceStore.isLoading || workspaceStore.operationBusy) return
  void incoming.check(workspaceStore.currentPath)
}
watch(() => workspaceStore.currentPath, (_, previous) => {
  if (previous) incoming.invalidate(previous)
}, { flush: 'sync' })
watch(() => workspaceStore.operationBusy, busy => {
  if (busy && workspaceStore.currentPath) incoming.invalidate(workspaceStore.currentPath)
}, { flush: 'sync' })
watch(() => [workspaceStore.currentPath, workspaceStore.isLoading, workspaceStore.operationBusy], checkIncomingSilently)
// Coalesce visibility/focus events and defer scans until mutations finish.
let activationRefreshPending = false
let activationRefreshTimer: number | undefined
const flushActivationRefresh = () => {
  if (!activationRefreshPending || document.hidden || workspaceStore.isLoading || workspaceStore.operationBusy) return
  activationRefreshPending = false
  if (workspaceStore.currentPath) void refreshCurrentView()
}
const refreshOnActivation = () => {
  if (document.hidden) return
  activationRefreshPending = true
  if (activationRefreshTimer !== undefined) window.clearTimeout(activationRefreshTimer)
  activationRefreshTimer = window.setTimeout(() => {
    activationRefreshTimer = undefined
    flushActivationRefresh()
    checkIncomingSilently()
  }, 100)
}
watch(() => [workspaceStore.isLoading, workspaceStore.operationBusy], () => {
  if (activationRefreshTimer === undefined) flushActivationRefresh()
})
let incomingTimer: number | undefined
const handleRefreshShortcut = (event: KeyboardEvent) => {
  const isF5 = event.key === 'F5' && !event.metaKey && !event.ctrlKey && !event.altKey && !event.shiftKey
  const isCommandR = event.metaKey && event.key.toLowerCase() === 'r' && !event.ctrlKey && !event.altKey && !event.shiftKey
  if (!isF5 && !isCommandR) return
  event.preventDefault()
  if (event.repeat || workspaceStore.isLoading || workspaceStore.operationBusy) return
  void refreshCurrentView()
}
const cachedViews = ref(['WorkspaceView', 'LogView', 'UpdateView', 'PropertiesView'])
const statusRefreshIntervalMs = 60_000
let statusRefreshTimer: number | undefined
const selectedOpenTarget = ref<OpenWorkspaceTarget>('explorer')
const openTargetIcons = {
  explorer: FolderOpenedIcon,
  vscode: Code,
  terminal: Terminal,
} satisfies Record<OpenWorkspaceTarget, typeof FolderOpenedIcon>

const repositoryName = computed(() => {
  const path = workspaceStore.currentPath
  if (!path) return t('workspace.welcomeRepository')
  return workspaceStore.workspaceName(path)
})

const projectSearch = ref('')
const visibleGroups = computed(() => {
  const query = projectSearch.value.trim().toLocaleLowerCase()
  return [...workspaceStore.organization.groups, { id: '', name: t('workspace.ungrouped'), collapsed: workspaceStore.organization.ungroupedCollapsed }]
    .map(group => ({ ...group, paths: workspaceStore.groupPaths(group.id).filter(path => !query || `${workspaceStore.workspaceName(path)} ${path}`.toLocaleLowerCase().includes(query)) }))
    .filter(group => !query || group.paths.length > 0)
})
const moveDialogOpen = ref(false)
const movePath = ref('')
const moveGroupId = ref('')
const confirmMove = () => {
  workspaceStore.assignGroup(movePath.value, moveGroupId.value)
  moveDialogOpen.value = false
}
const editGroup = async (id?: string) => {
  try {
    const answer = await ElMessageBox.prompt(t('workspace.groupName'), t(id ? 'workspace.renameGroup' : 'workspace.newGroup'), {
      inputValue: workspaceStore.organization.groups.find(group => group.id === id)?.name || '',
      confirmButtonText: t('common.save'), cancelButtonText: t('common.cancel'),
      inputValidator: value => !!value?.trim() && !workspaceStore.organization.groups.some(group => group.id !== id && group.name === value.trim()) || t('workspace.invalidGroupName'),
    })
    workspaceStore.saveGroup(answer.value, id)
  } catch (error) { if (error !== 'cancel' && error !== 'close') ElMessage.error(String(error)) }
}
const handleGroupCommand = (id: string, command: string) => {
  try {
    if (command === 'rename') void editGroup(id)
    if (command === 'up' || command === 'down') workspaceStore.moveGroup(id, command === 'up' ? -1 : 1)
    if (command === 'remove') { workspaceStore.removeGroup(id); ElMessage.success(t('workspace.groupRemoved')) }
  } catch (error) { ElMessage.error(String(error)) }
}

const repositoryRevision = computed(() => workspaceStore.svnInfo ? revisionText(workspaceStore.svnInfo.revision) : 'StoneSVN')

const routeName = computed(() => String(route.name || 'workspace'))
const currentRouteTitle = computed(() => {
  const titleKey = route.meta.title
  return t(typeof titleKey === 'string' ? titleKey : 'menu.workspace')
})

const navigateTo = (name: string) => {
  if (!workspaceStore.operationBusy) return router.push({ name })
}

const switchProject = async (path: string) => {
  if (workspaceStore.operationBusy || path === workspaceStore.currentPath) return
  if (!(await loadWorkspace(path)) && workspaceStore.error) ElMessage.error(workspaceStore.error)
}

const addProject = async () => {
  if (workspaceStore.operationBusy) return
  if (await openWorkspace(t('workspace.selectWorkspaceTitle')) && routeName.value !== 'properties') await router.push({ name: 'workspace' })
}

const projectTitle = (path: string) => {
  const summary = workspaceStore.projectSummaries[path]
  return summary ? `${workspaceStore.workspaceName(path)}\n${path}\n${t('workspace.lastScanned')}: ${new Date(summary.scannedAt).toLocaleString()}` : `${workspaceStore.workspaceName(path)}\n${path}`
}
const draggedProject = ref<string | null>(null)
const dropProject = (target: string) => {
  if (!workspaceStore.operationBusy && draggedProject.value) workspaceStore.moveProject(draggedProject.value, target)
  draggedProject.value = null
}
const branchesDialog = ref<InstanceType<typeof SvnBranches> | null>(null)
const relocateDialog = ref<InstanceType<typeof SvnRelocateAction> | null>(null)
const menuSvnPath = ref('')
const projectMenus = new Map<string, { handleClose(): void }>()
function registerProjectMenu(path: string, dropdown: unknown) {
  if (dropdown) projectMenus.set(path, dropdown as { handleClose(): void })
  else projectMenus.delete(path)
}
let lastMenuPath = ''
let menuRequest = 0
// Anchor at the pointer while keeping the project button as the keyboard trigger.
const menuPoint = ref<{ x: number; y: number } | null>(null)
const projectMenuOptions = {
  strategy: 'fixed',
  modifiers: [
    {
      name: 'projectPointer',
      enabled: true,
      phase: 'beforeRead',
      fn({ state }: { state: { rects: { reference: DOMRect } } }) {
        if (menuPoint.value) state.rects.reference = new DOMRect(menuPoint.value.x, menuPoint.value.y, 0, 0)
      },
    },
    { name: 'offset', options: { offset: [0, 3] } },
    { name: 'flip', options: { fallbackPlacements: ['top-start'], padding: 6 } },
    { name: 'preventOverflow', options: { altAxis: true, tether: false, padding: 6 } },
  ],
}

async function prepareProjectMenu(path: string, event: MouseEvent) {
  if (lastMenuPath !== path) projectMenus.get(lastMenuPath)?.handleClose()
  lastMenuPath = path
  menuPoint.value = event.clientX || event.clientY ? { x: event.clientX, y: event.clientY } : null
  const request = ++menuRequest
  menuSvnPath.value = ''
  try {
    const kind = await repositoryKind(path)
    if (request === menuRequest && kind === 'svn') menuSvnPath.value = path
  } catch {
    // Keep local project actions available when repository detection fails.
  }
}

const handleProjectCommand = async (path: string, command: string) => {
  try {
    if (command === 'rename') {
      const answer = await ElMessageBox.prompt(t('workspace.displayNameHint'), t('workspace.editDisplayName'), {
        inputValue: workspaceStore.organization.names[path] || '',
        confirmButtonText: t('common.save'), cancelButtonText: t('common.cancel'),
      })
      workspaceStore.setWorkspaceName(path, answer.value)
    }
    if (command === 'move') {
      movePath.value = path; moveGroupId.value = workspaceStore.projectGroup(path); moveDialogOpen.value = true
    }
    if (command === 'open') await openWorkspaceTarget(path, 'explorer')
    if (command === 'branches' && menuSvnPath.value === path) await branchesDialog.value?.open(path)
    if (command === 'relocate' && menuSvnPath.value === path) await relocateDialog.value?.open(path)
    if (command === 'copy-svn-url') {
      if (await repositoryKind(path) !== 'svn') throw new Error(t('workspace.svnUrlUnavailable'))
      const { url } = await svnInfo(path)
      if (!url) throw new Error(t('workspace.svnUrlUnavailable'))
      await writeClipboardText(url)
    }
    if (command === 'copy') await writeClipboardText(path)
    if (command === 'up' || command === 'down') {
      const paths = workspaceStore.groupPaths(workspaceStore.projectGroup(path))
      const index = paths.indexOf(path)
      const target = paths[index + (command === 'up' ? -1 : 1)]
      if (target) workspaceStore.moveProject(path, target)
    }
    if (command === 'remove' && !workspaceStore.operationBusy && !workspaceStore.isLoading) {
      const active = path === workspaceStore.currentPath
      workspaceStore.removeRecentWorkspace(path)
      if (active && workspaceStore.recentWorkspaces[0]) await switchProject(workspaceStore.recentWorkspaces[0])
    }
  } catch (err) { if (err !== 'cancel' && err !== 'close') ElMessage.error(`${t('common.error')}：${err}`) }
}

const SIDEBAR_WIDTH_KEY = 'orcasvn-project-sidebar-width'
const sidebarWidth = ref(Math.max(200, Math.min(360, Number(localStorage.getItem(SIDEBAR_WIDTH_KEY)) || 240)))
const resizeSidebar = (width: number) => {
  sidebarWidth.value = Math.max(200, Math.min(360, width))
  localStorage.setItem(SIDEBAR_WIDTH_KEY, String(sidebarWidth.value))
}
const startSidebarResize = (event: PointerEvent) => {
  if (event.button !== 0) return
  const handle = event.currentTarget as HTMLElement
  const startX = event.clientX, startWidth = sidebarWidth.value
  handle.setPointerCapture(event.pointerId)
  const move = (next: PointerEvent) => resizeSidebar(startWidth + next.clientX - startX)
  const stop = () => {
    handle.removeEventListener('pointermove', move)
    handle.removeEventListener('pointerup', stop)
    handle.removeEventListener('lostpointercapture', stop)
  }
  handle.addEventListener('pointermove', move)
  handle.addEventListener('pointerup', stop)
  handle.addEventListener('lostpointercapture', stop)
}

const openCurrentWorkspaceIn = async (target: OpenWorkspaceTarget) => {
  if (!workspaceStore.currentPath) return

  try {
    await openWorkspaceTarget(workspaceStore.currentPath, target)
    selectedOpenTarget.value = target
  } catch (err) {
    ElMessage.error(`${t('common.error')}：${err}`)
  }
}

const refreshStatusSilently = async () => {
  if (routeName.value === 'properties' || !workspaceStore.currentPath || workspaceStore.isLoading) return
  await refreshStatusIfStale(statusRefreshIntervalMs)
}

const startExplorer = /^Win/.test(navigator.platform) ? useExplorer() : null
let syncingExplorerOverlays = false
let explorerOverlaysPending = false

async function syncExplorerOverlays() {
  explorerOverlaysPending = true
  if (syncingExplorerOverlays) return
  syncingExplorerOverlays = true
  try {
    while (explorerOverlaysPending && !disposed) {
      explorerOverlaysPending = false
      await invoke('set_explorer_workspaces', { paths: [...workspaceStore.recentWorkspaces] })
    }
  } catch (error) {
    console.warn('Explorer overlay sync failed', error)
  } finally {
    syncingExplorerOverlays = false
  }
}
const onMac = /^Mac/.test(navigator.platform)
let stopFinderListener: UnlistenFn | undefined
let finderReady = false
let handlingFinderAction = false
let finderRequest = 0
let finderActionPending = false
const { settings: finderSettings } = useSettings()
let syncingFinder = false
let finderSyncPending = false
let disposed = false

async function syncFinderWorkspaces() {
  finderSyncPending = true
  if (syncingFinder) return
  syncingFinder = true
  try {
    while (finderSyncPending && !disposed) {
      finderSyncPending = false
      const enabled = finderSettings.finderIntegration
      const publishStatus = enabled && workspaceStore.repositoryKind === 'svn' && !workspaceStore.statusIsStale
      try {
        await invoke('set_finder_workspaces', {
          paths: enabled ? [...workspaceStore.recentWorkspaces] : [],
          workspace: publishStatus ? workspaceStore.currentPath : null,
          entries: publishStatus ? workspaceStore.statusList : null,
        })
      } catch (error) {
        console.warn('Finder workspace sync failed', error)
      }
    }
  } finally {
    syncingFinder = false
  }
}

async function openFinderAction(): Promise<boolean> {
  if (!finderSettings.finderIntegration || handlingFinderAction || disposed || workspaceStore.operationBusy || workspaceStore.isLoading) return false
  handlingFinderAction = true
  finderActionPending = false
  try {
    const action = await invoke<{ path: string; view: 'workspace' | 'update' | 'commit' | 'log'; files: string[]; directory: string | null } | null>('take_finder_action')
      .catch(() => null)
    if (!action || disposed || !finderSettings.finderIntegration) return false
    if (workspaceStore.currentPath === action.path || await loadWorkspace(action.path)) {
      if (workspaceStore.repositoryKind === 'svn' && finderSettings.finderIntegration) {
        const request = String(++finderRequest)
        const query = action.view === 'commit'
          ? { finder: '1', request, finderWorkspace: action.path, directory: action.directory || (!action.files.length ? '.' : undefined), files: action.files }
          : action.view === 'update' || action.view === 'log' ? { targets: action.files, finderWorkspace: action.path, request, kind: action.directory || !action.files.length ? 'dir' : 'file' } : {}
        await router.push({ name: action.view, query })
      }
    }
    return true
  } finally {
    handlingFinderAction = false
    if (finderReady && finderActionPending && finderSettings.finderIntegration) void openFinderAction()
  }
}

if (startExplorer) {
  watch(() => [...workspaceStore.recentWorkspaces], () => { void syncExplorerOverlays() })
}

if (onMac) {
  watch(() => finderSettings.finderIntegration, () => {
    if (finderReady) void syncFinderWorkspaces()
  })
  watch(() => [
    [...workspaceStore.recentWorkspaces],
    workspaceStore.currentPath,
    workspaceStore.statusList,
    workspaceStore.statusIsStale,
  ], () => {
    if (finderReady && finderSettings.finderIntegration) void syncFinderWorkspaces()
  })
  watch(() => workspaceStore.operationBusy || workspaceStore.isLoading, busy => {
    if (!busy && finderReady && finderActionPending) void openFinderAction()
  })
}

onMounted(async () => {
  window.addEventListener('stonesvn-git-runtime-required', requestGitRuntime)
  window.addEventListener('keydown', handleRefreshShortcut, true)
  window.addEventListener('focus', refreshOnActivation)
  document.addEventListener('visibilitychange', refreshOnActivation)
  incomingTimer = window.setInterval(checkIncomingSilently, incomingCheckIntervalMs)
  checkIncomingSilently()
  void checkAndShowUpdate('startup')
  if (onMac) {
    stopFinderListener = await listen('finder-action', () => {
      finderActionPending = true
      if (finderReady) void openFinderAction()
    }).catch(() => undefined)
    if (disposed) {
      stopFinderListener?.()
      return
    }
  }
  if (!(onMac && await openFinderAction()) && !(startExplorer && await startExplorer())) {
    const launchPath = await launchWorkspacePath().catch(() => null)
    if (!launchPath || !(await loadWorkspace(launchPath))) await restoreLastWorkspace()
  }
  if (disposed) return
  if (onMac) {
    finderReady = true
    void syncFinderWorkspaces()
    void openFinderAction()
  }
  if (startExplorer) void syncExplorerOverlays()
  statusRefreshTimer = window.setInterval(() => {
    void refreshStatusSilently()
    if (startExplorer) void syncExplorerOverlays()
  }, statusRefreshIntervalMs)
})

onUnmounted(() => {
  disposed = true
  if (activationRefreshTimer !== undefined) window.clearTimeout(activationRefreshTimer)
  stopFinderListener?.()
  window.removeEventListener('stonesvn-git-runtime-required', requestGitRuntime)
  window.removeEventListener('keydown', handleRefreshShortcut, true)
  window.removeEventListener('focus', refreshOnActivation)
  document.removeEventListener('visibilitychange', refreshOnActivation)
  if (incomingTimer !== undefined) window.clearInterval(incomingTimer)
  if (statusRefreshTimer !== undefined) {
    window.clearInterval(statusRefreshTimer)
  }
})
</script>

<style scoped>
.update-release-notes {
  max-height: min(320px, 40vh);
  overflow: auto;
  overflow-wrap: anywhere;
  white-space: pre-wrap;
}

.fork-shell {
  display: grid;
  grid-template-rows: auto minmax(0, 1fr) var(--app-size-statusbar);
  height: 100vh;
  overflow: hidden;
  color: var(--md-sys-color-on-surface);
  background: var(--md-sys-color-surface);
}

.fork-toolbar {
  position: relative;
  display: grid;
  grid-template-columns: auto minmax(0, 1fr) auto;
  align-items: center;
  gap: 16px;
  min-height: var(--app-size-toolbar);
  padding: 4px 14px;
  background: var(--app-color-toolbar);
  border-bottom: 1px solid var(--md-sys-color-outline-variant);
  box-shadow: none;
}

.toolbar-group {
  align-items: center;
  display: flex;
  min-width: 0;
  gap: 16px;
}

.toolbar-group-right {
  justify-content: flex-end;
}

.toolbar-brand { display: flex; align-items: center; }
.toolbar-actions { display: flex; flex-wrap: nowrap; justify-content: safe center; align-items: center; gap: 6px; min-width: 0; overflow-x: auto; scrollbar-width: thin; }
.toolbar-actions > * { flex-shrink: 0; }

.brand-button {
  display: flex;
  align-items: center;
  gap: 7px;
  min-width: 112px;
  padding: 0 10px 0 0;
  border: 0;
  border-radius: var(--app-radius-md);
  color: var(--md-sys-color-on-surface);
  background: transparent;
  cursor: pointer;
  transition:
    color var(--app-transition-control),
    background-color var(--app-transition-control);
}

.brand-button:hover {
  background: var(--md-sys-state-hover);
}

.brand-mark {
  display: grid;
  place-items: center;
  width: var(--app-size-control-compact);
  height: var(--app-size-control-compact);
  border-radius: var(--app-radius-md);
  color: var(--md-sys-color-on-primary);
  background: transparent;
  box-shadow: none;
}

.brand-mark img {
  display: block;
  width: 100%;
  height: 100%;
}

.brand-name {
  font-size: 15px;
  font-weight: 700;
  letter-spacing: -.01em;
}

:global(.theme-dark .fork-toolbar .brand-button),
:global(.dark .fork-toolbar .brand-button),
:global(.theme-dark .fork-toolbar .brand-button .brand-name),
:global(.dark .fork-toolbar .brand-button .brand-name) {
  color: var(--md-sys-color-on-surface) !important;
}

:global(.theme-dark .fork-toolbar .brand-button:hover),
:global(.dark .fork-toolbar .brand-button:hover),
:global(.theme-dark .fork-toolbar .brand-button:focus-visible),
:global(.dark .fork-toolbar .brand-button:focus-visible) {
  color: var(--md-sys-color-on-surface) !important;
  background: var(--md-sys-state-hover) !important;
}

.toolbar-divider {
  width: 1px;
  height: 32px;
  align-self: center;
  margin: 0 5px;
  background: var(--md-sys-color-outline-variant);
}

.incoming-badge {
  position: absolute;
  top: 1px;
  left: calc(50% + 10px);
  box-sizing: border-box;
  min-width: 16px;
  height: 16px;
  padding: 0 3px;
  border-radius: var(--app-radius-full);
  background: #c62828;
  color: #fff;
  font-size: 10px;
  font-weight: 600;
  line-height: 16px;
  text-align: center;
  font-variant-numeric: tabular-nums;
  pointer-events: none;
}

.conflict-badge { background: #f4c145; color: #3d2b00; }

.tool-button {
  position: relative;
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  min-width: 44px;
  height: var(--app-size-tool);
  gap: 3px;
  padding: 4px 9px;
  white-space: nowrap;
  flex-shrink: 0;
  border: 0;
  border-radius: var(--app-radius-md);
  color: var(--md-sys-color-on-surface-variant);
  background: transparent;
  font-size: var(--app-font-size-label);
  cursor: pointer;
  transition:
    color var(--app-transition-control),
    background-color var(--app-transition-control);
}

.tool-button:hover {
  background: var(--md-sys-state-hover);
  color: var(--md-sys-color-on-surface);
}

.tool-button:disabled {
  opacity: .45;
  cursor: not-allowed;
}

.tool-button:disabled:hover {
  color: var(--md-sys-color-on-surface-variant);
  background: transparent;
}

:global(.theme-dark .tool-button:disabled),
:global(.dark .tool-button:disabled) {
  opacity: .5;
  color: var(--md-sys-color-on-surface-variant);
}

:global(.theme-dark .tool-button:disabled:hover),
:global(.dark .tool-button:disabled:hover) {
  color: var(--md-sys-color-on-surface-variant);
  background: transparent;
}

.tool-button.is-refreshing:disabled {
  opacity: .82;
  color: var(--md-sys-color-on-primary-container);
  background: var(--md-sys-color-primary-container);
}

:global(.theme-dark .tool-button.is-refreshing:disabled),
:global(.dark .tool-button.is-refreshing:disabled) {
  opacity: 1;
  color: var(--md-sys-color-on-primary-container);
  background: var(--md-sys-color-primary-container);
}

.tool-button.is-refreshing .el-icon {
  animation: toolbar-refresh-spin .8s linear infinite;
}

.tool-button.active {
  color: var(--md-sys-color-on-primary-container);
  background: var(--md-sys-color-primary-container);
}

.tool-button .el-icon {
  font-size: var(--app-font-size-title);
}

.open-in-trigger {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  align-self: center;
  width: auto;
  height: var(--app-size-tool);
  flex-direction: column;
  gap: 3px;
  padding: 4px 9px;
  border: 0;
  border-radius: var(--app-radius-md);
  color: var(--md-sys-color-on-surface-variant);
  background: transparent;
  cursor: pointer;
  transition:
    color var(--app-transition-control),
    background-color var(--app-transition-control),
    border-color var(--app-transition-control);
}

.open-in-trigger:hover,
.open-in-trigger:focus-visible {
  color: var(--md-sys-color-on-surface);
  background: var(--md-sys-state-hover);
}

.open-in-trigger[aria-expanded="true"] {
  color: var(--md-sys-color-on-primary-container);
  background: var(--md-sys-color-primary-container);
}

.open-in-trigger:disabled {
  opacity: .45;
  cursor: not-allowed;
}

.open-in-trigger:disabled:hover {
  color: var(--md-sys-color-on-surface-variant);
  background: transparent;
}

.open-in-app-icon {
  font-size: 20px;
}

.open-in-label {
  max-width: 90px;
  overflow: hidden;
  font-size: var(--app-font-size-label);
  line-height: 14px;
  text-overflow: ellipsis;
  white-space: nowrap;
}

:global(.toolbar-dropdown .el-dropdown-menu__item.is-current-target) {
  color: var(--md-sys-color-on-primary-container);
  background: var(--md-sys-color-primary-container);
  font-weight: 600;
}

:global(.toolbar-dropdown .el-dropdown-menu__item.is-current-target .app-material-icon) {
  font-variation-settings:
    "FILL" 1,
    "wght" 500,
    "GRAD" 0,
    "opsz" 24;
}

@keyframes toolbar-refresh-spin {
  to {
    transform: rotate(360deg);
  }
}

.fork-content {
  display: grid;
  grid-template-columns: auto minmax(0, 1fr);
  min-height: 0;
  overflow: hidden;
  background: var(--md-sys-color-surface);
}

.shell-sidebar {
  position: relative;
  display: flex;
  flex-direction: column;
  min-width: 0;
  min-height: 0;
  padding: 10px 8px;
  background: var(--app-color-sidebar);
  border-right: 1px solid var(--md-sys-color-outline-variant);
}

.project-entries { display: grid; grid-template-columns: minmax(0, 1fr); gap: 5px; margin-top: 3px; }
.project-list { display: flex; flex-direction: column; gap: 9px; min-height: 0; overflow: auto; }
.project-group :deep(.el-dropdown) { display: block; flex-shrink: 0; min-width: 0; }
.project-search-row { display: flex; align-items: center; gap: 6px; margin-bottom: 8px; color: var(--app-color-sidebar-text); }
.project-search { flex: 1; min-width: 0; }
.project-search-row > .project-create-group { width: 32px; height: 32px; padding: 0; font-size: 18px; }
.project-group { flex-shrink: 0; min-width: 0; }
.group-heading { display: flex; align-items: center; color: var(--app-color-sidebar-text); }
.group-toggle, .group-action { display: flex; align-items: center; gap: 6px; min-height: 30px; border: 0; border-radius: var(--app-radius-sm); background: transparent; color: inherit; font: inherit; cursor: pointer; }
.group-toggle { flex: 1; min-width: 0; text-align: left; padding: 4px 8px; font-size: var(--app-font-size-sm); }
.group-toggle strong { flex: 1; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.group-action { justify-content: center; width: 30px; flex-shrink: 0; }
.group-toggle:hover, .group-action:hover { background: var(--app-color-sidebar-hover); }
.group-toggle:focus-visible, .group-action:focus-visible, .project-item:focus-visible { outline: 2px solid var(--el-color-primary); outline-offset: -2px; }
.group-toggle > span:last-child, .project-count { font-variant-numeric: tabular-nums; }
.move-project-name { overflow-wrap: anywhere; }
.project-item, .project-add { display: flex; align-items: center; gap: 10px; width: 100%; min-height: var(--app-size-project); padding: 4px 8px; border: 0; border-radius: var(--app-radius-sm); color: var(--app-color-sidebar-text); background: transparent; font: inherit; font-size: var(--app-font-size-label); text-align: left; cursor: pointer; }
.project-item:hover, .project-add:hover { color: var(--app-color-sidebar-selected-text); background: var(--app-color-sidebar-hover); }
.project-item.active { color: var(--app-color-sidebar-selected-text); background: var(--app-color-sidebar-selected); }
.project-item { -webkit-user-select: none; user-select: none; }
.project-item:disabled, .project-add:disabled { cursor: not-allowed; opacity: .6; }
.project-copy { display: flex; flex: 1; flex-direction: column; min-width: 0; gap: 3px; line-height: 1.35; }
.project-copy strong, .project-copy small { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.project-copy small { color: var(--app-color-sidebar-muted); font-size: var(--app-font-size-xs); }
.project-count { font-size: var(--app-font-size-xs); font-variant-numeric: tabular-nums; }
.project-add-actions { display: flex; flex-direction: column; gap: 6px; margin-top: auto; padding-top: 8px; flex-shrink: 0; }
.project-add {
  min-height: 32px;
  padding: 4px 10px;
  gap: 8px;
  flex-shrink: 0;
  justify-content: center;
  color: var(--md-sys-color-on-primary);
  background: var(--md-sys-color-primary);
  font-weight: var(--app-font-weight-semibold);
  box-shadow: var(--md-sys-elevation-1);
  transition: background var(--app-transition-control), box-shadow var(--app-transition-control);
}
.project-add:hover {
  color: var(--md-sys-color-on-primary);
  background: var(--md-sys-color-primary);
}
.project-add:not(:disabled):hover { background: var(--md-sys-color-primary-hover); box-shadow: var(--md-sys-elevation-2); }
.project-add:not(:disabled):active { background: var(--md-sys-color-primary-active); box-shadow: none; }
.project-add:focus-visible { outline: 2px solid var(--md-sys-color-primary); outline-offset: 3px; }
.project-empty { padding: 8px 10px; color: var(--app-color-sidebar-muted); font-size: var(--app-font-size-sm); }
.sidebar-resizer { position: absolute; right: -3px; top: 0; bottom: 0; width: 6px; z-index: 2; cursor: col-resize; touch-action: none; }
.sidebar-resizer:hover, .sidebar-resizer:focus-visible { background: var(--md-sys-color-primary); }

.route-workbench {
  display: grid;
  grid-template-columns: minmax(0, 1fr);
  grid-template-rows: var(--app-size-page-header) auto minmax(0, 1fr);
  min-width: 0;
  min-height: 0;
  margin: 6px;
  overflow: hidden;
  border: 1px solid var(--md-sys-color-outline-variant);
  border-radius: var(--app-radius-xs);
  background: var(--md-sys-color-surface-container-lowest);
}

.route-header {
  min-width: 0;
  gap: 16px;
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 0 14px;
  background: var(--md-sys-color-surface-container-lowest);
  border-bottom: 1px solid var(--md-sys-color-outline-variant);
  color: var(--md-sys-color-on-surface);
  font-size: var(--app-font-size-subtitle);
}

.route-title {
  flex: 1 1 0;
  min-width: 0;
  display: flex;
  align-items: center;
  gap: 10px;
}

.route-title strong { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.route-page { flex-shrink: 0; color: var(--md-sys-color-on-surface-variant); font-size: var(--app-font-size-label); }

.route-accent {
  display: none;
}

.route-header-tools { display: flex; flex: 0 1 auto; align-items: center; justify-content: flex-end; gap: 12px; min-width: 0; max-width: calc(100% - 120px); }
.route-header-actions { display: flex; flex: 0 1 auto; align-items: center; min-width: 0; overflow-x: auto; overflow-y: hidden; scrollbar-width: thin; direction: rtl; }
.route-header-tools > .route-repository { flex-shrink: 0; white-space: nowrap; }

.route-repository {
  color: var(--md-sys-color-on-surface-variant);
  font-size: var(--app-font-size-sm);
}

.workspace-feedback { min-width: 0; max-height: 160px; overflow: auto; }
.workspace-feedback :deep(.el-alert) { border-radius: 0; }
.workspace-feedback :deep(.el-alert__title) { white-space: pre-wrap; overflow-wrap: anywhere; }

.route-content {
  min-width: 0;
  min-height: 0;
  overflow: auto;
  background: var(--md-sys-color-surface-container-lowest);
}

.route-content :deep(.welcome-sidebar) {
  display: none;
}

.route-content :deep(.workspace-layout) {
  height: 100%;
}

.route-content :deep(.empty-state) {
  display: flex;
  align-items: center;
  justify-content: center;
  height: 100%;
  min-height: 0;
  padding: var(--app-spacing-2xl);
}

.route-content :deep(.empty-content) {
  margin: 0;
  width: min(100%, 570px);
}

.route-content :deep(.checkout-view),
.route-content :deep(.commit-view),
.route-content :deep(.update-view),
.route-content :deep(.settings-view),
.route-content :deep(.log-view),
.route-content :deep(.diff-view),
.route-content :deep(.properties-view) {
  width: 100%;
  max-width: none;
  min-height: 100%;
  margin: 0;
  padding: 0;
}

.route-content :deep(.el-card) {
  min-height: 100%;
  border: 0;
  border-radius: 0;
}

.route-content :deep(.el-card__header) {
  padding: 8px 16px;
  background: var(--md-sys-color-surface-container-lowest);
}

.route-content :deep(.el-card__body) {
  padding: 16px;
}

.route-content :deep(.checkout-view),
.route-content :deep(.commit-view),
.route-content :deep(.update-view),
.route-content :deep(.settings-view) {
  display: flex;
  min-height: 100%;
  background: transparent;
}

.route-content :deep(.checkout-view) {
  flex-direction: column;
}

.route-content :deep(.checkout-card),
.route-content :deep(.commit-card),
.route-content :deep(.update-card),
.route-content :deep(.settings-card) {
  display: flex;
  flex: 1;
  flex-direction: column;
  min-height: 100%;
  background: var(--md-sys-color-surface-container-lowest);
}

.route-content :deep(.checkout-card > .el-card__body),
.route-content :deep(.commit-card > .el-card__body),
.route-content :deep(.update-card > .el-card__body),
.route-content :deep(.settings-card > .el-card__body) {
  flex: 1;
  background: var(--md-sys-color-surface-container-lowest);
}

.fork-status {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 0 12px;
  border-top: 1px solid var(--md-sys-color-outline-variant);
  background: var(--md-sys-color-surface-container);
  color: var(--md-sys-color-on-surface-variant);
  font-size: var(--app-font-size-xs);
}

.fork-status div {
  display: flex;
  gap: 14px;
  flex-shrink: 0;
}

.version-update {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  padding: 0;
  border: 0;
  background: none;
  color: var(--md-sys-color-primary);
  font: inherit;
  cursor: pointer;
}

.version-update:hover {
  text-decoration: underline;
}

.update-dot {
  width: 6px;
  height: 6px;
  border-radius: 50%;
  background: var(--md-sys-color-primary);
}

.fork-status > span {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

@media (max-width: 1180px) {
  .fork-toolbar { gap: 8px; padding: 4px 12px; }
  .toolbar-actions, .toolbar-group-right { gap: 4px; }
  .toolbar-divider { margin-inline: 2px; }
  .tool-button, .open-in-trigger { padding-inline: 8px; }
}
@media (width < 1024px) {
  .toolbar-group-right .toolbar-language { display: none; }
}
@media (width < 940px) {
  .brand-button { min-width: 0; padding: 0; }
  .brand-name { display: none; }
  .tool-button, .open-in-trigger { padding-inline: 5px; }
}
@media (max-width: 650px) {
  .fork-content { grid-template-columns: minmax(0, 1fr); grid-template-rows: auto minmax(0, 1fr); }
  .shell-sidebar { width: auto !important; max-height: 170px; padding: 8px; border-right: 0; border-bottom: 1px solid var(--md-sys-color-outline-variant); }
  .project-list { flex-direction: row; overflow-x: auto; flex-shrink: 0; }
  .project-group :deep(.el-dropdown) { flex: 0 0 180px; }
  .project-copy small, .sidebar-resizer { display: none; }
  .project-add { min-height: 32px; padding: 4px 8px; }
  .route-header { padding-inline: 12px; gap: 8px; }
  .route-title { font-size: var(--app-font-size-body); gap: 6px; }
  .route-repository { max-width: 36%; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .route-content :deep(.empty-state) { padding: var(--app-spacing-xl) var(--app-spacing-lg); }
  .route-content :deep(.empty-actions) { flex-wrap: wrap; }
}

.fork-shell:has(.diff-focused) { grid-template-rows: minmax(0, 1fr); }
.fork-shell:has(.diff-focused) :is(.fork-toolbar, .shell-sidebar, .route-header, .fork-status) { display: none; }
.fork-shell:has(.diff-focused) .fork-content { grid-template: minmax(0, 1fr) / minmax(0, 1fr); }
.fork-shell:has(.diff-focused) .route-workbench { grid-template-rows: auto minmax(0, 1fr); margin: 0; }
</style>
