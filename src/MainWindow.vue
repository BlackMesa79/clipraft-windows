<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, ref, shallowRef, watch } from 'vue';
import { invoke } from '@tauri-apps/api/core';
import { getCurrentWindow } from '@tauri-apps/api/window';
async function windowAction(action: 'minimize' | 'toggleMaximize' | 'close') {
  try {
    await getCurrentWindow()[action]();
  } catch (e) {
    error.value = '窗口操作失败：' + String(e);
  }
}
import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import './styles/main.css';
import './styles/main-background.css';
import { backgroundStyle, useMainBackground } from './mainBackground';
import PreviewImage from './PreviewImage.vue';
import FileAnimationPreview from './FileAnimationPreview.vue';
import { canPreviewFileAnimation } from './fileAnimation';
import RichPreview from './RichPreview.vue';
import LoadingStatus from './LoadingStatus.vue';
import { createItemDetail } from './itemDetail';
import { createCompactPreview } from './compactPreview';
import HistoryList from './HistoryList.vue';
import SettingsView from './SettingsView.vue';
import { shortcutLabel, type Settings, type SettingOptions } from './settings';
import { useAppearance } from './useAppearance';
import { useUpdates } from './updates';
import ContextMenu from './ContextMenu.vue';
import DetailCard from './DetailCard.vue';
import FileSourceCard from './FileSourceCard.vue';
import RecordEditorDialog from './RecordEditorDialog.vue';
import RecordNoteCard from './RecordNoteCard.vue';
import { offersTextEditor, type EditorTarget, type RecordSaveResult } from './recordEditor';
import GroupSidebar from './GroupSidebar.vue';
import UiIcon from './UiIcon.vue';
import { groupColorStyle } from './groupColors';
import {
  cycleFilter,
  isSequencePasteShortcut,
  panelNavigation,
  type PanelNavigation,
} from './mainKeyboard';
import { brandName } from './brand';
import brandIcon from './assets/brand.svg?inline';
import {
  previewTitle,
  previewLoadingLabel,
  type Item,
  type HistoryFilter,
  type HistoryKind,
  type Group,
  type HistoryView,
  type TextTransform,
} from './history';
let fileTimer: ReturnType<typeof setInterval> | undefined;
const items = ref<Item[]>([]),
  selected = ref(0),
  error = ref(''),
  busy = ref(false);
const settingsOpen = ref(false),
  settingsBusy = ref(false),
  settingsRecording = ref(false),
  startupError = ref('');
const settings = ref<Settings>(),
  settingOptions = ref<SettingOptions>();
const colorScheme = useAppearance(settings);
const updates = useUpdates(() =>
  settings.value ? settings.value.auto_check_updates === true : undefined,
);
const { updateState } = updates;
const updateHint = computed(() =>
  updateState.value.kind === 'available' ? `有新版本 ${updateState.value.version}` : undefined,
);
const appearanceBusy = ref(false);
const compact = computed(() => settings.value?.compact ?? false);
const fluent = computed(() => settings.value?.skin === 'fluent');
const layout = computed(() => settings.value?.layout ?? 'list');
const { backgrounds, backgroundLoading, setBackground } = useMainBackground();
const backgroundLayout = computed(() => (compact.value ? 'compact' : 'regular'));
const background = computed(() =>
  settings.value ? backgrounds[backgroundLayout.value].asset : null,
);
const hasBackground = computed(() => !!background.value);
const backgroundStyles = computed(() => {
  const asset = background.value;
  return asset ? backgroundStyle(asset.jpeg, asset.options) : undefined;
});
let appearanceGeneration = 0;
let materialSync = Promise.resolve();
let savedAnchor: { id: string; offset: number } | undefined;
function rememberAnchor() {
  const list = listRoot.value;
  const top = list?.getBoundingClientRect().top ?? 0;
  const row =
    list &&
    Array.from(list.querySelectorAll<HTMLElement>('.item')).find(
      (el) => el.getBoundingClientRect().bottom > top + 1,
    );
  if (row?.dataset.id)
    savedAnchor = { id: row.dataset.id, offset: row.getBoundingClientRect().top - top };
}
function recordElement(id: string | undefined): HTMLElement | undefined {
  if (!id) return undefined;
  return Array.from(listRoot.value?.querySelectorAll<HTMLElement>('.item') ?? []).find(
    (element) => element.dataset.id === id,
  );
}
function restoreAnchor() {
  const list = listRoot.value;
  const row = recordElement(savedAnchor?.id);
  if (row && list && savedAnchor) {
    // 卡片切成短行时，旧负偏移可能超过整行高度；至少保留锚点的一部分可见。
    const offset = Math.max(savedAnchor.offset, 2 - row.getBoundingClientRect().height);
    list.scrollTop += row.getBoundingClientRect().top - list.getBoundingClientRect().top - offset;
  }
}
watch(settingsOpen, async (open) => {
  if (open) rememberAnchor();
  else {
    await nextTick();
    restoreAnchor();
  }
});
watch(
  [fluent, hasBackground, colorScheme, () => settings.value?.backdrop_strength, layout, compact],
  ([useFluent, customBackground, colorScheme], _, onCleanup) => {
    let current = true;
    onCleanup(() => {
      current = false;
    });
    if (!useFluent || customBackground) document.documentElement.dataset.nativeMaterial = 'solid';
    materialSync = materialSync
      .then(async () => {
        if (!current) return;
        const backdrop = await invoke<boolean>('sync_window_material', {
          customBackground,
          colorScheme,
        });
        if (current) {
          document.documentElement.dataset.nativeMaterial =
            backdrop && !customBackground ? 'host-backdrop' : 'solid';
        }
      })
      .catch((error: unknown) => {
        console.error('Window material sync failed', error);
      });
  },
  { flush: 'pre' },
);
watch(
  () => [
    settings.value?.theme,
    settings.value?.backdrop_strength,
    fluent.value,
    layout.value,
    compact.value,
  ],
  async () => {
    const generation = ++appearanceGeneration;
    rememberAnchor();
    conceal();
    await nextTick();
    if (generation !== appearanceGeneration) return;
    restoreAnchor();
    if (!compact.value) void loadDetail();
    void invoke('sync_main_layout')
      .then(syncFloatingPreview)
      .catch((e) => {
        error.value = '窗口尺寸调整失败：' + String(e);
      });
  },
  { flush: 'pre' },
);
async function toggleCompact() {
  if (
    !settings.value ||
    appearanceBusy.value ||
    settingsOpen.value ||
    organizing.value ||
    deleting.value ||
    busy.value ||
    pendingDelete.value
  )
    return;
  appearanceBusy.value = true;
  try {
    settings.value = await invoke<Settings>('update_settings', {
      settings: { ...settings.value, compact: !compact.value },
    });
  } catch (e) {
    error.value = String(e);
  } finally {
    appearanceBusy.value = false;
  }
}
const mainLabel = computed(() => shortcutLabel(settings.value?.main_hotkey));
const quickKey = computed(() => ({ label: shortcutLabel(settings.value?.quick_hotkey) }));
function toggleSettings() {
  if (settingsBusy.value || deleting.value || busy.value || organizing.value) return;
  if (!settingsOpen.value) rememberAnchor();
  conceal();
  settingsOpen.value = !settingsOpen.value;
  contextMenu.value = null;
  pendingDelete.value = null;
  if (!settingsOpen.value) {
    void nextTick(checkLoadMore);
    void focusSearch();
  }
}
const detailRoot = ref<HTMLElement | null>(null);
const searchInput = ref<HTMLInputElement | null>(null);
const query = ref(''),
  kind = ref<HistoryKind | null>(null),
  composing = ref(false);
const kinds: { value: HistoryKind | null; label: string }[] = [
  { value: null, label: '全部' },
  { value: 'text', label: '文本' },
  { value: 'image', label: '图片' },
  { value: 'files', label: '文件' },
  { value: 'link', label: '链接' },
];
function selectView(next: HistoryView) {
  view.value = next;
}
function selectCompactView(event: Event) {
  const value = (event.target as HTMLSelectElement).value;
  selectView(value === 'all' || value === 'ungrouped' ? value : Number(value));
  // 下拉选择提交后交还记录导航；弹层选择过程中仍由原生select处理。
  void focusSearch();
}

