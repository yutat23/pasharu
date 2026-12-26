import { tr } from '../i18n.ts';
/** 編集内容のデータと計算。座標はすべて元画像のピクセル。画面には触れない */
import { HANDLES, between, resize, type Handle, type Point, type Rect } from '../selection.ts';
import type { Frame } from './layout.ts';

export type LineStyle = 'solid' | 'dashed' | 'dotted' | 'hand';
export type HeadStyle = 'none' | 'triangle' | 'stealth' | 'open' | 'circle' | 'bar';

interface Base {
  id: number;
  locked?: boolean;
  hidden?: boolean;
  /** 不透明度（%） */
  opacity: number;
  shadow: boolean;
}
interface Line {
  line: LineStyle;
  /** 破線と点線の間隔、手描きの揺れの大きさ（%） */
  detail: number;
}
interface TextStyle extends Base {
  x: number;
  y: number;
  text: string;
  /** フォント名。空なら OS の標準 */
  font: string;
  weight: number;
  italic: boolean;
  align: 'left' | 'center' | 'right';
  color: string;
  size: number;
  /** 行の高さ（文字の大きさに対する %） */
  lineHeight: number;
  spacing: number;
  outline: boolean;
  outlineWidth: number;
  outlineColor: string;
  box: boolean;
  boxColor: string;
  boxOpacity: number;
  boxPadding: number;
  boxRadius: number;
}
export type TextItem = TextStyle & ({ type: 'text' } | { type: 'bubble'; tip: Point });

interface Segment extends Base {
  x1: number;
  y1: number;
  x2: number;
  y2: number;
  color: string;
  width: number;
}
export interface RulerItem extends Segment {
  type: 'ruler';
  /** 寸法の文字の大きさ */
  size: number;
}
export interface ArrowItem extends Segment, Line {
  type: 'arrow';
  /** line は同じ太さ、taper は先に向かって太くなる形 */
  body: 'line' | 'taper';
  head: HeadStyle;
  tail: HeadStyle;
  headSize: number;
  /** 曲がり具合。長さに対する、真ん中のふくらみの割合（%） */
  bend: number;
}
export interface ShapeItem extends Base, Line, Rect {
  type: 'shape';
  shape: 'rect' | 'ellipse' | 'triangle' | 'diamond';
  color: string;
  /** 0 なら線を描かない */
  lineWidth: number;
  radius: number;
  fill: boolean;
  fillColor: string;
  fillOpacity: number;
}
interface Stroke extends Base {
  points: Point[];
  color: string;
  width: number;
}
export type StrokeItem = (Stroke & Line & { type: 'pen' }) | (Stroke & { type: 'marker'; cap: 'round' | 'square' });
export interface StepItem extends Base {
  type: 'step';
  /** 中心 */
  x: number;
  y: number;
  size: number;
  shape: 'circle' | 'square';
  color: string;
  textColor: string;
  /** 縁の太さ（半径に対する %） */
  border: number;
  borderColor: string;
  label: 'number' | 'alphabet' | 'kana';
  /** 従来の画像と未指定時は連番。記号は連番に数えない。 */
  stamp?: 'number' | 'check' | 'cross' | 'warning' | 'question' | 'star';
  /** 最初の番号 */
  start: number;
}
interface Area extends Rect {
  shape: 'rect' | 'ellipse';
  radius: number;
}
export interface MosaicItem extends Base, Area {
  type: 'mosaic';
  /** 文字認識で追加した塗りなど、注釈の上まで隠すもの。 */
  cover?: boolean;
  mode: 'pixel' | 'blur' | 'fill';
  strength: number;
  color: string;
}
export interface SpotItem extends Base, Area {
  type: 'spot';
  dim: number;
  borderWidth: number;
  borderColor: string;
}
export interface LoupeItem extends Base {
  type: 'loupe';
  /** 拡大する場所の中心 */
  sx: number;
  sy: number;
  /** レンズの中心 */
  x: number;
  y: number;
  /** レンズの幅 */
  size: number;
  /** 幅に対する高さ（%） */
  aspect: number;
  zoom: number;
  shape: 'ellipse' | 'rect';
  radius: number;
  smooth: boolean;
  color: string;
  borderWidth: number;
  /** 拡大する場所を枠で示す */
  frame: boolean;
  /** 枠とレンズを線でつなぐ */
  link: boolean;
}

