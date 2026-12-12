<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref } from 'vue';
import { invoke } from '@tauri-apps/api/core';
import PreviewImage from './PreviewImage.vue';
import LoadingStatus from './LoadingStatus.vue';
import { animationUrl } from './fileAnimation';
import { createDetailImage } from './detailImage';

const props = defineProps<{
  recordId: string;
  hash?: string | null;
  placeholder?: string | null;
}>();
const emit = defineEmits<{ loaded: [] }>();

const animationSource = ref('');
const checking = ref(true);
const { imageSource: posterSource, replaceImage: replacePoster } = createDetailImage();
let request = 0;

function stopPlayback(): void {
  request++;
  if (!animationSource.value) return;
  URL.revokeObjectURL(animationSource.value);
  animationSource.value = '';
}

async function startPlayback(): Promise<void> {
  stopPlayback();
  checking.value = true;
  if (document.hidden) return;
  const generation = request;
  try {
    const available = await invoke<{ poster?: number[]; animated?: boolean } | null>(
      'check_file_animation',
      {
        id: props.recordId,
      },
    );
    if (request !== generation || !available || typeof available !== 'object') return;
    replacePoster(available.poster);
    if (available.animated === false) return;
    const bytes = await invoke<ArrayBuffer | number[]>('load_file_animation', {
      id: props.recordId,
    });
    if (request === generation) animationSource.value = animationUrl(bytes);
  } catch {
    if (request === generation) animationSource.value = '';
  } finally {
    if (request === generation) checking.value = false;
  }
}

function animationFailed(event: Event): void {
  if (event.target instanceof HTMLImageElement && event.target.src === animationSource.value) {
    stopPlayback();
  }
}

function visibilityChanged(): void {
  if (document.hidden) {
    stopPlayback();
    return;
  }
  void startPlayback();
}

onMounted(() => {
  document.addEventListener('visibilitychange', visibilityChanged);
  void startPlayback();
});
onBeforeUnmount(() => {
  stopPlayback();
  replacePoster();
  document.removeEventListener('visibilitychange', visibilityChanged);
});
</script>

<template>
  <div v-if="animationSource" class="large-preview">
    <img
      :src="animationSource"
      alt="选中文件动图预览"
      @load="emit('loaded')"
      @error="animationFailed"
    />
  </div>
  <LoadingStatus
    v-else-if="checking && placeholder && !hash && !posterSource"
    label="正在加载图片…"
  />
  <PreviewImage
    v-else-if="hash || placeholder || posterSource"
    :hash="hash"
    :source="hash ? undefined : posterSource"
    :placeholder="placeholder"
    large
    @loaded="emit('loaded')"
  />
</template>