const groups = ref<Group[]>([]),
  view = ref<HistoryView>('all'),
  groupError = ref('');
const mutationBusy = ref(false),
  groupInteracting = ref(false),
  groupMenuOpen = ref(false);
const organizing = computed(() => mutationBusy.value || groupInteracting.value);
const recordEditor = ref<EditorTarget>();
const selectedItems = computed(() => {
  const selection = explicitSelection.value;
  if (selection) return [...selection.values()];
  return active.value ? [active.value] : [];
});
const selectedIds = computed(() => new Set(selectedItems.value.map((item) => item.id)));
const hiddenSelectionCount = computed(
  () =>
    selectedIds.value.size - items.value.filter((item) => selectedIds.value.has(item.id)).length,
);
function hasPasteText(item: Item): boolean {
  return item.kind === 'text' && item.formats.includes('CF_UNICODETEXT');
}
const mergeBlockedCount = computed(
  () => selectedItems.value.filter((item) => !hasPasteText(item)).length,
);
const allPinned = computed(
  () => selectedItems.value.length > 0 && selectedItems.value.every((item) => item.pinned),
);
const allSensitive = computed(
  () => selectedItems.value.length > 0 && selectedItems.value.every((item) => item.sensitive),
);
const protectedDeleteCount = computed(
  () =>
    selectedItems.value.filter(
      (item) =>
        pendingDelete.value?.includes(item.id) &&
        (item.pinned || item.favorite || item.group_id != null),
    ).length,
);
const listFilter = computed<HistoryFilter>(() => {
  const filter: HistoryFilter = { query: query.value, kind: kind.value };
  if (view.value === 'ungrouped') filter.group_id = -1;
  if (typeof view.value === 'number') filter.group_id = view.value;
  return filter;
});
let groupGeneration = 0;
async function loadGroups() {
  const generation = ++groupGeneration;
  try {
    const result = await invoke<Group[]>('list_groups');
    if (generation !== groupGeneration) return;
    groups.value = result;
    groupError.value = '';
    if (typeof view.value === 'number' && !result.some((group) => group.id === view.value))
      view.value = 'ungrouped';
  } catch (e) {
    if (generation === groupGeneration) groupError.value = '分组读取失败：' + String(e);
  }
}
function groupsChanged() {
  void loadGroups();
  void load();
}
async function changeItems(
  command: 'set_pinned' | 'move_to_group' | 'set_sensitive' | 'keep_sensitive',
  groupId?: number | null,
) {
  if (
    organizing.value ||
    deleting.value ||
    busy.value ||
    pendingDelete.value ||
    !selectedItems.value.length
  )
    return;
  const ids = selectedItems.value.map((item) => item.id);
  const args = {
    move_to_group: { ids, groupId },
    set_pinned: { ids, value: !allPinned.value },
    set_sensitive: { ids, value: !allSensitive.value },
    keep_sensitive: { ids },
  }[command];
  mutationBusy.value = true;
  contextMenu.value = null;
  error.value = '';
  ++listGeneration;
  invalidateDetail();
  try {
    await invoke(command, args);
  } catch (e) {
    error.value = String(e);
  } finally {
    // 即使刷新事件失败，仍重新读库，避免把已提交的修改显示为未保存。
    deferredHistory = false;
    await Promise.all([loadGroups(), load()]);
    mutationBusy.value = false;
    if (deferredHistory) {
      deferredHistory = false;
      historyChanged();
    }
    void nextTick(checkLoadMore);
  }
}
const filtered = computed(
  () => !!query.value.trim() || kind.value !== null || view.value !== 'all',
);
let resetOnShow = false;
let searchTimer: ReturnType<typeof setTimeout> | undefined;
let keyboardFilterFocus = false;
const emptyState = ref<HTMLElement | null>(null);
async function focusSearch() {
  keyboardFilterFocus = false;
  await nextTick();
  if (!settingsOpen.value) searchInput.value?.focus();
}
function filtersChanged(delay = 150) {
  keyboardFilterFocus = false;
  resetOnShow = false;
  clearTimeout(searchTimer);
  searchTimer = undefined;
  ++listGeneration;
  invalidateDetail();
  afterDelete = undefined;
  contextMenu.value = null;
  pendingDelete.value = null;
  items.value = [];
  setActiveIndex(0);
  nextOffset = 0;
  hasMore.value = true;
  pageError.value = '';
  pageLoading.value = true;
  if (listRoot.value) listRoot.value.scrollTop = 0;
  if (!composing.value)
    searchTimer = setTimeout(() => {
      searchTimer = undefined;
      void load();
    }, delay);
}
watch(query, () => filtersChanged());
watch(kind, () => filtersChanged(0), { flush: 'sync' });
watch(view, () => filtersChanged(0), { flush: 'sync' });
function compositionStart() {
  composing.value = true;
  clearTimeout(searchTimer);
  searchTimer = undefined;
}
function compositionEnd() {
  composing.value = false;
  filtersChanged();
}
const PAGE_SIZE = 100;
const historyList = ref<InstanceType<typeof HistoryList> | null>(null);
const listRoot = computed(() => historyList.value?.element ?? null);
const pageLoading = ref(false),
  pageError = ref(''),
  hasMore = ref(true);
let listGeneration = 0,
  nextOffset = 0,
  retryRefresh = false;
let navigationGeneration = 0;
const explicitSelection = shallowRef<Map<string, Item> | null>(null),
  pendingDelete = ref<string[] | null>(null),
  deleting = ref(false);
const contextMenu = ref<{ x: number; y: number; id: string } | null>(null);
const menuInteracting = computed(() => groupMenuOpen.value || contextMenu.value !== null);
let anchorId: string | undefined,
  deferredHistory = false;