export interface PictureItem extends Base, Rect {
  type: 'picture';
  asset: number;
  naturalWidth: number;
  naturalHeight: number;
  color: string;
  borderWidth: number;
  radius: number;
  keepRatio: boolean;
}

export type Item = TextItem | ArrowItem | RulerItem | ShapeItem | StrokeItem | StepItem | MosaicItem | SpotItem | LoupeItem | PictureItem;
export type ItemType = Item['type'];
export const isText = (item: Item | null | undefined): item is TextItem => item?.type === 'text' || item?.type === 'bubble';

export interface Doc {
  version: 4;
  crop: Rect | null;
  items: Item[];
  frame?: Frame;
  /** 余白を含めた画像に適用する出力倍率。省略時は 100% */
  scale?: number;
}

export const emptyDoc = (): Doc => ({ version: 4, crop: null, items: [] });
export const isEmpty = (doc: Doc) => !doc.crop && !doc.frame && (doc.scale ?? 1) === 1 && doc.items.length === 0;

/** 白や黄色の上では黒、それ以外では白 */
export function readableOn(color: string): string {
  const [r = 0, g = 0, b = 0] = [1, 3, 5].map((i) => parseInt(color.slice(i, i + 2), 16));
  return r * 0.299 + g * 0.587 + b * 0.114 > 170 ? '#1d1d1f' : '#ffffff';
}

export function parseDoc(json: string | null): Doc {
  if (!json) return emptyDoc();
  const doc = JSON.parse(json) as { version: number; crop: Rect | null; items: Record<string, unknown>[] };
  if (doc.version === 1) return { version: 4, crop: doc.crop, items: doc.items.map(upgrade) };
  // 新しい版で作られた内容を、気付かずに壊さない
  if (![2, 3, 4].includes(doc.version)) throw new Error(tr('新しい版の pasharu で編集された画像です'));
  if (!('crop' in doc) || !Array.isArray(doc.items)) throw new Error(tr('編集内容の形式が正しくありません'));
  return { ...doc, version: 4, items: doc.items as unknown as Item[] };
}

/** 細かい設定がなかった版の内容に、当時と同じ見た目になる値を補う */
function upgrade(old: Record<string, unknown>): Item {
  const item = { opacity: 100, shadow: false, ...old } as Record<string, unknown>;
  const color = String(old.color);
  const add = (values: Record<string, unknown>) => ({ ...values, ...item }) as unknown as Item;
  switch (old.type as ItemType) {
    case 'text': {
      const box = old.decoration === 'box';
      Object.assign(item, { shadow: old.decoration === 'shadow', outline: !box && old.outline });
      delete item.decoration;
      return add({
        font: '', weight: 700, italic: false, align: 'left', lineHeight: 140, spacing: 0,
        box, boxColor: old.outlineColor, boxOpacity: 100, boxPadding: 0, boxRadius: Number(old.size) * 0.25,
      });
    }
    case 'arrow':
      return add({ detail: 100, body: 'line', head: 'triangle', tail: 'none', headSize: 100, bend: 0 });
    case 'shape':
      return add({ detail: 100, radius: Number(old.lineWidth) * 2, fillColor: color, fillOpacity: 100 });
    case 'pen':
      return add({ line: 'solid', detail: 100 });
    case 'marker':
      item.opacity = 45;
      return add({ cap: 'round' });
    case 'step':
      Object.assign(item, { shadow: true });
      return add({ shape: 'circle', textColor: readableOn(color), border: 16, borderColor: '#ffffff', start: 1 });
    case 'mosaic':
      return add({ shape: 'rect', radius: 0, color: '#1d1d1f' });
    case 'spot':
      return add({ shape: 'rect', radius: 12, borderWidth: 0, borderColor: '#ffffff' });
    default:
      return add({});
  }
}

export const nextId = (doc: Doc) => doc.items.reduce((max, i) => Math.max(max, i.id), 0) + 1;

export const replaceItem = (doc: Doc, item: Item): Doc => ({
  ...doc,
  items: doc.items.map((i) => (i.id === item.id ? item : i)),
});
export const removeItem = (doc: Doc, id: number): Doc => ({ ...doc, items: doc.items.filter((i) => i.id !== id) });

