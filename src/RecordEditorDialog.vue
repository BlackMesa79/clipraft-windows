<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, ref } from 'vue';
import { invoke } from '@tauri-apps/api/core';
import { containDialogFocus } from './dialogFocus';
import UiIcon from './UiIcon.vue';
import type { EditorTarget, RecordSaveResult } from './recordEditor';

const props = defineProps<{ target: EditorTarget }>();
const emit = defineEmits<{
  cancel: [];
  saved: [result: RecordSaveResult];
  locate: [id: string];
  private: [];
}>();
type Draft = { status: 'locked' } | { status: 'ready'; text: string; rich: boolean; token: string };
const title = { create: '新建记录', text: '编辑文本', note: '编辑备注' }[props.target.mode];
const element = ref<HTMLDialogElement>();
const field = ref<HTMLTextAreaElement>();
const text = ref('');
const startingText = ref('');
const stage = ref<'loading' | 'locked' | 'failed' | 'ready'>('loading');
const pending = ref(false);
const rich = ref(false);
const warning = ref('');
const confirmation = ref<'discard' | 'convert'>();
const duplicate = ref<string>();
const previousFocus = document.activeElement;
const limit = props.target.mode === 'note' ? 4096 : 65536;
const byteCount = computed(() => {
  const raw = props.target.mode === 'note' ? text.value : text.value.replace(/\n/g, '\r\n');
  return new TextEncoder().encode(raw).length;
});
const dirty = computed(() => text.value !== startingText.value);
const valid = computed(
  () =>
    !text.value.includes('\0') &&
    byteCount.value <= limit &&
    (props.target.mode === 'note' || !!text.value.trim()),
);
const saveLabel = computed(() => {
  if (pending.value) return '正在保存…';
  if (confirmation.value)
    return { convert: '保存为纯文本', discard: '继续编辑' }[confirmation.value];
  return props.target.mode === 'create' ? '保存记录' : '保存修改';
});
let token: string | undefined;
let disposed = false;

function release(issued: string): void {
  void invoke('close_record_editor', { token: issued }).catch(() => {
    console.warn('无法释放编辑凭据');
  });
}

async function load(reveal: boolean): Promise<void> {
  const { target } = props;
  if (target.mode === 'create') {
    stage.value = 'ready';
    void nextTick(() => field.value?.focus());
    return;
  }
  stage.value = 'loading';
  warning.value = '';
  try {
    const draft = await invoke<Draft>('open_record_editor', {
      request: { id: target.id, mode: target.mode, reveal },
    });
    if (disposed) {
      if (draft.status === 'ready') release(draft.token);
      return;
    }
    if (draft.status === 'locked') {
      stage.value = 'locked';
      emit('private');
      return;
    }
    token = draft.token;
    rich.value = draft.rich;
    startingText.value = text.value = draft.text;
    stage.value = 'ready';
    void nextTick(() => field.value?.focus());
  } catch (failure) {
    if (disposed) return;
    warning.value = '无法读取记录：' + String(failure);
    stage.value = 'failed';
  }
}

function resetNotice(): void {
  warning.value = '';
  confirmation.value = undefined;
  duplicate.value = undefined;
}

async function submit(): Promise<void> {
  if (pending.value || stage.value !== 'ready') return;
  if (confirmation.value === 'discard') {
    resetNotice();
    field.value?.focus();
    return;
  }
  if (!dirty.value || !valid.value) return;
  if (rich.value && confirmation.value !== 'convert') {
    confirmation.value = 'convert';
    return;
  }
  await saveDraft();
}

async function saveDraft(): Promise<void> {
  pending.value = true;
  warning.value = '';
  duplicate.value = undefined;
  try {
    const result = await invoke<RecordSaveResult>('save_record', {
      request: { mode: props.target.mode, text: text.value, token, confirm_plain: rich.value },
    });
    if (disposed) return;
    if (result.status === 'duplicate') {
      duplicate.value = result.id;
      warning.value = '内容已存在。';
      return;
    }
    emit('saved', result);
  } catch (failure) {
    if (!disposed) warning.value = '保存失败：' + String(failure);
  } finally {
    pending.value = false;
  }
}

function cancel(): void {
  if (pending.value) return;
  if (confirmation.value === 'convert') {
    resetNotice();
    field.value?.focus();
    return;
  }
  if (dirty.value && confirmation.value !== 'discard') {
    confirmation.value = 'discard';
    return;
  }
  emit('cancel');
}

function locate(): void {
  if (duplicate.value) emit('locate', duplicate.value);
}

onMounted(() => {
  element.value?.showModal();
  void load(false);
});
onUnmounted(() => {
  disposed = true;
  if (token) release(token);
  text.value = startingText.value = '';
  element.value?.close();
  if (previousFocus instanceof HTMLElement && previousFocus.isConnected) previousFocus.focus();
});
</script>

