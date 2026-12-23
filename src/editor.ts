import { listen } from '@tauri-apps/api/event';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { api, find, imageUrl, type Shot } from './api';
import { ICONS, el, icon, toaster } from './dom';
import * as m from './edit/model';
import { FONT, TEXT_PADDING, drawDoc, exportPng, measureText, sourceOf, type Source } from './edit/render';
import { move, resize, type Point, type Rect } from './selection';

type Tool = 'select' | 'crop' | m.ItemType;

const TOOLS: [Tool, string, string][] = [
  ['select', '選択', 'V'],
  ['crop', '切り抜き', 'C'],
  ['text', '文字', 'T'],
  ['arrow', '矢印', 'A'],
  ['shape', '図形', 'R'],
  ['pen', 'ペン', 'P'],
  ['marker', 'マーカー', 'H'],
  ['step', '番号', 'N'],
  ['mosaic', 'モザイク', 'M'],
  ['spot', '強調', 'S'],
];
const toolName = (t: Tool) => TOOLS.find(([k]) => k === t)?.[1] ?? '';

const COLORS: [string, string][] = [
  ['白', '#ffffff'],
  ['赤', '#e5342b'],
  ['黄', '#ffcc00'],
  ['緑', '#2fb457'],
  ['青', '#0066e6'],
  ['黒', '#1d1d1f'],
];

/** 道具ごとの設定。長さは画面上の大きさ（ポイント）で持ち、使うときに画像のピクセルへ直す */
type Style = Record<string, string | number | boolean>;
const LENGTHS = new Set(['size', 'outlineWidth', 'width', 'lineWidth', 'strength']);
const INITIAL: Record<m.ItemType, Style> = {
  text: { color: '#ffffff', size: 28, outline: true, outlineWidth: 6, outlineColor: '#e5342b', decoration: 'none' },
  arrow: { color: '#e5342b', width: 6, line: 'solid' },
  shape: { shape: 'rect', color: '#e5342b', lineWidth: 4, line: 'solid', fill: false },
  pen: { color: '#e5342b', width: 5 },
  marker: { color: '#ffcc00', width: 20 },
  step: { color: '#e5342b', size: 34, label: 'number' },
  mosaic: { mode: 'pixel', strength: 12 },
  spot: { dim: 50 },
};
const STYLE_KEY = 'pasharu.styles';
const styles = loadStyles();

function loadStyles(): Record<m.ItemType, Style> {
  const result = structuredClone(INITIAL);
  try {
    const saved = JSON.parse(localStorage.getItem(STYLE_KEY) ?? '{}') as Partial<Record<m.ItemType, Style>>;
    for (const type of Object.keys(result) as m.ItemType[]) {
      for (const [key, value] of Object.entries(saved[type] ?? {})) {
        if (typeof value === typeof result[type][key]) result[type][key] = value;
      }
    }
  } catch {
    // 読めなければ初期値を使う
  }
  return result;
}

const unit = () => devicePixelRatio;
const styleFor = (type: m.ItemType): Style =>
  Object.fromEntries(
    Object.entries(styles[type]).map(([k, v]) => [k, LENGTHS.has(k) && typeof v === 'number' ? v * unit() : v]),
  );

// ---------- 状態
const { mac } = await api.status();
document.body.classList.toggle('mac', mac);
let shot: Shot | null = null;
let source: Source | null = null;
let history = new m.History(m.emptyDoc());
let tool: Tool = 'select';
let selected: number | null = null;
let view = { x: 0, y: 0, scale: 1 };
let fitted = true;
/** 入力中の文字 */
let typing: { id: number; before: m.Doc } | null = null;
let drag: ((p: Point, square: boolean) => void) | null = null;
let endDrag: (() => void) | null = null;

const selectedItem = () => history.doc.items.find((i) => i.id === selected) ?? null;