/** 塗りで隠した場所を後から重ねたぼかしで上書きしない。 */
export function layer(item: Item): number {
  if (item.type === 'picture') return -1;
  if (item.type === 'mosaic') return item.mode === 'fill' ? (item.cover ? 4 : 1) : 0;
  return item.type === 'spot' ? 2 : 3;
}

export const visible = (item: Item) => item.type === 'mosaic' || !item.hidden;
export const editable = (item: Item) => visible(item) && !item.locked;

/** 同じ描画順の注釈だけを動かす。番号の順序は置いた順のまま保つ。 */
type Direction = 'front' | 'back' | 'up' | 'down';
export function reorder(doc: Doc, selection: number | ReadonlySet<number>, to: Direction): Doc {
  const ids = typeof selection === 'number' ? new Set([selection]) : selection;
  // 挿入画像は常にモザイクより下で、ほかの挿入画像とだけ入れ替える。
  return reorderLayer(reorderLayer(doc, ids, to, 3), ids, to, -1);
}

function reorderLayer(doc: Doc, ids: ReadonlySet<number>, to: Direction, level: number): Doc {
  const foreground = doc.items.filter((i) => layer(i) === level);
  const chosen = (i: Item) => ids.has(i.id) && editable(i);
  if (!foreground.some(chosen)) return doc;
  if (to === 'front' || to === 'back') {
    const sign = to === 'front' ? 1 : -1;
    foreground.sort((a, b) => sign * (Number(chosen(a)) - Number(chosen(b))));
  } else {
    const step = to === 'up' ? 1 : -1;
    for (let i = step === 1 ? foreground.length - 2 : 1; i >= 0 && i < foreground.length; i -= step) {
      const here = foreground[i]!;
      const next = foreground[i + step]!;
      if (chosen(here) && !chosen(next)) {
        foreground[i] = next;
        foreground[i + step] = here;
      }
    }
  }
  let index = 0;
  return { ...doc, items: doc.items.map((i) => layer(i) === level ? foreground[index++]! : i) };
}

const KANA = [...'アイウエオカキクケコサシスセソタチツテトナニヌネノハヒフヘホマミムメモヤユヨラリルレロワヲン'];
export const MARKS = { check: '✓', cross: '×', warning: '!', question: '?', star: '★' };
export const numbered = (item: StepItem) => !item.stamp || item.stamp === 'number';

