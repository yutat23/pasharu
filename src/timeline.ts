/** 日ごとに改行する履歴一覧。計算するのは各行の位置だけで、画像を読み込む必要はない。 */
export interface Row {
  start: number;
  end: number;
  top: number;
  cardsTop: number;
  bottom: number;
  title: string;
}

export function timeline(groups: [string, { length: number }][], width: number) {
  const gap = 22;
  const columns = Math.max(1, Math.floor((width + gap) / (176 + gap)));
  const cardWidth = (width - gap * (columns - 1)) / columns;
  // サムネイル（8:5）、余白、名前と時刻。library.css の行の高さとそろえる。
  const cardHeight = Math.ceil(cardWidth * 5 / 8) + 8 + 23 + 18;
  const rows: Row[] = [];
  let height = 0;
  let first = 0;
  for (const [day, items] of groups) {
    for (let i = 0; i < items.length; i += columns) {
      const start = first + i;
      const end = Math.min(start + columns, first + items.length);
      const top = height + (i ? gap : 0);
      const cardsTop = top + (i ? 0 : 48);
      height = cardsTop + cardHeight;
      rows.push({ start, end, top, cardsTop, bottom: height, title: i ? '' : day });
    }
    first += items.length;
  }
  return { rows, height, columns };
}

/** 指定位置か項目を含む最初の行を二分探索する。 */
export function firstRow(rows: Row[], value: number, key: 'bottom' | 'end') {
  let lo = 0, hi = rows.length;
  while (lo < hi) {
    const mid = (lo + hi) >>> 1;
    if (rows[mid]![key] <= value) lo = mid + 1;
    else hi = mid;
  }
  return lo;
}

export function adjacent(rows: Row[], index: number, by: number) {
  const current = firstRow(rows, index, 'end');
  const row = rows[current];
  const target = rows[current + by];
  if (!row || !target) return index;
  return Math.min(target.end - 1, target.start + index - row.start);
}