// ---------- 画面
const recent = el('div', { className: 'list' });
const nav = el(
  'nav',
  {},
  el('h2', { textContent: '最近' }),
  recent,
  el('button', { textContent: 'すべて表示', onclick: () => run(api.openLibrary) }),
);
const title = el('h1');
const size = el('small');
const undoButton = el('button', { title: '元に戻す', onclick: undo }, icon('undo'));
const redoButton = el('button', { title: 'やり直す', onclick: redo }, icon('redo'));
const saveButton = el(
  'button',
  { title: 'ファイルに保存', onclick: () => shot && run(() => flush().then(() => api.save(shot!.id)), '保存しました') },
  icon('save'),
);
for (const b of [undoButton, redoButton, saveButton]) b.setAttribute('aria-label', b.title);
const header = el(
  'header',
  {},
  el('div', {}, title, size),
  el('div', { className: 'pill' }, undoButton, redoButton),
  el('div', { className: 'pill' }, saveButton),
  el('button', { className: 'primary', textContent: 'コピー', onclick: () => copy() }),
);
const canvas = el('canvas');
const ctx = canvas.getContext('2d')!;
const zoomButton = el('button', { id: 'zoom', title: '全体表示と 100% を切り替え', onclick: toggleZoom });
const toolbar = el(
  'div',
  { id: 'tools' },
  ...TOOLS.map(([key, name, letter]) => {
    const b = el('button', { title: `${name}（${letter}）`, onclick: () => setTool(key) }, icon(key as keyof typeof ICONS));
    b.setAttribute('aria-label', name);
    b.dataset.tool = key;
    return b;
  }),
);
const aside = el('aside');
const stage = el('div', { id: 'stage' }, canvas, el('div', { id: 'dock' }, zoomButton, toolbar), aside);
header.dataset.tauriDragRegion = '';
nav.dataset.tauriDragRegion = '';
find('#app').append(nav, el('main', {}, header, stage));
const { say, run } = toaster();

// ---------- 表示
const fullRect = (): Rect => ({ x: 0, y: 0, width: source?.width ?? 1, height: source?.height ?? 1 });
/** 画面に見せる範囲。切り抜き中だけ全体を見せる */
const region = (): Rect => (tool === 'crop' ? fullRect() : (history.doc.crop ?? fullRect()));

const toScreen = (p: Point): Point => ({ x: view.x + p.x * view.scale, y: view.y + p.y * view.scale });
const toImage = (e: MouseEvent): Point => {
  const box = canvas.getBoundingClientRect();
  return { x: (e.clientX - box.left - view.x) / view.scale, y: (e.clientY - box.top - view.y) / view.scale };
};

/** 道具と設定に隠れない範囲の中央に置く */
function place(scale: number) {
  const r = region();
  const area = { x: 28, y: 16, width: stage.clientWidth - 28 - 288, height: stage.clientHeight - 16 - 124 };
  view = {
    scale,
    x: area.x + (area.width - r.width * scale) / 2 - r.x * scale,
    y: area.y + (area.height - r.height * scale) / 2 - r.y * scale,
  };
  return area;
}

function fit() {
  const r = region();
  const area = place(1);
  place(Math.max(0.02, Math.min(area.width / r.width, area.height / r.height, 1 / unit())));
  fitted = true;
  requestDraw();
}

function toggleZoom() {
  const actual = 1 / unit();
  if (Math.abs(view.scale - actual) < 0.001) return fit();
  place(actual);
  fitted = false;
  requestDraw();
}

function zoomAt(at: Point, factor: number) {
  const scale = Math.min(Math.max(view.scale * factor, 0.05), 16);
  const k = scale / view.scale;
  view = { scale, x: at.x - (at.x - view.x) * k, y: at.y - (at.y - view.y) * k };
  fitted = false;
  requestDraw();
}

let drawing = false;
function requestDraw() {
  if (drawing) return;
  drawing = true;
  requestAnimationFrame(() => {
    drawing = false;
    draw();
  });
}

function draw() {
  const dpr = unit();
  const width = Math.round(stage.clientWidth * dpr);
  const height = Math.round(stage.clientHeight * dpr);
  if (canvas.width !== width || canvas.height !== height) Object.assign(canvas, { width, height });
  ctx.setTransform(1, 0, 0, 1, 0, 0);
  ctx.clearRect(0, 0, width, height);
  if (!source) return;
  const { doc } = history;
  const r = region();

  ctx.save();
  ctx.setTransform(dpr * view.scale, 0, 0, dpr * view.scale, dpr * view.x, dpr * view.y);
  ctx.save();
  ctx.shadowColor = 'rgb(20 30 40 / 0.3)';
  ctx.shadowBlur = 40 * dpr;
  ctx.shadowOffsetY = 12 * dpr;
  ctx.fillStyle = '#fff';
  ctx.fillRect(r.x, r.y, r.width, r.height);
  ctx.restore();
  ctx.beginPath();
  ctx.rect(r.x, r.y, r.width, r.height);
  ctx.clip();
  drawDoc(ctx, source, doc, mac && typing ? typing.id : null);
  ctx.restore();

  ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
  if (tool === 'crop') drawCrop(doc.crop ?? fullRect());
  else drawSelection();
  layoutText();
  zoomButton.textContent = `${Math.round(view.scale * dpr * 100)}%`;
}

