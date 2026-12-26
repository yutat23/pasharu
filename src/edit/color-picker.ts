import { tr } from '../i18n.ts';
import { el, icon } from '../dom';
import type { Point, Rect } from '../selection';
import { backgroundColor, borders, hexColor, normalizeColor } from './colors';
import { layout } from './layout';
import type { Doc } from './model';
import { drawDoc, type Source } from './render';
import './color-picker.css';

type Apply = (color: string) => void;

export function colorHeading(label: string, key: string, value: string, apply: Apply,
  sample: (title: string, apply: Apply) => void, say: (message: string) => void) {
  const hex = el('input', { type: 'text', id: `hex-${key}`, value: value.toUpperCase(),
    placeholder: tr('混在'), spellcheck: false, title: tr('カラーコード（#RRGGBB）') });
  hex.setAttribute('aria-label', tr('{0}のカラーコード', label));
  const reset = () => { hex.value = value.toUpperCase(); };
  hex.onchange = () => {
    const next = normalizeColor(hex.value);
    if (next) apply(next);
    else {
      reset();
      say(tr('カラーコードは #3366FF のように指定してください'));
    }
  };
  hex.onkeydown = e => {
    if (e.isComposing || (e.key !== 'Escape' && e.key !== 'Enter')) return;
    e.preventDefault();
    if (e.key === 'Escape') reset();
    hex.blur();
  };
  const button = el('button', { className: 'dropper', id: `pick-${key}`, title: tr('画像から色を選ぶ'),
    onclick: () => sample(tr('クリックで{0}を設定', label), apply) }, icon('dropper'));
  button.setAttribute('aria-label', tr('{0}を画像から選ぶ', label));
  return el('div', { className: 'row color-code' }, el('span', { textContent: label }), hex, button);
}

/** 選択枠の青線などが入らないよう、仕上がりの必要な部分だけを描く。 */
export function surroundingColor(source: Source, doc: Doc, area: Rect) {
  const content = doc.crop ?? { x: 0, y: 0, width: source.width, height: source.height };
  const canvas = el('canvas');
  const ctx = canvas.getContext('2d', { willReadFrequently: true })!;
  try {
    return backgroundColor(borders(area, content).map(({ x, y, width, height }) => {
      canvas.width = width;
      canvas.height = height;
      ctx.translate(-x, -y);
      drawDoc(ctx, source, doc);
      return ctx.getImageData(0, 0, width, height).data;
    }));
  } finally {
    canvas.width = 0;
  }
}

/** スポイトは画像内だけを参照し、書き出し後の 1 px 単位で選ぶ。 */
export function pickColor(source: Source, doc: Doc, locate: (event: MouseEvent) => Point | null,
  title: string, apply: (hex: string) => void, error: (message: string) => void) {
  const { outer, width, height } = layout(doc, { x: 0, y: 0, width: source.width, height: source.height });
  const sx = width / outer.width;
  const sy = height / outer.height;
  const pixels = el('canvas', { width: 11, height: 11 });
  const ctx = pixels.getContext('2d', { willReadFrequently: true })!;
  const chip = el('i');
  const value = el('output');
  const lens = el('div', { className: 'lens', hidden: true }, pixels, el('div', {}, chip, value));
  const notice = el('div', { className: 'notice' }, title, tr('　矢印で微調整 ・ Enter で決定 ・ Esc で中止'));
  const dialog = el('dialog', { id: 'color-picker' }, lens, notice);
  dialog.setAttribute('aria-label', title);
  let point: Point | null = null;
  let color = '';
  let pending = 0;
  function paint() {
    pending = 0;
    if (!point || !dialog.open) return;
    const { x, y } = point;
    try {
      ctx.setTransform(1, 0, 0, 1, 0, 0);
      ctx.fillStyle = '#fff';
      ctx.fillRect(0, 0, 11, 11);
      ctx.setTransform(sx, 0, 0, sy, 5 - x - sx * outer.x, 5 - y - sy * outer.y);
      drawDoc(ctx, source, doc);
      const rgb = ctx.getImageData(5, 5, 1, 1).data;
      color = hexColor(rgb[0]! * 65536 + rgb[1]! * 256 + rgb[2]!);
      chip.style.background = color;
      value.value = color.toUpperCase();
      lens.hidden = false;
    } catch {
      color = '';
      dialog.close();
      error(tr('色を読み取れませんでした'));
    }
  }
  function move(e: MouseEvent) {
    const p = locate(e);
    color = '';
    if (!p || p.x < outer.x || p.x >= outer.x + outer.width || p.y < outer.y || p.y >= outer.y + outer.height) {
      point = null;
      lens.hidden = true;
      return;
    }
    point = { x: Math.floor((p.x - outer.x) * sx), y: Math.floor((p.y - outer.y) * sy) };
    lens.style.left = (e.clientX + 176 < innerWidth ? e.clientX + 20 : e.clientX - 166) + 'px';
    lens.style.top = Math.min(e.clientY + 18, innerHeight - 195) + 'px';
    if (!pending) pending = requestAnimationFrame(paint);
  }
  function confirm() {
    if (!point) return;
    if (pending) {
      cancelAnimationFrame(pending);
      paint();
    }
    if (!color) return;
    dialog.close();
    apply(color);
  }
  dialog.onpointermove = move;
  dialog.onclick = e => { move(e); confirm(); };
  dialog.oncontextmenu = e => { e.preventDefault(); dialog.close(); };
  dialog.onkeydown = e => {
    e.stopPropagation();
    if (!point) return;
    if (e.key === 'Enter') {
      e.preventDefault();
      confirm();
      return;
    }
    const by = e.shiftKey ? 10 : 1;
    if (e.key === 'ArrowLeft') point.x = Math.max(0, point.x - by);
    else if (e.key === 'ArrowRight') point.x = Math.min(width - 1, point.x + by);
    else if (e.key === 'ArrowUp') point.y = Math.max(0, point.y - by);
    else if (e.key === 'ArrowDown') point.y = Math.min(height - 1, point.y + by);
    else return;
    e.preventDefault();
    if (!pending) pending = requestAnimationFrame(paint);
  };
  dialog.onclose = () => {
    cancelAnimationFrame(pending);
    pixels.width = 0;
    dialog.remove();
  };
  document.body.append(dialog);
  dialog.showModal();
}
