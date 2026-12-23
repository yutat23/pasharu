/** 編集内容の描画。画面表示と書き出しで同じ関数を使い、見た目が変わらないようにする */
import type { Point, Rect } from '../selection';
import { stepLabel, type Doc, type Item, type LineStyle, type MosaicItem, type TextItem } from './model';

export const FONT = `-apple-system, BlinkMacSystemFont, 'Hiragino Sans', 'Yu Gothic UI', 'Segoe UI', sans-serif`;
export const LINE_HEIGHT = 1.4;
export const TEXT_PADDING = 0.3;

type Ctx = CanvasRenderingContext2D;
const ruler = document.createElement('canvas').getContext('2d')!;

export function measureText(item: TextItem): { width: number; height: number } {
  ruler.font = `700 ${item.size}px ${FONT}`;
  const lines = item.text.split('\n');
  const pad = item.size * TEXT_PADDING;
  return {
    width: Math.max(item.size * 0.5, ...lines.map((l) => ruler.measureText(l).width)) + pad * 2,
    height: lines.length * item.size * LINE_HEIGHT,
  };
}

function drawText(ctx: Ctx, item: TextItem) {
  const { width, height } = measureText(item);
  ctx.font = `700 ${item.size}px ${FONT}`;
  ctx.textBaseline = 'alphabetic';
  ctx.lineJoin = 'round';
  if (item.decoration === 'box') {
    ctx.fillStyle = item.outlineColor;
    ctx.beginPath();
    ctx.roundRect(item.x, item.y, width, height, item.size * 0.25);
    ctx.fill();
  }
  const m = ctx.measureText('あg');
  const line = item.size * LINE_HEIGHT;
  // CSS の行の中央そろえと同じ位置に置く
  const baseline = (line - m.fontBoundingBoxAscent - m.fontBoundingBoxDescent) / 2 + m.fontBoundingBoxAscent;
  const each = (draw: (text: string, x: number, y: number) => void) =>
    item.text
      .split('\n')
      .forEach((t, i) => draw(t, item.x + item.size * TEXT_PADDING, item.y + baseline + line * i));
  const shadow = () => {
    if (item.decoration !== 'shadow') return;
    const scale = ctx.getTransform().a;
    ctx.shadowColor = 'rgb(0 0 0 / 0.5)';
    ctx.shadowBlur = item.size * 0.25 * scale;
    ctx.shadowOffsetY = item.size * 0.06 * scale;
  };
  const outlined = item.outline && item.decoration !== 'box';
  shadow();
  if (outlined) {
    ctx.strokeStyle = item.outlineColor;
    ctx.lineWidth = item.outlineWidth;
    each((t, x, y) => ctx.strokeText(t, x, y));
    ctx.shadowColor = 'transparent';
  }
  ctx.fillStyle = item.color;
  each((t, x, y) => ctx.fillText(t, x, y));
}

/** 手描き風の揺れを加える。ID から決まるので、描き直しても形が変わらない */
function rough(points: Point[], amount: number, seed: number): Point[] {
  const out: Point[] = [];
  let travelled = 0;
  points.forEach((a, i) => {
    const b = points[i + 1];
    if (!b) return void out.push(a);
    const length = Math.hypot(b.x - a.x, b.y - a.y);
    const steps = Math.max(1, Math.ceil(length / (amount * 3)));
    for (let s = 0; s < steps; s++) {
      const t = s / steps;
      const d = (travelled + length * t) / (amount * 14);
      const wave = Math.sin(d * 2.1 + seed * 1.7) + 0.6 * Math.sin(d * 4.7 + seed * 3.1);
      const n = length ? (wave * amount) / length : 0;
      out.push({ x: a.x + (b.x - a.x) * t - (b.y - a.y) * n, y: a.y + (b.y - a.y) * t + (b.x - a.x) * n });
    }
    travelled += length;
  });
  return out;
}

/** 点を滑らかにつなぐ */
function trace(ctx: Ctx, points: Point[]) {
  const [first, ...rest] = points;
  if (!first) return;
  ctx.beginPath();
  ctx.moveTo(first.x, first.y);
  if (!rest.length) ctx.lineTo(first.x + 0.01, first.y);
  rest.forEach((p, i) => {
    const next = rest[i + 1];
    if (next) ctx.quadraticCurveTo(p.x, p.y, (p.x + next.x) / 2, (p.y + next.y) / 2);
    else ctx.lineTo(p.x, p.y);
  });
}

function setLine(ctx: Ctx, color: string, width: number, line: LineStyle = 'solid') {
  ctx.strokeStyle = ctx.fillStyle = color;
  ctx.lineWidth = width;
  ctx.lineCap = ctx.lineJoin = 'round';
  ctx.setLineDash(line === 'dashed' ? [width * 1.5, width * 2.2] : []);
}