let afterDelete: { index: number; id?: string; count: number } | undefined;
function setActiveIndex(index: number) {
  selected.value = index;
  anchorId = items.value[index]?.id;
}
function selectOnly(index: number) {
  setActiveIndex(index);
  explicitSelection.value = null;
}
function recordsById(records: readonly Item[]): Map<string, Item> {
  return new Map(records.map((item) => [item.id, item]));
}
function chooseRange(index: number, append: boolean): void {
  const anchorIndex = items.value.findIndex((item) => item.id === anchorId);
  const anchor = anchorIndex >= 0 ? anchorIndex : selected.value;
  const range = items.value.slice(Math.min(anchor, index), Math.max(anchor, index) + 1);
  explicitSelection.value = recordsById(append ? [...selectedItems.value, ...range] : range);
  selected.value = index;
}
function choose(index: number, event: MouseEvent) {
  ++navigationGeneration;
  resetOnShow = false;
  if (deleting.value || organizing.value || pendingDelete.value) return;
  contextMenu.value = null;
  const item = items.value[index];
  if (!item) return;
  if (event.shiftKey) {
    chooseRange(index, event.ctrlKey);
  } else if (event.ctrlKey) {
    const selection = recordsById(selectedItems.value);
    if (!selection.delete(item.id)) selection.set(item.id, item);
    explicitSelection.value = selection;
    setActiveIndex(index);
  } else selectOnly(index);
}
function openContext(index: number, event: MouseEvent) {
  resetOnShow = false;
  if (deleting.value || organizing.value || pendingDelete.value) return;
  const id = items.value[index]?.id;
  if (!id) return;
  if (!selectedIds.value.has(id)) selectOnly(index);
  else selected.value = index;
  contextMenu.value = { x: event.clientX, y: event.clientY, id };
}
function requestDelete() {
  if (deleting.value || organizing.value || busy.value || pendingDelete.value) return;
  contextMenu.value = null;
  const ids = [...selectedIds.value];
  if (ids.length > 1) pendingDelete.value = ids;
  else if (ids.length === 1) void performDelete(ids);
}
interface DeleteReport {
  deleted_items: number;
  reclaimed_blobs: number;
  failed_blobs: string[];
  maintenance_errors: string[];
}
async function performDelete(ids: string[]) {
  if (deleting.value || busy.value || organizing.value) return;
  const removed = new Set(ids),
    index = items.value.findIndex((item) => removed.has(item.id));
  const next = items.value.slice(Math.max(0, index)).find((item) => !removed.has(item.id));
  const position = { index: Math.max(0, index), id: next?.id, count: items.value.length };
  deleting.value = true;
  pendingDelete.value = null;
  contextMenu.value = null;
  error.value = '';
  ++listGeneration;
  invalidateDetail();
  try {
    const report = await invoke<DeleteReport>('delete_items', { ids });
    explicitSelection.value = null;
    afterDelete = position;
    if (report.failed_blobs.length || report.maintenance_errors.length)
      error.value =
        '记录已删除，部分维护未完成，将在下次启动重试。' + report.maintenance_errors.join('；');
    deferredHistory = false;
    await load();
  } catch (e) {
    error.value = String(e);
    pageLoading.value = false;
    void loadDetail();
  } finally {
    deleting.value = false;
    if (deferredHistory) {
      deferredHistory = false;
      void load();
    }
  }
}
function confirmDelete() {
  if (pendingDelete.value) void performDelete(pendingDelete.value);
}
const deleteConfirmation = ref<HTMLElement | null>(null);
watch(deleteConfirmation, (dialog) => {
  if (fluent.value) dialog?.querySelector<HTMLButtonElement>('.cancel-delete')?.focus();
});
function cancelDelete(): void {
  pendingDelete.value = null;
  if (fluent.value) void nextTick(focusSelectedRecord);
}
function historyChanged() {
  invalidateFloatingPreview();
  contextMenu.value = null;
  void loadGroups();
  if (deleting.value || mutationBusy.value || recordEditor.value) deferredHistory = true;
  else if (!searchTimer && !composing.value) void load();
}
function contextPaste() {
  contextMenu.value = null;
  void paste(false);
}

async function contextTransformPaste(transform: TextTransform): Promise<void> {
  const id = contextMenu.value?.id;
  contextMenu.value = null;
  if (!id || active.value?.id !== id || !canTransformRecord.value || pasteBlocked.value) return;
  await runPaste('paste_transformed', { id, transform });
}

async function contextMergePaste(separator: Settings['merge_paste_separator']) {
  contextMenu.value = null;
  if (selectedIds.value.size < 2 || mergeBlockedCount.value || pasteBlocked.value) return;
  const ids = [...selectedIds.value];
  await runPaste('paste_merged', { ids, separator });
}

async function pasteSequence(): Promise<void> {
  contextMenu.value = null;
  if (selectedIds.value.size < 2 || pasteBlocked.value) return;
  await runPaste('paste_sequence', { ids: [...selectedIds.value] });
}

function checkLoadMore() {
  const list = listRoot.value;
  if (list && list.scrollHeight - list.scrollTop - list.clientHeight < 120) void loadMore();
}
async function loadMore() {
  if (
    deleting.value ||
    mutationBusy.value ||
    pageLoading.value ||
    pageError.value ||
    !hasMore.value
  )
    return;
  const generation = listGeneration,
    offset = nextOffset;
  pageLoading.value = true;
  try {
    const page = await invoke<Item[]>('list_items', {
      filter: listFilter.value,
      offset,
      limit: PAGE_SIZE,
    });
    if (generation !== listGeneration) return;
    const known = new Set(items.value.map((item) => item.id));
    items.value.push(...page.filter((item) => !known.has(item.id)));
    nextOffset = offset + page.length;
    hasMore.value = page.length === PAGE_SIZE;
  } catch (e) {
    if (generation === listGeneration) {
      pageError.value = '加载下一页失败：' + String(e);
      retryRefresh = false;
    }
  } finally {
    if (generation === listGeneration) {
      pageLoading.value = false;
      await completeListLoad(generation);
    }
  }
}
function retryPage() {
  pageError.value = '';
  void (retryRefresh ? load() : loadMore());
}
const stops: UnlistenFn[] = [];
const active = computed(() => items.value[selected.value]);
const editorUnavailable = computed(
  () =>
    !!(
      settingsOpen.value ||
      organizing.value ||
      deleting.value ||
      pendingDelete.value ||
      busy.value
    ),
);
const singleRecord = computed(
  () => selectedIds.value.size === 1 && !!active.value && selectedIds.value.has(active.value.id),
);
const canEditRecord = computed(() => singleRecord.value && offersTextEditor(active.value));
const canTransformRecord = computed(
  () => singleRecord.value && !!active.value && hasPasteText(active.value),
);
const animationVisible = ref(!document.hidden);
const {
  detail,
  detailError,
  detailLoading,
  revealed,
  imageSource,
  imageNote,
  conceal,
  revealDetail,
  loadDetail,
  invalidateDetail,
} = createItemDetail({
  active: () => active.value,
  compact: () => compact.value,
  readImageNote: (id) => invoke<string | null>('preview_record_note', { id }),
  resetScroll: () => {
    if (detailRoot.value) detailRoot.value.scrollTop = 0;
  },
});
const recordNote = computed(() =>
  active.value?.sensitive && !revealed.value ? undefined : (detail.value?.note ?? imageNote.value),
);

const canRecognize = computed(
  () => singleRecord.value && (active.value?.kind === 'image' || !!active.value?.ocr_file),
);
function recognizeImage(): void {
  const item = active.value;
  if (!item || !canRecognize.value || editorUnavailable.value) return;
  contextMenu.value = null;
  suspendFloatingPreview();
  recordEditor.value = { mode: 'create', ocr: { id: item.id, sensitive: !!item.sensitive } };
}

function newRecord(): void {
  if (editorUnavailable.value) return;
  contextMenu.value = null;
  suspendFloatingPreview();
  recordEditor.value = { mode: 'create' };
}

function editRecord(mode: 'text' | 'note'): void {
  const item = active.value;
  if (!item || !singleRecord.value || editorUnavailable.value) return;
  if (mode === 'text' && !canEditRecord.value) return;
  contextMenu.value = null;
  suspendFloatingPreview();
  recordEditor.value = { mode, id: item.id, sensitive: !!item.sensitive };
}

function markEditorPrivate(): void {
  if (recordEditor.value && recordEditor.value.mode !== 'create')
    recordEditor.value.sensitive = true;
}

function dismissRecordEditor(): void {
  recordEditor.value = undefined;
  floatingActive.value = animationVisible.value;
  if (deferredHistory) {
    deferredHistory = false;
    void load();
  }
}

async function editorSaved(result: RecordSaveResult): Promise<void> {
  if (result.status === 'duplicate') return;
  const created = recordEditor.value?.mode === 'create';
  recordEditor.value = undefined;
  deferredHistory = false;
  if ((await focusEditorRecord(result.id)) && created) explicitSelection.value = null;
  if (result.status === 'saved' && result.warning) error.value = result.warning;
}

async function focusEditorRecord(id: string): Promise<boolean> {
  const generation = listGeneration;
  let target: string | undefined;
  try {
    const matches = await invoke<boolean>('record_matches_filter', {
      id,
      filter: listFilter.value,
    });
    if (generation === listGeneration && matches) target = id;
  } catch (failure) {
    error.value = '无法定位记录：' + String(failure);
  }
  resetOnShow = false;
  await load(target);
  floatingActive.value = animationVisible.value;
  if (!target || target !== active.value?.id) return false;
  focusSelectedRecord();
  return true;
}

