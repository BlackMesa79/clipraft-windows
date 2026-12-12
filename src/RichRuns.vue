<script setup lang="ts">
import type { CSSProperties } from 'vue';
import type { RichRun } from './richPreview';

defineProps<{ runs: RichRun[]; links?: string[] }>();
const emit = defineEmits<{ openLink: [index: number] }>();

function colorClass(color: number | null): string | undefined {
  if (color === null) return;
  const lightness = ((color >> 16) * 299 + ((color >> 8) & 255) * 587 + (color & 255) * 114) / 1000;
  if (lightness < 95) return 'dark-ink';
  if (lightness > 165) return 'light-ink';
}

function runStyle({
  bold,
  italic,
  strike,
  underline,
  size,
  color,
}: RichRun['style']): CSSProperties {
  const lines = [underline && 'underline', strike && 'line-through'].filter(Boolean);
  return {
    fontWeight: bold ? 700 : undefined,
    fontStyle: italic ? 'italic' : undefined,
    textDecorationLine: lines.join(' '),
    fontSize: size ? size + 'px' : undefined,
    '--ink': color === null ? undefined : '#' + color.toString(16).padStart(6, '0'),
  };
}
</script>

<template>
  <template v-for="(run, index) in runs" :key="index">
    <button
      v-if="run.style.link !== undefined && links?.[run.style.link]"
      type="button"
      role="link"
      class="rich-link"
      :style="runStyle(run.style)"
      :title="links[run.style.link]"
      @click.stop="emit('openLink', run.style.link)"
      @keydown.enter.stop
      @keydown.space.stop
      >{{ run.text }}</button
    >
    <span v-else :class="colorClass(run.style.color)" :style="runStyle(run.style)">{{
      run.text
    }}</span>
  </template>
</template>

<style scoped>
span {
  color: var(--ink, inherit);
}
button.rich-link {
  display: inline;
  vertical-align: baseline;
  min-height: 0;
  padding: 0;
  border: 0;
  background: none;
  color: #006ac1;
  cursor: pointer;
  font: inherit;
  white-space: inherit;
  overflow-wrap: anywhere;
  text-decoration: underline;
  text-underline-offset: 0.15em;
}
[data-theme='dark'] button.rich-link {
  color: #79c7ff;
}
[data-theme='dark'] .dark-ink {
  color: color-mix(in srgb, var(--ink), white 55%);
}
[data-theme='light'] .light-ink {
  color: color-mix(in srgb, var(--ink), black 48%);
}
</style>
