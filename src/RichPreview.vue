<script setup lang="ts">
import { computed, ref, watch } from 'vue';
import LoadingStatus from './LoadingStatus.vue';
import type { RichPreview } from './richPreview';
import RichRuns from './RichRuns.vue';
const props = defineProps<{ content: RichPreview; interactive?: boolean }>();
const emit = defineEmits<{ loaded: []; openLink: [index: number] }>();
const failed = ref(new Set<number>());
const loaded = ref(new Set<number>());
const revision = ref(0);
const images = computed(() =>
  props.content.blocks.map((block) => (block.kind === 'image' ? safeImage(block.src) : undefined)),
);
const pending = computed(() =>
  images.value.findIndex(
    (src, index) => src && !loaded.value.has(index) && !failed.value.has(index),
  ),
);
watch(
  () => props.content,
  () => {
    failed.value = new Set();
    loaded.value = new Set();
    revision.value++;
  },
);
function imageFinished(index: number, event: Event): void {
  const completed = event.type === 'error' ? failed : loaded;
  completed.value.add(index);
  emit('loaded');
}
function safeImage(source: string | null): string | undefined {
  // 预览只接受后端重新编码的位图，绝不把资源原地址交给浏览器。
  return source && /^data:image\/(png|jpeg|gif);base64,[A-Za-z0-9+/]+={0,2}$/.test(source)
    ? source
    : undefined;
}
</script>
<template>
  <div class="rich-preview" aria-label="图文内容预览">
    <template v-for="(block, index) in content.blocks" :key="revision + '-' + index">
      <p v-if="block.kind === 'text'" class="rich-text">{{ block.text }}</p>
      <p v-else-if="block.kind === 'styled'" class="rich-text"
        ><RichRuns
          :runs="block.runs"
          :links="interactive ? content.links : undefined"
          @open-link="emit('openLink', $event)"
      /></p>
      <div v-else-if="block.kind === 'table'" class="rich-table">
        <table>
          <tbody>
            <tr v-for="(row, rowIndex) in block.rows" :key="rowIndex">
              <td v-for="(cell, column) in row" :key="column" class="rich-text">
                <RichRuns
                  :runs="cell"
                  :links="interactive ? content.links : undefined"
                  @open-link="emit('openLink', $event)"
                />
              </td>
            </tr>
          </tbody>
        </table>
      </div>
      <figure v-else class="rich-picture">
        <LoadingStatus v-if="pending === index" label="正在加载图文中的图片…" />
        <img
          v-if="images[index] && !failed.has(index)"
          v-show="loaded.has(index)"
          :src="images[index]"
          alt="图文中的图片"
          @load="imageFinished(index, $event)"
          @error="imageFinished(index, $event)"
        />
        <figcaption v-else role="status">{{ block.message || '图片预览无法显示' }}</figcaption>
      </figure>
    </template>
    <p v-if="content.truncated" class="rich-note"
      >内容较长，仅显示部分图文预览；原始粘贴内容未改变。</p
    >
    <p v-if="content.linked_images" class="rich-note"
      >图片来自原记录引用的本地文件；原文件移动或删除后可能无法预览。</p
    >
  </div>
</template>
<style scoped>
.rich-preview {
  display: flex;
  flex-direction: column;
  gap: 12px;
  min-width: 0;
}
.rich-text {
  margin: 0;
  white-space: pre-wrap;
  overflow-wrap: anywhere;
  line-height: 1.65;
  font-size: var(--font-body-size);
}
.rich-table {
  overflow-x: auto;
}
.rich-table table {
  border-collapse: collapse;
  width: 100%;
}
.rich-table td {
  padding: 4px 8px;
  border: 1px solid var(--line);
  min-width: 4em;
  vertical-align: top;
}
.rich-picture {
  margin: 0;
  min-width: 0;
}
.rich-picture img {
  display: block;
  max-width: 100%;
  max-height: min(42vh, 320px);
  height: auto;
  object-fit: contain;
  object-position: left center;
  border-radius: var(--radius-media);
}
.rich-picture figcaption {
  padding: 12px;
  border: 1px dashed var(--line);
  border-radius: var(--radius-placeholder);
  color: var(--muted);
  font-size: var(--font-label-size);
  overflow-wrap: anywhere;
}
.rich-note {
  margin: 0;
  color: var(--muted);
  font-size: var(--font-note-size);
  line-height: 1.6;
}
</style>
