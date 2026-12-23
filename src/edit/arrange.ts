/** 注釈をまとめて操作する。選択状態は履歴や保存する画像には含めない */
import { boundsOf, editable, nextId, sourceInside, translate, type Doc, type Item, type Measure } from './model.ts';
import type { Rect } from '../selection.ts';

type Selection = ReadonlySet<number>;
export type Alignment = 'left' | 'center' | 'right' | 'top' | 'middle' | 'bottom' | 'horizontal' | 'vertical';

export function enclosed(doc: Doc, rect: Rect, measure: Measure): number[] {
  return doc.items.filter((item) => {
    if (!editable(item)) return false;
    const r = boundsOf(item, measure);
    return r.x >= rect.x && r.y >= rect.y && r.x + r.width <= rect.x + rect.width && r.y + r.height <= rect.y + rect.height;
  }).map((i) => i.id);
}

export function moveItems(doc: Doc, ids: Selection, dx: number, dy: number): Doc {
  if (!dx && !dy) return doc;
  return { ...doc, items: doc.items.map((i) => ids.has(i.id) && editable(i) ? translate(i, dx, dy) : i) };
}

/** 選択した注釈の重ね順と、番号を付けた順序をそれぞれ保つ */
export function pasteItems(doc: Doc, items: Item[], target: Rect, offset: number, measure: Measure) {
  const first = nextId(doc);
  const ids = new Map(items.map((i) => i.id).sort((a, b) => a - b).map((id, index) => [id, first + index]));
  const rects = items.map((i) => boundsOf(i, measure));
  // 小さい画像へ貼り付けるときも、まとめて見える範囲に移す
  const shift = (pos: 'x' | 'y', size: 'width' | 'height') => {
    const left = Math.min(...rects.map((r) => r[pos]));
    const right = Math.max(...rects.map((r) => r[pos] + r[size]));
    const min = target[pos] - left;
    const max = target[pos] + target[size] - right;
    return Math.max(min, Math.min(max, offset));
  };
  const [dx, dy] = [shift('x', 'width'), shift('y', 'height')];
  const series = doc.items.find((i) => i.type === 'step');
  const copies = items.map((item) => {
    const copy = { ...translate(item, dx, dy), id: ids.get(item.id)! };
    if (copy.type === 'step' && series) Object.assign(copy, { label: series.label, start: series.start });
    if (copy.type === 'loupe') {
      const confined = sourceInside({ ...copy, sx: copy.sx - target.x, sy: copy.sy - target.y }, target);
      return { ...copy, sx: confined.sx + target.x, sy: confined.sy + target.y };
    }
    return copy;
  });
  return { doc: { ...doc, items: [...doc.items, ...copies] }, ids: new Set(ids.values()) };
}

export function align(doc: Doc, ids: Selection, mode: Alignment, measure: Measure): Doc {
  const horizontal = ['left', 'center', 'right', 'horizontal'].includes(mode);
  const distribute = mode === 'horizontal' || mode === 'vertical';
  const entries = doc.items.filter((item) => ids.has(item.id) && editable(item)).map((item) => {
    const r = boundsOf(item, measure);
    return { id: item.id, start: horizontal ? r.x : r.y, length: horizontal ? r.width : r.height };
  });
  if (entries.length < (distribute ? 3 : 2)) return doc;
  const min = Math.min(...entries.map((e) => e.start));
  const max = Math.max(...entries.map((e) => e.start + e.length));
  const shifts = new Map<number, number>();
  if (distribute) {
    entries.sort((a, b) => a.start - b.start);
    // 両端を動かさず、幅の違う注釈も隙間の長さを同じにする
    const last = entries[entries.length - 1]!;
    const occupied = entries.reduce((sum, e) => sum + e.length, 0);
    const gap = (last.start + last.length - min - occupied) / (entries.length - 1);
    let pos = min;
    for (const e of entries) {
      shifts.set(e.id, e === last ? 0 : pos - e.start);
      pos += e.length + gap;
    }
  } else {
    const anchor = mode === 'left' || mode === 'top' ? 0 : mode === 'center' || mode === 'middle' ? 0.5 : 1;
    for (const e of entries) shifts.set(e.id, min + (max - min - e.length) * anchor - e.start);
  }
  const items = doc.items.map((item) => {
    const d = shifts.get(item.id);
    return d ? translate(item, horizontal ? d : 0, horizontal ? 0 : d) : item;
  });
  return { ...doc, items };
}
