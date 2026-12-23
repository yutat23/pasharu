/** 編集内容のデータと計算。座標はすべて元画像のピクセル。画面には触れない */
import { HANDLES, between, resize, type Handle, type Point, type Rect } from '../selection.ts';

export type LineStyle = 'solid' | 'dashed' | 'hand';

interface Base {
  id: number;
}
export interface TextItem extends Base {
  type: 'text';
  x: number;
  y: number;
  text: string;
  color: string;
  size: number;
  outline: boolean;
  outlineWidth: number;
  outlineColor: string;
  decoration: 'none' | 'shadow' | 'box';
}
export interface ArrowItem extends Base {
  type: 'arrow';
  x1: number;
  y1: number;
  x2: number;
  y2: number;
  color: string;
  width: number;
  line: LineStyle;
}
export interface ShapeItem extends Base, Rect {
  type: 'shape';
  shape: 'rect' | 'ellipse';
  color: string;
  lineWidth: number;
  line: LineStyle;
  fill: boolean;
}
interface Stroke extends Base {
  points: Point[];
  color: string;
  width: number;
}
export type StrokeItem = (Stroke & { type: 'pen' }) | (Stroke & { type: 'marker' });
export interface StepItem extends Base {
  type: 'step';
  /** 中心 */
  x: number;
  y: number;
  size: number;
  color: string;
  label: 'number' | 'alphabet' | 'kana';
}
export interface MosaicItem extends Base, Rect {
  type: 'mosaic';
  mode: 'pixel' | 'blur' | 'fill';
  strength: number;
}
export interface SpotItem extends Base, Rect {
  type: 'spot';
  dim: number;
}

export type Item = TextItem | ArrowItem | ShapeItem | StrokeItem | StepItem | MosaicItem | SpotItem;
export type ItemType = Item['type'];

export interface Doc {
  version: 1;
  crop: Rect | null;
  items: Item[];
}

export const emptyDoc = (): Doc => ({ version: 1, crop: null, items: [] });
export const isEmpty = (doc: Doc) => !doc.crop && doc.items.length === 0;

export function parseDoc(json: string | null): Doc {
  if (!json) return emptyDoc();
  const doc = JSON.parse(json) as Doc;
  // 新しい版で作られた内容を、気付かずに壊さない
  if (doc.version !== 1) throw new Error('新しい版の pasharu で編集された画像です');
  return doc;
}

export const nextId = (doc: Doc) => doc.items.reduce((max, i) => Math.max(max, i.id), 0) + 1;

export const replaceItem = (doc: Doc, item: Item): Doc => ({
  ...doc,
  items: doc.items.map((i) => (i.id === item.id ? item : i)),
});
export const removeItem = (doc: Doc, id: number): Doc => ({ ...doc, items: doc.items.filter((i) => i.id !== id) });

/** 重ね順を一番手前か一番奥に変える。番号の順序は置いた順のまま保つ */
export function reorder(doc: Doc, id: number, to: 'front' | 'back'): Doc {
  const item = doc.items.find((i) => i.id === id);
  if (!item) return doc;
  const rest = doc.items.filter((i) => i.id !== id);
  return { ...doc, items: to === 'front' ? [...rest, item] : [item, ...rest] };
}

const KANA = [...'アイウエオカキクケコサシスセソタチツテトナニヌネノハヒフヘホマミムメモヤユヨラリルレロワヲン'];

/** 番号スタンプの表示。番号は保存せず、置いた順（ID の順）から毎回求める */
export function stepLabel(doc: Doc, item: StepItem): string {
  const order = doc.items.filter((i) => i.type === 'step' && i.id <= item.id).length;
  if (item.label === 'number') return String(order);
  if (item.label === 'kana') return KANA[(order - 1) % KANA.length] ?? '';
  let n = order;
  let label = '';
  while (n > 0) {
    label = String.fromCharCode(65 + ((n - 1) % 26)) + label;
    n = Math.floor((n - 1) / 26);
  }
  return label;
}

/** 文字の色に合う縁の色 */
export const outlineFor = (color: string) =>
  color === '#ffffff' ? '#e5342b' : color === '#ffcc00' ? '#1d1d1f' : '#ffffff';

export type Measure = (item: TextItem) => { width: number; height: number };

