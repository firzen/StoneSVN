import { reactive } from 'vue'
export interface GitSettingsValues { remoteUrl: string; remoteBranch: string; authorName: string; authorEmail: string }
// Session-only, like SVN property drafts; author identity is never put in localStorage.
export const gitRepositorySettingsDrafts = reactive(new Map<string, { token: string; values: GitSettingsValues }>())