function screenRect(r: Rect): Rect {
  return { ...toScreen(r), width: r.width * view.scale, height: r.height * view.scale };
}

function drawGrips(points: Point[]) {
  for (const p of points) {
    const s = toScreen(p);
    ctx.beginPath();
    ctx.arc(s.x, s.y, 5, 0, Math.PI * 2);
    ctx.fillStyle = '#fff';
    ctx.fill();
    ctx.lineWidth = 2;
    ctx.strokeStyle = '#0066e6';
    ctx.stroke();
  }
}

function drawSelection() {
  const item = selectedItem();
  if (!item || typing) return;
  if (item.type !== 'arrow') {
    const r = screenRect(m.boundsOf(item, measureText));
    ctx.lineWidth = 1.5;
    ctx.strokeStyle = '#0066e6';
    ctx.strokeRect(r.x, r.y, r.width, r.height);
  }
  drawGrips(m.gripsOf(item, measureText).map((g) => g.at));
}

function drawCrop(crop: Rect) {
  const all = screenRect(fullRect());
  const r = screenRect(crop);
  ctx.beginPath();
  ctx.rect(all.x, all.y, all.width, all.height);
  ctx.rect(r.x, r.y, r.width, r.height);
  ctx.fillStyle = 'rgb(8 18 28 / 0.55)';
  ctx.fill('evenodd');
  ctx.lineWidth = 1.5;
  ctx.strokeStyle = '#fff';
  ctx.strokeRect(r.x, r.y, r.width, r.height);
  drawGrips(m.rectGrips(crop).map((g) => g.at));
}

function renderHeader() {
  const r = history.doc.crop ?? fullRect();
  title.textContent = shot?.name ?? '';
  size.textContent = source ? `${r.width} × ${r.height}${m.isEmpty(history.doc) ? '' : '　編集済み'}` : '';
  undoButton.disabled = !history.canUndo;
  redoButton.disabled = !history.canRedo;
}

function render() {
  for (const b of toolbar.querySelectorAll<HTMLElement>('button')) {
    b.setAttribute('aria-pressed', String(b.dataset.tool === tool));
  }
  renderHeader();
  renderInspector();
  requestDraw();
}

// ---------- 変更と保存
let dirty = false;
let saveTimer = 0;
let saving: Promise<void> = Promise.resolve();

/** 変更を履歴に記録し、少し待ってから保存する */
function commit(before: m.Doc) {
  if (history.commit(before)) markDirty();
  render();
}

function markDirty() {
  dirty = true;
  clearTimeout(saveTimer);
  saveTimer = setTimeout(() => void run(save), 600);
}

function save(): Promise<void> {
  clearTimeout(saveTimer);
  if (!dirty || !shot || !source) return saving;
  dirty = false;
  const { id } = shot;
  const { doc } = history;
  const from = source;
  saving = saving
    .catch(() => undefined)
    .then(async () => {
      if (m.isEmpty(doc)) await api.clearEdits(id);
      else await api.saveEdits(id, JSON.stringify(doc), await exportPng(from, doc));
    })
    .catch((e: unknown) => {
      if (shot?.id === id) dirty = true;
      throw new Error(`編集内容を保存できませんでした: ${e instanceof Error ? e.message : String(e)}`);
    });
  return saving;
}

/** 入力中の文字も確定して、すべて保存する */
async function flush() {
  finishText();
  await save();
}

function undo() {
  finishText();
  if (history.undo()) afterTimeTravel();
}
function redo() {
  finishText();
  if (history.redo()) afterTimeTravel();
}
function afterTimeTravel() {
  if (!selectedItem()) selected = null;
  markDirty();
  if (fitted) fit();
  render();
}

const copy = () => shot && run(() => flush().then(() => api.copy(shot!.id)), 'コピーしました');

// ---------- 設定
function setTool(next: Tool) {
  finishText();
  const cropping = tool === 'crop' || next === 'crop';
  tool = next;
  selected = null;
  if (cropping) fit();
  render();
}