<template>
  <Teleport to="body">
    <dialog
      ref="element"
      class="record-editor"
      aria-labelledby="record-editor-title"
      @cancel.prevent="cancel"
      @keydown.stop="containDialogFocus(element, $event)"
    >
      <form @submit.prevent="submit">
        <header class="record-editor-header">
          <h2 id="record-editor-title">{{ title }}</h2>
          <button
            type="button"
            class="record-editor-close"
            aria-label="关闭编辑器"
            :disabled="pending"
            @click="cancel"
            ><UiIcon name="close"
          /></button>
        </header>
        <div class="record-editor-content">
          <p v-if="stage === 'loading'" role="status">正在读取记录…</p>
          <template v-if="stage === 'locked'">
            <p>此记录已标记为敏感。</p>
            <button type="button" @click="load(true)">解锁并编辑</button>
          </template>
          <template v-if="stage === 'ready'">
            <p v-if="rich" class="record-editor-warning"
              >此记录含富文本格式。保存修改后仅保留纯文本。</p
            >
            <p class="record-editor-count">
              {{ byteCount.toLocaleString('zh-CN') }} / {{ limit.toLocaleString('zh-CN') }} 字节
            </p>
            <textarea
              id="record-editor-input"
              ref="field"
              aria-labelledby="record-editor-title"
              v-model="text"
              :rows="target.mode === 'note' ? 4 : 7"
              :readonly="pending"
              spellcheck="false"
              @input="resetNotice"
            />
            <p v-if="target.mode === 'note'" class="record-editor-hint"
              >普通记录的备注可搜索，粘贴时只输出记录内容。</p
            >
            <p v-if="byteCount > limit" role="alert">内容超过长度上限。</p>
          </template>
          <p v-if="warning" role="alert">{{ warning }}</p>
          <p v-if="confirmation" role="status" class="record-editor-warning">{{
            confirmation === 'discard'
              ? '要放弃未保存的修改吗？'
              : '保存后将移除这条记录的富文本格式。'
          }}</p>
        </div>
        <footer class="record-editor-actions">
          <button v-if="duplicate" type="button" @click="locate">放弃草稿并定位</button>
          <button type="button" :disabled="pending" @click="cancel">{{
            confirmation === 'discard' ? '放弃修改' : '取消'
          }}</button>
          <button
            v-if="stage === 'ready'"
            type="submit"
            class="record-editor-submit"
            :disabled="pending || (confirmation !== 'discard' && (!dirty || !valid))"
            >{{ saveLabel }}</button
          >
        </footer>
      </form>
    </dialog>
  </Teleport>
</template>

<style scoped>
.record-editor {
  box-sizing: border-box;
  width: min(510px, calc(100% - 24px));
  padding: 0;
  border: 1px solid var(--line);
  border-radius: var(--radius-dialog);
  background: var(--bg);
  color: var(--text);
  box-shadow: var(--shadow-dialog);
}
.record-editor::backdrop {
  background: var(--dialog-backdrop);
}
.record-editor-header,
.record-editor-actions {
  display: flex;
  align-items: center;
  justify-content: space-between;
  flex-wrap: wrap;
  gap: 8px;
}
.record-editor-header,
.record-editor-actions {
  padding: 10px 15px;
  background: var(--surface);
}
.record-editor-header {
  border-bottom: 1px solid var(--line);
}
.record-editor-header h2 {
  margin: 0;
  font-size: var(--font-heading-size);
}
.record-editor-content {
  display: grid;
  gap: 8px;
  padding: 12px 15px;
}
.record-editor-content p {
  margin: 0;
}
.record-editor-count,
.record-editor-hint {
  color: var(--muted);
  font-size: var(--font-note-size);
}
.record-editor-count {
  text-align: right;
}
.record-editor textarea {
  width: 100%;
  padding: 8px;
  resize: vertical;
  border: 1px solid var(--line);
  border-radius: var(--radius-input);
  background: var(--surface);
  color: var(--text);
  font: inherit;
}
.record-editor-warning {
  color: var(--warning);
}
.record-editor [role='alert'] {
  color: var(--danger);
}
.record-editor-actions {
  justify-content: flex-end;
  border-top: 1px solid var(--line);
}
.record-editor button {
  min-height: var(--control-min-height);
  padding: 4px 10px;
  border: 1px solid var(--line);
  border-radius: var(--radius-button);
  background: var(--control-bg);
  color: var(--text);
}
.record-editor .record-editor-close {
  display: grid;
  place-items: center;
  width: var(--control-min-height);
  padding: 0;
  border-color: transparent;
  background: transparent;
  color: var(--muted);
}
.record-editor-close .ui-icon {
  width: 20px;
  height: 20px;
}
.record-editor-close:enabled {
  cursor: pointer;
}
.record-editor-close:enabled:hover {
  background: var(--control-hover-bg);
  color: var(--text);
}
.record-editor .record-editor-submit {
  background: var(--primary-bg);
  color: var(--primary-text);
}
.record-editor button:disabled {
  opacity: var(--opacity-control-disabled);
}
</style>
