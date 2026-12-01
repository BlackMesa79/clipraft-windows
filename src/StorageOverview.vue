<script setup lang="ts">
import { computed, onMounted, ref } from 'vue';
import { invoke } from '@tauri-apps/api/core';
import { kindLabel } from './history';
import UiIcon from './UiIcon.vue';

interface KindUsage {
  kind: string;
  count: number;
  bytes: number;
}

interface Overview {
  kinds: KindUsage[];
  directory_bytes: number;
}

const overview = ref<Overview>();
const loading = ref(false);
const error = ref('');
const total = computed(() =>
  (overview.value?.kinds ?? []).reduce(
    (sum, row) => ({ count: sum.count + row.count, bytes: sum.bytes + row.bytes }),
    { count: 0, bytes: 0 },
  ),
);

const number = new Intl.NumberFormat('zh-CN');
const size = new Intl.NumberFormat('zh-CN', { maximumFractionDigits: 2 });
const kibibyte = 1024;
function formatSize(bytes: number): string {
  const units = ['B', 'KiB', 'MiB', 'GiB', 'TiB'];
  const unit = Math.min(
    units.length - 1,
    Math.floor(Math.log(Math.max(1, bytes)) / Math.log(kibibyte)),
  );
  return `${size.format(bytes / kibibyte ** unit)} ${units[unit]}`;
}

async function refresh(): Promise<void> {
  if (loading.value) return;
  loading.value = true;
  error.value = '';
  try {
    overview.value = await invoke<Overview>('storage_overview');
  } catch (reason) {
    error.value = '存储占用读取失败：' + String(reason);
  } finally {
    loading.value = false;
  }
}

onMounted(refresh);
</script>

<template>
  <section class="storage-overview" aria-label="存储占用" :aria-busy="loading">
    <h3>存储占用</h3>
    <button class="overview-refresh" type="button" :disabled="loading" @click="refresh"
      >刷新统计</button
    >
    <p v-if="loading" class="detail-note" role="status">正在统计存储占用…</p>
    <p v-if="error" class="error" role="alert">{{ error }}</p>
    <template v-if="overview">
      <div class="directory-usage">
        <dl>
          <dt>数据目录文件大小</dt>
          <dd>{{ formatSize(overview.directory_bytes) }}</dd>
        </dl>
        <p class="detail-note">包含数据库、图片、预览等目录内文件。</p>
      </div>
      <table>
        <caption>记录明细</caption>
        <thead>
          <tr
            ><th scope="col">记录类型</th><th scope="col">条数</th
            ><th scope="col">压缩前大小</th></tr
          >
        </thead>
        <tbody>
          <tr v-for="row in overview.kinds" :key="row.kind">
            <th scope="row"><UiIcon :name="row.kind" />{{ kindLabel(row) }}</th>
            <td>{{ number.format(row.count) }}</td>
            <td>{{ formatSize(row.bytes) }}</td>
          </tr>
        </tbody>
        <tfoot>
          <tr>
            <th scope="row">合计</th>
            <td>{{ number.format(total.count) }}</td>
            <td>{{ formatSize(total.bytes) }}</td>
          </tr>
        </tfoot>
      </table>
      <p class="detail-note"
        >每条记录可含多种剪贴板格式，表中按压缩前的大小累计。实际保存时可能压缩内容或共用相同数据。文件记录按路径及附带格式计算。</p
      >
    </template>
  </section>
</template>

<style scoped>
.storage-overview {
  display: grid;
  grid-template-columns: minmax(0, 1fr) auto;
  align-items: center;
  gap: 10px 12px;
}
.storage-overview > :not(h3, .overview-refresh) {
  grid-column: 1 / -1;
}
h3 {
  margin: 0;
  font-size: var(--font-section-size);
}
.directory-usage {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 6px 20px;
  padding: 9px 10px;
  border: 1px solid var(--line);
  border-radius: var(--radius-control);
  background: var(--surface);
}
.directory-usage :is(dl, dd, p),
.storage-overview > p {
  margin: 0;
}
.directory-usage dl {
  display: flex;
  flex-wrap: wrap;
  align-items: baseline;
  gap: 2px 10px;
}
dt {
  color: var(--muted);
  font-size: var(--font-caption-size);
}
dd {
  font-size: var(--font-heading-size);
  font-weight: 600;
  font-variant-numeric: tabular-nums;
}
table {
  width: 100%;
  border-spacing: 0;
  overflow: hidden;
  border: 1px solid var(--line);
  border-radius: var(--radius-control);
  background: var(--surface);
}
caption {
  padding-bottom: 8px;
  text-align: left;
  font-weight: 600;
}
th,
td {
  padding: 7px 12px;
  border-bottom: 1px solid var(--line);
  text-align: right;
}
th:first-child {
  text-align: left;
}
tbody th {
  font-weight: 400;
}
tbody tr:nth-child(even) {
  background: color-mix(in srgb, var(--line) 20%, var(--surface));
}
tbody .ui-icon {
  width: 14px;
  height: 14px;
  margin-inline-end: 6px;
  color: var(--muted);
}
td {
  font-variant-numeric: tabular-nums;
}
thead {
  background: var(--fluent-base, var(--bg));
  color: var(--muted);
  font-size: var(--font-note-size);
}
thead th {
  font-weight: 600;
}
thead th:nth-child(2) {
  width: 22%;
}
thead th:last-child {
  width: 33%;
}
tfoot {
  background: var(--select);
  font-weight: 600;
}
tfoot :is(th, td) {
  border-bottom: 0;
}
</style>
