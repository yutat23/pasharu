import { tr } from './i18n.ts';
import { el } from './dom';
import { placeRegion, recordingSize, type Rect, type Point } from './selection';
import './region-size.css';

const presets = [[640, 360], [800, 600], [1024, 768], [1280, 720], [1920, 1080], [1080, 1080], [1080, 1920]] as const;
type Kind = 'region' | 'record' | 'scroll';

/** 数値は静止画では元のピクセル、録画では縮小する前の入力寸法。 */
export function specifyRegion(kind: Kind, display: Point, minimum: Point, initial: Rect | null,
  maxHeight: 720 | 1080, apply: (r: Rect) => void) {
  const key = 'region-size-' + kind;
  const dialog = el('dialog', { id: 'region-size' });
  const sizes = el('div', { className: 'presets' });
  const result = el('output');
  const center = el('button', { id: 'center-region', textContent: tr('中央に配置'), type: 'button' });
  const submit = el('button', { textContent: tr('範囲を設定'), className: 'primary', type: 'submit' });
  const cancel = el('button', { textContent: tr('キャンセル'), type: 'button', onclick: dismiss });
  const field = (id: string, min: number, max: number) => el('input', {
    type: 'number', id: 'region-' + id, min: String(min), max: String(max), step: '1', required: true,
  });
  const x = field('x', 0, display.x - 1);
  const y = field('y', 0, display.y - 1);
  const width = field('width', minimum.x, display.x);
  const height = field('height', minimum.y, display.y);
  const fixed = el('input', { type: 'checkbox' });
  const title = tr('位置と大きさを指定');
  function dismiss() {
    // close イベントを待つと、直後の Enter が非表示の送信ボタンに届いてしまう。
    dialog.close();
    dialog.remove();
  }
  dialog.setAttribute('aria-label', title);
  let ratio = 0;
  const read = (): Rect => ({ x: x.valueAsNumber, y: y.valueAsNumber, width: width.valueAsNumber, height: height.valueAsNumber });
  const fits = (w: number, h: number) => w >= minimum.x && w <= display.x && h >= minimum.y && h <= display.y;
  const label = (w: number, h: number) => w + ' × ' + h;
  function update() {
    const r = read();
    const valid = [x, y, width, height].every((i) => i.validity.valid);
    const outside = r.x + r.width > display.x || r.y + r.height > display.y;
    center.disabled = !width.validity.valid || !height.validity.valid;
    submit.disabled = !valid || outside;
    if (!valid) result.value = tr('画面内の整数を指定してください（最小 {0}）', label(minimum.x, minimum.y));
    else if (outside) result.value = tr('画面からはみ出します。位置を調整してください');
    else if (kind === 'record') {
      const size = recordingSize({ x: 0, y: 0, width: r.width / display.x, height: r.height / display.y }, display, maxHeight);
      if (Math.min(size.x, size.y) < 64) {
        result.value = tr('出力が 64 px 以上になるように範囲を広げてください');
        submit.disabled = true;
      } else result.value = tr('録画の仕上がり　') + label(size.x, size.y) + ' px';
    } else result.value = tr('撮影範囲　') + label(r.width, r.height) + ' px';
  }
  function set(r: Rect) {
    for (const [input, value] of [[x, r.x], [y, r.y], [width, r.width], [height, r.height]] as const) input.valueAsNumber = value;
    ratio = r.width / r.height;
    update();
  }
  const choose = (w: number, h: number) => {
    const pos = read();
    set(placeRegion(w, h, display, x.validity.valid && y.validity.valid ? pos : undefined));
    width.focus();
    width.select();
  };
  const preset = (w: number, h: number, prefix = '') => {
    sizes.append(el('button', { type: 'button', textContent: prefix + label(w, h), onclick: () => choose(w, h) }));
  };
  let last: Rect | undefined;
  try {
    const saved = JSON.parse(localStorage.getItem(key) ?? 'null') as { width: number; height: number } | null;
    if (saved && Number.isInteger(saved.width) && Number.isInteger(saved.height) && fits(saved.width,saved.height)) {
      last = placeRegion(saved.width, saved.height, display);
      preset(saved.width, saved.height, tr('前回 '));
    }
  } catch { /* 初期値を使う */ }
  for (const [w, h] of presets) if (fits(w,h) && (w !== last?.width || h !== last.height)) preset(w, h);
  const form = el('form', {},
    el('div', { className: 'title' }, el('h2', { textContent: title }), el('small', { textContent: tr('画面 ') + label(display.x, display.y) })),
    sizes,
    el('div', { className: 'fields' },
      el('label', {}, tr('幅'), width), el('label', {}, tr('高さ'), height),
      el('label', {}, 'X', x), el('label', {}, 'Y', y)),
    el('div', { className: 'row' }, el('label', {}, fixed, tr('縦横比を固定')), center),
    result, el('div', { className: 'actions' }, cancel, submit));
  sizes.hidden = !sizes.children.length;
  dialog.append(form);
  form.oninput = (e) => {
    if (e.target === fixed) ratio = width.valueAsNumber / height.valueAsNumber;
    if (fixed.checked && Number.isFinite(ratio) && ratio > 0) {
      if (e.target === width && width.validity.valid) height.valueAsNumber = Math.round(width.valueAsNumber / ratio);
      if (e.target === height && height.validity.valid) width.valueAsNumber = Math.round(height.valueAsNumber * ratio);
    }
    update();
  };
  center.onclick = () => {
    set(placeRegion(width.valueAsNumber, height.valueAsNumber, display));
    submit.focus();
  };
  form.onsubmit = (event) => {
    event.preventDefault();
    if (!dialog.open) return;
    update();
    if (submit.disabled) return;
    const r = read();
    try {
      localStorage.setItem(key, JSON.stringify({ width: r.width, height: r.height }));
    } catch { /* 寸法を記憶できないときも範囲指定は続ける */ }
    dismiss();
    apply(r);
  };
  dialog.oncancel = (e) => { e.preventDefault(); dismiss(); };
  const standard = placeRegion(Math.min(640, display.x), Math.min(360, display.y), display);
  set(initial ?? last ?? standard);
  dialog.onclose = () => dialog.remove();
  document.body.append(dialog);
  dialog.showModal();
  width.focus();
  width.select();
  return dialog;
}