function select(id: number | null) {
  if (selected === id) return requestDraw();
  selected = id;
  render();
}

let styling: m.Doc | null = null;
/** 選んでいるものと、次に描くものの両方に設定を反映する */
function applyStyle(type: m.ItemType, patch: Style, final = true) {
  Object.assign(styles[type], patch);
  const before = (styling ??= history.doc);
  const scaled = Object.fromEntries(
    Object.entries(patch).map(([k, v]) => [k, LENGTHS.has(k) && typeof v === 'number' ? v * unit() : v]),
  );
  const target = selected ?? typing?.id;
  history.doc = {
    ...history.doc,
    items: history.doc.items.map((i) =>
      // 番号の種類が混ざると順序が分からなくなるので、すべてそろえる
      i.id === target || ('label' in patch && i.type === 'step') ? ({ ...i, ...scaled } as m.Item) : i,
    ),
  };
  if (!final) return requestDraw();
  styling = null;
  try {
    localStorage.setItem(STYLE_KEY, JSON.stringify(styles));
  } catch {
    // 設定を覚えられなくても編集は続けられる
  }
  if (typing) {
    // 文字の入力を終えたときに、まとめて 1 回の変更として記録する
    render();
    find<HTMLTextAreaElement>('textarea', stage).focus();
  } else commit(before);
}

function renderInspector() {
  const item = selectedItem();
  const type = item?.type ?? (tool === 'select' || tool === 'crop' ? null : tool);
  aside.replaceChildren(el('h2', { textContent: toolName(type ?? tool) }));
  if (type) aside.append(...controls(type, item));
  else if (tool === 'crop') {
    aside.append(el('p', { textContent: '残す範囲をドラッグして決めます。元の画像は残るので、あとから広げられます。' }));
    const reset = el('button', {
      textContent: '切り抜きを解除',
      disabled: !history.doc.crop,
      onclick: () => {
        const before = history.doc;
        history.doc = { ...before, crop: null };
        commit(before);
      },
    });
    aside.append(el('div', { className: 'pair' }, reset, el('button', { className: 'primary', textContent: '完了', onclick: () => setTool('select') })));
  } else {
    aside.append(
      el('p', { textContent: '文字や図形をクリックして選び、移動や大きさの変更をします。編集は自動で保存されます。' }),
      el('button', {
        textContent: '編集をすべて取り消す',
        disabled: m.isEmpty(history.doc),
        onclick: () => {
          const before = history.doc;
          history.doc = m.emptyDoc();
          commit(before);
          fit();
        },
      }),
    );
  }
  if (item && !typing) {
    const { id } = item;
    const change = (f: (doc: m.Doc) => m.Doc) => () => {
      const before = history.doc;
      history.doc = f(before);
      commit(before);
    };
    if (item.type !== 'mosaic' && item.type !== 'spot') {
      aside.append(
        el(
          'div',
          { className: 'pair' },
          el('button', { textContent: '一番手前へ', onclick: change((d) => m.reorder(d, id, 'front')) }),
          el('button', { textContent: '一番奥へ', onclick: change((d) => m.reorder(d, id, 'back')) }),
        ),
      );
    }
    aside.append(el('button', { className: 'danger', textContent: '削除', onclick: removeSelected }));
  }
}