export function boundsOf(item: Item, measure: Measure): Rect {
  switch (item.type) {
    case 'text':
      return { x: item.x, y: item.y, ...measure(item) };
    case 'arrow':
      return {
        x: Math.min(item.x1, item.x2),
        y: Math.min(item.y1, item.y2),
        width: Math.abs(item.x1 - item.x2),
        height: Math.abs(item.y1 - item.y2),
      };
    case 'pen':
    case 'marker': {
      const xs = item.points.map((p) => p.x);
      const ys = item.points.map((p) => p.y);
      const min = (v: number[]) => v.reduce((a, b) => Math.min(a, b), Infinity);
      const max = (v: number[]) => v.reduce((a, b) => Math.max(a, b), -Infinity);
      return { x: min(xs), y: min(ys), width: max(xs) - min(xs), height: max(ys) - min(ys) };
    }
    case 'step':
      return { x: item.x - item.size / 2, y: item.y - item.size / 2, width: item.size, height: item.size };
    default:
      return { x: item.x, y: item.y, width: item.width, height: item.height };
  }
}

function distanceToSegment(p: Point, a: Point, b: Point): number {
  const dx = b.x - a.x;
  const dy = b.y - a.y;
  const length = dx * dx + dy * dy;
  const t = length ? Math.min(Math.max(((p.x - a.x) * dx + (p.y - a.y) * dy) / length, 0), 1) : 0;
  return Math.hypot(p.x - a.x - t * dx, p.y - a.y - t * dy);
}

const inside = (p: Point, r: Rect, margin: number) =>
  p.x >= r.x - margin && p.y >= r.y - margin && p.x <= r.x + r.width + margin && p.y <= r.y + r.height + margin;

export function hits(item: Item, p: Point, tolerance: number, measure: Measure): boolean {
  switch (item.type) {
    case 'arrow':
      return (
        distanceToSegment(p, { x: item.x1, y: item.y1 }, { x: item.x2, y: item.y2 }) <= item.width / 2 + tolerance
      );
    case 'pen':
    case 'marker':
      return item.points.some(
        (a, i) => distanceToSegment(p, a, item.points[i + 1] ?? a) <= item.width / 2 + tolerance,
      );
    case 'step':
      return Math.hypot(p.x - item.x, p.y - item.y) <= item.size / 2 + tolerance;
    case 'shape': {
      const edge = item.lineWidth / 2 + tolerance;
      if (!inside(p, item, edge)) return false;
      if (item.shape === 'rect') return item.fill || !inside(p, item, -edge);
      const rx = item.width / 2;
      const ry = item.height / 2;
      const at = (grow: number) =>
        Math.hypot(
          (p.x - item.x - rx) / Math.max(rx + grow, 0.01),
          (p.y - item.y - ry) / Math.max(ry + grow, 0.01),
        );
      return at(edge) <= 1 && (item.fill || Math.min(rx, ry) <= edge || at(-edge) >= 1);
    }
    default:
      return inside(p, boundsOf(item, measure), tolerance);
  }
}

/** 手前にあるものを優先して探す。モザイクと強調は必ず奥に描くので、最後に見る */
export function itemAt(doc: Doc, p: Point, tolerance: number, measure: Measure): Item | null {
  const under = (i: Item) => i.type === 'mosaic' || i.type === 'spot';
  const front = doc.items.filter((i) => !under(i)).reverse();
  const back = doc.items.filter(under).reverse();
  return [...front, ...back].find((i) => hits(i, p, tolerance, measure)) ?? null;
}

export function translate(item: Item, dx: number, dy: number): Item {
  if (item.type === 'arrow') {
    return { ...item, x1: item.x1 + dx, y1: item.y1 + dy, x2: item.x2 + dx, y2: item.y2 + dy };
  }
  if (item.type === 'pen' || item.type === 'marker') {
    return { ...item, points: item.points.map((p) => ({ x: p.x + dx, y: p.y + dy })) };
  }
  return { ...item, x: item.x + dx, y: item.y + dy };
}

export type Grip = Handle | 'start' | 'end';

export function gripsOf(item: Item, measure: Measure): { grip: Grip; at: Point }[] {
  if (item.type === 'arrow') {
    return [
      { grip: 'start', at: { x: item.x1, y: item.y1 } },
      { grip: 'end', at: { x: item.x2, y: item.y2 } },
    ];
  }
  if (item.type === 'pen' || item.type === 'marker') return [];
  const only: Handle[] | null = item.type === 'text' || item.type === 'step' ? ['se'] : null;
  return rectGrips(boundsOf(item, measure)).filter((g) => !only || only.includes(g.grip));
}