/** 番号スタンプの表示。番号は保存せず、置いた順（ID の順）から毎回求める */
export function stepLabel(doc: Doc, item: StepItem): string {
  if (item.stamp && item.stamp !== 'number') return MARKS[item.stamp];
  let order = item.start - 1;
  for (const i of doc.items) {
    if (i.type === 'step' && numbered(i) && !i.hidden && i.id <= item.id) order++;
  }
  if (item.label === 'number') return String(order);
  if (item.label === 'kana') return KANA[(order - 1) % KANA.length] ?? String(order);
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
  color === '#ffffff' ? '#e5342b' : readableOn(color) === '#1d1d1f' ? '#1d1d1f' : '#ffffff';

/** 矢印の線を点の並びにする。まっすぐなら両端だけ */
export function arrowPath(a: ArrowItem | RulerItem): Point[] {
  const from = { x: a.x1, y: a.y1 };
  const to = { x: a.x2, y: a.y2 };
  if (a.type === 'ruler' || !a.bend) return [from, to];
  const peak = arrowMiddle(a);
  // 真ん中の点を通る 2 次曲線の制御点
  const c = { x: peak.x * 2 - (from.x + to.x) / 2, y: peak.y * 2 - (from.y + to.y) / 2 };
  return Array.from({ length: 33 }, (_, i) => {
    const t = i / 32;
    const [p, q, r] = [(1 - t) ** 2, 2 * t * (1 - t), t * t];
    return { x: p * from.x + q * c.x + r * to.x, y: p * from.y + q * c.y + r * to.y };
  });
}

export const arrowMiddle = (a: ArrowItem): Point => ({
  x: (a.x1 + a.x2) / 2 + ((a.y2 - a.y1) * a.bend) / 100,
  y: (a.y1 + a.y2) / 2 - ((a.x2 - a.x1) * a.bend) / 100,
});

/** レンズの範囲 */
export function lensRect(l: LoupeItem): Rect {
  const height = (l.size * l.aspect) / 100;
  return { x: l.x - l.size / 2, y: l.y - height / 2, width: l.size, height };
}

/** 拡大する場所の範囲 */
export function lensSource(l: LoupeItem): Rect {
  const width = (l.size * 100) / l.zoom;
  const height = (width * l.aspect) / 100;
  return { x: l.sx - width / 2, y: l.sy - height / 2, width, height };
}

/** 拡大する範囲を画像の内側に収める。範囲のほうが大きい向きは中央にそろえる */
export function sourceInside<T extends Item>(item: T, size: { width: number; height: number }): T {
  if (item.type !== 'loupe') return item;
  const area = lensSource(item);
  const fit = (v: number, length: number, limit: number) =>
    length >= limit ? limit / 2 : Math.min(Math.max(v, length / 2), limit - length / 2);
  return { ...item, sx: fit(item.sx, area.width, size.width), sy: fit(item.sy, area.height, size.height) };
}

export type Measure = (item: TextItem) => { width: number; height: number };

export function rulerLabel(item: RulerItem): string {
  return `${Math.round(Math.hypot(item.x2 - item.x1, item.y2 - item.y1))} px`;
}

/** 数字を水平に置く。線が短くても、ラベルの上から選べるようにする */
export function rulerBadge(item: RulerItem): Rect {
  const width = (rulerLabel(item).length * 0.62 + 1) * item.size;
  const height = item.size * 1.55;
  return { x: (item.x1 + item.x2 - width) / 2, y: (item.y1 + item.y2 - height) / 2, width, height };
}

export function textBox(item: TextItem, measure: Measure): Rect {
  const { width, height } = measure(item);
  const pad = item.box ? item.boxPadding : 0;
  return { x: item.x - pad, y: item.y - pad, width: width + pad * 2, height: height + pad * 2 };
}

/** ボックスの中心から先端に向かう辺に、吹き出しの付け根を置く。頂点は時計回り */
export function bubbleTail(box: Rect, tip: Point, size: number): Point[] {
  const { x, y, width, height } = box;
  if (inside(tip, box, 0)) return [];
  const [cx, cy] = [x + width / 2, y + height / 2];
  const [dx, dy] = [tip.x - cx, tip.y - cy];
  const vertical = Math.abs(dy) * width >= Math.abs(dx) * height;
  const length = vertical ? width : height;
  const half = Math.min(size * 0.6, length / 5);
  const offset = vertical ? (dx * height) / (2 * Math.abs(dy)) : (dy * width) / (2 * Math.abs(dx));
  const reach = length / 2 - half * 1.5;
  // 斜めを指すときに付け根が角に寄りすぎないようにする
  const middle = Math.min(reach, Math.max(-reach, offset * 0.65));
  const base = (d: number) => vertical
    ? { x: cx + middle - d * Math.sign(dy), y: cy + Math.sign(dy) * (height / 2 - half) }
    : { x: cx + Math.sign(dx) * (width / 2 - half), y: cy + middle + d * Math.sign(dx) };
  return [base(-half), tip, base(half)];
}

export function boundsOf(item: Item, measure: Measure): Rect {
  switch (item.type) {
    case 'text':
    case 'bubble':
      return { x: item.x, y: item.y, ...measure(item) };
    case 'loupe':
      return lensRect(item);
    case 'arrow':
    case 'ruler':
    case 'pen':
    case 'marker': {
      const points = item.type === 'arrow' || item.type === 'ruler' ? arrowPath(item) : item.points;
      if (!points.length) return { x: 0, y: 0, width: 0, height: 0 };
      let left = Infinity, top = Infinity, right = -Infinity, bottom = -Infinity;
      for (const p of points) {
        left = Math.min(left, p.x);
        top = Math.min(top, p.y);
        right = Math.max(right, p.x);
        bottom = Math.max(bottom, p.y);
      }
      return { x: left, y: top, width: right - left, height: bottom - top };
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
    case 'text':
    case 'bubble': {
      const box = textBox(item, measure);
      return inside(p, box, tolerance) || (item.type === 'bubble' && insidePolygon(p, bubbleTail(box, item.tip, item.size)));
    }
    case 'ruler':
      return inside(p, rulerBadge(item), tolerance) ||
        distanceToSegment(p, { x: item.x1, y: item.y1 }, { x: item.x2, y: item.y2 }) <= item.width / 2 + tolerance;
    case 'arrow':
    case 'pen':
    case 'marker': {
      const points = item.type === 'arrow' ? arrowPath(item) : item.points;
      return points.some((a, i) => distanceToSegment(p, a, points[i + 1] ?? a) <= item.width / 2 + tolerance);
    }
    case 'step':
      return Math.hypot(p.x - item.x, p.y - item.y) <= item.size / 2 + tolerance;
    case 'shape': {
      const edge = item.lineWidth / 2 + tolerance;
      if (!inside(p, item, edge)) return false;
      if (item.shape === 'triangle' || item.shape === 'diamond') {
        const corners = polygonOf(item);
        const onEdge = corners.some((a, i) => distanceToSegment(p, a, corners[(i + 1) % corners.length]!) <= edge);
        return onEdge || (item.fill && insidePolygon(p, corners));
      }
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

/** 三角、ひし形、四角の頂点 */
export function polygonOf(s: Rect & { shape: string }): Point[] {
  const { x, y, width: w, height: h } = s;
  const at = (px: number, py: number) => ({ x: x + w * px, y: y + h * py });
  if (s.shape === 'triangle') return [at(0.5, 0), at(1, 1), at(0, 1)];
  if (s.shape === 'diamond') return [at(0.5, 0), at(1, 0.5), at(0.5, 1), at(0, 0.5)];
  return [at(0, 0), at(1, 0), at(1, 1), at(0, 1)];
}

function insidePolygon(p: Point, corners: Point[]): boolean {
  let result = false;
  corners.forEach((a, i) => {
    const b = corners[(i + 1) % corners.length]!;
    if (a.y > p.y !== b.y > p.y && p.x < ((b.x - a.x) * (p.y - a.y)) / (b.y - a.y) + a.x) result = !result;
  });
  return result;
}

/** 手前にあるものを優先して探す。注釈の上を塗りつぶした場合はその塗りが最優先。 */
export function itemAt(doc: Doc, p: Point, tolerance: number, measure: Measure): Item | null {
  let found: Item | null = null;
  for (let index = doc.items.length - 1; index >= 0; index--) {
    const item = doc.items[index]!;
    if (!editable(item) || (found && layer(found) >= layer(item))) continue;
    if (!hits(item, p, tolerance, measure)) continue;
    if (layer(item) === 4) return item;
    found = item;
  }
  return found;
}

export function translate(item: Item, dx: number, dy: number): Item {
  if (item.type === 'arrow' || item.type === 'ruler') {
    return { ...item, x1: item.x1 + dx, y1: item.y1 + dy, x2: item.x2 + dx, y2: item.y2 + dy };
  }
  if (item.type === 'pen' || item.type === 'marker') {
    return { ...item, points: item.points.map((p) => ({ x: p.x + dx, y: p.y + dy })) };
  }
  if (item.type === 'bubble') {
    return { ...item, x: item.x + dx, y: item.y + dy, tip: { x: item.tip.x + dx, y: item.tip.y + dy } };
  }
  return { ...item, x: item.x + dx, y: item.y + dy };
}

export type Grip = Handle | 'start' | 'end' | 'bend' | 'source' | 'tip';

export function gripsOf(item: Item, measure: Measure): { grip: Grip; at: Point }[] {
  if (item.type === 'arrow' || item.type === 'ruler') {
    const grips: { grip: Grip; at: Point }[] = [
      { grip: 'start', at: { x: item.x1, y: item.y1 } },
      { grip: 'end', at: { x: item.x2, y: item.y2 } },
    ];
    if (item.type === 'arrow') grips.push({ grip: 'bend', at: arrowMiddle(item) });
    return grips;
  }
  if (item.type === 'pen' || item.type === 'marker') return [];
  if (item.type === 'loupe') {
    const r = lensRect(item);
    return [
      { grip: 'source', at: { x: item.sx, y: item.sy } },
      { grip: 'se', at: { x: r.x + r.width, y: r.y + r.height } },
    ];
  }
  const only: Handle[] | null = isText(item) || item.type === 'step' ? ['se']
    : item.type === 'picture' && item.keepRatio ? ['ne', 'nw', 'se', 'sw'] : null;
  const grips = rectGrips(boundsOf(item, measure)).filter((g) => !only || only.includes(g.grip));
  return item.type === 'bubble' ? [{ grip: 'tip', at: item.tip }, ...grips] : grips;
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
  if (origin.type === 'arrow' || origin.type === 'ruler') {
    if (origin.type === 'arrow' && grip === 'bend') {
      const [lx, ly] = [origin.x2 - origin.x1, origin.y2 - origin.y1];
      const across = (to.x - (origin.x1 + origin.x2) / 2) * ly - (to.y - (origin.y1 + origin.y2) / 2) * lx;
      const bend = Math.round((across / Math.max(lx * lx + ly * ly, 1)) * 100);
      // 少しのずれなら、まっすぐに戻す
      return { ...origin, bend: Math.abs(bend) < 4 ? 0 : Math.min(Math.max(bend, -100), 100) };
    }
    if (grip === 'start') {
      const p = square ? snapAngle({ x: origin.x2, y: origin.y2 }, to) : { x: origin.x1 + dx, y: origin.y1 + dy };
      return { ...origin, x1: p.x, y1: p.y };
    }
    const p = square ? snapAngle({ x: origin.x1, y: origin.y1 }, to) : { x: origin.x2 + dx, y: origin.y2 + dy };
    return { ...origin, x2: p.x, y2: p.y };
  }
  if (origin.type === 'loupe') {
    if (grip === 'source') return { ...origin, sx: origin.sx + dx, sy: origin.sy + dy };
    return { ...origin, size: Math.max(24, origin.size + dx * 2) };
  }
  if (origin.type === 'step') return { ...origin, size: Math.max(12, origin.size + dx + dy) };
  if (isText(origin)) {
    if (origin.type === 'bubble' && grip === 'tip') return { ...origin, tip: { x: origin.tip.x + dx, y: origin.tip.y + dy } };
    const { width } = measure(origin);
    return { ...origin, size: Math.max(8, Math.round(origin.size * Math.max(0.05, (width + dx) / width))) };
  }
  if (origin.type === 'pen' || origin.type === 'marker') return origin;
  if (origin.type === 'picture' && origin.keepRatio && !square) {
    // 対角の角を固定し、ドラッグした距離を対角線方向に射影する。
    const { width: w, height: h } = origin;
    const left = grip.includes('w');
    const top = grip.includes('n');
    const delta = (left ? -dx : dx) * w + (top ? -dy : dy) * h;
    const scale = Math.max(1 / Math.min(w, h), 1 + delta / (w * w + h * h));
    const width = w * scale;
    const height = h * scale;
    return { ...origin, width, height, x: origin.x + (left ? w - width : 0), y: origin.y + (top ? h - height : 0) };
  }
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

/** 縦横比（幅 ÷ 高さ）をそろえる。`anchor` は動かさない点で、`limit` からはみ出さない */
export function withRatio(r: Rect, ratio: number, anchor: Point, limit: Point): Rect {
  const left = anchor.x > r.x + r.width / 2;
  const up = anchor.y > r.y + r.height / 2;
  const width = Math.min(
    Math.max(r.width, r.height * ratio),
    left ? anchor.x : limit.x - anchor.x,
    (up ? anchor.y : limit.y - anchor.y) * ratio,
  );
  const height = width / ratio;
  return { x: left ? anchor.x - width : anchor.x, y: up ? anchor.y - height : anchor.y, width, height };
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
    // 長いペンの線など、変えていない注釈を何度も文字列にしない
    const same = (a: unknown, b: unknown) => a === b || JSON.stringify(a) === JSON.stringify(b);
    const doc = this.doc;
    if (before === doc || (
      before.items.length === doc.items.length &&
      before.scale === doc.scale && same(before.frame, doc.frame) && same(before.crop, doc.crop) &&
      before.items.every((item, index) => same(item, doc.items[index]))
    )) return false;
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