async function editorLocate(id: string): Promise<void> {
  recordEditor.value = undefined;
  deferredHistory = false;
  explicitSelection.value = null;
  query.value = '';
  kind.value = null;
  view.value = 'all';
  await nextTick();
  clearTimeout(searchTimer);
  searchTimer = undefined;
  await focusEditorRecord(id);
}
function visibilityChanged() {
  if (document.hidden) hiddenMain();
  else focusMain();
}
const {
  floatingActive,
  syncFloatingPreview,
  suspendFloatingPreview,
  schedulePreviewGeometry,
  cancelPreviewGeometry,
  invalidateFloatingPreview,
} = createCompactPreview({
  active: () => active.value,
  compact: () => compact.value,
  settingsOpen: () => settingsOpen.value || !!recordEditor.value,
  listRoot: () => listRoot.value,
  recordElement,
  reportError: (message) => {
    error.value = message;
  },
});
function focusMain() {
  animationVisible.value = true;
  floatingActive.value = true;
  if (
    !compact.value &&
    !settingsOpen.value &&
    (active.value?.kind !== 'image' || active.value?.sensitive) &&
    !detail.value &&
    !detailLoading.value
  )
    void loadDetail();
  syncFloatingPreview();
}
// 浮窗显隐由原生前台归属复核处理，避免标题栏拖动时的 WebView blur 误关浮窗。
function blurMain() {
  if (active.value?.sensitive) conceal();
}
function hiddenMain() {
  animationVisible.value = false;
  resetOnShow = false;
  conceal();
  const editor = recordEditor.value;
  if (editor?.mode === 'create' ? editor.ocr : editor?.sensitive) dismissRecordEditor();
  suspendFloatingPreview();
}
watch([active, compact, settingsOpen, floatingActive], syncFloatingPreview);

