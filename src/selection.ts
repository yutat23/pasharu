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