function controls(type: m.ItemType, item: m.Item | null): HTMLElement[] {
  const current: Style = item
    ? (Object.fromEntries(
        Object.keys(styles[type]).map((k) => {
          const v = (item as unknown as Style)[k]!;
          return [k, LENGTHS.has(k) && typeof v === 'number' ? Math.round(v / unit()) : v];
        }),
      ) as Style)
    : styles[type];

  const swatches = (label: string, key: string, also: (color: string) => Style = () => ({})) =>
    el(
      'div',
      { className: 'group' },
      el('div', { textContent: label }),
      el(
        'div',
        { className: 'swatches' },
        ...COLORS.map(([name, color]) => {
          const b = el('button', { title: name, onclick: () => applyStyle(type, { [key]: color, ...also(color) }) });
          b.style.background = color;
          b.setAttribute('aria-label', `${label}: ${name}`);
          b.setAttribute('aria-pressed', String(current[key] === color));
          return b;
        }),
      ),
    );
  const slider = (label: string, key: string, min: number, max: number, suffix = '') => {
    const output = el('output', { textContent: `${String(current[key])}${suffix}` });
    const input = el('input', { type: 'range', id: `s-${key}`, min: String(min), max: String(max), value: String(current[key]) });
    input.oninput = () => {
      output.textContent = `${input.value}${suffix}`;
      applyStyle(type, { [key]: input.valueAsNumber }, false);
    };
    input.onchange = () => applyStyle(type, { [key]: input.valueAsNumber });
    const text = el('label', { textContent: label, htmlFor: input.id });
    return el('div', { className: 'group' }, el('div', { className: 'row' }, text, output), input);
  };
  const segments = (label: string, key: string, options: [string | boolean, string][]) =>
    el(
      'div',
      { className: 'group' },
      el('div', { textContent: label }),
      el(
        'div',
        { className: 'segments' },
        ...options.map(([value, text]) => {
          const b = el('button', { textContent: text, onclick: () => applyStyle(type, { [key]: value }) });
          b.setAttribute('aria-pressed', String(current[key] === value));
          return b;
        }),
      ),
    );
  const toggle = (label: string, key: string) => {
    const b = el('button', { className: 'switch', onclick: () => applyStyle(type, { [key]: !current[key] }) });
    b.setAttribute('role', 'switch');
    b.setAttribute('aria-label', label);
    b.setAttribute('aria-checked', String(current[key]));
    return el('div', { className: 'row' }, el('span', { textContent: label }), b);
  };
  const note = (text: string) => el('p', { textContent: text });
  const lines: [string, string][] = [
    ['solid', '実線'],
    ['dashed', '破線'],
    ['hand', '手描き'],
  ];

  switch (type) {
    case 'text': {
      const box = current.decoration === 'box';
      return [
        // 縁の色を自分で選んでいなければ、文字の色に合わせて見やすい色に変える
        swatches('色', 'color', (c): Style =>
          current.outlineColor === m.outlineFor(String(current.color)) ? { outlineColor: m.outlineFor(c) } : {},
        ),
        segments('飾り', 'decoration', [['none', 'なし'], ['shadow', '影'], ['box', '背景']]),
        ...(box ? [] : [toggle('縁取り', 'outline')]),
        ...(box || current.outline ? [swatches(box ? '背景の色' : '縁の色', 'outlineColor')] : []),
        ...(!box && current.outline ? [slider('縁の太さ', 'outlineWidth', 1, 24)] : []),
        slider('文字の大きさ', 'size', 10, 120),
      ];
    }
    case 'arrow':
      return [swatches('色', 'color'), slider('線の太さ', 'width', 1, 24), segments('線の種類', 'line', lines)];
    case 'shape':
      return [
        segments('形', 'shape', [['rect', '四角'], ['ellipse', '丸']]),
        swatches('色', 'color'),
        toggle('塗りつぶし', 'fill'),
        slider('線の太さ', 'lineWidth', 1, 24),
        segments('線の種類', 'line', lines),
      ];
    case 'pen':
      return [swatches('色', 'color'), slider('線の太さ', 'width', 1, 24)];
    case 'marker':
      return [swatches('色', 'color'), slider('線の太さ', 'width', 8, 60)];
    case 'step':
      return [
        segments('番号の種類', 'label', [['number', '1 2 3'], ['alphabet', 'A B C'], ['kana', 'ア イ ウ']]),
        swatches('色', 'color'),
        slider('大きさ', 'size', 20, 80),
        note('クリックした順に番号が付きます。途中を消すと、残りの番号は自動で詰まります。'),
      ];
    case 'mosaic':
      return [
        segments('隠し方', 'mode', [['pixel', 'モザイク'], ['blur', 'ぼかし'], ['fill', '塗り']]),
        ...(current.mode === 'fill' ? [] : [slider('粗さ', 'strength', 4, 40)]),
        note('パスワードなど大事な情報は「塗り」で隠すと確実です。元の画像は、このパソコンの履歴には残ります。'),
      ];
    case 'spot':
      return [slider('まわりの暗さ', 'dim', 10, 90, '%'), note('見てほしい場所を囲むと、まわりが暗くなります。')];
  }
}

function removeSelected() {
  if (selected === null) return;
  const before = history.doc;
  history.doc = m.removeItem(before, selected);
  selected = null;
  commit(before);
}

// ---------- 文字の入力
const textarea = el('textarea', { spellcheck: false });
textarea.setAttribute('aria-label', '文字');
textarea.setAttribute('autocapitalize', 'off');
textarea.setAttribute('autocorrect', 'off');

