<script setup lang="ts">
defineProps<{ label: string; layout?: 'inline' | 'dialog' }>();
</script>

<template>
  <div class="loading-status" :class="layout" role="status" aria-live="polite" aria-atomic="true">
    <svg class="progress-ring" viewBox="0 0 32 32" aria-hidden="true">
      <circle cx="16" cy="16" r="14" opacity=".16" />
      <circle class="arc" cx="16" cy="16" r="14" stroke-linecap="round" />
    </svg>
    <span>{{ label }}</span>
  </div>
</template>

<style scoped>
.loading-status {
  display: flex;
  align-items: center;
  justify-content: center;
  gap: 10px;
  min-height: 84px;
  color: var(--muted);
  font-size: var(--font-body-size);
  line-height: 1.5;
  text-align: center;
  animation: appear 120ms ease-out 220ms backwards;
}
.progress-ring {
  width: 24px;
  height: 24px;
  flex: none;
  fill: none;
  stroke: var(--accent);
  stroke-width: 3;
  animation: turn 1.35s linear infinite;
}
.arc {
  stroke-dasharray: 60 88;
  animation: sweep 1.5s ease-in-out infinite;
}
.inline {
  min-height: 24px;
  gap: 7px;
  font-size: var(--font-label-size);
}
.inline .progress-ring {
  width: 16px;
  height: 16px;
  stroke-width: 4;
}
.dialog {
  min-height: 124px;
  flex-direction: column;
  gap: 14px;
  color: var(--text);
  font-size: 14px;
  animation-delay: 0s;
}
.dialog .progress-ring {
  width: 36px;
  height: 36px;
}
@keyframes appear {
  from {
    opacity: 0;
  }
}
@keyframes turn {
  to {
    transform: rotate(1turn);
  }
}
@keyframes sweep {
  0% {
    stroke-dasharray: 6 88;
    stroke-dashoffset: 0;
  }
  50% {
    stroke-dasharray: 64 88;
    stroke-dashoffset: -12;
  }
  100% {
    stroke-dasharray: 6 88;
    stroke-dashoffset: -88;
  }
}
@media (prefers-reduced-motion: reduce) {
  .progress-ring,
  .arc,
  .loading-status {
    animation: none;
  }
}
</style>