watch(
  () => active.value?.id,
  () => {
    void loadDetail();
  },
  { flush: 'sync' },
);
type DeletionPosition = { index: number; id?: string; count: number };
interface RefreshedPage {
  refreshed: Item[];
  more: boolean;
}
function refreshTargetId(
  deletion: DeletionPosition | undefined,
  target?: string,
): string | undefined {
  return resetOnShow ? undefined : (target ?? deletion?.id ?? active.value?.id);
}
async function refreshPages(
  generation: number,
  targetCount: number,
  deletion: DeletionPosition | undefined,
  target?: string,
): Promise<RefreshedPage | undefined> {
  const refreshed: Item[] = [];
  let more = true;
  // 重建已加载范围；选中项移到下一页时继续查找，保留选择。
  while (more) {
    const page = await invoke<Item[]>('list_items', {
      filter: listFilter.value,
      offset: refreshed.length,
      limit: PAGE_SIZE,
    });
    if (generation !== listGeneration) return;
    refreshed.push(...page);
    more = page.length === PAGE_SIZE;
    const id = refreshTargetId(deletion, target);
    if (
      refreshed.length >= targetCount &&
      ((!target && deletion) || !id || refreshed.some((item) => item.id === id))
    )
      break;
  }
  return { refreshed, more };
}
function restoreActiveRecord(refreshed: Item[], id: string | undefined, oldIndex: number): void {
  items.value = [...recordsById(refreshed).values()];
  const found = items.value.findIndex((item) => item.id === id);
  selected.value = found >= 0 ? found : Math.max(0, Math.min(oldIndex, items.value.length - 1));
  if (!items.value.some((item) => item.id === anchorId)) anchorId = active.value?.id;
}
async function refreshExplicitSelection(generation: number): Promise<void> {
  const selection = explicitSelection.value;
  if (!selection?.size) return;
  try {
    const records = await invoke<Item[]>('selected_items', { ids: [...selection.keys()] });
    if (generation !== listGeneration || explicitSelection.value !== selection) return;
    explicitSelection.value = records.length ? recordsById(records) : null;
  } catch (failure) {
    if (generation === listGeneration && explicitSelection.value === selection)
      error.value = '多选记录刷新失败：' + String(failure);
  }
}
function refreshSelectionPosition(
  deletion: DeletionPosition | undefined,
  target?: string,
): {
  resetSelection: boolean;
  id: string | undefined;
  oldIndex: number;
} {
  const resetSelection = resetOnShow && !!settings.value?.select_first_on_show;
  const retainedId = target ?? (deletion ? deletion.id : active.value?.id);
  const id = resetSelection ? undefined : retainedId;
  const oldIndex = resetSelection ? 0 : (deletion?.index ?? selected.value);
  return { resetSelection, id, oldIndex };
}
function applyRefreshedPage(
  result: RefreshedPage,
  deletion: DeletionPosition | undefined,
  target?: string,
): boolean {
  const { refreshed, more } = result;
  const { resetSelection, id, oldIndex } = refreshSelectionPosition(deletion, target);
  resetOnShow = false;
  restoreActiveRecord(refreshed, id, oldIndex);
  if (afterDelete === deletion) afterDelete = undefined;
  nextOffset = refreshed.length;
  hasMore.value = more;
  if (id === active.value?.id) void loadDetail();
  return resetSelection;
}
async function restoreRefreshScroll(generation: number, scrollTop: number): Promise<void> {
  await nextTick();
  if (generation === listGeneration && listRoot.value) listRoot.value.scrollTop = scrollTop;
}
function refreshTargetCount(): number {
  return resetOnShow ? PAGE_SIZE : Math.max(PAGE_SIZE, afterDelete?.count ?? items.value.length);
}
async function load(target?: string) {
  conceal();
  const generation = ++listGeneration,
    targetCount = refreshTargetCount();
  const deletion = afterDelete;
  const scrollTop = listRoot.value?.scrollTop ?? 0;
  pageLoading.value = true;
  pageError.value = '';
  try {
    const [result] = await Promise.all([
      refreshPages(generation, targetCount, deletion, target),
      refreshExplicitSelection(generation),
    ]);
    if (!result || generation !== listGeneration) return;
    const resetSelection = applyRefreshedPage(result, deletion, target);
    await restoreRefreshScroll(generation, resetSelection ? 0 : scrollTop);
  } catch (e) {
    if (generation === listGeneration) {
      pageError.value = '刷新历史失败：' + String(e);
      retryRefresh = true;
    }
  } finally {
    if (generation === listGeneration) {
      pageLoading.value = false;
      await completeListLoad(generation);
    }
  }
}
async function completeListLoad(generation: number): Promise<void> {
  await nextTick();
  if (generation !== listGeneration) return;
  if (keyboardFilterFocus && canRestoreFilterFocus()) focusSelectedRecord();
  keyboardFilterFocus = false;
  checkLoadMore();
}
const fileActionBusy = ref(false);
const fileActionBlocked = computed(
  () =>
    fileActionBusy.value || busy.value || deleting.value || organizing.value || pendingDelete.value,
);
async function runFileAction(action: 'open' | 'reveal', index: number) {
  const id = contextMenu.value?.id ?? active.value?.id;
  if (!id || fileActionBlocked.value) return;
  contextMenu.value = null;
  fileActionBusy.value = true;
  error.value = '';
  try {
    await invoke('file_action', { id, index, action });
  } catch (e) {
    error.value = String(e);
  } finally {
    fileActionBusy.value = false;
  }
}
const canOpenLink = computed(() => !!active.value?.is_link && !active.value.sensitive);
function openLink(): void {
  const id = contextMenu.value?.id ?? active.value?.id;
  if (!id || !canOpenLink.value) return;
  void launchLink({ id });
}
function openRichLink(index: number): void {
  const item = active.value;
  if (!item || item.sensitive) return;
  void launchLink({ id: item.id, index });
}
async function launchLink(args: { id: string; index?: number }): Promise<void> {
  if (fileActionBlocked.value) return;
  contextMenu.value = null;
  fileActionBusy.value = true;
  error.value = '';
  try {
    await invoke('open_link', args);
  } catch (failure) {
    error.value = String(failure);
  } finally {
    fileActionBusy.value = false;
  }
}
const pasteBlocked = computed(
  () => busy.value || deleting.value || organizing.value || pendingDelete.value !== null,
);
async function runPaste(
  command: 'paste_item' | 'paste_transformed' | 'paste_merged' | 'paste_sequence',
  args: Record<string, unknown>,
) {
  busy.value = true;
  error.value = '';
  try {
    await invoke(command, args);
  } catch (e) {
    error.value = String(e);
  } finally {
    busy.value = false;
  }
}
async function paste(plain = false) {
  if (!active.value || pasteBlocked.value) return;
  await runPaste('paste_item', { id: active.value.id, plain });
}
function selectFocusedRecord(target: Element | null): void {
  const row = target?.closest<HTMLElement>('.list .item[data-id]');
  if (row) {
    const index = items.value.findIndex((item) => item.id === row.dataset.id);
    if (index >= 0 && index !== selected.value) {
      resetOnShow = false;
      setActiveIndex(index);
    }
  }
}
function isRecordEnterTarget(event: KeyboardEvent): boolean {
  const target = event.target instanceof Element ? event.target : document.activeElement;
  if (
    target?.closest(
      'button:not(.item), select, a, textarea, input:not([type="search"]), [contenteditable]',
    )
  )
    return false;
  const inSearch = target === searchInput.value;
  const inList = !!target?.closest('.list');
  const noFocus = !target || target === document.body || target === document.documentElement;
  if (!inSearch && !inList && !noFocus) return false;
  return true;
}
function isPinShortcut(event: KeyboardEvent): boolean {
  return (
    event.ctrlKey &&
    !event.altKey &&
    !event.metaKey &&
    !event.shiftKey &&
    event.key.toLowerCase() === 'p'
  );
}
function settingsKeydown(event: KeyboardEvent): void {
  if (isPinShortcut(event)) event.preventDefault();
  if (event.key !== 'Escape') return;
  // 让原生下拉框先撤销临时选择并恢复焦点。
  if (CSS.supports('selector(select:open)') && document.querySelector('select:open')) return;
  event.preventDefault();
  if (!settingsBusy.value) toggleSettings();
}
function isSearchShortcut(event: KeyboardEvent): boolean {
  return !settingsOpen.value && event.ctrlKey && !event.altKey && event.key.toLowerCase() === 'f';
}
function keyboardInputBlocked(event: KeyboardEvent): boolean {
  return event.defaultPrevented || event.isComposing || composing.value || event.keyCode === 229;
}
async function keydown(event: KeyboardEvent): Promise<void> {
  if (recordEditor.value) return;
  if (settingsOpen.value && settingsRecording.value) return;
  if (keyboardInputBlocked(event)) return;
  if (menuInteracting.value) {
    if (event.key === 'Escape') {
      event.preventDefault();
      contextMenu.value = null;
    }
    return;
  }
  if (isSearchShortcut(event)) {
    event.preventDefault();
    void focusSearch();
    return;
  }
  if (settingsOpen.value) {
    settingsKeydown(event);
    return;
  }
  await recordKeydown(event);
}
function handleRecordInput(event: KeyboardEvent): boolean {
  const recordShortcut = isPinShortcut(event);
  const target = event.target instanceof Element ? event.target : document.activeElement;
  const otherInput =
    target !== searchInput.value && !!target?.closest('input, textarea, select, [contenteditable]');
  if (otherInput) return true;
  if (recordShortcut) {
    event.preventDefault();
    if (!event.repeat && !organizing.value && !pendingDelete.value) void changeItems('set_pinned');
    return true;
  }
  return false;
}
async function recordKeydown(event: KeyboardEvent): Promise<void> {
  if (handleRecordInput(event)) return;
  if (organizing.value) return;
  // 保留工具按钮的原生激活；记录按钮的 Enter 属于记录粘贴协议。
  if (event.key === ' ') return;
  if (event.key === 'Enter' && !isSequencePasteShortcut(event) && !isRecordEnterTarget(event))
    return;
  if (pendingDelete.value) {
    if (event.key === 'Escape') {
      event.preventDefault();
      cancelDelete();
    }
    // 确认条按钮仍可通过 Tab / Enter 操作，但不触发列表粘贴。
    return;
  }
  if (deleting.value) {
    event.preventDefault();
    return;
  }
  await dispatchRecordKeydown(event);
}
function visiblePageStep(): number {
  const list = listRoot.value;
  if (!list) return 1;
  const bounds = list.getBoundingClientRect();
  const rows = new Set<number>();
  for (const item of Array.from(list.querySelectorAll<HTMLElement>('.item'))) {
    const rect = item.getBoundingClientRect();
    if (rect.bottom > bounds.top && rect.top < bounds.bottom) rows.add(Math.round(rect.top));
  }
  const columns = getComputedStyle(list).gridTemplateColumns.split(' ').length;
  return Math.max(1, rows.size * columns);
}
async function moveToIndex(index: number, sequence: number, generation: number): Promise<void> {
  while (index >= items.value.length && hasMore.value) {
    if (pageLoading.value) return;
    if (pageError.value) return;
    const previousLength = items.value.length;
    await loadMore();
    if (!navigationIsCurrent(sequence, generation)) return;
    if (pageError.value || previousLength === items.value.length) return;
  }
  if (!navigationIsCurrent(sequence, generation) || !items.value.length) return;
  setActiveIndex(Math.max(0, Math.min(index, items.value.length - 1)));
}
function navigationIsCurrent(sequence: number, generation: number): boolean {
  return generation === listGeneration && sequence === navigationGeneration;
}
async function loadLastRecord(sequence: number, generation: number): Promise<void> {
  if (pageLoading.value) return;
  while (hasMore.value) {
    const previousLength = items.value.length;
    await loadMore();
    if (!navigationIsCurrent(sequence, generation)) return;
    if (pageError.value || previousLength === items.value.length) break;
  }
  if (navigationIsCurrent(sequence, generation) && items.value.length)
    setActiveIndex(items.value.length - 1);
}
async function navigateRecords(event: KeyboardEvent, action: PanelNavigation): Promise<void> {
  event.preventDefault();
  resetOnShow = false;
  contextMenu.value = null;
  const sequence = ++navigationGeneration;
  const generation = listGeneration;
  const current = selected.value;
  const targetByAction: Readonly<Record<PanelNavigation, number | undefined>> = {
    'previous-record': Math.max(0, current - 1),
    'next-record': current + 1,
    'first-record': 0,
    'last-record': undefined,
    'previous-page': Math.max(0, current - visiblePageStep()),
    'next-page': current + visiblePageStep(),
    'previous-kind': undefined,
    'next-kind': undefined,
    'previous-group': undefined,
    'next-group': undefined,
  };
  if (action === 'last-record') await loadLastRecord(sequence, generation);
  else await moveToIndex(targetByAction[action] ?? current, sequence, generation);
  if (navigationIsCurrent(sequence, generation))
    void nextTick(() => {
      if (navigationIsCurrent(sequence, generation)) focusSelectedRecord();
    });
}
function canRestoreFilterFocus(): boolean {
  if (settingsOpen.value || organizing.value || menuInteracting.value) return false;
  const focused = document.activeElement;
  return focused === document.body || !!focused?.closest('.list, .empty');
}
function focusSelectedRecord(): void {
  const row = recordElement(active.value?.id);
  row?.scrollIntoView({ block: 'nearest' });
  (row ?? emptyState.value)?.focus({ preventScroll: true });
}
function navigationTarget(event: KeyboardEvent, action: PanelNavigation): boolean {
  const target = event.target instanceof Element ? event.target : document.activeElement;
  if (target === searchInput.value) return searchNavigation(action, query.value.length > 0);
  if (!target || target === document.body || target === document.documentElement) return true;
  if (target.closest('.list, .empty')) return true;
  if (target.closest('.kind-filters button, .group-sidebar button[aria-pressed]')) return true;
  return false;
}
function searchNavigation(action: PanelNavigation, hasQuery: boolean): boolean {
  return (
    action === 'previous-record' ||
    action === 'next-record' ||
    action.endsWith('group') ||
    (action.endsWith('kind') && !hasQuery)
  );
}
function changeKeyboardFilter(event: KeyboardEvent, action: PanelNavigation): void {
  const target = event.target instanceof Element ? event.target : document.activeElement;
  const direction = action.startsWith('previous') ? -1 : 1;
  if (action.endsWith('kind')) {
    kind.value = cycleFilter(
      kinds.map((option) => option.value),
      kind.value,
      direction,
    );
  } else {
    const views: HistoryView[] = ['all', 'ungrouped', ...groups.value.map((group) => group.id)];
    selectView(cycleFilter(views, view.value, direction));
  }
  const controls = target?.closest('.kind-filters, .group-sidebar');
  keyboardFilterFocus = target !== searchInput.value && !controls;
  if (controls)
    void nextTick(() =>
      controls.querySelector<HTMLElement>('button[aria-pressed="true"]')?.focus(),
    );
}
function navigatePanel(event: KeyboardEvent): boolean {
  if (
    ![
      'ArrowUp',
      'ArrowDown',
      'ArrowLeft',
      'ArrowRight',
      'Home',
      'End',
      'PageUp',
      'PageDown',
    ].includes(event.key)
  )
    return false;
  const action = panelNavigation(event);
  if (!action || busy.value || !navigationTarget(event, action)) return true;
  event.preventDefault();
  if (action.endsWith('record') || action.endsWith('page')) {
    void navigateRecords(event, action);
    return true;
  }
  changeKeyboardFilter(event, action);
  return true;
}
function pasteFromKeyboard(event: KeyboardEvent): void {
  if (contextMenu.value) return;
  event.preventDefault();
  if (isSequencePasteShortcut(event)) {
    if (!event.repeat) void pasteSequence();
    return;
  }
  selectFocusedRecord(event.target instanceof Element ? event.target : document.activeElement);
  void paste(event.shiftKey);
}
function escapeRecords(event: KeyboardEvent): void {
  event.preventDefault();
  if (query.value.length) {
    query.value = '';
    void focusSearch();
    return;
  }
  conceal();
  void invoke('hide_main');
}
const recordKeyActions: Readonly<Record<string, (event: KeyboardEvent) => void | Promise<void>>> = {
  Enter: pasteFromKeyboard,
  Escape: escapeRecords,
};
async function dispatchRecordKeydown(event: KeyboardEvent): Promise<void> {
  if (navigatePanel(event)) return;
  await dispatchRecordAction(event);
}
async function dispatchRecordAction(event: KeyboardEvent): Promise<void> {
  const inSearch = event.target === searchInput.value;
  if (event.key === 'Escape' && contextMenu.value) {
    event.preventDefault();
    contextMenu.value = null;
    return;
  }
  // 搜索框非空时保留原生 Delete，光标在末尾也不会误删历史。
  if (event.key === 'Delete') {
    if (inSearch && query.value.length) return;
    event.preventDefault();
    requestDelete();
    return;
  }
  if (event.ctrlKey && event.key.toLowerCase() === 'a') {
    if (inSearch) return;
    event.preventDefault();
    explicitSelection.value = recordsById(items.value);
    contextMenu.value = null;
    return;
  }
  await recordKeyActions[event.key]?.(event);
}

