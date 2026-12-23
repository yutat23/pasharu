/** 編集内容の描画。画面表示と書き出しで同じ関数を使い、見た目が変わらないようにする */
import type { Point, Rect } from '../selection';
import * as m from './model';
import { layout } from './layout';
import type { Doc, HeadStyle, Item, LoupeItem, MosaicItem, TextItem } from './model';

const SYSTEM_FONT = `-apple-system, BlinkMacSystemFont, 'Hiragino Sans', 'Yu Gothic UI', 'Segoe UI', sans-serif`;
export const TEXT_PADDING = 0.3;

type Ctx = CanvasRenderingContext2D;
const ruler = document.createElement('canvas').getContext('2d')!;

/** CSS の font-family。指定したフォントがない環境では標準のフォントで表示する */
export const fontFamily = (name: string) =>
  name ? `"${name.replace(/["\\]/g, '\\$&')}", ${SYSTEM_FONT}` : SYSTEM_FONT;
const fontOf = (t: TextItem) => `${t.italic ? 'italic ' : ''}${t.weight} ${t.size}px ${fontFamily(t.font)}`;

const lineWidth = (ctx: Ctx, line: string, spacing: number) =>
  ctx.measureText(line).width + spacing * [...line].length;

export function measureText(item: TextItem): { width: number; height: number } {
  ruler.font = fontOf(item);
  const lines = item.text.split('\n');
  return {
    width:
      Math.max(item.size * 0.5, ...lines.map((l) => lineWidth(ruler, l, item.spacing))) + item.size * TEXT_PADDING * 2,
    height: (lines.length * item.size * item.lineHeight) / 100,
  };
}

// ルーペの中で挿入画像を合成することがあるので、両者の作業領域を分ける。
const layers: HTMLCanvasElement[] = [];

/**
 * 不透明度や影を、描いたもの全体にまとめてかける。
 * 線と塗りに別々にかけると、重なった部分だけ濃くなるため
 */
function compose(ctx: Ctx, item: Item, blur: number, draw: (ctx: Ctx) => void, blend?: GlobalCompositeOperation) {
  if (item.opacity >= 100 && !item.shadow && !blend) return draw(ctx);
  const t = ctx.getTransform();
  // 影も描く範囲に含める。含めないと、影の端が四角く切れる環境がある
  const reach = item.shadow ? blur * 2 : 0;
  const area = grow(extentOf(item), reach);
  // 画面全体を重ねると注釈の数だけ遅くなるので、描く範囲だけの大きさにする
  // 端で切れた注釈の影が薄くならないように、影が届く分だけ外側も描く
  const edge = item.shadow ? Math.ceil(reach * t.a) : 0;
  const x = Math.max(-edge, Math.floor(area.x * t.a + t.e));
  const y = Math.max(-edge, Math.floor(area.y * t.d + t.f));
  const width = Math.min(ctx.canvas.width + edge, Math.ceil((area.x + area.width) * t.a + t.e)) - x;
  const height = Math.min(ctx.canvas.height + edge, Math.ceil((area.y + area.height) * t.d + t.f)) - y;
  if (width <= 0 || height <= 0) return;
  const layer = layers[item.type === 'picture' ? 1 : 0] ??= document.createElement('canvas');
  // 大きさを変えると作り直しになるので、きりのよい大きさにそろえる
  const [w, h] = [Math.ceil(width / 128) * 128, Math.ceil(height / 128) * 128];
  if (layer.width !== w || layer.height !== h) Object.assign(layer, { width: w, height: h });
  const sub = layer.getContext('2d')!;
  sub.setTransform(1, 0, 0, 1, 0, 0);
  sub.clearRect(0, 0, w, h);
  sub.setTransform(t.a, 0, 0, t.d, t.e - x, t.f - y);
  sub.save();
  draw(sub);
  sub.restore();
  ctx.setTransform(1, 0, 0, 1, 0, 0);
  ctx.globalAlpha = item.opacity / 100;
  if (blend) ctx.globalCompositeOperation = blend;
  if (item.shadow) {
    ctx.shadowColor = 'rgb(0 0 0 / 0.45)';
    ctx.shadowBlur = blur * t.a;
    ctx.shadowOffsetY = blur * 0.25 * t.a;
  }
  ctx.drawImage(layer, 0, 0, width, height, x, y, width, height);
  if (w * h > 4_000_000) layer.width = 0;
}

const grow = (r: Rect, by: number): Rect => ({ x: r.x - by, y: r.y - by, width: r.width + by * 2, height: r.height + by * 2 });

