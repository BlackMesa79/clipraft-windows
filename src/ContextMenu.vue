<script setup lang="ts">
import { nextTick, onMounted, onUnmounted, ref, watch } from 'vue';
import type { Group, TextTransform } from './history';
import type { Settings } from './settings';
import { groupColorStyle } from './groupColors';
import { isSequencePasteShortcut } from './mainKeyboard';
import UiIcon from './UiIcon.vue';
const props = defineProps<{
  x: number;
  y: number;
  groups?: Group[];
  allPinned?: boolean;
  allSensitive?: boolean;
  allSensitiveKept?: boolean;
  label?: string;
  files?: string[];
  canOpenLink?: boolean;
  canEditText?: boolean;
  canTransform?: boolean;
  canRecognize?: boolean;
  canEditNote?: boolean;
  hasNote?: boolean;
  linkBusy?: boolean;
  fluent?: boolean;
  selectedCount?: number;
  mergeBlockedCount?: number;
  mergeSeparator?: Settings['merge_paste_separator'];
}>();
type Submenu = 'move' | 'merge' | 'transform';
const expanded = ref<Submenu | null>(null);
const previousFocus = document.activeElement instanceof HTMLElement ? document.activeElement : null;
let restoreOnClose = false;
const emit = defineEmits<{
  delete: [];
  paste: [];
  transformPaste: [transform: TextTransform];
  recognize: [];
  close: [];
  pin: [];
  sensitive: [];
  keepSensitive: [];
  move: [groupId: number | null];
  openFile: [index: number];
  openLink: [];
  editText: [];
  editNote: [];
  revealFile: [index: number];
  mergePaste: [separator: Settings['merge_paste_separator']];
  pasteSequence: [];
}>();
const root = ref<HTMLElement | null>(null),
  left = ref(props.x),
  top = ref(props.y);
const mergeSeparators = [
  { value: 'newline', label: '换行', icon: 'newline' },
  { value: 'blank_line', label: '空行', icon: 'sequence' },
  { value: 'space', label: '空格', icon: 'space' },
  { value: 'tab', label: 'Tab', icon: 'tab' },
  { value: 'comma', label: '逗号', icon: 'comma' },
] satisfies { value: Settings['merge_paste_separator']; label: string; icon: string }[];
const transforms = [
  { value: 'uppercase', label: '转为大写', icon: 'uppercase' },
  { value: 'lowercase', label: '转为小写', icon: 'lowercase' },
  { value: 'trim', label: '去首尾空白', icon: 'trim' },
  { value: 'remove_newlines', label: '移除换行', icon: 'remove-newlines' },
] satisfies { value: TextTransform; label: string; icon: string }[];
function outside(event: PointerEvent) {
  if (!root.value?.contains(event.target as Node)) emit('close');
}
function close() {
  emit('close');
}
function menuItems(menu: Element | null | undefined) {
  return Array.from(
    menu?.querySelectorAll<HTMLButtonElement>('[role="menuitem"]:not(:disabled)') ?? [],
  ).filter((item) => item.closest('[role="menu"]') === menu);
}
function closeSubmenu() {
  root.value?.querySelector<HTMLButtonElement>('button[aria-expanded="true"]')?.focus();
  expanded.value = null;
}
function focusSubmenu() {
  const options = menuItems(root.value?.querySelector('.group-submenu'));
  const current = options.find(
    (option) => option.dataset.separator === (props.mergeSeparator ?? 'newline'),
  );
  (current ?? options[0])?.focus();
}
async function toggleSubmenu(menu: Submenu) {
  if (expanded.value === menu) return closeSubmenu();
  expanded.value = menu;
  await nextTick();
  focusSubmenu();
}
function focusedMenuItem(): HTMLButtonElement | null {
  const focused = document.activeElement;
  if (!(focused instanceof HTMLButtonElement)) return null;
  return root.value?.contains(focused) && focused.matches('[role="menuitem"]') ? focused : null;
}
function moveMenuFocus(item: HTMLButtonElement | null, direction: number): void {
  const entries = menuItems(item?.closest('[role="menu"]') ?? root.value);
  const index = item ? entries.indexOf(item) : -1;
  if (index < 0) {
    entries[direction > 0 ? 0 : entries.length - 1]?.focus();
    return;
  }
  entries[(index + direction + entries.length) % entries.length]?.focus();
}
function activateMenuItem(event: KeyboardEvent): void {
  if (!event.repeat) focusedMenuItem()?.click();
}
const menuKeyActions: Readonly<Record<string, (event: KeyboardEvent) => void>> = {
  Escape: () => {
    restoreOnClose = true;
    close();
  },
  ArrowDown: () => moveMenuFocus(focusedMenuItem(), 1),
  ArrowUp: () => moveMenuFocus(focusedMenuItem(), -1),
  ArrowRight: () => {
    const focused = focusedMenuItem();
    if (!focused?.matches('[aria-haspopup="menu"]')) return;
    if (focused.getAttribute('aria-expanded') === 'true') return focusSubmenu();
    focused.click();
  },
  ArrowLeft: () => {
    const menu = focusedMenuItem()?.closest('[role="menu"]') ?? root.value;
    if (menu !== root.value) closeSubmenu();
  },
  Enter: activateMenuItem,
  ' ': activateMenuItem,
  Tab: () => {
    if (!focusedMenuItem()) menuItems(root.value)[0]?.focus();
  },
};
function keydown(event: KeyboardEvent): void {
  // 菜单独占键盘；组合输入不取消默认行为，也不传给列表快捷键。
  event.stopImmediatePropagation();
  if (event.isComposing || event.keyCode === 229) return;
  event.preventDefault();
  if (isSequencePasteShortcut(event)) {
    if (!event.repeat && (props.selectedCount ?? 0) > 1) emit('pasteSequence');
    return;
  }
  menuKeyActions[event.key]?.(event);
}
async function position() {
  await nextTick();
  if (root.value) {
    const box = root.value.getBoundingClientRect();
    left.value = Math.max(4, Math.min(props.x, window.innerWidth - box.width - 4));
    top.value = Math.max(4, Math.min(props.y, window.innerHeight - box.height - 4));
  }
}
watch(expanded, position);
onMounted(() => {
  menuItems(root.value)[0]?.focus({ preventScroll: true });
  void position();
  window.addEventListener('pointerdown', outside);
  window.addEventListener('blur', close);
  window.addEventListener('keydown', keydown, true);
  window.addEventListener('resize', close);
});
onUnmounted(() => {
  window.removeEventListener('pointerdown', outside);
  window.removeEventListener('blur', close);
  window.removeEventListener('keydown', keydown, true);
  window.removeEventListener('resize', close);
  void nextTick(() => {
    // 新编辑器或外部点击已主动取得焦点时，保留新的焦点。
    if (previousFocus?.isConnected && (restoreOnClose || document.activeElement === document.body))
      previousFocus.focus({ preventScroll: true });
  });
});
</script>