function mainShown() {
  focusMain();
  void focusSearch();
  resetOnShow = !!settings.value?.select_first_on_show;
  if (resetOnShow) {
    selectOnly(0);
    if (listRoot.value) listRoot.value.scrollTop = 0;
    // 重新读取当前筛选的首屏，包含隐藏期间新增/重新排序的记录。
    void load();
  } else if (items.value.some((i) => i.kind === 'files')) historyChanged();
}
// 此入口按顺序注册窗口事件并初始化状态；保留统一生命周期编排。
// eslint-disable-next-line max-lines-per-function
onMounted(async () => {
  try {
    stops.push(await listen('main-shown', mainShown));
    stops.push(await listen('main-hidden', hiddenMain));
    stops.push(
      await listen('main-deactivated', () => {
        blurMain();
        suspendFloatingPreview();
      }),
    );
    stops.push(await listen('main-activated', focusMain));
    stops.push(
      await listen('open-settings', () => {
        if (recordEditor.value) return;
        conceal();
        settingsOpen.value = true;
        contextMenu.value = null;
        pendingDelete.value = null;
      }),
    );
    stops.push(
      await listen('file-status-changed', () => {
        historyChanged();
      }),
    );
    stops.push(
      await listen('history-changed', () => {
        historyChanged();
      }),
    );
    stops.push(
      await listen<string>('operation-error', ({ payload }) => {
        error.value = payload;
      }),
    );
    stops.push(
      await listen<Settings>('settings-changed', ({ payload }) => {
        settings.value = payload;
      }),
    );
    stops.push(
      await listen<string>('startup-error', ({ payload }) => {
        startupError.value = payload;
      }),
    );
    const [initialSettings, options] = await Promise.all([
      invoke<Settings>('get_settings'),
      invoke<SettingOptions>('get_setting_options'),
    ]);
    // 初始化等待期间可能已收到保存事件，不能用旧快照覆盖新设置。
    settings.value ??= initialSettings;
    settingOptions.value = options;
    startupError.value = (await invoke<string | null>('startup_error')) ?? '';
    await loadGroups();
    await load();
    error.value = (await invoke<string | null>('last_error')) ?? '';
    await invoke('frontend_ready');
    await focusSearch();
  } catch (e) {
    error.value = '初始化失败：' + String(e);
  }
  fileTimer = setInterval(() => {
    if (!document.hidden && !settingsOpen.value && items.value.some((i) => i.kind === 'files'))
      historyChanged();
  }, 30_000);
  window.addEventListener('keydown', keydown);
  window.addEventListener('focus', focusMain);
  window.addEventListener('blur', blurMain);
  document.addEventListener('visibilitychange', visibilityChanged);
  window.addEventListener('resize', checkLoadMore);
  window.addEventListener('resize', schedulePreviewGeometry);
});
onUnmounted(() => {
  cancelPreviewGeometry();
  window.removeEventListener('resize', schedulePreviewGeometry);
  suspendFloatingPreview();
  clearInterval(fileTimer);
  conceal();
  window.removeEventListener('blur', blurMain);
  document.removeEventListener('visibilitychange', visibilityChanged);
  clearTimeout(searchTimer);
  stops.forEach((stop) => stop());
  window.removeEventListener('keydown', keydown);
  window.removeEventListener('focus', focusMain);
  window.removeEventListener('resize', checkLoadMore);
  listGeneration++;
  invalidateDetail();
  groupGeneration++;
});
</script>

