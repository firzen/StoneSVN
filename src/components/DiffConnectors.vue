<template>
  <canvas ref="bridge" aria-hidden="true"></canvas>
  <button v-for="link in links" :key="link.index" class="jump" :style="{ top: `${link.y}px` }" :aria-label="t('diff.nextChange')" @pointerdown.stop @click="emit('reveal', link.index)">›</button>
</template>

<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import type { CompareBlock } from '@/utils/textCompare'

const props = defineProps<{
  blocks: CompareBlock[]
  rowHeight: number
  scrollTop: () => number
}>()
const emit = defineEmits<{ reveal: [index: number] }>()
const { t } = useI18n()
const bridge = ref<HTMLCanvasElement | null>(null)
const bridgeHeight = ref(0)
const noLinks: never[] = []
const links = computed(() => {
  const top = props.scrollTop()
  const first = top / props.rowHeight, last = first + bridgeHeight.value / props.rowHeight
  const all = props.blocks
  let low = 0, high = all.length
  while (low < high) { const mid = (low + high) >>> 1; if (all[mid].end < first) low = mid + 1; else high = mid }
  const visible = []
  for (let i = low; i < all.length && all[i].start <= last; i++) {
    const b = all[i], a = b.start * props.rowHeight - top, oldEnd = a + b.oldCount * props.rowHeight, newEnd = a + b.newCount * props.rowHeight
    visible.push({ index: b.index, kind: b.kind, a, oldEnd, newEnd, y: Math.max(0, a + Math.max(b.oldCount, b.newCount) * props.rowHeight / 2 - 9) })
  }
  return visible.length ? visible : noLinks
})
// Paint the entire narrow strip atomically. Incremental SVG invalidation
// can leave fragments of previous curves behind during WebKit scrolling.
watch(bridge, (canvas, _, cleanup) => {
  if (!canvas) return
  const context = canvas.getContext('2d')
  if (!context) return
  let colors: Record<string, [string, string]>
  const paint = () => {
    context.clearRect(0, 0, canvas.width, canvas.height)
    for (const link of links.value) {
      context.beginPath()
      context.moveTo(0, link.a)
      context.lineTo(44, link.a)
      context.lineTo(44, link.newEnd)
      context.bezierCurveTo(22, link.newEnd, 22, link.oldEnd, 0, link.oldEnd)
      context.closePath()
      const [fill, stroke] = colors[link.kind]
      context.fillStyle = fill
      context.strokeStyle = stroke
      context.fill()
      context.stroke()
    }
  }
  const refresh = () => {
    const scale = window.devicePixelRatio || 1
    bridgeHeight.value = canvas.clientHeight
    canvas.width = Math.round(44 * scale)
    canvas.height = Math.round(bridgeHeight.value * scale)
    context.setTransform(scale, 0, 0, scale, 0, 0)
    const style = getComputedStyle(canvas)
    const color = (key: string) => style.getPropertyValue('--' + key).trim()
    colors = {
      added: [color('app-color-status-added-bg'), color('app-color-status-added-text')],
      removed: [color('app-color-status-error-bg'), color('app-color-status-error-text')],
      changed: [style.color, color('md-sys-color-info')],
    }
    paint()
  }
  refresh()
  const stop = watch(links, paint, { flush: 'post' })
  const resize = new ResizeObserver(refresh)
  resize.observe(canvas)
  const theme = new MutationObserver(refresh)
  theme.observe(document.documentElement, { attributes: true, attributeFilter: ['class', 'data-theme'] })
  window.addEventListener('resize', refresh)
  cleanup(() => {
    stop()
    resize.disconnect()
    theme.disconnect()
    window.removeEventListener('resize', refresh)
  })
}, { flush: 'post' })
</script>

<style scoped>
canvas { position:absolute; inset:0; width:100%; height:100%; pointer-events:none; color:color-mix(in srgb, var(--md-sys-color-info) 16%, var(--app-color-diff-canvas)); }
.jump { cursor:pointer; color:var(--md-sys-color-primary); position:absolute; left:13px; width:18px; height:18px; padding:0; border:1px solid var(--md-sys-color-outline); border-radius:50%; background:var(--md-sys-color-surface); }
</style>
