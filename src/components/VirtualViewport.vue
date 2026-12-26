<template>
  <div ref="element" class="virtual-viewport" tabindex="0" @scroll="updateScroll">
    <div class="virtual-spacer" :style="{ height: `${windowRange.height}px`, width: `max(100%, ${contentWidth}px)` }">
      <div class="virtual-window" :style="{ '--virtual-row-height': `${rowHeight}px`, top: `${windowRange.start * rowHeight}px` }">
        <slot :start="windowRange.start" :end="windowRange.end" />
      </div>
    </div>
  </div>
</template>

<script setup lang="ts">
import { computed, nextTick, onActivated, onBeforeUnmount, onDeactivated, onMounted, ref, watch } from 'vue'
import { getVirtualWindow } from '@/utils/virtualWindow'

const props = withDefaults(defineProps<{
  itemCount: number
  rowHeight: number
  contentWidth?: number
  windowStep?: number
  resetKey?: string | number
}>(), { contentWidth: 0, windowStep: 1 })
const element = ref<HTMLElement | null>(null)
const scrollTop = ref(0)
const viewportHeight = ref(0)
const range = computed(() => getVirtualWindow(props.itemCount, props.rowHeight, scrollTop.value, viewportHeight.value))
// Keep the rendered slice stable while the browser scrolls inside a batch.
// Both ends include overscan, even when the viewport straddles a batch.
const windowRange = computed<{ start: number; end: number; height: number }>(previous => {
  const { start, end, height } = range.value
  const step = Math.max(1, props.windowStep)
  const first = Math.floor(start / step) * step
  const last = step === 1 ? end : Math.min(props.itemCount,
    first + step + 12 + Math.ceil(viewportHeight.value / props.rowHeight))
  if (previous && previous.start === first && previous.end === last && previous.height === height) return previous
  return { start: first, end: last, height }
})
let observer: ResizeObserver | undefined

function updateScroll() {
  scrollTop.value = element.value?.scrollTop || 0
}
function measure() {
  if (!element.value) return
  viewportHeight.value = element.value.clientHeight
  element.value.scrollTop = range.value.top
  updateScroll()
}
function observe() {
  if (!element.value) return
  observer ??= new ResizeObserver(measure)
  observer.observe(element.value)
  measure()
}
function scrollToIndex(index: number, align: 'nearest' | 'center' = 'nearest') {
  const viewport = element.value
  if (!viewport || props.itemCount === 0) return
  const top = Math.max(0, Math.min(index, props.itemCount - 1)) * props.rowHeight
  if (align === 'center') viewport.scrollTop = Math.max(0, top - (viewport.clientHeight - props.rowHeight) / 2)
  else if (top < viewport.scrollTop) viewport.scrollTop = top
  else if (top + props.rowHeight > viewport.scrollTop + viewport.clientHeight) {
    viewport.scrollTop = top + props.rowHeight - viewport.clientHeight
  }
  updateScroll()
}
function setScrollPosition(top: number, left: number) {
  if (!element.value) return
  if (element.value.scrollTop !== top) element.value.scrollTop = top
  if (element.value.scrollLeft !== left) element.value.scrollLeft = left
  updateScroll()
}
function resetScroll() {
  if (element.value) {
    element.value.scrollTop = 0
    element.value.scrollLeft = 0
  }
  updateScroll()
}
watch(() => props.resetKey, resetScroll, { flush: 'post' })
watch(() => [props.itemCount, props.rowHeight], () => { void nextTick(measure) }, { flush: 'post' })
onMounted(observe)
onActivated(observe)
onDeactivated(() => observer?.disconnect())
onBeforeUnmount(() => observer?.disconnect())
defineExpose({ scrollToIndex, resetScroll, setScrollPosition, element })
</script>

<style scoped>
.virtual-viewport { flex: 1; min-width: 0; min-height: 0; overflow: auto; overflow-anchor: none; }
.virtual-spacer { position: relative; }
.virtual-window { position: absolute; left: 0; width: 100%; }
</style>