<template>
  <main
    :class="[
      'app',
      'main-window',
      { compact, 'cards-layout': layout === 'cards', 'settings-open': settingsOpen },
    ]"
    :data-custom-background="hasBackground || undefined"
    :style="backgroundStyles"
  >
    <header data-tauri-drag-region>
      <button
        v-if="fluent && settingsOpen"
        type="button"
        class="settings-back settings-title-back"
        aria-label="设置，返回列表"
        title="返回列表"
        :disabled="settingsBusy || deleting || busy || organizing"
        @click="toggleSettings"
        ><UiIcon name="back" /> 设置</button
      >
      <div v-else class="brand" data-tauri-drag-region
        ><span class="brand-mark"><img :src="brandIcon" alt="" /></span
        ><div
          ><h1>{{ brandName }}</h1
          ><p>你的内容，随时可用 · {{ mainLabel }}</p></div
        ></div
      >
      <button
        type="button"
        class="compact-toggle icon-button"
        :aria-label="compact ? '展开视图' : '紧凑模式'"
        :title="compact ? '展开视图' : '紧凑模式'"
        :aria-pressed="compact"
        :disabled="
          appearanceBusy || settingsOpen || organizing || deleting || busy || !!pendingDelete
        "
        @click="toggleCompact"
        ><UiIcon :name="compact ? 'expand' : 'compact'" /><span class="sr-only">{{
          compact ? '展开视图' : '紧凑模式'
        }}</span></button
      >
      <div class="window-controls" aria-label="窗口操作">
        <button type="button" aria-label="最小化" title="最小化" @click="windowAction('minimize')"
          >−</button
        >
        <button
          type="button"
          aria-label="最大化或还原"
          title="最大化或还原"
          @click="windowAction('toggleMaximize')"
          >□</button
        >
        <button
          type="button"
          aria-label="隐藏到托盘"
          title="隐藏到托盘"
          @click="windowAction('close')"
          >×</button
        >
      </div>
    </header>
    <div class="app-body">
      <GroupSidebar
        v-if="!settingsOpen"
        v-show="!compact"
        :groups="groups"
        :fluent="fluent"
        :view="view"
        :disabled="deleting || mutationBusy || busy || !!pendingDelete"
        @select="selectView"
        @changed="groupsChanged"
        @interacting="
          groupInteracting = $event;
          contextMenu = null;
        "
        @menu-open="
          groupMenuOpen = $event;
          if ($event) contextMenu = null;
        "
      >
        <button
          v-if="!compact"
          type="button"
          class="settings-toggle"
          aria-label="设置"
          :aria-description="updateHint"
          :title="updateHint"
          :disabled="settingsBusy || deleting || busy || organizing || !!pendingDelete"
          @click="toggleSettings"
          ><UiIcon name="settings" />
          <span class="settings-toggle-label"
            >设置<UiIcon v-if="updateHint" name="update" class="settings-update-badge"
          /></span>
        </button>
      </GroupSidebar>
      <section class="main-content">
        <div v-if="!settingsOpen" class="search-tools">
          <div class="record-search-bar">
            <div class="searchbox"
              ><UiIcon name="search" /><input
                ref="searchInput"
                v-model="query"
                type="search"
                aria-label="搜索历史"
                placeholder="搜索文本、文件、备注或拼音…"
                title="Ctrl+F 搜索；↑/↓进入记录；列表中←/→切类型，Ctrl+↑/↓切分组"
                autocomplete="off"
                :readonly="mutationBusy"
                :disabled="deleting || groupInteracting || !!pendingDelete"
                @compositionstart="compositionStart"
                @compositionend="compositionEnd"
              /><kbd>Ctrl+F</kbd></div
            >
            <button
              type="button"
              class="record-new"
              :disabled="editorUnavailable"
              @click="newRecord"
              ><UiIcon name="plus" />新建记录</button
            >
          </div>
          <label
            v-if="compact"
            class="compact-groups"
            :style="groupColorStyle(typeof view === 'number' ? view : null)"
            >分组<select
              aria-label="分组筛选"
              title="列表或搜索中按 Ctrl+↑/↓ 切换分组；此下拉框保持原生键盘操作"
              :value="view"
              :disabled="deleting || organizing || !!pendingDelete"
              @change="selectCompactView"
              ><option value="all">全部分组</option
              ><option value="ungrouped">未分组</option
              ><option v-for="group in groups" :key="group.id" :value="group.id">{{
                group.name
              }}</option></select
            ></label
          >
          <div class="filter-row"
            ><span class="filter-label">类型</span
            ><div class="kind-filters" role="group" aria-label="类型筛选">
              <button
                v-for="option in kinds"
                :key="option.label"
                type="button"
                :aria-pressed="kind === option.value"
                :title="`${option.label}（←/→ 切换类型）`"
                :disabled="deleting || organizing || !!pendingDelete"
                @click="kind = option.value"
                >{{
                  compact && !fluent && option.value === null ? '全部类型' : option.label
                }}</button
              > </div
            ><span class="count">已加载 {{ items.length }} 条</span></div
          >
          <p v-if="hiddenSelectionCount" class="selection-count" role="status"
            >已选 {{ selectedIds.size }} 条，其中 {{ hiddenSelectionCount }} 条未显示</p
          >
        </div>

        <div v-if="!settingsOpen && groupError" class="error" role="alert"
          >{{ groupError }} <button type="button" @click="loadGroups">重试分组</button></div
        >
        <div v-if="startupError" class="error" role="alert">{{ startupError }}</div>
        <SettingsView
          v-if="settingsOpen"
          :fluent="fluent"
          :backgrounds="backgrounds"
          :background-layout="backgroundLayout"
          :background-loading="backgroundLoading"
          :updates="updates"
          @background-changed="setBackground"
          @saved="settings = $event"
          @busy="settingsBusy = $event"
          @recording="settingsRecording = $event"
          @cancel="toggleSettings"
        />
        <div v-if="error" class="error" role="alert">{{ error }}</div>
        <div v-if="!settingsOpen && pageError" class="error" role="alert"
          >{{ pageError }} <button type="button" @click="retryPage">重试</button></div
        >
        <div
          v-if="!settingsOpen && pendingDelete"
          ref="deleteConfirmation"
          class="delete-confirm"
          role="alertdialog"
          aria-label="确认删除"
          aria-describedby="delete-description"
        >
          <span id="delete-description"
            >将删除 {{ pendingDelete.length }} 条，其中
            {{ protectedDeleteCount }} 条受清理保护</span
          >
          <template
            v-for="action in fluent ? ['cancel', 'confirm'] : ['confirm', 'cancel']"
            :key="action"
          >
            <button
              v-if="action === 'cancel'"
              class="cancel-delete"
              type="button"
              @click="cancelDelete"
              >取消</button
            ><button v-else class="confirm-delete" type="button" @click="confirmDelete"
              >确认</button
            >
          </template>
        </div>
        <ContextMenu
          v-if="!settingsOpen && contextMenu"
          :fluent="fluent"
          :key="contextMenu.id + ':' + contextMenu.x + ':' + contextMenu.y"
          :x="contextMenu.x"
          :y="contextMenu.y"
          :groups="groups"
          :all-pinned="allPinned"
          :all-sensitive="allSensitive"
          :all-sensitive-kept="selectedItems.every((item) => item.sensitive && !item.expires_at)"
          :files="active?.kind === 'files' && !active.sensitive ? active.files : undefined"
          :can-open-link="canOpenLink && selectedIds.size === 1"
          :can-edit-text="canEditRecord"
          :can-transform="canTransformRecord"
          :can-recognize="canRecognize"
          @recognize="recognizeImage"
          :can-edit-note="singleRecord"
          :has-note="!!recordNote"
          :link-busy="!!fileActionBlocked"
          :selected-count="selectedIds.size"
          :merge-blocked-count="mergeBlockedCount"
          :merge-separator="settings?.merge_paste_separator"
          @open-link="openLink"
          @edit-text="editRecord('text')"
          @edit-note="editRecord('note')"
          @open-file="runFileAction('open', $event)"
          @reveal-file="runFileAction('reveal', $event)"
          @sensitive="changeItems('set_sensitive')"
          @keep-sensitive="changeItems('keep_sensitive')"
          @pin="changeItems('set_pinned')"
          @move="changeItems('move_to_group', $event)"
          @delete="requestDelete"
          @paste="contextPaste"
          @transform-paste="contextTransformPaste"
          @merge-paste="contextMergePaste"
          @paste-sequence="pasteSequence"
          @close="contextMenu = null"
        />
        <section v-if="!settingsOpen && !items.length" ref="emptyState" tabindex="-1" class="empty">
          <LoadingStatus v-if="pageLoading" label="正在搜索…" />
          <template v-else
            ><span>▤</span><h2>{{ filtered ? '没有匹配的记录' : '从一次复制开始' }}</h2
            ><p>{{
              filtered ? '试试其他关键词或类型。' : '复制文本、图片或文件后，会显示在这里。'
            }}</p
            ><p v-if="!filtered">{{ quickKey?.label }} 打开快速面板</p></template
          ></section
        >
        <div v-else-if="!settingsOpen" class="workspace">
          <div class="history-pane">
            <header v-if="fluent" class="history-list-heading">
              <h2>{{ filtered ? '筛选结果' : '最近复制' }}</h2>
              <span>已加载 {{ items.length }} 条</span>
            </header>
            <HistoryList
              ref="historyList"
              :items="items"
              :groups="groups"
              :selected="selected"
              :selected-ids="selectedIds"
              :quick="false"
              :fluent="fluent"
              :filtered="filtered"
              :loading="pageLoading"
              :has-more="hasMore"
              :disabled="deleting || organizing || !!pendingDelete"
              @choose="choose"
              @context="openContext"
              @paste="paste(false)"
              @scroll="
                contextMenu = null;
                checkLoadMore();
                schedulePreviewGeometry();
              "
              @thumbnail-loaded="invoke('thumbnail_loaded').catch(() => {})"
            />
          </div>
          <aside v-if="active && !compact" class="detail" aria-label="选中项预览">
            <div ref="detailRoot" class="detail-scroll" :key="active.id">
              <div v-if="active.sensitive" class="sensitive-actions"
                ><span>敏感内容</span
                ><button
                  v-if="!revealed"
                  type="button"
                  :disabled="detailLoading"
                  @click="revealDetail"
                  >显示原文</button
                ><button v-else type="button" @click="loadDetail">隐藏原文</button></div
              >
              <DetailCard
                class="preview-content"
                :title="previewTitle(active, detail?.rich)"
                icon="eye"
              >
                <template #actions>
                  <div class="record-preview-actions">
                    <button
                      v-if="canRecognize"
                      type="button"
                      class="icon-button"
                      aria-label="识别图片文字"
                      title="识别图片文字"
                      :disabled="editorUnavailable"
                      @click="recognizeImage"
                      ><UiIcon name="ocr"
                    /></button>
                    <button
                      v-if="canEditRecord"
                      type="button"
                      class="icon-button"
                      aria-label="编辑文本"
                      title="编辑文本"
                      :disabled="editorUnavailable"
                      @click="editRecord('text')"
                      ><UiIcon name="edit"
                    /></button>
                    <button
                      v-if="singleRecord && !recordNote"
                      type="button"
                      class="icon-button"
                      aria-label="添加备注"
                      title="添加备注"
                      :disabled="editorUnavailable"
                      @click="editRecord('note')"
                      ><UiIcon name="note"
                    /></button>
                    <button
                      type="button"
                      class="preview-refresh icon-button"
                      aria-label="刷新状态"
                      title="刷新状态"
                      :disabled="detailLoading"
                      @click="loadDetail"
                      ><UiIcon name="refresh" /><span class="sr-only">刷新状态</span></button
                    >
                  </div>
                </template>
                <div
                  v-if="active.sensitive && (active.kind === 'image' || imageSource)"
                  class="sensitive-image"
                >
                  <PreviewImage
                    v-if="imageSource"
                    :source="imageSource"
                    large
                    @loaded="invoke('preview_loaded').catch(() => {})"
                  />
                  <p v-else-if="!detailLoading && !detailError" class="detail-note"
                    >记录没有可用的图片预览</p
                  >
                  <p class="detail-note">{{
                    revealed ? '正在显示原图' : '图片已用马赛克遮挡，点击“显示原文”查看原图。'
                  }}</p>
                </div>
                <FileAnimationPreview
                  v-else-if="animationVisible && canPreviewFileAnimation(active)"
                  :key="active.id"
                  :record-id="active.id"
                  :hash="active.preview || active.thumbnail"
                  :placeholder="active.placeholder"
                  @loaded="invoke('preview_loaded').catch(() => {})"
                />
                <PreviewImage
                  v-else-if="
                    active.kind === 'image' ||
                    active.thumbnail ||
                    active.preview ||
                    active.placeholder
                  "
                  :hash="active.preview || active.thumbnail"
                  :placeholder="active.placeholder"
                  large
                  @loaded="invoke('preview_loaded').catch(() => {})"
                />
                <p
                  v-if="
                    !active.sensitive &&
                    active.kind === 'image' &&
                    !active.preview &&
                    active.thumbnail
                  "
                  class="detail-note"
                  >旧记录：显示缩略图</p
                >
                <LoadingStatus
                  v-if="detailLoading && !(active.kind === 'files' && active.placeholder)"
                  :label="previewLoadingLabel(active)"
                />
                <p v-else-if="detailError" class="error" role="alert">{{ detailError }}</p>
                <template v-else-if="detail">
                  <template v-if="active.kind === 'text' || active.kind === 'rich'">
                    <RichPreview
                      v-if="detail.rich"
                      :content="detail.rich"
                      :interactive="!active.sensitive"
                      @open-link="openRichLink"
                    />
                    <template v-else>
                      <p v-if="detail.truncated" class="detail-note">仅显示前 20000 个字符</p>
                      <pre class="text-detail">{{ detail.text || '此记录没有纯文本内容' }}</pre>
                    </template>
                  </template>
                  <p
                    v-else-if="
                      active.kind === 'files' &&
                      !active.thumbnail &&
                      !active.preview &&
                      !active.placeholder
                    "
                    class="detail-note"
                    >此记录没有可显示的缩略图。</p
                  >
                </template>
              </DetailCard>
              <RecordNoteCard
                v-if="recordNote"
                :note="recordNote"
                :editable="singleRecord && !editorUnavailable"
                @edit="editRecord('note')"
              />
              <FileSourceCard
                v-if="active.kind === 'files' && detail"
                :files="detail.files"
                :read-only="active.sensitive"
                :blocked="!!fileActionBlocked || detailLoading"
                @open="runFileAction('open', $event)"
                @reveal="runFileAction('reveal', $event)"
              />
            </div>
            <div class="detail-bottom">
              <div class="detail-origin"
                ><span v-if="active.source_exe" class="source-name" :title="active.source_exe"
                  >来源：{{ active.source_exe }}</span
                ><span
                  v-if="active.group_id != null"
                  class="detail-group group-badge"
                  :style="groupColorStyle(active.group_id)"
                  >分组：{{ groups.find((g) => g.id === active.group_id)?.name || '分组' }}</span
                ></div
              >
              <div class="detail-actions">
                <button
                  class="paste-primary"
                  :disabled="busy || deleting || organizing || !!pendingDelete"
                  @click="paste(false)"
                  >粘贴此条记录</button
                >
                <div v-if="canOpenLink" class="link-actions preview-secondary">
                  <button
                    type="button"
                    title="用默认浏览器打开"
                    aria-label="用默认浏览器打开"
                    :disabled="!!fileActionBlocked"
                    @click="openLink"
                    >打开链接</button
                  >
                </div>
              </div>
            </div>
          </aside>
        </div>
      </section>
    </div>
    <footer v-if="!settingsOpen" class="main-statusbar">
      <button
        v-if="compact"
        type="button"
        class="settings-toggle"
        aria-label="设置"
        :aria-description="updateHint"
        :title="updateHint"
        :disabled="settingsBusy || deleting || busy || organizing || !!pendingDelete"
        @click="toggleSettings"
        ><UiIcon name="settings" />
        <span class="settings-toggle-label"
          >设置<UiIcon v-if="updateHint" name="update" class="settings-update-badge"
        /></span>
      </button>
      <span v-else>本地加密保存</span>
      <span
        class="keyboard-hint"
        :title="
          '↑↓ 选择记录；←→ 切换类型；Ctrl+↑↓ 切换分组；Enter 粘贴' +
          (compact ? '' : '；Shift+Enter 粘贴纯文本；Ctrl+Enter 依次粘贴')
        "
        >↑↓ 选择 · ←→ 类型 · Ctrl+↑↓ 分组 · Enter 粘贴<span v-if="!compact">
          <span> · Shift+Enter 粘贴纯文本</span><span> · Ctrl+Enter 依次粘贴</span></span
        ></span
      >
      <button
        v-if="compact"
        :disabled="!active || busy || deleting || organizing || !!pendingDelete"
        @click="paste(false)"
        >粘贴选中项 ↵</button
      >
    </footer>
    <RecordEditorDialog
      v-if="recordEditor"
      :target="recordEditor"
      @private="markEditorPrivate"
      @cancel="dismissRecordEditor"
      @saved="editorSaved"
      @locate="editorLocate"
    />
  </main>
</template>
