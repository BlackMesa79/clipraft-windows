<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, ref } from 'vue';
import { invoke } from '@tauri-apps/api/core';
import { containDialogFocus } from './dialogFocus';
import UiIcon from './UiIcon.vue';
import OcrLanguage from './OcrLanguage.vue';
import LoadingStatus from './LoadingStatus.vue';
import OcrImage from './OcrImage.vue';
import { revealText, type Recognition, type TextRange } from './ocrSelection';
import type { EditorTarget, RecordSaveResult } from './recordEditor';

const props = defineProps<{ target: EditorTarget }>();
const emit = defineEmits<{
  cancel: [];
  saved: [result: RecordSaveResult];
  locate: [id: string];
  private: [];
}>();
type Draft = { status: 'locked' } | { status: 'ready'; text: string; rich: boolean; token: string };
const ocr = props.target.mode === 'create' ? props.target.ocr : undefined;
const title = ocr
  ? '识别图片文字'
  : { create: '新建记录', text: '编辑文本', note: '编辑备注' }[props.target.mode];
const copied = ref(false);
const recognition = ref<Recognition>();
const selection = ref<TextRange>({ start: 0, end: 0 });
const selectedText = computed(() => text.value.slice(selection.value.start, selection.value.end));
const element = ref<HTMLDialogElement>();
const field = ref<HTMLTextAreaElement>();
const text = ref('');
const startingText = ref('');
const stage = ref<'loading' | 'locked' | 'failed' | 'ready'>(ocr?.sensitive ? 'locked' : 'loading');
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
const canSave = computed(() => (dirty.value || !!ocr) && valid.value);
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
  if (ocr) return '存为新记录';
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
    if (ocr) {
      stage.value = ocr.sensitive && !reveal ? 'locked' : 'loading';
      return;
    }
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
  copied.value = false;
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
  if (!canSave.value) return;
  if (rich.value && confirmation.value !== 'convert') {
    confirmation.value = 'convert';
    return;
  }
  await saveDraft();
}

function recognized(result: Recognition): void {
  resetNotice();
  recognition.value = result;
  selection.value = { start: 0, end: 0 };
  startingText.value = text.value = result.text;
  stage.value = 'ready';
  void nextTick(() => field.value?.focus());
}

function readSelection(): void {
  const input = field.value;
  if (!ocr || !input) return;
  const { selectionStart: start, selectionEnd: end } = input;
  if (start === selection.value.start && end === selection.value.end) return;
  selection.value = { start, end };
  copied.value = false;
}

function selectImage(range: TextRange): void {
  const input = field.value;
  if (!input || pending.value) return;
  input.focus({ preventScroll: true });
  input.setSelectionRange(range.start, range.end);
  revealText(input, range.end);
  readSelection();
}

function copySelection(event: ClipboardEvent): void {
  if (!ocr) return;
  readSelection();
  if (!selectedText.value) return;
  event.preventDefault();
  if (!pending.value) void copyText();
}

async function copyText(): Promise<void> {
  pending.value = true;
  resetNotice();
  try {
    await invoke('copy_ocr_text', { text: selectedText.value || text.value });
    copied.value = true;
  } catch (failure) {
    warning.value = '复制失败：' + String(failure);
  } finally {
    pending.value = false;
  }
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
      :class="{ 'ocr-wide': stage === 'ready' && recognition?.preview }"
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
          <OcrLanguage
            v-if="ocr && stage !== 'locked'"
            :source="ocr"
            :disabled="dirty || pending"
            @loading="
              recognition = undefined;
              stage = 'loading';
            "
            @result="recognized"
          />
          <LoadingStatus v-else-if="stage === 'loading'" label="正在读取记录…" />
          <template v-if="stage === 'locked'">
            <p>此记录已标记为敏感。</p>
            <button type="button" @click="load(true)">{{
              ocr ? '解锁并识别' : '解锁并编辑'
            }}</button>
          </template>
          <template v-if="stage === 'ready'">
            <p v-if="ocr?.sensitive" class="record-editor-warning">
              新记录会重新检测敏感内容，不继承图片的手动敏感标记。
            </p>
            <p v-if="rich" class="record-editor-warning"
              >此记录含富文本格式。保存修改后仅保留纯文本。</p
            >
            <div :class="{ 'ocr-columns': recognition?.preview }">
              <OcrImage
                v-if="recognition?.preview"
                :result="recognition"
                :dirty="dirty"
                :selection="selection"
                @select="selectImage"
              />
              <div class="text-column">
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
                  @selectionchange="readSelection"
                  @select="readSelection"
                  @copy="copySelection"
                />
              </div>
            </div>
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
          <button
            v-if="ocr && stage === 'ready' && !confirmation && !duplicate"
            type="button"
            :disabled="pending || (selectedText ? !selectedText.trim() : !valid)"
            @click="copyText"
            >{{ copied ? '已复制' : selectedText ? '复制选中' : '复制文字' }}</button
          >
          <button v-if="duplicate" type="button" @click="locate">放弃草稿并定位</button>
          <button type="button" :disabled="pending" @click="cancel">{{
            confirmation === 'discard' ? '放弃修改' : '取消'
          }}</button>
          <button
            v-if="stage === 'ready'"
            type="submit"
            class="record-editor-submit"
            :disabled="pending || (confirmation !== 'discard' && !canSave)"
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
.record-editor.ocr-wide {
  width: min(1180px, calc(100% - 24px));
  max-height: calc(100% - 24px);
  overflow: auto;
}
.text-column {
  display: grid;
  gap: 8px;
  min-width: 0;
  min-height: 0;
  grid-template-rows: auto minmax(0, 1fr);
}
.ocr-columns {
  display: grid;
  grid-template-columns: minmax(0, 1.45fr) minmax(0, 1fr);
  gap: 14px;
  height: clamp(180px, calc(100dvh - 265px), 760px);
}
.ocr-columns .record-editor-count {
  line-height: 26px;
}
.record-editor .ocr-columns textarea {
  box-sizing: border-box;
  resize: none;
  height: 100%;
  min-height: 0;
  line-height: 1.55;
  user-select: text;
}
@media (max-width: 650px) {
  .ocr-columns {
    grid-template-columns: 1fr;
    grid-template-rows: 55fr 45fr;
    gap: 8px;
    height: max(320px, calc(100dvh - 246px));
  }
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
