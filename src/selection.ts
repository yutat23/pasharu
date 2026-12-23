/** 範囲選択の計算。画面には触れない。単位は CSS ピクセル */
export interface Rect {
  x: number;
  y: number;
  width: number;
  height: number;
}

export interface Point {
  x: number;
  y: number;
}

/** つまみの位置。例: "nw" は左上、"e" は右 */
export const HANDLES = ['nw', 'n', 'ne', 'e', 'se', 's', 'sw', 'w'] as const;
export type Handle = (typeof HANDLES)[number];

const clamp = (v: number, min: number, max: number) => Math.min(Math.max(v, min), max);

export function between(a: Point, b: Point, bounds: Point): Rect {
  const ax = clamp(a.x, 0, bounds.x);
  const ay = clamp(a.y, 0, bounds.y);
  const bx = clamp(b.x, 0, bounds.x);
  const by = clamp(b.y, 0, bounds.y);
  return { x: Math.min(ax, bx), y: Math.min(ay, by), width: Math.abs(ax - bx), height: Math.abs(ay - by) };
}

export function move(r: Rect, dx: number, dy: number, bounds: Point): Rect {
  return {
    ...r,
    x: clamp(r.x + dx, 0, bounds.x - r.width),
    y: clamp(r.y + dy, 0, bounds.y - r.height),
  };
}

/** つまみを動かす。反対側を越えたら向きが入れ替わる */
export function resize(r: Rect, handle: Handle, dx: number, dy: number, bounds: Point): Rect {
  const a = { x: r.x, y: r.y };
  const b = { x: r.x + r.width, y: r.y + r.height };
  if (handle.includes('w')) a.x += dx;
  if (handle.includes('e')) b.x += dx;
  if (handle.includes('n')) a.y += dy;
  if (handle.includes('s')) b.y += dy;
  return between(a, b, bounds);
}

export const isUsable = (r: Rect | null): r is Rect => !!r && r.width >= 3 && r.height >= 3;

/** 録画結果の寸法を表示する。録画側の Spec::new と同じく内側に丸める。 */
export function recordingSize(region: Rect, display: Point, maxHeight: 720 | 1080 = 1080): Point {
  const length = (start: number, extent: number, max: number) =>
    Math.max(0, Math.floor((start + extent) * max + 1e-7) - Math.ceil(start * max - 1e-7)) & ~1;
  const w = length(region.x, region.width, display.x);
  const h = length(region.y, region.height, display.y);
  const scale = Math.min(1, maxHeight * 16 / 9 / Math.max(w, h), maxHeight / Math.min(w, h));
  return { x: Math.round(w * scale) & ~1, y: Math.round(h * scale) & ~1 };
}

/** 画面上の CSS ピクセルと、撮影元の画素を相互に変換する。四辺の丸めを撮影側に合わせる。 */
export function rescaleRect(r: Rect, from: Point, to: Point, integral = false): Rect {
  const scale = (n: number, axis: keyof Point) => {
    const v = n * to[axis] / from[axis];
    return integral ? Math.round(v) : v;
  };
  const x = scale(r.x, 'x');
  const y = scale(r.y, 'y');
  return { x, y, width: scale(r.x + r.width, 'x') - x, height: scale(r.y + r.height, 'y') - y };
}

/** 右端・下端の近くでも指定サイズを優先して位置を調整する。 */
export function placeRegion(width: number, height: number, limit: Point, origin?: Point): Rect {
  return {
    x: Math.min(Math.max(0, origin?.x ?? Math.floor((limit.x - width) / 2)), limit.x - width),
    y: Math.min(Math.max(0, origin?.y ?? Math.floor((limit.y - height) / 2)), limit.y - height),
    width, height,
  };
}
