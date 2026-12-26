import { reactive, watch } from 'vue'
import { detectSystemLocale } from '@/i18n'

export interface ServerSecurity {
  legacyTls: boolean
  trustInvalidCertificates: boolean
}

export interface AppSettings {
  svnPath: string
  svnServerSecurity: Record<string, ServerSecurity>
  encoding: string
  logLimit: number
  theme: 'light' | 'dark' | 'auto'
  language: string
  finderIntegration: boolean
  gitignoreEnabled: boolean
  filterRules: string
  diffView: 'unified' | 'split'
  diffFontSize: number
  diffTool: 'builtin' | 'vscode' | 'custom'
  diffArguments: string
  diffSidebarWidth: number
  diffSidebarHidden: boolean
}

const STORAGE_KEY = 'orcasvn-settings'

const defaults: AppSettings = {
  svnPath: '',
  svnServerSecurity: {},
  encoding: 'utf-8',
  logLimit: 50,
  theme: 'auto',
  language: detectSystemLocale(),
  finderIntegration: false,
  gitignoreEnabled: false,
  filterRules: '.gitignore',
  diffView: 'unified',
  diffFontSize: 13,
  diffTool: 'builtin',
  diffArguments: '{left} {right}',
  diffSidebarWidth: 240,
  diffSidebarHidden: false,
}

function httpsOrigin(value: string): string | null {
  try {
    const url = new URL(value)
    return url.protocol === 'https:' ? url.origin : null
  } catch {
    return null
  }
}

function loadSettings(): AppSettings {
  try {
    const stored = localStorage.getItem(STORAGE_KEY)
    if (stored) {
      const { svnLegacyTlsEnabled, svnLegacyTlsServer, svnLegacyTlsTrustInvalidCertificates, ...saved } = JSON.parse(stored)
      const servers: Record<string, ServerSecurity> = {}
      for (const [server, policy] of Object.entries(saved.svnServerSecurity || {})) {
        const entry = policy as Partial<ServerSecurity> | null
        if (entry && typeof entry.legacyTls === 'boolean' && typeof entry.trustInvalidCertificates === 'boolean') {
          const origin = httpsOrigin(server)
          if (origin) servers[origin] = { legacyTls: entry.legacyTls, trustInvalidCertificates: entry.trustInvalidCertificates }
        }
      }
      if (svnLegacyTlsEnabled && typeof svnLegacyTlsServer === 'string') {
        const origin = httpsOrigin(svnLegacyTlsServer)
        if (origin && !servers[origin]) {
          servers[origin] = { legacyTls: true, trustInvalidCertificates: svnLegacyTlsTrustInvalidCertificates === true }
        }
      }
      return { ...defaults, ...saved, finderIntegration: saved.finderIntegration === true, filterRules: typeof saved.filterRules === 'string' ? saved.filterRules : defaults.filterRules,
        diffFontSize: Number.isInteger(saved.diffFontSize) && saved.diffFontSize >= 10 && saved.diffFontSize <= 28 ? saved.diffFontSize : defaults.diffFontSize,
        diffView: saved.diffView === 'split' ? 'split' : 'unified',
        diffTool: ['vscode', 'custom'].includes(saved.diffTool) ? saved.diffTool : 'builtin',
        diffArguments: typeof saved.diffArguments === 'string' ? saved.diffArguments : defaults.diffArguments,
        diffSidebarWidth: Number.isInteger(saved.diffSidebarWidth) ? Math.min(480, Math.max(160, saved.diffSidebarWidth)) : defaults.diffSidebarWidth,
        diffSidebarHidden: saved.diffSidebarHidden === true,
        svnServerSecurity: servers }
    }
  } catch {
    // ignore parse errors
  }
  return { ...defaults }
}

const settings = reactive<AppSettings>(loadSettings())

watch(
  () => ({ ...settings }),
  (val) => {
    localStorage.setItem(STORAGE_KEY, JSON.stringify(val))
  },
  { deep: true }
)

export function useSettings() {
  function updateSettings(partial: Partial<AppSettings>) {
    Object.assign(settings, partial)
  }

  function resetSettings() {
    Object.assign(settings, defaults)
  }

  return { settings, updateSettings, resetSettings }
}
