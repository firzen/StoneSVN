import { Channel } from '@tauri-apps/api/core'
import { reactive } from 'vue'

interface ProgressItem {
  action: string
  path: string
}

export type SvnProgressEvent =
  | { type: 'phase'; phase: string }
  | { type: 'items'; items: ProgressItem[] }

export function useSvnProgress() {
  const state = reactive({
    phase: '', total: 0, counts: {} as Record<string, number>, items: [] as ProgressItem[],
    active: false, attempt: 0,
  })
  let channel: Channel<SvnProgressEvent> | undefined

  function clear() {
    if (channel) channel.onmessage = () => {}
    channel = undefined
    Object.assign(state, { active: false, phase: '', total: 0, counts: {}, items: [] })
  }

  function start() {
    clear()
    state.attempt++
    state.phase = 'connecting'
    state.active = true
    channel = new Channel<SvnProgressEvent>(event => {
      if (event.type === 'phase') {
        if (state.active && state.phase !== 'refreshing' && state.phase !== 'loadingWorkspace') {
          state.phase = event.phase
        }
      } else {
        for (const { action } of event.items) {
          state.counts[action] = (state.counts[action] ?? 0) + 1
        }
        state.total += event.items.length
        state.items = [...state.items, ...event.items].slice(-2000)
      }
    })
    return channel
  }

  function finish(phase: string) {
    state.active = false
    if (state.phase) state.phase = phase
  }

  return { state, start, clear, finish }
}
