import { boundsOf, visible, type Doc, type Measure } from './model.ts';
import type { Rect } from '../selection.ts';

export type Guides = { x?: number; y?: number };

function axis(start: number, end: number, marks: number[]) {
  const anchors = [(start + end) / 2, start, end];
  return (offset: number, tolerance: number) => {
    let line: number | undefined;
    let shift = 0;
    // 動かしていない軸は固定する。Shift で方向を決めたときもぶれない。
    if (offset) {
      for (const origin of anchors) {
        for (const mark of marks) {
          const delta = mark - (origin + offset);
          if (Math.abs(delta) > tolerance || (line !== undefined && Math.abs(delta) >= Math.abs(shift))) continue;
          shift = delta;
          line = mark;
        }
      }
    }
    return { distance: offset + shift, line };
  };
}

/** 注釈の計測はドラッグ開始時に一度だけ行い、複数選択は全体の枠で合わせる。 */
export function guideTargets(doc: Doc, ids: ReadonlySet<number>, area: Rect, measure: Measure) {
  const xs: number[] = [], ys: number[] = [];
  const add = (r: Rect) => {
    xs.push(r.x + r.width / 2, r.x, r.x + r.width);
    ys.push(r.y + r.height / 2, r.y, r.y + r.height);
  };
  add(area);
  let left = Infinity, top = Infinity, right = -Infinity, bottom = -Infinity;
  for (const item of doc.items) {
    if (!visible(item)) continue;
    const r = boundsOf(item, measure);
    if (ids.has(item.id)) {
      // 隠す領域の意図しないずれを防ぐ。
      if (item.type === 'mosaic') return null;
      left = Math.min(left, r.x);
      right = Math.max(right, r.x + r.width);
      top = Math.min(top, r.y);
      bottom = Math.max(bottom, r.y + r.height);
    } else if (r.x + r.width >= area.x && r.y + r.height >= area.y && r.x <= area.x + area.width && r.y <= area.y + area.height) {
      add(r);
    }
  }
  if (!Number.isFinite(left)) return null;
  const horizontal = axis(left, right, xs), vertical = axis(top, bottom, ys);
  return (dx: number, dy: number, tolerance: number) => {
    const x = horizontal(dx, tolerance);
    const y = vertical(dy, tolerance);
    return { dx: x.distance, dy: y.distance, guides: { x: x.line, y: y.line } };
  };
}
