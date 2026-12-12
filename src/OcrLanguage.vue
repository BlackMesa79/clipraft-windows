<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref } from 'vue';
import { invoke } from '@tauri-apps/api/core';
import type { OcrSource } from './recordEditor';
import type { Recognition } from './ocrSelection';
import LoadingStatus from './LoadingStatus.vue';

const props = defineProps<{ source: OcrSource; disabled: boolean }>();
const emit = defineEmits<{ loading: []; result: [result: Recognition] }>();
const languages = ref<Recognition['languages']>([]);
const language = ref('');
const missingChinese = computed(
  () => languages.value.length && !languages.value.some(({ tag }) => /^zh(-|$)/i.test(tag)),
);
const loading = ref(false);
const message = ref('');
let disposed = false;
async function readImage(): Promise<void> {
  loading.value = true;
  message.value = '';
  emit('loading');
  try {
    const result = await invoke<Recognition>('recognize_image', {
      request: {
        id: props.source.id,
        reveal: props.source.sensitive,
        language: language.value || null,
      },
    });
    if (disposed) return;
    languages.value = result.languages;
    language.value = result.language;
    if (!result.text.trim()) message.value = '没有识别到文字，请尝试裁剪图片后重试。';
    emit('result', result);
  } catch (failure) {
    message.value = '识别失败：' + String(failure);
  } finally {
    loading.value = false;
  }
}
onMounted(readImage);
onUnmounted(() => {
  disposed = true;
});
</script>

<template>
  <label v-if="languages.length">
    识别语言
    <select
      v-model="language"
      aria-label="识别语言"
      :disabled="disabled || loading"
      @change="readImage"
    >
      <option v-for="item in languages" :key="item.tag" :value="item.tag">{{ item.name }}</option>
    </select>
  </label>
  <p v-if="missingChinese">未安装中文 OCR，请在 Windows 语言设置中添加中文光学字符识别功能。</p>
  <LoadingStatus v-if="loading" layout="dialog" label="正在本机识别图片文字…" />
  <p v-else-if="message" role="status">{{ message }}</p>
</template>

<style scoped>
select {
  margin-left: 8px;
  max-width: 65%;
  color: var(--text);
  background: var(--surface);
  border: 1px solid var(--line);
  border-radius: var(--radius-input);
  padding: 4px 8px;
}
</style>
