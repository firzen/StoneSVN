<template>
  <span class="compact-path" :title="path">
    <span v-if="split" class="directory"><bdi dir="ltr">{{ path.slice(0, split) }}</bdi></span>
    <bdi class="filename">{{ path.slice(split) }}</bdi>
  </span>
</template>

<script setup lang="ts">
import { computed } from 'vue'

const props = defineProps<{ path: string }>()
// Keep a trailing directory separator with the final component.
const split = computed(() => {
  const end = props.path.length - 2
  return Math.max(props.path.lastIndexOf('/', end), props.path.lastIndexOf('\\', end)) + 1
})
</script>

<style scoped>
.compact-path { display: flex; min-width: 0; white-space: nowrap; }
.directory, .filename { overflow: hidden; text-overflow: ellipsis; }
.directory { direction: rtl; text-align: left; color: var(--md-sys-color-on-surface-variant); }
.filename { flex: none; max-width: 100%; }
</style>
