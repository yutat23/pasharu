import { between, move, resize, type Rect, type Point, type Handle } from './selection.ts';

export type Boundary = 'startMs' | 'endMs';
export interface Interval { startMs: number; endMs: number }
export interface Regions { crop: Rect | null; masks: Rect[] }
export type Clip = Interval & Regions & { exclude: boolean; mute: boolean };

/** 残す区間を元の録画内の時刻で表す。境界は開始を含み終了を含まない。 */
export function retained(range: Interval, total: number, exclude: boolean): Interval[] {
  if (!exclude) return [range];
  return [{ startMs: 0, endMs: range.startMs }, { startMs: range.endMs, endMs: total }]
    .filter((r) => r.startMs < r.endMs);
}

export function previewTime(parts: Interval[], ms: number): number | null {
  for (const part of parts) {
    if (ms < part.endMs) return Math.max(ms, part.startMs);
  }
  return null;
}

/** 最短 0.1 秒。入力欄とタイムラインの境界を同じミリ秒にそろえる。 */
export function limitTime(range: Interval, edge: Boundary, value: number, duration: number): Interval {
  if (!Number.isFinite(value)) return range;
  const min = edge === 'startMs' ? 0 : range.startMs + Math.min(duration, 100);
  const max = edge === 'startMs' ? range.endMs - Math.min(duration, 100) : duration;
  return { ...range, [edge]: Math.min(Math.max(Math.round(value), min), max) };
}

export type Drawing = 'mask' | 'crop';
export type Grip = 'move' | Handle;

export function drawArea(size: Point, from: Point, to: Point, original?: { rect: Rect; grip: Grip }): Rect {
  if (!original) return between(from, to, size);
  const dx = Math.round(to.x - from.x);
  const dy = Math.round(to.y - from.y);
  const { grip, rect } = original;
  return grip === 'move' ? move(rect, dx, dy, size) : resize(rect, grip, dx, dy, size);
}

/** 切り抜きは内側に丸め、隠す範囲は外側に広げる。選択しなかった画素を含めない。 */
export function finishArea(rect: Rect, tool: Drawing): Rect | null {
  const { x, y, width, height } = rect;
  if (tool === 'mask') {
    if (width < 1 || height < 1) return null;
    const left = Math.floor(x);
    const top = Math.floor(y);
    return { x: left, y: top, width: Math.ceil(x + width) - left, height: Math.ceil(y + height) - top };
  }
  const left = Math.ceil(x);
  const top = Math.ceil(y);
  const w = (Math.floor(x + width) - left) & ~1;
  const h = (Math.floor(y + height) - top) & ~1;
  return w >= 64 && h >= 64 ? { x: left, y: top, width: w, height: h } : null;
}