const typingItem = () => history.doc.items.find((i): i is m.TextItem => i.id === typing?.id && i.type === 'text');

function startText(item: m.TextItem, before: m.Doc) {
  typing = { id: item.id, before };
  selected = item.id;
  textarea.value = item.text;
  stage.append(textarea);
  render();
  layoutText();
  // クリックの既定の動作でフォーカスが外れないように、次の処理まで待つ
  setTimeout(() => {
    textarea.focus();
    textarea.setSelectionRange(textarea.value.length, textarea.value.length);
  });
}

function layoutText() {
  const item = typingItem();
  if (!item) return;
  const at = toScreen(item);
  const k = view.scale;
  const box = measureText(item);
  // WebView2 の入力欄は縁を文字の上に重ねてしまうので、文字は canvas に描き、入力欄にはカーソルだけを出す
  textarea.style.setProperty('-webkit-text-fill-color', mac ? 'currentcolor' : 'transparent');
  const boxed = mac && item.decoration === 'box';
  Object.assign(textarea.style, {
    left: `${at.x}px`,
    top: `${at.y}px`,
    // 変換中の文字は少し広いことがあるので余裕を持たせる
    width: `${(box.width + item.size) * k}px`,
    height: `${box.height * k}px`,
    padding: `0 ${item.size * TEXT_PADDING * k}px`,
    fontFamily: FONT,
    fontSize: `${item.size * k}px`,
    color: item.color,
    caretColor: '#0066e6',
    background: boxed ? item.outlineColor : 'none',
  });
  textarea.style.setProperty(
    '-webkit-text-stroke',
    mac && item.outline && !boxed ? `${item.outlineWidth * k}px ${item.outlineColor}` : '0',
  );
}

textarea.addEventListener('input', () => {
  const item = typingItem();
  if (!item) return;
  history.doc = m.replaceItem(history.doc, { ...item, text: textarea.value });
  requestDraw();
});
textarea.addEventListener('keydown', (e) => {
  e.stopPropagation();
  // 日本語入力の取り消しや確定では終えない
  if (e.isComposing || e.keyCode === 229) return;
  if (e.key === 'Escape' || (e.key === 'Enter' && (e.metaKey || e.ctrlKey))) {
    e.preventDefault();
    finishText();
  }
});

function finishText() {
  if (!typing) return;
  const { id, before } = typing;
  const item = typingItem();
  typing = null;
  styling = null;
  textarea.remove();
  if (!item?.text.trim()) {
    history.doc = m.removeItem(history.doc, id);
    selected = null;
  }
  commit(before);
}

// ---------- マウス操作
const GRAB = 9;
const near = (a: Point, p: Point) => Math.hypot(a.x - p.x, a.y - p.y) * view.scale <= GRAB;

function track(onMove: (p: Point, square: boolean) => void, before: m.Doc, onEnd: () => void = () => undefined) {
  drag = (p, square) => {
    onMove(p, square);
    requestDraw();
  };
  endDrag = () => {
    onEnd();
    commit(before);
  };
}

function put(item: m.Item) {
  const { doc } = history;
  const exists = doc.items.some((i) => i.id === item.id);
  history.doc = exists ? m.replaceItem(doc, item) : { ...doc, items: [...doc.items, item] };
}

function startMove(item: m.Item, from: Point, before: m.Doc) {
  track((p) => put(m.translate(item, p.x - from.x, p.y - from.y)), before);
}

function startCrop(p: Point) {
  const before = history.doc;
  const full = { x: fullRect().width, y: fullRect().height };
  const origin = before.crop ?? fullRect();
  const grip = m.rectGrips(origin).find((g) => near(g.at, p))?.grip;
  const within = p.x > origin.x && p.y > origin.y && p.x < origin.x + origin.width && p.y < origin.y + origin.height;
  const set = (crop: Rect) => (history.doc = { ...history.doc, crop });
  track(
    (to) => {
      const [dx, dy] = [to.x - p.x, to.y - p.y];
      if (grip) set(resize(origin, grip, dx, dy, full));
      else if (before.crop && within) set(move(origin, dx, dy, full));
      else set(m.dragRect(p, to, false));
    },
    before,
    () => {
      const crop = m.normalizeCrop(history.doc.crop, full);
      // 誤ってクリックしただけのときは、前の範囲に戻す
      const tiny = history.doc.crop && Math.min(history.doc.crop.width, history.doc.crop.height) * view.scale < 4;
      history.doc = { ...history.doc, crop: tiny ? before.crop : crop };
    },
  );
}