/** 線の太さや矢印の先など、はみ出す分も含めた描画範囲。影は含まない */
function extentOf(item: Item): Rect {
  const bounds = m.boundsOf(item, measureText);
  switch (item.type) {
    case 'bubble': {
      const box = grow(bounds, item.size + item.outlineWidth + item.boxPadding);
      const x = Math.min(box.x, item.tip.x);
      const y = Math.min(box.y, item.tip.y);
      return { x, y, width: Math.max(box.x + box.width, item.tip.x) - x, height: Math.max(box.y + box.height, item.tip.y) - y };
    }
    case 'ruler':
      return grow(bounds, Math.max(m.rulerBadge(item).width, item.width * 6));
    case 'text':
      // 飾りの多いフォントは、文字の枠から大きくはみ出すことがある
      return grow(bounds, item.size + item.outlineWidth + item.boxPadding);
    case 'arrow':
      return grow(bounds, item.width * (4 + (item.headSize * 4) / 100));
    case 'pen':
    case 'marker':
      return grow(bounds, item.width * 4);
    case 'shape':
      return grow(bounds, Math.max(item.lineWidth, 2) * 4);
    case 'picture':
      return grow(bounds, item.borderWidth / 2 + 1);
    case 'step':
      return grow(bounds, item.size * 0.5);
    case 'loupe': {
      const from = m.lensSource(item);
      const x = Math.min(from.x, bounds.x);
      const y = Math.min(from.y, bounds.y);
      const width = Math.max(from.x + from.width, bounds.x + bounds.width) - x;
      const height = Math.max(from.y + from.height, bounds.y + bounds.height) - y;
      return grow({ x, y, width, height }, item.borderWidth * 2 + 2);
    }
    default:
      return bounds;
  }
}

function drawText(ctx: Ctx, item: TextItem) {
  const { width } = measureText(item);
  if (item.box) {
    const box = m.textBox(item, measureText);
    ctx.save();
    ctx.globalAlpha = item.boxOpacity / 100;
    ctx.fillStyle = item.boxColor;
    ctx.beginPath();
    roundRect(ctx, box, item.boxRadius);
    if (item.type === 'bubble') {
      const tail = m.bubbleTail(box, item.tip, item.size);
      if (tail.length) {
        ctx.moveTo(tail[0]!.x, tail[0]!.y);
        for (const p of tail.slice(1)) ctx.lineTo(p.x, p.y);
        ctx.closePath();
      }
    }
    ctx.fill();
    ctx.restore();
  }
  ctx.font = fontOf(item);
  ctx.textBaseline = 'alphabetic';
  ctx.lineJoin = 'round';
  const f = ctx.measureText('あg');
  const row = (item.size * item.lineHeight) / 100;
  // CSS の行の中央そろえと同じ位置に置く
  const baseline = (row - f.fontBoundingBoxAscent - f.fontBoundingBoxDescent) / 2 + f.fontBoundingBoxAscent;
  const pad = item.size * TEXT_PADDING;
  const each = (draw: (text: string, x: number, y: number) => void) =>
    item.text.split('\n').forEach((line, i) => {
      const free = width - pad * 2 - lineWidth(ctx, line, item.spacing);
      let x = item.x + pad + (item.align === 'left' ? 0 : item.align === 'center' ? free / 2 : free);
      const y = item.y + baseline + row * i;
      if (!item.spacing) return draw(line, x, y);
      for (const c of line) {
        draw(c, x, y);
        x += ctx.measureText(c).width + item.spacing;
      }
    });
  if (item.outline) {
    ctx.strokeStyle = item.outlineColor;
    ctx.lineWidth = item.outlineWidth;
    each((t, x, y) => ctx.strokeText(t, x, y));
  }
  ctx.fillStyle = item.color;
  each((t, x, y) => ctx.fillText(t, x, y));
}

