import type { Shot } from './api';
import { el } from './dom';
import { groupByDay } from './shots';
import { adjacent, firstRow, timeline, type Row } from './timeline';

/** 見える範囲の上下に少し余分に用意し、残りは読まずにスクロールできるようにする。 */
export function gallery(grid: HTMLElement, card: (shot: Shot) => HTMLButtonElement, selected: (id: number) => boolean) {
  const surface = el('div', { className: 'timeline' });
  let shots: Shot[] = [];
  let groups: [string, Shot[]][] = [];
  let layout = timeline([], 0);
  let width = 0;
  let height = 0;
  let highlighted: number | null = null;
  let rendered = new Map<Row, HTMLElement>();
  let previous = new Map<number, HTMLButtonElement>();

  function build(row: Row) {
    const box = el('section');
    box.style.top = row.top + 'px';
    if (row.title) box.append(el('h2', { textContent: row.title }));
    const cells = el('div', { className: 'cards' });
    for (let i = row.start; i < row.end; i++) {
      const shot = shots[i]!;
      const cached = previous.get(shot.id);
      const b = cached && cached.dataset.version === String(shot.editedAt)
        && cached.querySelector('b')?.textContent === shot.name && cached.dataset.trash === String(shot.trashed)
        ? cached : card(shot);
      b.dataset.trash = String(shot.trashed);
      b.setAttribute('aria-pressed', String(selected(shot.id)));
      cells.append(b);
    }
    box.append(cells);
    return box;
  }

  function paint() {
    if (!shots.length) return;
    const { rows } = layout;
    const top = grid.scrollTop;
    const first = Math.max(0, firstRow(rows, top, 'bottom') - 2);
    const end = Math.min(rows.length, firstRow(rows, top + grid.clientHeight, 'bottom') + 3);
    const needed = rows.slice(first, end);
    if (rendered.size === needed.length && needed.every((row) => rendered.has(row))) return;
    const next = new Map<Row, HTMLElement>();
    for (const row of needed) next.set(row, rendered.get(row) ?? build(row));
    for (const [row, box] of rendered) if (!next.has(row)) box.remove();
    // 重なる行のフォーカスや画像を保ち、増えた分だけ前後に足す。
    let current = surface.firstChild;
    for (const box of next.values()) {
      if (current === box) current = current.nextSibling;
      else surface.insertBefore(box, current);
    }
    rendered = next;
    previous.clear();
  }

  function reveal(index: number) {
    const row = layout.rows[firstRow(layout.rows, index, 'end')];
    if (!row) return;
    const top = grid.scrollTop;
    if (row.cardsTop < top || index === 0) grid.scrollTop = row.top;
    else if (row.bottom + 12 > top + grid.clientHeight) grid.scrollTop = row.bottom + 12 - grid.clientHeight;
  }

  function place(scroll: number, seek: boolean, next = timeline(groups, surface.clientWidth)) {
    const focus = grid.contains(document.activeElement);
    // 選択ボタンの説明や「編集済み」の表示もカードが保持している。
    const lang = document.documentElement.lang;
    previous = surface.lang === lang
      ? new Map(Array.from(surface.querySelectorAll<HTMLButtonElement>('.card'), (b) => [Number(b.dataset.id), b]))
      : new Map();
    surface.lang = lang;
    width = surface.clientWidth;
    height = grid.clientHeight;
    layout = next;
    surface.style.height = layout.height + 'px';
    surface.style.setProperty('--columns', String(layout.columns));
    grid.scrollTop = scroll;
    if (seek) reveal(shots.findIndex((s) => s.id === highlighted));
    paint();
    if (focus) surface.querySelector<HTMLButtonElement>(`[data-id="${highlighted}"]`)?.focus({ preventScroll: true });
  }

  function update(list: Shot[], id: number | null, scroll: number, seek: boolean) {
    shots = list;
    highlighted = id;
    groups = groupByDay(shots, new Date());
    if (surface.parentElement !== grid) grid.replaceChildren(surface);
    place(scroll, seek);
  }

  function focus(id: number, index: number) {
    highlighted = id;
    reveal(index);
    paint();
    for (const c of surface.querySelectorAll<HTMLButtonElement>('.card')) {
      const on = c.dataset.id === String(id);
      c.setAttribute('aria-pressed', String(selected(Number(c.dataset.id))));
      if (on) c.focus({ preventScroll: true });
    }
  }

  new ResizeObserver(() => {
    if (!shots.length) return;
    if (surface.clientWidth === width && grid.clientHeight === height) return paint();
    const current = layout.rows[firstRow(layout.rows, grid.scrollTop, 'bottom')];
    const index = shots.findIndex((s) => s.id === highlighted);
    const selected = layout.rows[firstRow(layout.rows, index, 'end')];
    const inView = !!selected && selected.bottom > grid.scrollTop && selected.cardsTop < grid.scrollTop + height;
    const next = timeline(groups, surface.clientWidth);
    const anchor = next.rows[firstRow(next.rows, current?.start ?? 0, 'end')];
    place(anchor?.top ?? 0, inView, next);
  }).observe(grid);
  grid.addEventListener('scroll', paint, { passive: true });
  return {
    update, focus, adjacent: (index: number, by: number) => adjacent(layout.rows, index, by),
    clear() {
      shots = [];
      groups = [];
      layout = timeline([], 0);
      rendered.clear();
      previous.clear();
      surface.replaceChildren();
      surface.remove();
    },
  };
}
