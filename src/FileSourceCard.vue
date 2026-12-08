<script setup lang="ts">
import DetailCard from './DetailCard.vue';
import UiIcon from './UiIcon.vue';
import { filename } from './history';
import type { DetailFile } from './itemDetail';

defineProps<{ files: DetailFile[]; readOnly?: boolean; blocked?: boolean }>();
defineEmits<{ open: [index: number]; reveal: [index: number] }>();

function fileStatus(exists: DetailFile['exists']): string {
  switch (exists) {
    case true:
      return '存在';
    case false:
      return '已失效';
    default:
      return '无法检查';
  }
}
</script>

<template>
  <DetailCard v-if="files.length" class="file-source-card" title="文件来源列表" icon="file-tree">
    <template #actions>
      <span class="file-count">{{ files.length }} 项</span>
    </template>
    <ul class="file-detail">
      <li v-for="(file, index) in files" :key="index" class="file-entry">
        <div class="file-heading">
          <strong>
            <UiIcon :name="file.is_directory ? 'folder' : 'files'" /><span>{{
              filename(file.path) || file.path
            }}</span>
          </strong>
        </div>
        <small class="file-path">{{ file.path }}</small>
        <div class="file-footer">
          <span class="file-source-status" :class="{ missing: file.exists !== true }">{{
            fileStatus(file.exists)
          }}</span>
          <div v-if="!readOnly" class="file-actions">
            <button
              type="button"
              :title="(file.is_directory ? '打开目录：' : '打开文件：') + file.path"
              :disabled="blocked || file.exists === false"
              @click="$emit('open', index)"
            >
              <UiIcon name="open" />{{ file.is_directory ? '打开目录' : '打开文件' }}
            </button>
            <button
              type="button"
              :title="'在资源管理器中定位：' + file.path"
              :disabled="blocked || file.exists === false"
              @click="$emit('reveal', index)"
            >
              <UiIcon name="locate" />定位
            </button>
          </div>
        </div>
      </li>
    </ul>
  </DetailCard>
</template>

<style scoped>
.file-detail {
  list-style: none;
  margin: 0;
  padding: 0;
  user-select: text;
}
.file-entry {
  display: grid;
  gap: 4px;
  min-width: 0;
  padding: 7px 0;
  border-top: 1px solid var(--line);
  font-size: var(--font-label-size);
}
.file-entry:last-child {
  padding-bottom: 0;
}
.file-heading strong {
  display: flex;
  align-items: flex-start;
  gap: 5px;
  line-height: 1.5;
}
.file-heading span,
.file-path {
  overflow-wrap: anywhere;
}
.file-footer {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
}
.file-path,
.file-source-status,
.file-count {
  color: var(--muted);
  font-size: var(--font-note-size);
}
.file-source-status {
  flex-shrink: 0;
}
.file-source-status.missing {
  color: var(--danger);
}
.file-actions {
  display: flex;
  flex-wrap: wrap;
  justify-content: flex-end;
  gap: var(--gap-file-actions);
}
.file-actions button {
  border: 1px solid var(--line);
  border-radius: var(--radius-button);
  min-height: 28px;
  padding: 3px 7px;
  background: var(--control-bg);
  color: var(--accent);
  cursor: pointer;
}
.file-actions button:hover:not(:disabled) {
  background: var(--control-hover-bg);
}
.file-actions button:disabled {
  opacity: var(--opacity-disabled);
  cursor: default;
}
.file-heading .ui-icon,
.file-actions .ui-icon {
  width: 14px;
  height: 14px;
}
.file-heading .ui-icon {
  margin-block-start: calc((1.5em - 14px) / 2);
}
.file-actions .ui-icon {
  margin-right: 4px;
}
</style>
