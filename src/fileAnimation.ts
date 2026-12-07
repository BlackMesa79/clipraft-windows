import type { Item } from './history';

export function canPreviewFileAnimation(item: Item): boolean {
  return (
    item.kind === 'files' &&
    !item.sensitive &&
    item.files.length === 1 &&
    item.file_status !== 'missing'
  );
}

export function animationUrl(bytes: ArrayBuffer | number[]): string {
  // Tauri 的 Windows IPC 走二进制响应，兼容消息通道回退返回的字节数组。
  const payload = Array.isArray(bytes) ? Uint8Array.from(bytes).buffer : bytes;
  const signature = new Uint8Array(payload, 0, 1)[0];
  const type = signature === 0x47 ? 'image/gif' : 'image/webp';
  return URL.createObjectURL(new Blob([payload], { type }));
}
