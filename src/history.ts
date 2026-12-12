import type { RichPreview } from './richPreview';

export interface Group {
  id: number;
  name: string;
  sort: number;
  count: number;
}
export type HistoryView = 'all' | 'ungrouped' | number;
export type TextTransform = 'uppercase' | 'lowercase' | 'trim' | 'remove_newlines';
export interface Item {
  ocr_file?: boolean;
  is_link?: boolean;
  created?: number;
  used_at?: number;
  file_status?: string | null;
  sensitive?: boolean;
  expires_at?: number | null;
  source_exe?: string | null;
  source_title?: string | null;
  pinned: boolean;
  favorite: boolean;
  group_id: number | null;
  id: string;
  kind: string;
  summary: string;
  formats: string[];
  thumbnail: string | null;
  preview?: string | null;
  placeholder: string | null;
  files: string[];
}
export const kindLabel = (item: Pick<Item, 'kind'>) =>
  ({ text: '文本', image: '图片', files: '文件', rich: '富文本' })[item.kind] ?? '内容';
export function previewLoadingLabel(item: Item): string {
  if (item.sensitive) return '正在读取详情…';
  if (item.formats.includes('HTML Format')) return '正在加载图文内容…';
  if (item.formats.includes('Rich Text Format')) return '正在加载富文本…';
  return '正在读取详情…';
}

export function previewTitle(item: Pick<Item, 'kind' | 'is_link'>, rich?: RichPreview): string {
  if (rich) return rich.blocks.some((block) => block.kind === 'image') ? '图文预览' : '富文本预览';
  if (item.is_link) return '链接预览';
  return kindLabel(item) + '预览';
}
export const filename = (p: string) => p.split(/[\\/]/).pop() ?? p;

export type HistoryKind = 'text' | 'image' | 'files' | 'link';
export interface HistoryFilter {
  query?: string;
  kind?: HistoryKind | null;
  group_id?: number;
}