export function rectGrips(r: Rect): { grip: Handle; at: Point }[] {
  const at = (h: Handle, near: string, far: string, start: number, length: number) =>
    h.includes(near) ? start : h.includes(far) ? start + length : start + length / 2;
  return HANDLES.map((grip) => ({
    grip,
    at: { x: at(grip, 'w', 'e', r.x, r.width), y: at(grip, 'n', 's', r.y, r.height) },
  }));
}

const FAR = 1e7;

/** つまみを動かした結果。`origin` は動かし始めたときの状態 */
export function dragGrip(origin: Item, grip: Grip, from: Point, to: Point, square: boolean, measure: Measure): Item {
  const dx = to.x - from.x;
  const dy = to.y - from.y;
  if (origin.type === 'arrow') {
    if (grip === 'start') {
      const p = square ? snapAngle({ x: origin.x2, y: origin.y2 }, to) : { x: origin.x1 + dx, y: origin.y1 + dy };
      return { ...origin, x1: p.x, y1: p.y };
    }
    const p = square ? snapAngle({ x: origin.x1, y: origin.y1 }, to) : { x: origin.x2 + dx, y: origin.y2 + dy };
    return { ...origin, x2: p.x, y2: p.y };
  }
  if (origin.type === 'step') return { ...origin, size: Math.max(12, origin.size + dx + dy) };
  if (origin.type === 'text') {
    const { width } = measure(origin);
    return { ...origin, size: Math.max(8, Math.round(origin.size * Math.max(0.05, (width + dx) / width))) };
  }
  if (origin.type === 'pen' || origin.type === 'marker') return origin;
  // 画像の外に少しはみ出すことは許す
  const shifted = { x: origin.x + FAR / 2, y: origin.y + FAR / 2, width: origin.width, height: origin.height };
  const r = resize(shifted, grip as Handle, dx, dy, { x: FAR, y: FAR });
  return { ...origin, ...r, x: r.x - FAR / 2, y: r.y - FAR / 2 };
}

/** Shift を押している間、45 度ごとにそろえる */
export function snapAngle(from: Point, to: Point): Point {
  const step = Math.PI / 4;
  const angle = Math.round(Math.atan2(to.y - from.y, to.x - from.x) / step) * step;
  const length = Math.hypot(to.x - from.x, to.y - from.y);
  return { x: from.x + Math.cos(angle) * length, y: from.y + Math.sin(angle) * length };
}

export function dragRect(from: Point, to: Point, square: boolean): Rect {
  let { x, y } = to;
  if (square) {
    const side = Math.max(Math.abs(x - from.x), Math.abs(y - from.y));
    x = from.x + side * (x < from.x ? -1 : 1);
    y = from.y + side * (y < from.y ? -1 : 1);
  }
  return { x: Math.min(from.x, x), y: Math.min(from.y, y), width: Math.abs(x - from.x), height: Math.abs(y - from.y) };
}

/** 切り抜きを整数にそろえる。画像全体なら切り抜きなしとして扱う */
export function normalizeCrop(crop: Rect | null, size: Point): Rect | null {
  if (!crop) return null;
  const a = { x: Math.round(crop.x), y: Math.round(crop.y) };
  const b = { x: Math.round(crop.x + crop.width), y: Math.round(crop.y + crop.height) };
  const r = between(a, b, size);
  if (r.width < 1 || r.height < 1) return null;
  return r.x === 0 && r.y === 0 && r.width === size.x && r.height === size.y ? null : r;
}

/** 元に戻す、やり直す */
export class History {
  private past: Doc[] = [];
  private future: Doc[] = [];
  doc: Doc;

  constructor(doc: Doc) {
    this.doc = doc;
  }

  /** `before` は変更を始める前の状態。変わっていなければ何も記録しない */
  commit(before: Doc): boolean {
    if (JSON.stringify(before) === JSON.stringify(this.doc)) return false;
    this.past.push(before);
    if (this.past.length > 200) this.past.shift();
    this.future = [];
    return true;
  }

  undo(): boolean {
    const doc = this.past.pop();
    if (!doc) return false;
    this.future.push(this.doc);
    this.doc = doc;
    return true;
  }

  redo(): boolean {
    const doc = this.future.pop();
    if (!doc) return false;
    this.past.push(this.doc);
    this.doc = doc;
    return true;
  }

  get canUndo() {
    return this.past.length > 0;
  }

  get canRedo() {
    return this.future.length > 0;
  }
}
