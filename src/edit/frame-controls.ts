import { tr } from '../i18n.ts';
import { el } from '../dom';
import { layout, type Frame } from './layout';
import type { Doc } from './model';
import type { Rect } from '../selection';

const PRESETS: [string, string, string][] = [
  [tr('白'), '#ffffff', ''],
  [tr('墨'), '#20242e', ''],
  [tr('空'), '#b8eaff', '#7587f4'],
  [tr('薄明'), '#ffd9b7', '#ad80e9'],
  [tr('若葉'), '#d1facd', '#5ccac9'],
];

export function frameControls(doc: Doc, full: Rect, change: (doc: Doc, final: boolean) => void) {
  const { width, height, scale, max, outer, content } = layout(doc, full);
  const setScale = (v: number) => {
    const next = Math.min(max, v);
    change({ ...doc, scale: next === 1 ? undefined : next }, true);
  };
  const field = (key: 'width' | 'height', label: string, value: number) => {
    const input = el('input', {
      type: 'number', id: 'output-' + key, min: '1', max: String(Math.round(max * outer[key])), value: String(value),
    });
    input.onchange = () => {
      const v = Math.round(input.valueAsNumber);
      if (v > 0) setScale(v / outer[key]);
      else input.value = String(value);
    };
    return el('label', {}, label, input);
  };
  const dimensions = el('div', { className: 'group' },
    el('div', { className: 'row' }, tr('仕上がりサイズ'), el('small', { textContent: tr('縦横比を固定') })),
    el('div', { className: 'fields' }, field('width', tr('幅'), width), field('height', tr('高さ'), height)),
    el('div', { className: 'segments' }, ...[0.5, 0.75, 1, 2].map((v) => {
      const b = el('button', { textContent: v * 100 + '%', disabled: v > max, onclick: () => setScale(v) });
      b.setAttribute('aria-pressed', String(scale === v));
      return b;
    })),
  );

  const { frame } = doc;
  const unit = Math.max(1, Math.round(Math.min(content.width, content.height) / 10));
  const set = (props: Partial<Frame>, final = true) => {
    change({
      ...doc,
      frame: { padding: unit, radius: Math.round(unit * 0.26), shadow: 30, color: '#ffffff', end: '', ...frame, ...props },
    }, final);
  };
  const reset = el('button', { className: 'bare', textContent: tr('なし'), onclick: () => change({ ...doc, frame: undefined }, true) });
  reset.setAttribute('aria-pressed', String(!frame));
  const colors = PRESETS.map(([label, color, end]) => {
    const b = el('button', { title: label, onclick: () => set({ color, end }) });
    b.style.background = end ? `linear-gradient(135deg, ${color}, ${end})` : color;
    b.setAttribute('aria-label', tr('背景色 ') + label);
    b.setAttribute('aria-pressed', String(frame?.color === color && frame.end === end));
    return b;
  });
  const custom = el('input', { id: 'frame-color', type: 'color', value: frame?.color ?? '#ffffff', title: tr('背景色を選ぶ') });
  custom.className = 'any';
  if (frame && !frame.end && !PRESETS.some(([, color]) => color === frame.color)) {
    custom.style.background = frame.color;
    custom.classList.add('chosen');
  }
  custom.setAttribute('aria-label', custom.title);
  custom.oninput = () => set({ color: custom.value, end: '' }, false);
  custom.onchange = () => set({ color: custom.value, end: '' });
  const background = el('div', { className: 'group' },
    el('div', { className: 'row' }, tr('背景'), reset),
    el('div', { className: 'swatches' }, ...colors, custom));
  if (!frame) return [background, dimensions];

  const slider = (key: 'padding' | 'radius' | 'shadow', label: string, limit: number) => {
    const value = String(frame[key]);
    const input = el('input', { type: 'range', id: 'frame-' + key, min: '0', max: String(Math.max(limit, frame[key])), value });
    input.setAttribute('aria-label', label);
    const number = el('input', { type: 'number', id: 'frame-n-' + key, min: '0', max: input.max, value });
    number.setAttribute('aria-label', label);
    input.oninput = () => {
      number.value = input.value;
      set({ [key]: input.valueAsNumber }, false);
    };
    input.onchange = () => set({ [key]: input.valueAsNumber });
    number.onchange = () => {
      input.value = number.value || value;
      set({ [key]: input.valueAsNumber });
    };
    return el('div', { className: 'group' },
      el('div', { className: 'row' }, label, el('span', { className: 'number' }, number, key === 'shadow' ? '%' : 'px')), input);
  };
  return [
    background,
    slider('padding', tr('余白'), Math.min(1024, Math.max(120, unit * 4))),
    slider('radius', tr('角の丸さ'), Math.min(160, Math.floor(Math.min(content.width, content.height) / 2))),
    slider('shadow', tr('影の濃さ'), 80),
    dimensions,
  ];
}
