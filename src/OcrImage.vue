<script setup lang="ts">
import { computed, ref, watch } from 'vue';
import {
  character,
  linesFor,
  linkedHighlight,
  type Recognition,
  type OcrLine,
  type TextRange,
} from './ocrSelection';

const props = defineProps<{ result: Recognition; selection: TextRange; dirty: boolean }>();
const emit = defineEmits<{ select: [range: TextRange] }>();
const canvas = ref<HTMLElement>();
const viewport = ref<HTMLElement>();
const zoom = ref(100);
const lines = computed(() => linesFor(props.result));
let drag: { line: OcrLine; anchor: TextRange; x: number; y: number; moved: boolean } | undefined;

function position(event: PointerEvent) {
  const rect = canvas.value!.getBoundingClientRect();
  return {
    x: (event.clientX - rect.left) / rect.width,
    y: (event.clientY - rect.top) / rect.height,
  };
}
function begin(event: PointerEvent, line: OcrLine): void {
  if (event.button !== 0 || props.dirty) return;
  event.preventDefault();
  canvas.value!.setPointerCapture(event.pointerId);
  drag = {
    line,
    anchor: character(line, position(event).x),
    x: event.clientX,
    y: event.clientY,
    moved: false,
  };
}
function nearest(x: number, y: number): OcrLine {
  let distance = Infinity;
  let nearestLine = lines.value[0];
  for (const line of lines.value) {
    const dx = Math.max(line.left - x, x - line.left - line.width, 0);
    const dy = Math.max(line.top - y, y - line.top - line.height, 0);
    const score = dy * canvas.value!.clientHeight + dx * canvas.value!.clientWidth;
    if (score >= distance) continue;
    distance = score;
    nearestLine = line;
  }
  return nearestLine;
}
function move(event: PointerEvent): void {
  if (!drag) return;
  if (!drag.moved && Math.hypot(drag.x - event.clientX, drag.y - event.clientY) < 3) return;
  drag.moved = true;
  const view = viewport.value!;
  const box = view.getBoundingClientRect();
  if (event.clientY < box.top + 12) view.scrollTop -= 14;
  if (event.clientY > box.bottom - 12) view.scrollTop += 14;
  const { x, y } = position(event);
  const end = character(nearest(x, y), x);
  emit('select', {
    start: Math.min(drag.anchor.start, end.start),
    end: Math.max(drag.anchor.end, end.end),
  });
}
function finish(event: PointerEvent): void {
  if (!drag) return;
  move(event);
  if (!drag.moved) emit('select', { start: drag.line.start, end: drag.line.end });
  drag = undefined;
}
function style(line: OcrLine) {
  return {
    left: line.left * 100 + '%',
    top: line.top * 100 + '%',
    width: line.width * 100 + '%',
    height: line.height * 100 + '%',
  };
}
watch(
  () => props.selection,
  ({ start, end }) => {
    if (drag || start === end || props.dirty) return;
    const index = lines.value.findIndex((row) => row.end > start);
    canvas.value?.children[index + 1]?.scrollIntoView({ block: 'nearest', inline: 'nearest' });
  },
  { flush: 'post' },
);
</script>

<template>
  <section class="ocr-image" aria-label="图片文字选区">
    <div class="ocr-tools">
      <span>{{ dirty ? '已编辑，选区联动暂停' : '点击选行，拖动选字' }}</span>
      <button type="button" aria-label="缩小图片" :disabled="zoom <= 100" @click="zoom -= 50"
        >−</button
      >
      <button type="button" aria-label="还原图片" @click="zoom = 100">{{ zoom }}%</button>
      <button type="button" aria-label="放大图片" :disabled="zoom >= 400" @click="zoom += 50"
        >+</button
      >
    </div>
    <div class="ocr-scroll" ref="viewport">
      <div
        class="ocr-canvas"
        ref="canvas"
        :style="{ width: zoom + '%' }"
        @pointermove="move"
        @pointerup="finish"
        @lostpointercapture="drag = undefined"
      >
        <img :src="result.preview" alt="识别原图" draggable="false" />
        <template v-if="!dirty">
          <span
            v-for="(line, i) in lines"
            :key="i"
            class="ocr-line"
            :style="style(line)"
            @pointerdown="begin($event, line)"
          >
            <i
              v-if="
                selection.end > line.start &&
                selection.start < line.end &&
                selection.end > selection.start
              "
              :style="linkedHighlight(line, selection)"
            />
          </span>
        </template>
      </div>
    </div>
  </section>
</template>

<style scoped>
.ocr-image {
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: 6px;
  min-height: 0;
}
.ocr-tools {
  display: flex;
  align-items: center;
  gap: 4px;
  color: var(--muted);
  font-size: var(--font-note-size);
}
.ocr-tools span {
  margin-right: auto;
}
.ocr-tools button {
  font: inherit;
  color: var(--text);
  background: var(--surface);
  border: 1px solid var(--line);
  border-radius: var(--radius-button);
  padding: 3px 7px;
  cursor: pointer;
}
.ocr-tools button:disabled {
  opacity: 0.45;
  cursor: default;
}
.ocr-scroll {
  overflow: auto;
  overscroll-behavior: contain;
  border: 1px solid var(--line);
  border-radius: var(--radius-input);
  background: var(--surface);
  flex: 1;
  display: flex;
  align-items: safe center;
}
.ocr-canvas {
  position: relative;
  flex: none;
  user-select: none;
}
.ocr-canvas img {
  display: block;
  width: 100%;
  pointer-events: none;
}
.ocr-line {
  position: absolute;
  cursor: text;
  touch-action: none;
  box-shadow: inset 0 -1.5px #269cdaaa;
}
.ocr-line:hover {
  background: #3299ff22;
}
.ocr-line i {
  position: absolute;
  top: 0;
  height: 100%;
  background: #3299ff66;
  pointer-events: none;
}
</style>
