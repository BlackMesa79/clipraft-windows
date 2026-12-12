<script setup lang="ts">
import { ref, watch } from 'vue';
import { convertFileSrc, invoke } from '@tauri-apps/api/core';
import UiIcon from './UiIcon.vue';
import LoadingStatus from './LoadingStatus.vue';
const props = defineProps<{
  hash?: string | null;
  source?: string;
  placeholder?: string | null;
  large?: boolean;
  symbolic?: boolean;
}>();
const emit = defineEmits<{ loaded: [] }>();
const failure = ref('');
const loading = ref(!!props.large && !!(props.source || props.hash));
let generation = 0;
watch(
  () => [props.hash, props.source],
  () => {
    generation++;
    loading.value = !!props.large && !!(props.source || props.hash);
    failure.value = '';
  },
);
function loaded(): void {
  loading.value = false;
  emit('loaded');
}
async function failed() {
  if (props.source) {
    failure.value = '图片预览无法显示';
    loading.value = false;
    return;
  }
  const current = ++generation;
  failure.value = '图片加载失败，正在检查对象…';
  try {
    const reason = await invoke<string>('image_failure_reason', { id: props.hash });
    if (current === generation) failure.value = reason;
  } catch {
    if (current === generation) failure.value = '图片加载失败，无法读取后端诊断信息';
  } finally {
    if (current === generation) loading.value = false;
  }
}
</script>
<template>
  <div :class="large ? 'large-preview' : 'preview'">
    <LoadingStatus v-if="loading" label="正在加载图片…" />
    <img
      v-if="(source || hash) && !failure"
      v-show="!loading"
      :key="source || hash || undefined"
      :src="source || convertFileSrc(hash!, 'thumb')"
      :alt="large ? '选中项图片预览' : '图片缩略图'"
      @load="loaded"
      @error="failed"
    />
    <span
      v-else-if="!loading"
      class="image-placeholder"
      role="status"
      :title="failure || placeholder || '记录没有可用的图片预览'"
      :aria-label="symbolic ? failure || placeholder || '记录没有可用的图片预览' : undefined"
      ><UiIcon v-if="symbolic" name="image" /><template v-else>{{
        failure || placeholder || '记录没有可用的图片预览'
      }}</template></span
    >
  </div>
</template>
