<script setup lang="ts">
import UiIcon from './UiIcon.vue';

defineProps<{ title: string; icon: string }>();
</script>

<template>
  <section class="detail-card">
    <header class="detail-caption detail-header">
      <h2><UiIcon :name="icon" />{{ title }}</h2>
      <slot name="actions" />
    </header>
    <slot />
  </section>
</template>

<style scoped>
.detail-card {
  min-width: 0;
  padding: 6px 11px 11px;
  border: 1px solid var(--line);
  border-radius: var(--radius-preview);
  background: var(--surface);
}
.detail-caption {
  display: flex;
  align-items: center;
  justify-content: space-between;
  min-height: 32px;
  gap: 8px;
  margin-bottom: 4px;
}
.detail-caption h2 {
  display: flex;
  align-items: center;
  gap: 6px;
  margin: 0;
  font-size: var(--font-body-size);
  font-weight: 600;
  color: var(--text);
}
.detail-caption h2 .ui-icon {
  width: 15px;
  height: 15px;
}
</style>
