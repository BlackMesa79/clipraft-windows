import type { Item } from './history';

export interface OcrSource {
  id: string;
  sensitive: boolean;
}
export type EditorTarget =
  { mode: 'create'; ocr?: OcrSource } | { mode: 'text' | 'note'; id: string; sensitive: boolean };

export type RecordSaveResult =
  | { status: 'saved'; id: string; warning?: string }
  | { status: 'unchanged'; id: string }
  | { status: 'duplicate'; id: string };

const TEXT_FORMATS = new Set(['CF_UNICODETEXT', 'HTML Format', 'Rich Text Format']);

export function offersTextEditor(item: Item | undefined): boolean {
  return (
    item?.kind === 'text' &&
    item.formats.includes('CF_UNICODETEXT') &&
    item.formats.every((format) => TEXT_FORMATS.has(format))
  );
}