canvas.addEventListener('pointerdown', (e) => {
  if (e.button !== 0 || !source) return;
  (document.activeElement as HTMLElement | null)?.blur();
  if (typing) return finishText();
  canvas.setPointerCapture(e.pointerId);
  const p = toImage(e);
  const before = history.doc;
  const tolerance = 6 / view.scale;
  if (tool === 'crop') return startCrop(p);

  const current = selectedItem();
  const grip = current && m.gripsOf(current, measureText).find((g) => near(g.at, p));
  if (current && grip) {
    return track((to, square) => put(m.dragGrip(current, grip.grip, p, to, square, measureText)), before);
  }
  if (tool === 'select') {
    const hit = m.itemAt(before, p, tolerance, measureText);
    select(hit?.id ?? null);
    if (hit) startMove(hit, p, before);
    return;
  }
  if (current && current.type === tool && m.hits(current, p, tolerance, measureText)) {
    if (current.type === 'text') return startText(current, before);
    return startMove(current, p, before);
  }
  create(tool, p, before);
});

function create(type: m.ItemType, from: Point, before: m.Doc) {
  const id = m.nextId(before);
  const base = { id, type, ...styleFor(type) };
  if (type === 'text') {
    const hit = m.itemAt(before, from, 0, measureText);
    if (hit?.type === 'text') return startText(hit, before);
    const item = { ...base, text: '', x: from.x, y: from.y } as m.TextItem;
    // クリックした位置に文字の中央が来るようにする
    item.x -= item.size * TEXT_PADDING;
    item.y -= measureText(item).height / 2;
    put(item);
    return startText(item, before);
  }
  if (type === 'step') {
    const item = { ...base, x: from.x, y: from.y } as m.StepItem;
    put(item);
    select(id);
    return startMove(item, from, before);
  }
  if (type === 'pen' || type === 'marker') {
    selected = null;
    let points = [from];
    const draw = () => put({ ...base, points } as m.StrokeItem);
    draw();
    requestDraw();
    return track((p, straight) => {
      const last = points[points.length - 1]!;
      if (straight) points = [from, m.snapAngle(from, p)];
      else if (Math.hypot(p.x - last.x, p.y - last.y) * view.scale >= 1.5) points = [...points, p];
      draw();
    }, before);
  }
  selected = null;
  let far = false;
  track(
    (p, square) => {
      far ||= Math.hypot(p.x - from.x, p.y - from.y) * view.scale >= 4;
      if (!far) return;
      if (type === 'arrow') {
        const to = square ? m.snapAngle(from, p) : p;
        put({ ...base, x1: from.x, y1: from.y, x2: to.x, y2: to.y } as m.ArrowItem);
      } else put({ ...base, ...m.dragRect(from, p, square) } as m.Item);
    },
    before,
    () => (selected = far ? id : null),
  );
}

canvas.addEventListener('pointermove', (e) => {
  const p = toImage(e);
  if (drag) return drag(p, e.shiftKey);
  canvas.style.cursor = cursorAt(p);
});
function finishDrag() {
  const end = endDrag;
  drag = endDrag = null;
  end?.();
}
canvas.addEventListener('pointerup', finishDrag);
canvas.addEventListener('pointercancel', finishDrag);
canvas.addEventListener('dblclick', (e) => {
  const hit = m.itemAt(history.doc, toImage(e), 0, measureText);
  if (tool === 'select' && hit?.type === 'text' && !typing) startText(hit, history.doc);
});

const GRIP_CURSORS: Record<m.Grip, string> = {
  nw: 'nwse-resize', se: 'nwse-resize', ne: 'nesw-resize', sw: 'nesw-resize',
  n: 'ns-resize', s: 'ns-resize', e: 'ew-resize', w: 'ew-resize', start: 'pointer', end: 'pointer',
};
function cursorAt(p: Point): string {
  const item = selectedItem();
  const grips = tool === 'crop' ? m.rectGrips(history.doc.crop ?? fullRect()) : item ? m.gripsOf(item, measureText) : [];
  const grip = grips.find((g) => near(g.at, p));
  if (grip) return GRIP_CURSORS[grip.grip];
  if (tool === 'select') return m.itemAt(history.doc, p, 6 / view.scale, measureText) ? 'move' : 'default';
  return tool === 'text' ? 'text' : 'crosshair';
}