<template>
  <div
    ref="root"
    class="context-menu"
    :class="{ 'context-menu--with-icons': fluent }"
    role="menu"
    :aria-label="label ?? '记录操作'"
    :style="{ left: left + 'px', top: top + 'px' }"
    @contextmenu.prevent
  >
    <slot>
      <button type="button" role="menuitem" @click="emit('pin')"
        ><UiIcon v-if="fluent" :name="allPinned ? 'pin-off' : 'pin'" />{{
          allPinned ? '取消置顶' : '置顶'
        }}</button
      >
      <button
        type="button"
        role="menuitem"
        aria-haspopup="menu"
        :aria-expanded="expanded === 'move'"
        @click="toggleSubmenu('move')"
        ><UiIcon v-if="fluent" name="folder-move" />{{ fluent ? '移到分组' : '移到分组 ▸'
        }}<UiIcon v-if="fluent" name="chevron" class="menu-chevron"
      /></button>
      <div v-if="expanded === 'move'" role="menu" aria-label="移到分组" class="group-submenu">
        <button
          v-for="group in groups"
          :key="group.id"
          class="colored-group"
          :style="groupColorStyle(group.id)"
          type="button"
          role="menuitem"
          @click="emit('move', group.id)"
          ><UiIcon v-if="fluent" name="folder" /><span
            v-else
            class="group-dot"
            aria-hidden="true"
          ></span
          >{{ group.name }}</button
        >
        <div role="separator" class="menu-separator"></div>
        <button
          type="button"
          role="menuitem"
          class="remove-group"
          title="保留记录，仅移出当前分组"
          @click="emit('move', null)"
          ><UiIcon v-if="fluent" name="folder-remove" /><svg
            v-else
            aria-hidden="true"
            width="14"
            height="14"
            viewBox="0 0 24 24"
            fill="none"
            stroke="currentColor"
            stroke-width="2"
            stroke-linecap="round"
          >
            <path
              d="m9 15-2 2a4 4 0 0 1-6-6l4-4a4 4 0 0 1 6 0m4 2 2-2a4 4 0 0 1 6 6l-4 4a4 4 0 0 1-6 0M4 2v3M2 4h3m15 18v-3m2 1h-3"
            />
          </svg>
          移出分组</button
        >
      </div>
      <button v-if="canRecognize" type="button" role="menuitem" @click="emit('recognize')"
        ><UiIcon v-if="fluent" name="ocr" />识别图片文字</button
      >
      <button v-if="canEditText" type="button" role="menuitem" @click="emit('editText')"
        ><UiIcon v-if="fluent" name="edit" />编辑文本</button
      >
      <button v-if="canEditNote" type="button" role="menuitem" @click="emit('editNote')"
        ><UiIcon v-if="fluent" name="note" />{{ hasNote ? '编辑备注' : '添加备注' }}</button
      >
      <button
        v-if="selectedCount && selectedCount > 1"
        class="merge-paste"
        type="button"
        role="menuitem"
        aria-haspopup="menu"
        :aria-expanded="expanded === 'merge'"
        :disabled="!!mergeBlockedCount"
        @click="toggleSubmenu('merge')"
        ><UiIcon v-if="fluent" name="merge" /><span>{{
          mergeBlockedCount
            ? `合并粘贴（含 ${mergeBlockedCount} 条非文本记录）`
            : fluent
              ? '合并粘贴'
              : '合并粘贴 ▸'
        }}</span
        ><UiIcon v-if="fluent && !mergeBlockedCount" name="chevron" class="menu-chevron"
      /></button>
      <div
        v-if="expanded === 'merge'"
        role="menu"
        aria-label="合并粘贴分隔符"
        class="group-submenu merge-submenu"
      >
        <button
          v-for="separator in mergeSeparators"
          :key="separator.value"
          :data-separator="separator.value"
          type="button"
          role="menuitem"
          @click="emit('mergePaste', separator.value)"
          ><UiIcon v-if="fluent" :name="separator.icon" />{{ separator.label
          }}{{ separator.value === (mergeSeparator ?? 'newline') ? '（当前）' : '' }}</button
        >
      </div>
      <button
        v-if="selectedCount && selectedCount > 1"
        type="button"
        role="menuitem"
        aria-keyshortcuts="Control+Enter"
        @click="emit('pasteSequence')"
        ><UiIcon v-if="fluent" name="sequence" />依次粘贴</button
      >
      <button type="button" role="menuitem" @click="emit('sensitive')"
        ><UiIcon v-if="fluent" :name="allSensitive ? 'lock-open' : 'lock'" />{{
          allSensitive ? '取消敏感标记' : '标记为敏感'
        }}</button
      >
      <button
        v-if="allSensitive"
        type="button"
        role="menuitem"
        :disabled="allSensitiveKept"
        @click="emit('keepSensitive')"
        ><UiIcon v-if="fluent" name="timer" />{{
          allSensitiveKept ? '已取消敏感删除倒计时' : '取消敏感删除倒计时'
        }}</button
      >
      <button v-if="!fluent" type="button" role="menuitem" @click="emit('delete')">删除</button>
      <button
        v-if="canTransform"
        class="transform-paste"
        type="button"
        role="menuitem"
        aria-haspopup="menu"
        :aria-expanded="expanded === 'transform'"
        @click="toggleSubmenu('transform')"
        ><UiIcon v-if="fluent" name="transform" />{{ fluent ? '转换后粘贴' : '转换后粘贴 ▸'
        }}<UiIcon v-if="fluent" name="chevron" class="menu-chevron"
      /></button>
      <div
        v-if="canTransform && expanded === 'transform'"
        role="menu"
        aria-label="转换后粘贴"
        class="group-submenu transform-submenu"
      >
        <button
          v-for="option in transforms"
          :key="option.value"
          :data-transform="option.value"
          type="button"
          role="menuitem"
          @click="emit('transformPaste', option.value)"
          ><UiIcon v-if="fluent" :name="option.icon" />{{ option.label }}</button
        >
      </div>
      <button type="button" role="menuitem" @click="emit('paste')"
        ><UiIcon v-if="fluent" name="paste" />粘贴</button
      >
      <button
        v-if="canOpenLink"
        type="button"
        role="menuitem"
        :disabled="linkBusy"
        @click="emit('openLink')"
        ><UiIcon v-if="fluent" name="globe" />用默认浏览器打开</button
      >
      <template v-if="files?.length">
        <div role="separator" class="menu-separator"></div>
        <button v-if="files.length === 1" type="button" role="menuitem" @click="emit('openFile', 0)"
          ><UiIcon v-if="fluent" name="open" />用默认应用打开</button
        >
        <button type="button" role="menuitem" @click="emit('revealFile', 0)"
          ><UiIcon v-if="fluent" name="locate" />在资源管理器中定位</button
        >
      </template>
      <template v-if="fluent">
        <div role="separator" class="menu-separator"></div>
        <button type="button" role="menuitem" class="delete-record" @click="emit('delete')"
          ><UiIcon name="trash" />删除记录</button
        >
      </template>
    </slot>
  </div>
</template>
