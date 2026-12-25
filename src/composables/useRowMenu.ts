import { nextTick, onDeactivated, ref, shallowRef } from 'vue'

// Mount one dropdown on demand, independent of the number of visible rows.
export function useRowMenu<T>(run: (command: string, row: T) => void) {
  const menu = ref<{ handleOpen(): void }>()
  const target = shallowRef<T>()
  const anchor = shallowRef<{ getBoundingClientRect(): DOMRect }>()
  const clear = () => { target.value = undefined }
  onDeactivated(clear)

  async function open(event: MouseEvent | KeyboardEvent, row: T) {
    const element = event.currentTarget as HTMLElement
    const pointer = event.type === 'contextmenu' && event instanceof MouseEvent
    const bounds = pointer ? new DOMRect(event.clientX, event.clientY, 0, 0) : element.getBoundingClientRect()
    anchor.value = { getBoundingClientRect: () => bounds }
    target.value = row
    await nextTick()
    menu.value?.handleOpen()
  }

  function visibility(visible: boolean) {
    // Element Plus hides the menu before dispatching its command.
    const current = anchor.value
    if (!visible) void nextTick(() => { if (anchor.value === current) clear() })
  }

  function command(action: string) {
    if (target.value !== undefined) run(action, target.value)
  }
  return { menu, target, anchor, open, visibility, command, clear }
}