function outline(item: Extract<Item, { type: 'shape' }>): Point[] {
  const { x, y, width: w, height: h } = item;
  if (item.shape === 'rect') {
    return [
      [x, y],
      [x + w, y],
      [x + w, y + h],
      [x, y + h],
      [x, y],
    ].map(([px = 0, py = 0]) => ({ x: px, y: py }));
  }
  return Array.from({ length: 49 }, (_, i) => {
    const a = (i / 48) * Math.PI * 2;
    return { x: x + w / 2 + (Math.cos(a) * w) / 2, y: y + h / 2 + (Math.sin(a) * h) / 2 };
  });
}

function drawItem(ctx: Ctx, doc: Doc, item: Item) {
  switch (item.type) {
    case 'text':
      drawText(ctx, item);
      break;
    case 'arrow': {
      const length = Math.hypot(item.x2 - item.x1, item.y2 - item.y1);
      if (length < 1) break;
      setLine(ctx, item.color, item.width, item.line);
      const head = Math.min(item.width * 4, length);
      const ux = (item.x2 - item.x1) / length;
      const uy = (item.y2 - item.y1) / length;
      const base = { x: item.x2 - ux * head * 0.8, y: item.y2 - uy * head * 0.8 };
      const shaft = [{ x: item.x1, y: item.y1 }, base];
      trace(ctx, item.line === 'hand' ? rough(shaft, item.width * 0.6, item.id) : shaft);
      ctx.stroke();
      const side = head * 0.45;
      ctx.setLineDash([]);
      ctx.lineWidth = item.width * 0.5;
      ctx.beginPath();
      ctx.moveTo(item.x2, item.y2);
      ctx.lineTo(item.x2 - ux * head - uy * side, item.y2 - uy * head + ux * side);
      ctx.lineTo(item.x2 - ux * head + uy * side, item.y2 - uy * head - ux * side);
      ctx.closePath();
      ctx.fill();
      ctx.stroke();
      break;
    }
    case 'shape': {
      setLine(ctx, item.color, item.lineWidth, item.line);
      if (item.line === 'hand') trace(ctx, rough(outline(item), item.lineWidth * 0.6, item.id));
      else {
        ctx.beginPath();
        if (item.shape === 'rect') {
          const radius = Math.min(item.lineWidth * 2, item.width / 2, item.height / 2);
          ctx.roundRect(item.x, item.y, item.width, item.height, radius);
        } else {
          const [rx, ry] = [item.width / 2, item.height / 2];
          ctx.ellipse(item.x + rx, item.y + ry, rx, ry, 0, 0, Math.PI * 2);
        }
      }
      if (item.fill) ctx.fill();
      ctx.stroke();
      break;
    }
    case 'pen':
    case 'marker':
      setLine(ctx, item.color, item.width);
      if (item.type === 'marker') {
        ctx.globalAlpha = 0.45;
        ctx.globalCompositeOperation = 'multiply';
      }
      trace(ctx, item.points);
      ctx.stroke();
      break;
    case 'step': {
      const r = item.size / 2;
      const text = stepLabel(doc, item);
      ctx.beginPath();
      ctx.arc(item.x, item.y, r, 0, Math.PI * 2);
      ctx.fillStyle = '#ffffff';
      ctx.shadowColor = 'rgb(0 0 0 / 0.35)';
      ctx.shadowBlur = r * 0.4 * ctx.getTransform().a;
      ctx.fill();
      ctx.shadowColor = 'transparent';
      ctx.beginPath();
      ctx.arc(item.x, item.y, r * 0.84, 0, Math.PI * 2);
      ctx.fillStyle = item.color;
      ctx.fill();
      ctx.fillStyle = item.color === '#ffffff' || item.color === '#ffcc00' ? '#1d1d1f' : '#ffffff';
      ctx.font = `700 ${r * (text.length > 1 ? 0.8 : 1)}px ${FONT}`;
      ctx.textAlign = 'center';
      ctx.textBaseline = 'alphabetic';
      const m = ctx.measureText(text);
      ctx.fillText(text, item.x, item.y + (m.actualBoundingBoxAscent - m.actualBoundingBoxDescent) / 2);
      break;
    }
  }
}

export interface Source {
  image: HTMLImageElement;
  width: number;
  height: number;
  /** 縮小済みのモザイクの控え。元画像ごとに持つ */
  blocks: Map<string, HTMLCanvasElement>;
}

export const sourceOf = (image: HTMLImageElement): Source => ({
  image,
  width: image.naturalWidth,
  height: image.naturalHeight,
  blocks: new Map(),
});

