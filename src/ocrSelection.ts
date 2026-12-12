export interface Recognition {
  language: string;
  languages: { tag: string; name: string }[];
  text: string;
  preview: string;
  rows: { text: string; bounds: [number, number, number, number] }[];
}

export type TextRange = { start: number; end: number };
export interface OcrLine extends TextRange {
  left: number;
  top: number;
  width: number;
  height: number;
  stops: number[];
}

// 识别引擎给出行框。用字符的显示宽度估算行内位置，索引沿用 textarea 的 UTF-16 偏移。
export function linesFor(result: Recognition): OcrLine[] {
  const context = document.createElement('canvas').getContext('2d')!;
  context.font = '24px "Microsoft YaHei", sans-serif';
  const segments = new Intl.Segmenter(undefined, { granularity: 'grapheme' });
  let start = 0;
  return result.rows.map(({ text, bounds: [left, top, right, bottom] }) => {
    const stops = [0];
    let width = 0;
    for (const { segment } of segments.segment(text)) {
      for (let i = 1; i < segment.length; i++) stops.push(width);
      width += context.measureText(segment).width;
      stops.push(width);
    }
    const line = {
      start,
      end: start + text.length,
      left,
      top,
      width: right - left,
      height: bottom - top,
      stops: stops.map((x) => x / (width || 1)),
    };
    start = line.end + 1;
    return line;
  });
}

export function character(line: OcrLine, x: number): TextRange {
  const ratio = Math.max(0, (x - line.left) / line.width);
  let end = 1;
  while (end < line.stops.length - 1 && line.stops[end] <= ratio) end++;
  let start = end - 1;
  while (start > 0 && line.stops[start] === line.stops[start - 1]) start--;
  return { start: line.start + start, end: line.start + end };
}

// 用相同排版测量软换行后的选区位置，避免按行数估算时偏移。
export function revealText(input: HTMLTextAreaElement, offset: number): void {
  if (input.scrollHeight <= input.clientHeight) return;
  const mirror = input.cloneNode(false) as HTMLTextAreaElement;
  mirror.removeAttribute('id');
  Object.assign(mirror.style, {
    position: 'absolute',
    visibility: 'hidden',
    width: input.clientWidth + 'px',
    height: '0px',
    overflow: 'hidden',
    border: 'none',
  });
  mirror.value = input.value.slice(0, offset);
  input.after(mirror);
  const bottom = mirror.scrollHeight;
  mirror.remove();
  const line = parseFloat(getComputedStyle(input).lineHeight);
  if (bottom > input.scrollTop + input.clientHeight || bottom - 2 * line < input.scrollTop)
    input.scrollTop = Math.max(0, bottom - input.clientHeight / 2);
}

export function linkedHighlight(line: OcrLine, selection: TextRange) {
  const start = Math.max(selection.start, line.start);
  const end = Math.min(selection.end, line.end);
  if (end <= start) return;
  const left = line.stops[start - line.start];
  return { left: left * 100 + '%', width: (line.stops[end - line.start] - left) * 100 + '%' };
}
