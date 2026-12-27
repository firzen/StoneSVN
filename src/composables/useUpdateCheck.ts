import { readonly, ref } from 'vue'
import { open } from '@tauri-apps/plugin-shell'
import packageInfo from '../../package.json'
import { isNewerVersion } from '@/utils/version'

const LATEST_RELEASE_API = 'https://api.github.com/repos/firzen/StoneSVN/releases/latest'
export const RELEASES_PAGE = 'https://github.com/firzen/StoneSVN/releases'
const REQUEST_TIMEOUT_MS = 10_000

export type UpdateCheckState = 'idle' | 'checking' | 'upToDate' | 'available' | 'failed'

const state = ref<UpdateCheckState>('idle')
const latestVersion = ref<string | null>(null)
const releaseNotes = ref('')
const releaseUrl = ref(RELEASES_PAGE)
const updateDialogOpen = ref(false)
const automaticallyShownVersions = new Set<string>()
let pending: Promise<void> | null = null

async function fetchLatestRelease(): Promise<void> {
  state.value = 'checking'
  const controller = new AbortController()
  const timer = window.setTimeout(() => controller.abort(), REQUEST_TIMEOUT_MS)
  try {
    const response = await fetch(LATEST_RELEASE_API, {
      headers: { Accept: 'application/vnd.github+json' },
      signal: controller.signal,
    })
    if (!response.ok) throw new Error(`HTTP ${response.status}`)
    const release = await response.json() as { tag_name?: unknown; html_url?: unknown; body?: unknown }
    const tag = typeof release.tag_name === 'string' ? release.tag_name : ''
    if (isNewerVersion(tag, packageInfo.version)) {
      latestVersion.value = tag.replace(/^v/, '')
      releaseNotes.value = typeof release.body === 'string' ? release.body.trim() : ''
      releaseUrl.value = typeof release.html_url === 'string' ? release.html_url : RELEASES_PAGE
      state.value = 'available'
    } else {
      state.value = 'upToDate'
    }
  } catch {
    // Offline or API errors stay silent; the settings page offers a manual retry.
    state.value = 'failed'
  } finally {
    window.clearTimeout(timer)
  }
}

export function useUpdateCheck() {
  const checkForUpdates = () => {
    pending ??= fetchLatestRelease().finally(() => { pending = null })
    return pending
  }

  const checkAndShowUpdate = async (trigger: 'startup' | 'manual') => {
    await checkForUpdates()
    const version = latestVersion.value
    if (state.value !== 'available' || !version) return
    if (trigger === 'startup' && automaticallyShownVersions.has(version)) return

    automaticallyShownVersions.add(version)
    updateDialogOpen.value = true
  }

  const openReleasePage = () => open(releaseUrl.value)

  return {
    currentVersion: packageInfo.version,
    state: readonly(state),
    latestVersion: readonly(latestVersion),
    releaseNotes: readonly(releaseNotes),
    checkAndShowUpdate,
    updateDialogOpen,
    openReleasePage,
  }
}