/** 範囲をマスごとの平均色にする。ブラウザの縮小処理は一部の画素しか見ないことがあるので、自分で計算する */
function average(source: Source, r: Rect, size: number): HTMLCanvasElement {
  const key = [r.x, r.y, r.width, r.height, size].join();
  const cached = source.blocks.get(key);
  if (cached) return cached;
  const full = document.createElement('canvas');
  full.width = r.width;
  full.height = r.height;
  const fullCtx = full.getContext('2d', { willReadFrequently: true })!;
  fullCtx.drawImage(source.image, -r.x, -r.y);
  const input = fullCtx.getImageData(0, 0, r.width, r.height).data;
  const out = document.createElement('canvas');
  out.width = Math.ceil(r.width / size);
  out.height = Math.ceil(r.height / size);
  const outCtx = out.getContext('2d')!;
  const output = outCtx.createImageData(out.width, out.height);
  for (let by = 0; by < out.height; by++) {
    for (let bx = 0; bx < out.width; bx++) {
      const sum = [0, 0, 0];
      const right = Math.min((bx + 1) * size, r.width);
      const bottom = Math.min((by + 1) * size, r.height);
      for (let y = by * size; y < bottom; y++) {
        for (let x = bx * size; x < right; x++) {
          const i = (y * r.width + x) * 4;
          for (let c = 0; c < 3; c++) sum[c]! += input[i + c]!;
        }
      }
      const count = (right - bx * size) * (bottom - by * size);
      const o = (by * out.width + bx) * 4;
      for (let c = 0; c < 3; c++) output.data[o + c] = sum[c]! / count;
      output.data[o + 3] = 255;
    }
  }
  outCtx.putImageData(output, 0, 0);
  if (source.blocks.size > 60) source.blocks.clear();
  source.blocks.set(key, out);
  return out;
}

function drawMosaic(ctx: Ctx, source: Source, item: MosaicItem) {
  const left = Math.max(0, Math.floor(item.x));
  const top = Math.max(0, Math.floor(item.y));
  const width = Math.min(source.width, Math.ceil(item.x + item.width)) - left;
  const height = Math.min(source.height, Math.ceil(item.y + item.height)) - top;
  if (width < 1 || height < 1) return;
  ctx.beginPath();
  ctx.rect(left, top, width, height);
  if (item.mode === 'fill') {
    ctx.fillStyle = '#1d1d1f';
    ctx.fill();
    return;
  }
  const size = Math.max(2, Math.round(item.strength));
  const blocks = average(source, { x: left, y: top, width, height }, size);
  ctx.clip();
  ctx.imageSmoothingEnabled = item.mode === 'blur';
  ctx.imageSmoothingQuality = 'high';
  // 端のマスが欠けていても、はみ出した分は clip で切れる
  ctx.drawImage(blocks, left, top, blocks.width * size, blocks.height * size);
}

/** 元画像の座標で描く。`skip` は入力中の文字など、描かないもの */
export function drawDoc(ctx: Ctx, source: Source, doc: Doc, skip: number | null = null) {
  const draw = (f: () => void) => {
    ctx.save();
    f();
    ctx.restore();
  };
  draw(() => {
    ctx.imageSmoothingQuality = 'high';
    ctx.drawImage(source.image, 0, 0);
  });
  // 隠す処理は必ず元画像に対して行い、その上に注釈を重ねる
  for (const item of doc.items) if (item.type === 'mosaic') draw(() => drawMosaic(ctx, source, item));
  const spots = doc.items.filter((i) => i.type === 'spot');
  if (spots.length) {
    draw(() => {
      // 範囲が重なっても明るいままにするため、重なりを除いた外側を 1 つずつ切り取る
      for (const s of spots) {
        ctx.beginPath();
        ctx.rect(0, 0, source.width, source.height);
        ctx.roundRect(s.x, s.y, s.width, s.height, Math.min(12, s.width / 2, s.height / 2));
        ctx.clip('evenodd');
      }
      ctx.fillStyle = `rgb(0 0 0 / ${Math.max(...spots.map((s) => s.dim)) / 100})`;
      ctx.fillRect(0, 0, source.width, source.height);
    });
  }
  for (const item of doc.items) if (item.id !== skip) draw(() => drawItem(ctx, doc, item));
}

/** 編集を焼き込んだ PNG を作る */
export async function exportPng(source: Source, doc: Doc): Promise<Uint8Array> {
  const crop = doc.crop ?? { x: 0, y: 0, width: source.width, height: source.height };
  const canvas = document.createElement('canvas');
  canvas.width = crop.width;
  canvas.height = crop.height;
  const ctx = canvas.getContext('2d')!;
  ctx.translate(-crop.x, -crop.y);
  drawDoc(ctx, source, doc);
  const blob = await new Promise<Blob | null>((r) => canvas.toBlob(r, 'image/png'));
  if (!blob) throw new Error('画像を書き出せませんでした');
  return new Uint8Array(await blob.arrayBuffer());
}