stage.addEventListener(
  'wheel',
  (e) => {
    if (aside.contains(e.target as Node)) return;
    e.preventDefault();
    if (e.ctrlKey || e.metaKey) {
      const box = canvas.getBoundingClientRect();
      zoomAt({ x: e.clientX - box.left, y: e.clientY - box.top }, Math.exp(-e.deltaY * 0.01));
    } else {
      view = { ...view, x: view.x - e.deltaX, y: view.y - e.deltaY };
      fitted = false;
      requestDraw();
    }
  },
  { passive: false },
);

// ---------- キー操作
const ARROWS: Record<string, [number, number]> = {
  ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1],
};
addEventListener('keydown', (e) => {
  if (e.isComposing) return;
  const command = e.metaKey || e.ctrlKey;
  const key = e.key.toLowerCase();
  const middle = { x: stage.clientWidth / 2, y: stage.clientHeight / 2 };
  const arrow = ARROWS[e.key];
  const item = selectedItem();
  if (command) {
    if (key === 'z') e.shiftKey ? redo() : undo();
    else if (key === 'y') redo();
    else if (key === 'c') void copy();
    else if (key === 's') saveButton.click();
    else if (key === '0') fit();
    else if (key === '=' || key === '+' || key === ';') zoomAt(middle, 1.25);
    else if (key === '-') zoomAt(middle, 0.8);
    else if (key === 'd' && item) {
      const before = history.doc;
      const id = m.nextId(before);
      put({ ...m.translate(item, 16 * unit(), 16 * unit()), id });
      selected = id;
      commit(before);
    } else return;
  } else if (key === 'escape') {
    if (selected !== null) select(null);
    else setTool('select');
  } else if (key === 'enter' && tool === 'crop') setTool('select');
  else if ((key === 'backspace' || key === 'delete') && item) removeSelected();
  else if (arrow && item && !(e.target instanceof HTMLInputElement)) {
    const before = history.doc;
    const step = (e.shiftKey ? 10 : 1) * unit();
    put(m.translate(item, arrow[0] * step, arrow[1] * step));
    commit(before);
  } else {
    const next = TOOLS.find(([, , letter]) => letter.toLowerCase() === key);
    if (!next || e.altKey) return;
    setTool(next[0]);
  }
  e.preventDefault();
});

// ---------- 画像を開く
async function refreshRecent() {
  const shots = (await api.listShots()).filter((s) => !s.trashed);
  shot = shots.find((s) => s.id === shot?.id) ?? shot;
  recent.replaceChildren(
    ...shots.slice(0, 12).map((s) => {
      const b = el(
        'button',
        { title: s.name, onclick: () => run(() => open(s.id)) },
        el('img', { alt: s.name, src: imageUrl('thumb', s.id, s.editedAt) }),
      );
      b.setAttribute('aria-current', String(s.id === shot?.id));
      return b;
    }),
  );
  renderHeader();
}

let opening = 0;
async function open(id: number) {
  if (id === shot?.id) return;
  const turn = ++opening;
  // 保存できなければ、失わないように今の画像を開いたままにする
  await flush();
  const image = new Image();
  image.crossOrigin = 'anonymous';
  image.src = imageUrl('original', id);
  const [json, shots] = await Promise.all([api.loadEdits(id), api.listShots(), image.decode()]);
  if (turn !== opening) return;
  const doc = m.parseDoc(json);
  await flush();
  shot = shots.find((s) => s.id === id) ?? null;
  source = sourceOf(image);
  history = new m.History(doc);
  tool = 'select';
  selected = null;
  fit();
  render();
  await refreshRecent();
}

async function openTarget() {
  const id = await api.editorTarget();
  if (id !== null) await open(id);
}

new ResizeObserver(() => (fitted ? fit() : requestDraw())).observe(stage);
void listen('shots-changed', () => run(refreshRecent));
void listen('editor-open', () => run(openTarget));
void listen('editor-flush', async () => {
  await run(flush);
  await api.editorFlushed();
});
void getCurrentWindow().onCloseRequested(async (e) => {
  try {
    await flush();
  } catch (error) {
    e.preventDefault();
    say(String(error));
  }
});

await run(openTarget);