/** 手描き風の揺れを加える。ID から決まるので、描き直しても形が変わらない */
function rough(points: Point[], amount: number, seed: number): Point[] {
  const out: Point[] = [];
  let travelled = 0;
  const pitch = Math.max(amount, 0.5);
  points.forEach((a, i) => {
    const b = points[i + 1];
    if (!b) return void out.push(a);
    const length = Math.hypot(b.x - a.x, b.y - a.y);
    const steps = Math.max(1, Math.ceil(length / (pitch * 3)));
    for (let s = 0; s < steps; s++) {
      const t = s / steps;
      const d = (travelled + length * t) / (pitch * 14);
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

function setLine(ctx: Ctx, color: string, width: number, style?: { line: m.LineStyle; detail: number }) {
  ctx.strokeStyle = ctx.fillStyle = color;
  ctx.lineWidth = width;
  ctx.lineCap = ctx.lineJoin = 'round';
  const gap = (style?.detail ?? 100) / 100;
  if (style?.line === 'dashed') ctx.setLineDash([width * 1.5, width * (1 + 1.2 * gap)]);
  else if (style?.line === 'dotted') ctx.setLineDash([0.01, width * (1 + gap)]);
}

const wobble = (item: { id: number; detail: number }, width: number, points: Point[]) =>
  rough(points, (width * 0.6 * item.detail) / 100, item.id);

function roundRect(ctx: Ctx, r: Rect, radius: number) {
  ctx.roundRect(r.x, r.y, r.width, r.height, Math.max(0, Math.min(radius, r.width / 2, r.height / 2)));
}

/** 角を丸めた多角形 */
function roundPolygon(ctx: Ctx, corners: Point[], radius: number) {
  const at = (i: number) => corners[(i + corners.length) % corners.length]!;
  corners.forEach((p, i) => {
    const [a, b] = [at(i - 1), at(i + 1)];
    const [la, lb] = [Math.hypot(a.x - p.x, a.y - p.y), Math.hypot(b.x - p.x, b.y - p.y)];
    if (la < 0.01 || lb < 0.01) return;
    // 角の両側で辺の半分までしか使わない
    const cos = ((a.x - p.x) * (b.x - p.x) + (a.y - p.y) * (b.y - p.y)) / (la * lb);
    const tanHalf = Math.sqrt(Math.max(1 - cos, 0) / Math.max(1 + cos, 1e-6));
    const r = Math.min(radius, (Math.min(la, lb) / 2) * tanHalf);
    if (i === 0) ctx.moveTo((p.x + a.x) / 2, (p.y + a.y) / 2);
    ctx.arcTo(p.x, p.y, (p.x + b.x) / 2, (p.y + b.y) / 2, Math.max(r, 0));
  });
  ctx.closePath();
}

function areaPath(ctx: Ctx, r: Rect, shape: string, radius: number) {
  if (shape === 'ellipse') {
    ctx.moveTo(r.x + r.width, r.y + r.height / 2);
    ctx.ellipse(r.x + r.width / 2, r.y + r.height / 2, r.width / 2, r.height / 2, 0, 0, Math.PI * 2);
  } else if (shape === 'rect') roundRect(ctx, r, radius);
  else roundPolygon(ctx, m.polygonOf({ ...r, shape }), radius);
}

/** 手描き用に、図形の輪郭を点の並びにする */
function outline(r: Rect, shape: string): Point[] {
  if (shape !== 'ellipse') {
    const corners = m.polygonOf({ ...r, shape });
    return [...corners, corners[0]!];
  }
  return Array.from({ length: 49 }, (_, i) => {
    const a = (i / 48) * Math.PI * 2;
    return { x: r.x + r.width / 2 + (Math.cos(a) * r.width) / 2, y: r.y + r.height / 2 + (Math.sin(a) * r.height) / 2 };
  });
}

/** 先端の形ごとに、線を手前で止める長さ（先端の大きさに対する割合） */
const HEAD_CUT: Record<HeadStyle, number> = { none: 0, bar: 0, open: 0.05, circle: 0.2, stealth: 0.6, triangle: 0.8 };

/** 並びの先頭から `length` だけ切り落とす */
function cutStart(points: Point[], length: number): Point[] {
  let left = length;
  for (let i = 0; i + 1 < points.length; i++) {
    const [a, b] = [points[i]!, points[i + 1]!];
    const d = Math.hypot(b.x - a.x, b.y - a.y);
    if (d > left) {
      const t = left / d;
      return [{ x: a.x + (b.x - a.x) * t, y: a.y + (b.y - a.y) * t }, ...points.slice(i + 1)];
    }
    left -= d;
  }
  return points.slice(-1);
}

function drawHead(ctx: Ctx, style: HeadStyle, tip: Point, back: Point, size: number, width: number) {
  if (style === 'none') return;
  const length = Math.hypot(tip.x - back.x, tip.y - back.y) || 1;
  const u = { x: (tip.x - back.x) / length, y: (tip.y - back.y) / length };
  /** 先端から後ろへ `along`、横へ `side` の位置 */
  const at = (along: number, side: number): [number, number] => [
    tip.x - u.x * along * size - u.y * side * size,
    tip.y - u.y * along * size + u.x * side * size,
  ];
  ctx.setLineDash([]);
  ctx.beginPath();
  if (style === 'circle') {
    ctx.arc(tip.x, tip.y, size * 0.32, 0, Math.PI * 2);
    return ctx.fill();
  }
  if (style === 'bar' || style === 'open') {
    ctx.lineWidth = width;
    if (style === 'bar') {
      ctx.moveTo(...at(0, 0.45));
      ctx.lineTo(...at(0, -0.45));
    } else {
      ctx.moveTo(...at(0.75, 0.55));
      ctx.lineTo(tip.x, tip.y);
      ctx.lineTo(...at(0.75, -0.55));
    }
    return ctx.stroke();
  }
  ctx.moveTo(tip.x, tip.y);
  ctx.lineTo(...at(1, 0.45));
  if (style === 'stealth') ctx.lineTo(...at(0.68, 0));
  ctx.lineTo(...at(1, -0.45));
  ctx.closePath();
  ctx.fill();
  ctx.lineWidth = width * 0.5;
  ctx.stroke();
}

function drawArrow(ctx: Ctx, item: m.ArrowItem) {
  const path = m.arrowPath(item);
  const length = path.reduce((sum, p, i) => (i ? sum + Math.hypot(p.x - path[i - 1]!.x, p.y - path[i - 1]!.y) : 0), 0);
  if (length < 1) return;
  const ends = (item.head === 'none' ? 0 : 1) + (item.tail === 'none' ? 0 : 1);
  const head = Math.min((item.width * 4 * item.headSize) / 100, length / Math.max(ends, 1));
  let shaft = cutStart(path, head * HEAD_CUT[item.tail]);
  shaft = cutStart(shaft.reverse(), head * HEAD_CUT[item.head]).reverse();
  if (item.line === 'hand' && shaft.length > 1) shaft = wobble(item, item.width, shaft);
  setLine(ctx, item.color, item.width, item);
  if (item.body === 'taper' && shaft.length > 1) {
    // 元は細く、先に向かって太くなる帯を塗る
    const sides: [Point[], Point[]] = [[], []];
    shaft.forEach((p, i) => {
      const [a, b] = [shaft[Math.max(i - 1, 0)]!, shaft[Math.min(i + 1, shaft.length - 1)]!];
      const d = Math.hypot(b.x - a.x, b.y - a.y) || 1;
      const half = (item.width / 2) * (0.15 + (1.35 * i) / (shaft.length - 1));
      const n = { x: (-(b.y - a.y) / d) * half, y: ((b.x - a.x) / d) * half };
      sides[0].push({ x: p.x + n.x, y: p.y + n.y });
      sides[1].unshift({ x: p.x - n.x, y: p.y - n.y });
    });
    ctx.beginPath();
    for (const p of sides.flat()) ctx.lineTo(p.x, p.y);
    ctx.closePath();
    ctx.fill();
  } else {
    trace(ctx, shaft);
    ctx.stroke();
  }
  // 曲がっているときは、先端の少し手前の点から向きを決める
  const aim = (points: Point[]) => cutStart(points, Math.min(head * 0.7, length * 0.4))[0]!;
  drawHead(ctx, item.head, path[path.length - 1]!, aim([...path].reverse()), head, item.width);
  drawHead(ctx, item.tail, path[0]!, aim(path), head, item.width);
}

function drawRuler(ctx: Ctx, item: m.RulerItem) {
  const { x1, x2, y1, y2, size, color, width } = item;
  const length = Math.hypot(x2 - x1, y2 - y1);
  if (length < 1) return;
  const cap = Math.max(width * 2, size * 0.44) / length;
  const dx = -(y2 - y1) * cap;
  const dy = (x2 - x1) * cap;
  setLine(ctx, color, width);
  ctx.beginPath();
  ctx.moveTo(x1, y1);
  ctx.lineTo(x2, y2);
  for (const p of m.arrowPath(item)) {
    ctx.moveTo(p.x - dx, p.y - dy);
    ctx.lineTo(p.x + dx, p.y + dy);
  }
  ctx.stroke();
  ctx.beginPath();
  roundRect(ctx, m.rulerBadge(item), size * 0.45);
  ctx.fill();
  ctx.font = `600 ${size}px ${SYSTEM_FONT}`;
  ctx.fillStyle = m.readableOn(color);
  ctx.textBaseline = 'middle';
  ctx.textAlign = 'center';
  ctx.fillText(m.rulerLabel(item), (x1 + x2) / 2, (y1 + y2) / 2);
}

function drawShape(ctx: Ctx, item: m.ShapeItem) {
  const path = () => {
    if (item.line === 'hand') trace(ctx, wobble(item, Math.max(item.lineWidth, 2), outline(item, item.shape)));
    else {
      ctx.beginPath();
      areaPath(ctx, item, item.shape, item.radius);
    }
  };
  if (item.fill) {
    path();
    ctx.save();
    ctx.globalAlpha = item.fillOpacity / 100;
    ctx.fillStyle = item.fillColor;
    ctx.fill();
    ctx.restore();
  }
  if (item.lineWidth <= 0) return;
  setLine(ctx, item.color, item.lineWidth, item);
  path();
  ctx.stroke();
}

function drawStep(ctx: Ctx, doc: Doc, item: m.StepItem) {
  const r = item.size / 2;
  const plate = (radius: number, color: string) => {
    ctx.beginPath();
    areaPath(
      ctx,
      { x: item.x - radius, y: item.y - radius, width: radius * 2, height: radius * 2 },
      item.shape === 'circle' ? 'ellipse' : 'rect',
      radius * 0.4,
    );
    ctx.fillStyle = color;
    ctx.fill();
  };
  if (item.border > 0) plate(r, item.borderColor);
  plate(r * (1 - item.border / 100), item.color);
  if (item.stamp === 'check' || item.stamp === 'cross' || item.stamp === 'star') {
    // 記号は OS ごとの絵文字フォントの影響を受けないように線と面で描く。
    const radius = r * (1 - item.border / 100);
    ctx.translate(item.x, item.y);
    ctx.scale(radius, radius);
    ctx.beginPath();
    if (item.stamp === 'star') {
      for (let i = 0; i < 10; i++) {
        const a = i * Math.PI / 5;
        const d = i % 2 === 0 ? 0.75 : 0.34;
        ctx.lineTo(Math.sin(a) * d, 0.04 - Math.cos(a) * d);
      }
      ctx.fillStyle = item.textColor;
      ctx.fill();
    } else {
      ctx.lineWidth = 0.22;
      ctx.strokeStyle = item.textColor;
      ctx.lineCap = ctx.lineJoin = 'round';
      if (item.stamp === 'check') {
        ctx.moveTo(-0.52, 0);
        ctx.lineTo(-0.13, 0.39);
        ctx.lineTo(0.53, -0.39);
      } else {
        ctx.moveTo(-0.4, -0.4);
        ctx.lineTo(0.4, 0.4);
        ctx.moveTo(-0.4, 0.4);
        ctx.lineTo(0.4, -0.4);
      }
      ctx.stroke();
    }
    return;
  }
  const text = m.stepLabel(doc, item);
  ctx.fillStyle = item.textColor;
  ctx.font = `700 ${r * (text.length > 2 ? 0.62 : text.length > 1 ? 0.8 : 1)}px ${SYSTEM_FONT}`;
  ctx.textAlign = 'center';
  ctx.textBaseline = 'alphabetic';
  const f = ctx.measureText(text);
  ctx.fillText(text, item.x, item.y + (f.actualBoundingBoxAscent - f.actualBoundingBoxDescent) / 2);
}

/**
 * 拡大する場所とレンズをつなぐ 2 本の線。2 つは相似なので、相似の中心から見て一番外側の点同士を結ぶ。
 * 重なっているときは線を引かない
 */
function lensLinks(item: LoupeItem): [Point, Point][] {
  const [small, big] = [m.lensSource(item), m.lensRect(item)];
  const z = item.zoom / 100;
  const center = { x: (z * item.sx - item.x) / (z - 1), y: (z * item.sy - item.y) / (z - 1) };
  const axis = { x: item.x - item.sx, y: item.y - item.sy };
  const [from, to] = [outline(small, item.shape), outline(big, item.shape)];
  const angles = from.map((p) => {
    const v = { x: p.x - center.x, y: p.y - center.y };
    return Math.atan2(axis.x * v.y - axis.y * v.x, axis.x * v.x + axis.y * v.y);
  });
  const [low, high] = [Math.min(...angles), Math.max(...angles)];
  if (high - low > Math.PI * 0.95 || high >= Math.PI / 2 || low <= -Math.PI / 2) return [];
  return [low, high].map((a) => {
    const i = angles.indexOf(a);
    return [from[i]!, to[i]!];
  });
}

function drawLoupe(ctx: Ctx, source: Source, doc: Doc, item: LoupeItem) {
  const lens = m.lensRect(item);
  const area = m.lensSource(item);
  const z = item.zoom / 100;
  const border = item.borderWidth;
  if (border > 0) {
    setLine(ctx, item.color, Math.max(border * 0.6, 1));
    if (item.link) {
      ctx.beginPath();
      for (const [a, b] of lensLinks(item)) {
        ctx.moveTo(a.x, a.y);
        ctx.lineTo(b.x, b.y);
      }
      ctx.stroke();
    }
    if (item.frame) {
      ctx.beginPath();
      areaPath(ctx, area, item.shape, item.radius / z);
      ctx.stroke();
    }
  }
  ctx.save();
  ctx.beginPath();
  areaPath(ctx, lens, item.shape, item.radius);
  ctx.clip();
  // 画像の外側にあたる部分
  ctx.fillStyle = '#d5d8db';
  ctx.fillRect(lens.x, lens.y, lens.width, lens.height);
  ctx.translate(item.x, item.y);
  ctx.scale(z, z);
  ctx.translate(-item.sx, -item.sy);
  // 隠した部分がレンズの中で見えないように、モザイク済みの画像を拡大する
  if (doc.crop) {
    const { x, y, width, height } = doc.crop;
    ctx.beginPath();
    ctx.rect(x, y, width, height);
    ctx.clip();
  }
  drawBase(ctx, source, doc, item.smooth);
  ctx.restore();
  if (border > 0) {
    setLine(ctx, item.color, border);
    ctx.beginPath();
    areaPath(ctx, lens, item.shape, item.radius);
    ctx.stroke();
  }
}

function drawItem(ctx: Ctx, source: Source, doc: Doc, item: Item) {
  switch (item.type) {
    case 'text':
    case 'bubble':
      return compose(ctx, item, item.size * 0.25, (c) => drawText(c, item));
    case 'ruler':
      return compose(ctx, item, item.size * 0.2, (c) => drawRuler(c, item));
    case 'arrow':
      return compose(ctx, item, item.width * 1.5, (c) => drawArrow(c, item));
    case 'shape':
      return compose(ctx, item, Math.max(item.lineWidth, 4) * 2, (c) => drawShape(c, item));
    case 'pen':
      return compose(ctx, item, item.width * 1.5, (c) => {
        setLine(c, item.color, item.width, item);
        trace(c, item.line === 'hand' ? wobble(item, item.width, item.points) : item.points);
        c.stroke();
      });
    case 'marker':
      return compose(
        ctx,
        item,
        0,
        (c) => {
          setLine(c, item.color, item.width);
          c.lineCap = item.cap === 'square' ? 'butt' : 'round';
          trace(c, item.points);
          c.stroke();
        },
        'multiply',
      );
    case 'step':
      return compose(ctx, item, item.size * 0.2, (c) => drawStep(c, doc, item));
    case 'loupe':
      return compose(ctx, item, item.size * 0.08, (c) => drawLoupe(c, source, doc, item));
  }
}

export interface Source {
  image: HTMLImageElement;
  width: number;
  height: number;
  pictures: Map<number, HTMLImageElement>;
  placed: m.PictureItem[];
  /** 縮小済みのモザイクの控え。元画像ごとに持つ */
  blocks: Map<string, HTMLCanvasElement>;
}

export const sourceOf = (image: HTMLImageElement): Source => ({
  image,
  width: image.naturalWidth,
  height: image.naturalHeight,
  pictures: new Map(),
  placed: [],
  blocks: new Map(),
});

/** 範囲をマスごとの平均色にする。ブラウザの縮小処理は一部の画素しか見ないことがあるので、自分で計算する */
function average(source: Source, r: Rect, size: number): HTMLCanvasElement {
  const key = [r.x, r.y, r.width, r.height, size].join();
  const cached = source.blocks.get(key);
  if (cached) {
    source.blocks.delete(key);
    source.blocks.set(key, cached);
    return cached;
  }
  const full = document.createElement('canvas');
  full.width = r.width;
  full.height = r.height;
  const fullCtx = full.getContext('2d', { willReadFrequently: true })!;
  fullCtx.drawImage(source.image, -r.x, -r.y);
  fullCtx.translate(-r.x, -r.y);
  drawPictures(fullCtx, source);
  const input = fullCtx.getImageData(0, 0, r.width, r.height).data;
  full.width = 0;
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
  // 同じ領域の拡大や再描画用。細かいモザイクを動かしたときも合計 8 MiB まで
  const limit = 2 * 1024 * 1024;
  let pixels = out.width * out.height;
  if (pixels <= limit) {
    for (const c of source.blocks.values()) pixels += c.width * c.height;
    for (const [old, c] of source.blocks) {
      if (pixels <= limit && source.blocks.size < 60) break;
      pixels -= c.width * c.height;
      source.blocks.delete(old);
      c.width = 0;
    }
    source.blocks.set(key, out);
  }
  return out;
}

function drawMosaic(ctx: Ctx, source: Source, item: MosaicItem) {
  const left = Math.max(0, Math.floor(item.x));
  const top = Math.max(0, Math.floor(item.y));
  const width = Math.min(source.width, Math.ceil(item.x + item.width)) - left;
  const height = Math.min(source.height, Math.ceil(item.y + item.height)) - top;
  if (width < 1 || height < 1) return;
  const area = { x: left, y: top, width, height };
  ctx.beginPath();
  areaPath(ctx, area, item.shape, item.radius);
  if (item.mode === 'fill') {
    ctx.fillStyle = item.color;
    ctx.fill();
    return;
  }
  const size = Math.max(2, Math.round(item.strength));
  const blocks = average(source, area, size);
  ctx.clip();
  ctx.imageSmoothingEnabled = item.mode === 'blur';
  ctx.imageSmoothingQuality = 'high';
  // 端のマスが欠けていても、はみ出した分は clip で切れる
  ctx.drawImage(blocks, left, top, blocks.width * size, blocks.height * size);
}

function isolated(ctx: Ctx, draw: () => void) {
  ctx.save();
  draw();
  ctx.restore();
}

function drawPictures(ctx: Ctx, source: Source) {
  for (const item of source.placed) {
    const image = source.pictures.get(item.asset);
    if (!image) throw new Error('重ねた画像を読み込めませんでした');
    isolated(ctx, () => {
      const draw = (c: Ctx) => {
        c.beginPath();
        roundRect(c, item, item.radius);
        isolated(c, () => {
          if (item.radius > 0) c.clip();
          c.drawImage(image, item.x, item.y, item.width, item.height);
        });
        if (item.borderWidth > 0) {
          setLine(c, item.color, item.borderWidth);
          c.stroke();
        }
      };
      if (item.shadow || item.borderWidth) compose(ctx, item, Math.min(18, item.width / 10), draw);
      else {
        ctx.globalAlpha = item.opacity / 100;
        draw(ctx);
      }
    });
  }
}

/** 元画像と、隠す処理。注釈はこの上に重ねる */
function drawBase(ctx: Ctx, source: Source, doc: Doc, smooth = true) {
  isolated(ctx, () => {
    ctx.imageSmoothingEnabled = smooth;
    ctx.imageSmoothingQuality = 'high';
    ctx.drawImage(source.image, 0, 0);
    if (source.placed.length) {
      ctx.beginPath();
      ctx.rect(0, 0, source.width, source.height);
      ctx.clip();
      drawPictures(ctx, source);
    }
  });
  // 塗りは最後に描く。ルーペの中でも、重なったぼかしから元の情報を見せない。
  for (const fill of [false, true]) {
    for (const item of doc.items) {
      if (item.type === 'mosaic' && (item.mode === 'fill') === fill) isolated(ctx, () => drawMosaic(ctx, source, item));
    }
  }
}

/** 編集画面と書き出しで同じ枠を使う。切り抜きの外側は余白にも写さない */
export function drawDoc(ctx: Ctx, source: Source, doc: Doc, cropping = false) {
  const { frame } = doc;
  if (source.pictures.size) {
    const placed = doc.items.filter((i): i is m.PictureItem => i.type === 'picture' && !i.hidden);
    if (placed.length !== source.placed.length || placed.some((item, i) => item !== source.placed[i])) {
      for (const block of source.blocks.values()) block.width = 0;
      source.blocks.clear();
      source.placed = placed;
    }
  }
  ctx.save();
  if (!cropping && (frame || doc.crop)) {
    const { content, outer } = layout(doc, { x: 0, y: 0, width: source.width, height: source.height });
    if (frame) {
      ctx.fillStyle = frame.color;
      if (frame.end) {
        const gradient = ctx.createLinearGradient(outer.x, outer.y, outer.x + outer.width, outer.y + outer.height);
        gradient.addColorStop(0, frame.color);
        gradient.addColorStop(1, frame.end);
        ctx.fillStyle = gradient;
      }
      ctx.fillRect(outer.x, outer.y, outer.width, outer.height);
    }
    ctx.beginPath();
    roundRect(ctx, content, frame?.radius ?? 0);
    if (frame?.shadow && frame.padding) {
      isolated(ctx, () => {
        const spread = frame.padding * ctx.getTransform().a;
        ctx.shadowColor = `rgb(12 18 36 / ${frame.shadow / 100})`;
        ctx.shadowBlur = spread * 0.65;
        ctx.shadowOffsetY = spread * 0.25;
        ctx.fillStyle = '#fff';
        ctx.fill();
      });
    }
    ctx.clip();
  }
  drawBase(ctx, source, doc);
  const spots = doc.items.filter((i): i is m.SpotItem => !i.hidden && i.type === 'spot');
  if (spots.length) {
    isolated(ctx, () => {
      // 範囲が重なっても明るいままにするため、1 つずつ外側だけに絞り込む
      for (const s of spots) {
        ctx.beginPath();
        ctx.rect(0, 0, source.width, source.height);
        areaPath(ctx, s, s.shape, s.radius);
        ctx.clip('evenodd');
      }
      ctx.fillStyle = `rgb(0 0 0 / ${Math.max(...spots.map((s) => s.dim)) / 100})`;
      ctx.fillRect(0, 0, source.width, source.height);
    });
    for (const s of spots) {
      if (s.borderWidth <= 0) continue;
      isolated(ctx, () => {
        setLine(ctx, s.borderColor, s.borderWidth);
        ctx.beginPath();
        areaPath(ctx, s, s.shape, s.radius);
        ctx.stroke();
      });
    }
  }
  for (const item of doc.items) {
    if (!item.hidden && item.type !== 'spot' && item.type !== 'mosaic' && item.type !== 'picture') {
      isolated(ctx, () => drawItem(ctx, source, doc, item));
    }
  }
  // OCR は注釈やルーペも含めた画像を読む。元画像だけでなく仕上がりにも塗りを重ねる。
  for (const item of doc.items) {
    if (item.type === 'mosaic' && item.cover && item.mode === 'fill') isolated(ctx, () => drawMosaic(ctx, source, item));
  }
  ctx.restore();
}

let encoder: Worker | null = null;
let encodeId = 0;

/** 別スレッドで PNG にする。使えない環境や失敗したときは null を返す */
async function encodeInWorker(canvas: HTMLCanvasElement): Promise<ArrayBuffer | null> {
  if (typeof OffscreenCanvas === 'undefined') return null;
  try {
    const worker = (encoder ??= new Worker(new URL('./encode.ts', import.meta.url), { type: 'module' }));
    const image = await createImageBitmap(canvas);
    const id = ++encodeId;
    return await new Promise((resolve, reject) => {
      const stop = new AbortController();
      const { signal } = stop;
      worker.addEventListener(
        'message',
        ({ data }: MessageEvent<{ id: number; png?: ArrayBuffer }>) => {
          if (data.id !== id) return;
          stop.abort();
          resolve(data.png ?? null);
        },
        { signal },
      );
      worker.addEventListener(
        'error',
        () => {
          stop.abort();
          reject(new Error('別スレッドを使えません'));
        },
        { signal },
      );
      worker.postMessage({ id, image }, [image]);
    });
  } catch {
    encoder?.terminate();
    encoder = null;
    return null;
  }
}

/** 編集を焼き込んだ PNG を作る */
export async function exportPng(source: Source, doc: Doc): Promise<Uint8Array> {
  const { outer, width, height } = layout(doc, { x: 0, y: 0, width: source.width, height: source.height });
  const canvas = document.createElement('canvas');
  canvas.width = width;
  canvas.height = height;
  const ctx = canvas.getContext('2d')!;
  ctx.scale(width / outer.width, height / outer.height);
  ctx.translate(-outer.x, -outer.y);
  drawDoc(ctx, source, doc);
  try {
    const png = await encodeInWorker(canvas);
    if (png) return new Uint8Array(png);
    const blob = await new Promise<Blob | null>((r) => canvas.toBlob(r, 'image/png'));
    if (!blob) throw new Error('画像を書き出せませんでした');
    return new Uint8Array(await blob.arrayBuffer());
  } finally {
    canvas.width = 0;
  }
}
