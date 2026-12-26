import { tr } from './i18n.ts';
import { listen } from '@tauri-apps/api/event';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { api, find, imageUrl, type Font, type OcrSource, type PictureSource, type Shot } from './api';
import { ICONS, el, icon, toaster } from './dom';
import { showOcr } from './ocr';
import { dropImages } from './drop-images';
import * as m from './edit/model';
import { align, enclosed, moveItems, pasteItems, type Alignment } from './edit/arrange';
import { layout } from './edit/layout';
import { frameControls } from './edit/frame-controls';
import { layerList } from './edit/layers';
import { restyle, type Style } from './edit/appearance';
import { guideTargets, type Guides } from './edit/guides';
import { redact } from './edit/redact';
import { TEXT_PADDING, drawDoc, exportPng, fontFamily, measureText, sourceOf, type Source } from './edit/render';
import { colorHeading, pickColor, surroundingColor } from './edit/color-picker';
import { move, resize, type Point, type Rect } from './selection';

type HeadStyle = m.HeadStyle;
type Tool = 'select' | 'crop' | 'erase' | Exclude<m.ItemType, 'picture'>;

// 一時編集には履歴の ID がない。通常の編集画面と同時に開いても書き込み先を共有しない。
const editorWindow = getCurrentWindow();
const draft = editorWindow.label.startsWith('draft-');

const TOOLS: [Tool, string, string][] = [
  ['select', tr('選択'), 'V'],
  ['crop', tr('切り抜き'), 'C'],
  ['text', tr('文字'), 'T'],
  ['bubble', tr('吹き出し'), 'B'],
  ['arrow', tr('矢印'), 'A'],
  ['ruler', tr('寸法線'), 'D'],
  ['shape', tr('図形'), 'R'],
  ['pen', tr('ペン'), 'P'],
  ['marker', tr('マーカー'), 'H'],
  ['step', tr('番号・スタンプ'), 'N'],
  ['loupe', tr('ルーペ'), 'L'],
  ['mosaic', tr('モザイク'), 'M'],
  ['erase', tr('背景色で消す'), 'E'],
  ['spot', tr('強調'), 'S'],
];
const toolName = (t: Tool | 'picture') => t === 'picture' ? tr('挿入画像') : TOOLS.find(([k]) => k === t)?.[1] ?? '';

const COLORS: [string, string][] = [
  [tr('白'), '#ffffff'],
  [tr('赤'), '#e5342b'],
  [tr('黄'), '#ffcc00'],
  [tr('緑'), '#2fb457'],
  [tr('青'), '#0066e6'],
  [tr('黒'), '#1d1d1f'],
];

/** 道具ごとの設定。長さは画面上の大きさ（ポイント）で持ち、使うときに画像のピクセルへ直す */
const LENGTHS = new Set([
  'size', 'outlineWidth', 'width', 'lineWidth', 'strength', 'radius', 'spacing', 'boxPadding', 'boxRadius', 'borderWidth',
]);
const LINE: Style = { line: 'solid', detail: 100 };
const TEXT: Style = {
  color: '#ffffff', font: '', size: 28, weight: 700, italic: false, align: 'left', lineHeight: 140, spacing: 0,
  outline: true, outlineWidth: 6, outlineColor: '#e5342b',
  box: false, boxColor: '#1d1d1f', boxOpacity: 100, boxPadding: 4, boxRadius: 8, shadow: false, opacity: 100,
};
const INITIAL: Record<m.ItemType, Style> = {
  picture: { color: '#ffffff', radius: 0, borderWidth: 0, shadow: false, opacity: 100, keepRatio: true },
  text: TEXT,
  bubble: { ...TEXT, size: 20, outline: false, box: true, boxColor: '#0066e6', boxPadding: 9, boxRadius: 12, shadow: true },
  ruler: { width: 2, color: '#0066e6', size: 15, opacity: 100, shadow: false },
  arrow: {
    color: '#e5342b', width: 6, body: 'line', head: 'triangle', tail: 'none', headSize: 100, bend: 0,
    ...LINE, shadow: false, opacity: 100,
  },
  shape: {
    shape: 'rect', color: '#e5342b', lineWidth: 4, radius: 8, fill: false, fillColor: '#ffcc00', fillOpacity: 40,
    ...LINE, shadow: false, opacity: 100,
  },
  pen: { color: '#e5342b', width: 5, ...LINE, shadow: false, opacity: 100 },
  marker: { color: '#ffcc00', width: 20, cap: 'round', opacity: 45, shadow: false },
  step: {
    color: '#e5342b', textColor: '#ffffff', size: 34, shape: 'circle', label: 'number', stamp: 'number', start: 1,
    border: 16, borderColor: '#ffffff', shadow: true, opacity: 100,
  },
  loupe: {
    zoom: 200, size: 160, aspect: 100, shape: 'ellipse', radius: 12, color: '#e5342b', borderWidth: 4,
    frame: true, link: true, smooth: true, shadow: true, opacity: 100,
  },
  mosaic: { mode: 'pixel', strength: 12, shape: 'rect', radius: 0, color: '#1d1d1f', cover: false, shadow: false, opacity: 100 },
  spot: { dim: 50, shape: 'rect', radius: 8, borderWidth: 0, borderColor: '#ffffff', shadow: false, opacity: 100 },
};
const STYLE_KEY = 'pasharu.styles.2';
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
document.body.classList.toggle('mac', (await api.status()).mac);
let shot: Shot | null = null;
let source: Source | null = null;
let history = new m.History(m.emptyDoc());
let tool: Tool = 'select';
let selected = new Set<number>();
let marquee: Rect | null = null;
let guides: Guides = {};
let snap = localStorage.getItem('pasharu.snap') !== 'off';
let copiedItems: m.Item[] = [];
let panning = false;
let view = { x: 0, y: 0, scale: 1 };
let fitted = true;
/** 入力中の文字 */
let typing: { id: number; before: m.Doc } | null = null;
type Drag = (p: Point, square: boolean, free: boolean) => void;
let drag: Drag | null = null;
let endDrag: (() => void) | null = null;

const selectedItems = () => history.doc.items.filter((i) => selected.has(i.id) && m.editable(i));
const selectedItem = () => selected.size === 1 ? history.doc.items.find((i) => selected.has(i.id)) ?? null : null;
const choose = (id: number | null) => { selected = new Set(id === null ? [] : [id]); };

// ---------- 画面
const recent = el('div', { className: 'list' });
const layers = layerList(recent, toolName, (id, action) => {
  finishText();
  finishStyling();
  const item = history.doc.items.find((i) => i.id === id);
  if (!item) return;
  if (action === 'hide' || action === 'lock') {
    selected.delete(id);
    changeSelection((doc) => m.replaceItem(doc, action === 'lock'
      ? { ...item, locked: !item.locked || undefined }
      : { ...item, hidden: !item.hidden || undefined }));
    return;
  }
  if (tool === 'crop') setTool('select');
  tool = 'select';
  if (action === 'select') select(id);
  else toggleSelection(id);
});
const nav = draft
  ? el('nav', {}, el('strong', { className: 'draft-heading', textContent: tr('注釈') }), layers.list,
    el('p', { className: 'draft-note', textContent: tr('履歴には残りません。閉じると元画像と編集内容を破棄します。') }))
  : el('nav', {}, layers.tabs, recent, layers.list,
    el('button', { textContent: tr('すべて表示'), onclick: () => run(api.openLibrary) }));
if (draft) layers.show(true);
const title = el('h1');
const size = el('small');
const undoButton = el('button', { title: tr('元に戻す'), onclick: undo }, icon('undo'));
const redoButton = el('button', { title: tr('やり直す'), onclick: redo }, icon('redo'));
const saveButton = el(
  'button',
  { title: tr('PNG で保存'), onclick: () => withSavedShot(api.save, tr('保存しました')) },
  icon('save'),
);
const jpegButton = el('button', {
  className: 'jpeg', title: tr('JPEG で保存'), textContent: 'JPEG', onclick: () => withSavedShot((id) => api.save(id, true), tr('JPEG で保存しました')),
});
const keysButton = el('button', { title: tr('キーボードショートカット'), onclick: showKeys }, icon('keys'));
const pinButton = el('button', { title: tr('最前面にピン留め'), onclick: () => withSavedShot(api.pin, tr('ピン留めしました')) }, icon('pin'));
const ocrButton = el('button', {
  title: tr('文字を抽出（OCR）'),
  onclick: () => run(() => recognize(false)),
}, icon('ocr'));
for (const b of [undoButton, redoButton, saveButton, jpegButton, keysButton, pinButton, ocrButton]) b.setAttribute('aria-label', b.title);
const zoomButton = el('button', { id: 'zoom', title: tr('全体表示と 100% を切り替え'), onclick: toggleZoom });
const copyButton = el('button', { className: 'primary', textContent: draft ? tr('コピーして閉じる') : tr('コピー'),
  disabled: draft, onclick: () => copy() });
const header = el(
  'header',
  {},
  el('div', {}, title, size),
  el('div', { className: 'pill' }, keysButton, ...(draft ? [] : [pinButton]), ocrButton),
  zoomButton,
  el('div', { className: 'pill' }, undoButton, redoButton),
  ...(draft ? [] : [el('div', { className: 'pill' }, saveButton, jpegButton)]),
  copyButton,
);
const canvas = el('canvas');
const ctx = canvas.getContext('2d')!;
const toolbar = el(
  'div',
  { id: 'tools' },
  ...TOOLS.map(([key, name, letter]) => {
    const b = el('button', { title: tr('{0}（{1}）', name, letter), onclick: () => setTool(key) }, icon(key as keyof typeof ICONS));
    b.setAttribute('aria-label', name);
    b.dataset.tool = key;
    return b;
  }),
);
const aside = el('aside');
const stage = el('div', { id: 'stage' }, canvas, el('div', { id: 'dock' }, toolbar), aside);
header.dataset.tauriDragRegion = '';
nav.dataset.tauriDragRegion = '';
find('#app').append(nav, el('main', {}, header, stage));
const { say, run } = toaster();

// ---------- 表示
const fullRect = (): Rect => ({ x: 0, y: 0, width: source?.width ?? 1, height: source?.height ?? 1 });
/** 画面に見せる範囲。切り抜き中だけ全体を見せる */
const region = (): Rect => (tool === 'crop' ? fullRect() : (history.doc.crop ?? fullRect()));
const output = () => layout(history.doc, fullRect());
const viewport = () => tool === 'crop' ? fullRect() : output().outer;
const outputScale = () => tool === 'crop' ? 1 : output().scale;

const toScreen = (p: Point): Point => ({ x: view.x + p.x * view.scale, y: view.y + p.y * view.scale });
const toImage = (e: Pick<MouseEvent, 'clientX' | 'clientY'>): Point => {
  const box = canvas.getBoundingClientRect();
  return { x: (e.clientX - box.left - view.x) / view.scale, y: (e.clientY - box.top - view.y) / view.scale };
};

/** 道具と設定に隠れない範囲の中央に置く */
function place(scale: number) {
  const r = viewport();
  const area = { x: 16, y: 8, width: stage.clientWidth - 16 - 280, height: stage.clientHeight - 8 - 84 };
  view = {
    scale,
    x: area.x + (area.width - r.width * scale) / 2 - r.x * scale,
    y: area.y + (area.height - r.height * scale) / 2 - r.y * scale,
  };
  return area;
}

/** 全体が入る、できるだけ大きな倍率にする。小さな画像はぼやけすぎないように 200% までにとどめる */
function fit() {
  const r = viewport();
  const area = place(1);
  place(Math.max(0.01, Math.min(area.width / r.width, area.height / r.height, 2 / unit())));
  fitted = true;
  requestDraw();
}

function toggleZoom() {
  const actual = outputScale() / unit();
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
  const r = viewport();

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
  drawDoc(ctx, source, doc, tool === 'crop');
  ctx.restore();

  ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
  if (tool === 'crop') drawCrop(doc.crop ?? fullRect());
  else drawSelection();
  layoutText();
  zoomButton.textContent = `${Math.round(view.scale * dpr * 100 / outputScale())}%`;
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
  if (typing) return;
  ctx.lineWidth = 1.5;
  ctx.strokeStyle = '#0066e6';
  for (const item of selectedItems()) {
    if (selected.size > 1 || (item.type !== 'arrow' && item.type !== 'ruler')) {
      const r = screenRect(m.boundsOf(item, measureText));
      ctx.strokeRect(r.x, r.y, Math.max(r.width, 2), Math.max(r.height, 2));
    }
    if (selected.size === 1) drawGrips(m.gripsOf(item, measureText).map((g) => g.at));
  }
  if (marquee) {
    const r = screenRect(marquee);
    ctx.fillStyle = 'rgb(0 102 230 / 0.1)';
    ctx.fillRect(r.x, r.y, r.width, r.height);
    ctx.strokeRect(r.x, r.y, r.width, r.height);
  }
  if (guides.x !== undefined || guides.y !== undefined) {
    const r = screenRect(region());
    ctx.save();
    ctx.strokeStyle = '#ff237d';
    ctx.lineWidth = 1;
    ctx.setLineDash([5, 3]);
    ctx.beginPath();
    if (guides.x !== undefined) {
      const x = view.x + guides.x * view.scale;
      ctx.moveTo(x, r.y);
      ctx.lineTo(x, r.y + r.height);
    }
    if (guides.y !== undefined) {
      const y = view.y + guides.y * view.scale;
      ctx.moveTo(r.x, y);
      ctx.lineTo(r.x + r.width, y);
    }
    ctx.stroke();
    ctx.restore();
  }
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
  const r = output();
  title.textContent = draft ? tr('編集してコピー（履歴なし）') : shot ? shot.name + (shot.trashed ? tr('（ごみ箱）') : '') : '';
  size.textContent = source ? `${r.width} × ${r.height}${m.isEmpty(history.doc) ? '' : tr('　編集済み')}` : '';
  undoButton.disabled = !history.canUndo;
  redoButton.disabled = !history.canRedo;
}

function render() {
  for (const b of toolbar.querySelectorAll<HTMLElement>('button')) {
    b.setAttribute('aria-pressed', String(b.dataset.tool === tool));
  }
  renderHeader();
  layers.update(history.doc, selected);
  renderInspector();
  requestDraw();
}

// ---------- 変更と保存
let dirty = false;
let saveTimer = 0;
let saving: Promise<void> = Promise.resolve();

/** 変更を履歴に記録し、少し待ってから保存する */
function commit(before: m.Doc) {
  if (history.commit(before) || dirty) markDirty();
  render();
}

function markDirty() {
  if (draft) return;
  dirty = true;
  clearTimeout(saveTimer);
  saveTimer = setTimeout(() => {
    // ドラッグ中や文字の変換中の仮の状態を保存しない
    if (endDrag || typing || styling) return;
    void run(save);
  }, 600);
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
      throw new Error(tr('編集内容を保存できませんでした: {0}', e instanceof Error ? e.message : String(e)));
    });
  return saving;
}

/** 入力中の文字も確定して、すべて保存する */
async function flush() {
  const id = shot?.id;
  // 大きな画像を PNG にしている間に追加された塗りつぶしなども反映してから渡す。
  // 後続の自動保存が既に始まっていると dirty は false に戻っている。
  while (id !== undefined && shot?.id === id) {
    finishDrag();
    finishText();
    finishStyling();
    const pending = save();
    await pending;
    if (pending === saving && !dirty && !endDrag && !typing && !styling) return;
  }
}

function undo() {
  finishText();
  finishStyling();
  if (history.undo()) afterTimeTravel();
}
function redo() {
  finishText();
  finishStyling();
  if (history.redo()) afterTimeTravel();
}
function afterTimeTravel() {
  selected = new Set(selectedItems().map((i) => i.id));
  markDirty();
  if (fitted) fit();
  render();
}

function withSavedShot(action: (id: number) => Promise<unknown>, message: string) {
  const id = shot?.id;
  if (id !== undefined) return run(() => flush().then(() => action(id)), message);
}

function copy() {
  if (!draft) return withSavedShot(api.copy, tr('コピーしました'));
  if (!source || copyButton.disabled) return;
  const from = source;
  finishDrag();
  finishText();
  finishStyling();
  const app = find('#app');
  app.inert = copyButton.disabled = true;
  copyButton.textContent = tr('コピー中…');
  return run(async () => {
    try {
      await api.copyRendered(await exportPng(from, history.doc));
      await editorWindow.destroy();
    } finally {
      app.inert = copyButton.disabled = false;
      copyButton.textContent = tr('コピーして閉じる');
    }
  });
}

async function recognize(pickFirst: boolean) {
  if (!source || document.querySelector('dialog[open]')) return;
  if (draft) {
    finishDrag();
    finishText();
    finishStyling();
  } else await flush();
  const id = shot?.id;
  const before = history.doc;
  const { showLinePicker } = await import('./edit/line-picker');
  let input: OcrSource;
  let url: string;
  if (draft) {
    const png = await exportPng(source, before);
    if (history.doc !== before) return say(tr('画像が変更されました。もう一度お試しください'));
    input = { kind: 'draft', png };
    url = URL.createObjectURL(new Blob([png], { type: 'image/png' }));
  } else {
    if (id === undefined) return;
    const current = (await api.listShots(id)).find((s) => s.id === id);
    if (!current || shot?.id !== id || history.doc !== before) return;
    input = { kind: 'shot', id };
    url = imageUrl('image', id, current.editedAt);
  }
  const modal = showOcr(input, undefined, (lines, close) => {
    showLinePicker(url, lines, (regions) => {
      close();
      if (shot?.id !== id || history.doc !== before) return say(tr('画像が変更されました。もう一度お試しください'));
      const next = redact(before, fullRect(), regions);
      if (next === before) return say(tr('隠す範囲を確認してください'));
      setTool('select');
      history.doc = next;
      selected = new Set(next.items.slice(before.items.length).map((i) => i.id));
      commit(before);
      say(tr('塗りつぶした範囲を確認してください'));
    });
  }, pickFirst);
  if (draft) {
    if (modal) modal.addEventListener('close', () => URL.revokeObjectURL(url), { once: true });
    else URL.revokeObjectURL(url);
  }
}

async function transform() {
  const id = shot?.id;
  if (id === undefined) return;
  await flush();
  const [module, shots] = await Promise.all([import('./edit/transform'), api.listShots(id)]);
  if (shot?.id !== id) return;
  const current = shots.find((s) => s.id === id);
  if (!current || current.trashed) throw new Error(tr('ごみ箱の画像は元に戻してから加工してください'));
  module.showTransform(current, shots, (created) => {
    if (shot?.id === id) void run(() => open(created), tr('新しい画像を作成しました'));
  });
}

let inserting = false;
if (!draft) dropImages(say, async (drop) => {
  if (!source || inserting) return say(tr('画像の読み込み後にもう一度ドロップしてください'));
  const point = toImage(drop);
  const r = region();
  const inside = point.x >= r.x && point.x <= r.x + r.width && point.y >= r.y && point.y <= r.y + r.height;
  await insertPicture({ kind: 'dropped', ticket: drop.ticket }, inside ? point : undefined);
});
async function insertPicture(from: PictureSource, center?: Point) {
  if (draft || !source || inserting) return false;
  const target = source;
  inserting = true;
  try {
    const picture = await api.addPicture(from);
    if (!picture || target !== source) return false;
    const { id, width, height } = picture;
    const item = { ...styleFor('picture'), type: 'picture', asset: id, naturalWidth: width, naturalHeight: height } as m.PictureItem;
    await (await import('./edit/picture')).loadPictures(target, [item]);
    if (target !== source) return false;
    finishDrag();
    setTool('select');
    const before = history.doc;
    const r = region();
    const scale = Math.min(1, r.width * 0.65 / width, r.height * 0.65 / height);
    item.id = m.nextId(before);
    item.width = Math.max(1, width * scale);
    item.height = Math.max(1, height * scale);
    const x = center?.x ?? r.x + r.width / 2;
    const y = center?.y ?? r.y + r.height / 2;
    item.x = Math.max(r.x, Math.min(r.x + r.width - item.width, Math.round(x - item.width / 2)));
    item.y = Math.max(r.y, Math.min(r.y + r.height - item.height, Math.round(y - item.height / 2)));
    history.doc = { ...before, items: [...before.items, item] };
    choose(item.id);
    commit(before);
    if (picture.reduced) say(tr('大きな画像を {0} × {1} に縮小して取り込みました', width, height));
    return true;
  } finally {
    inserting = false;
  }
}

async function choosePicture() {
  if (!shot || inserting) return;
  const id = shot.id;
  const [module, recent] = await Promise.all([import('./edit/picture'), api.listShots(id)]);
  if (shot?.id === id) module.choosePicture(id, recent, insertPicture);
}

// ---------- 設定
function setTool(next: Tool) {
  finishText();
  finishStyling();
  const cropping = tool === 'crop' || next === 'crop';
  tool = next;
  choose(null);
  aside.scrollTop = 0;
  if (cropping) fit();
  render();
}

function sampleColor(title: string, apply: (color: string) => void) {
  if (!source || drag || tool === 'crop') return;
  finishStyling();
  const { doc } = history;
  const original = source;
  const locate = (e: MouseEvent) => {
    const inside = (element: HTMLElement) => {
      const r = element.getBoundingClientRect();
      return e.clientX >= r.left && e.clientX < r.right && e.clientY >= r.top && e.clientY < r.bottom;
    };
    return inside(canvas) && !inside(aside) && !inside(toolbar) ? toImage(e) : null;
  };
  pickColor(original, doc, locate, title, (color) => {
    if (source !== original || history.doc !== doc) return say(tr('画像が変わりました。色を選び直してください'));
    apply(color);
  }, say);
}

function copyColor() {
  sampleColor(tr('クリックで色をコピー'), color => {
    const hex = color.toUpperCase();
    void run(() => api.copyText(hex), tr('{0} をコピーしました', hex));
  });
}

/** 色だけを保存するので、挿入画像や元画像が変わっても隠した箇所は透けない。 */
function matchBackground(doc: m.Doc, ids: Set<number>) {
  if (!source) return doc;
  const image = source;
  let failed = false;
  const items = doc.items.map((item): m.Item => {
    if (item.type !== 'mosaic' || !ids.has(item.id)) return item;
    let color: string | null = null;
    try {
      color = surroundingColor(image, doc, item);
    } catch {
      // 読み出せない場合にも塗りを解除しない。
    }
    if (!color) {
      failed = true;
      return item;
    }
    return { ...item, mode: 'fill', color };
  });
  if (failed) say(tr('背景色を特定できない範囲があります。「塗り」のスポイトで色を選べます'));
  return { ...doc, items };
}

function select(id: number | null) {
  choose(id);
  aside.scrollTop = 0;
  render();
}

function toggleSelection(id: number) {
  if (selected.has(id)) selected.delete(id);
  else selected.add(id);
  aside.scrollTop = 0;
  render();
}

let styling: m.Doc | null = null;
/** つまみや色の調整が途中なら、そこまでを 1 回の変更として記録する */
function finishStyling() {
  if (!styling) return;
  const before = styling;
  styling = null;
  commit(before);
}
/** 選んでいるものと、次に描くものの両方に設定を反映する */
function applyStyle(type: m.ItemType, patch: Style, final = true) {
  if (selected.size < 2) Object.assign(styles[type], patch);
  const before = (styling ??= history.doc);
  const scaled = Object.fromEntries(
    Object.entries(patch).map(([k, v]) => [k, LENGTHS.has(k) && typeof v === 'number' ? v * unit() : v]),
  );
  history.doc = restyle(before, selected, type, scaled, fullRect());
  if (!final) return requestDraw();
  styling = null;
  try {
    if (!draft) localStorage.setItem(STYLE_KEY, JSON.stringify(styles));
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
  // 作り直しても、操作していた場所とスクロール位置を保つ
  const focused = aside.contains(document.activeElement) ? document.activeElement?.id : '';
  const { scrollTop } = aside;
  buildInspector();
  aside.scrollTop = scrollTop;
  if (focused) document.getElementById(focused)?.focus({ preventScroll: true });
}

function buildInspector() {
  const item = selectedItem();
  if (selected.size > 1) {
    const items = selectedItems();
    const mixed = items.some((i) => i.type !== items[0]?.type);
    const targets = mixed ? items.filter((i) => m.layer(i) === 3 || i.type === 'picture') : items;
    const first = targets[0];
    aside.replaceChildren(
      el('h2', { textContent: tr('{0} 個の注釈を選択中', selected.size) }),
      ...arrangementControls(),
      ...(first ? [el('details', {
        className: 'batch', open: batchOpen,
        ontoggle: (e) => { batchOpen = (e.target as HTMLDetailsElement).open; },
      }, el('summary', { textContent: mixed ? tr('まとめて変更（{0} 個）', targets.length) : toolName(first.type) + tr('をまとめて変更') }),
      ...controls(first.type, first, targets, mixed))] : []),
      ...selectionControls(),
      el('p', { textContent: tr('Shift を押しながらクリックすると、選択に追加したり外したりできます。') }),
    );
    return;
  }
  const type = item?.type ?? (tool === 'select' || tool === 'crop' ? null : tool);
  aside.replaceChildren(el('h2', { textContent: toolName(tool === 'erase' ? tool : (type ?? tool)) }));
  if (type === 'erase') {
    aside.append(el('p', { textContent: tr('消したい文字や図をドラッグで囲みます。周囲と同じ色で塗りつぶします。') }),
      el('p', { textContent: tr('単色の背景に向いています。背景色を特定できないときは黒で塗ります。色と範囲はあとから調整できます。') }));
  }
  else if (type) aside.append(...controls(type, item));
  else if (tool === 'crop') {
    aside.append(el('p', { textContent: tr('残す範囲をドラッグして決めます。元の画像は残るので、あとから広げられます。') }), ...cropControls());
    const reset = el('button', {
      textContent: tr('切り抜きを解除'),
      disabled: !history.doc.crop,
      onclick: () => {
        const before = history.doc;
        history.doc = { ...before, crop: null };
        commit(before);
      },
    });
    aside.append(el('div', { className: 'pair' }, reset, el('button', { className: 'primary', textContent: tr('完了'), onclick: () => setTool('select') })));
  } else {
    aside.replaceChildren(el('h2', { textContent: tr('画像') }));
    const guideToggle = el('button', { className: 'switch', id: 'guide-toggle', onclick: toggleGuides });
    guideToggle.setAttribute('role', 'switch');
    guideToggle.setAttribute('aria-label', tr('位置合わせガイド'));
    guideToggle.setAttribute('aria-checked', String(snap));
    aside.append(
      el('div', { className: 'group' },
        el('button', { hidden: draft, id: 'insert-picture', textContent: tr('画像を重ねる…'), title: tr('画像を重ねる（I またはドロップ）'), onclick: () => run(choosePicture) }),
        el('button', { id: 'copy-color', textContent: tr('色をコピー'), title: tr('色をコピー（Y）'), onclick: copyColor }),
        el('button', { hidden: draft, id: 'transform-image', textContent: tr('中抜き・回転・連結'), title: tr('加工して新しい画像を作成（K）'), onclick: () => run(transform) })),
      ...frameControls(history.doc, fullRect(), (doc, final) => {
        styling ??= history.doc;
        history.doc = doc;
        fit();
        if (final) finishStyling();
        else renderHeader();
      }),
      el('div', { className: 'row' }, tr('位置合わせガイド'), guideToggle),
      el('p', { textContent: tr('Shift ＋ クリック、またはドラッグで囲んで複数選択できます。') + (draft ? '' : tr('編集は自動で保存されます。')) }),
      ...(copiedItems.length ? [el('button', { textContent: tr('注釈を貼り付け'), onclick: () => paste(copiedItems) })] : []),
      el('button', {
        textContent: tr('編集をすべて取り消す'),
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
  if (item && !typing) aside.append(placement(item), ...selectionControls());
}

function changeSelection(change: (doc: m.Doc) => m.Doc) {
  const before = history.doc;
  history.doc = change(before);
  commit(before);
}

function arrangementControls() {
  const button = (mode: Alignment, label: string) => el('button', {
    textContent: label,
    disabled: selected.size < 3 && (mode === 'horizontal' || mode === 'vertical'),
    onclick: () => changeSelection((d) => align(d, selected, mode, measureText)),
  });
  return [
    el('div', { className: 'group' }, tr('位置をそろえる'),
      el('div', { className: 'align' },
        button('left', tr('左')), button('center', tr('左右中央')), button('right', tr('右')),
        button('top', tr('上')), button('middle', tr('上下中央')), button('bottom', tr('下')))),
    el('div', { className: 'group' }, tr('間隔をそろえる'),
      el('div', { className: 'pair' }, button('horizontal', tr('横に等間隔')), button('vertical', tr('縦に等間隔')))),
  ];
}

function selectionControls() {
  const tools = [];
  if (selectedItems().some((i) => i.type !== 'mosaic' && i.type !== 'spot')) {
    tools.push(el('div', { className: 'pair' },
      el('button', { textContent: tr('手前へ'), title: tr('手前へ（]）'), onclick: () => changeSelection((d) => m.reorder(d, selected, 'up')) }),
      el('button', { textContent: tr('奥へ'), title: tr('奥へ（[）'), onclick: () => changeSelection((d) => m.reorder(d, selected, 'down')) }),
      el('button', { textContent: tr('一番手前へ'), onclick: () => changeSelection((d) => m.reorder(d, selected, 'front')) }),
      el('button', { textContent: tr('一番奥へ'), onclick: () => changeSelection((d) => m.reorder(d, selected, 'back')) })));
  }
  tools.push(
    el('div', { className: 'pair' },
      el('button', { textContent: tr('複製'), onclick: () => paste(selectedItems()) }),
      el('button', { textContent: tr('注釈をコピー'), onclick: copySelection })),
    el('div', { className: 'pair' },
      el('button', { textContent: tr('ロック'), onclick: lockSelection }),
      el('button', { className: 'danger', textContent: tr('削除'), onclick: removeSelected })),
  );
  return tools;
}

/** 位置と大きさを数値で決める。単位は画像のピクセル */
function placement(item: m.Item): HTMLElement {
  const box = m.boundsOf(item, measureText);
  const sized = item.type === 'shape' || item.type === 'mosaic' || item.type === 'spot' || item.type === 'picture';
  const fixed = item.type === 'picture' && item.keepRatio;
  const field = (label: string, id: string, value: number, apply: (n: number) => m.Item, min = -99999) =>
    numberField(label, id, value, min, (n) => {
      const before = history.doc;
      put(apply(n));
      commit(before);
    });
  return el(
    'div',
    { className: 'group' },
    el('div', { textContent: sized ? tr('位置と大きさ') : tr('位置') }),
    el(
      'div',
      { className: 'fields' },
      field('X', 'p-x', box.x, (n) => m.translate(item, n - box.x, 0)),
      field('Y', 'p-y', box.y, (n) => m.translate(item, 0, n - box.y)),
      ...(sized
        ? [
            field(tr('幅'), 'p-w', box.width, (n) => ({ ...item, width: n, height: fixed ? Math.max(1, box.height * n / box.width) : box.height }), 1),
            field(tr('高さ'), 'p-h', box.height, (n) => ({ ...item, height: n, width: fixed ? Math.max(1, box.width * n / box.height) : box.width }), 1),
          ]
        : []),
    ),
  );
}

function numberField(label: string, id: string, value: number, min: number, apply: (n: number) => void) {
  const input = el('input', { type: 'number', id, value: String(Math.round(value)), min: String(min) });
  input.onchange = () => {
    const n = input.valueAsNumber;
    if (Number.isFinite(n)) apply(Math.max(n, min));
    else input.value = String(Math.round(value));
  };
  return el('label', {}, label, input);
}

const RATIOS: [string, number][] = [[tr('自由'), 0], ['1:1', 1], ['4:3', 4 / 3], ['16:9', 16 / 9]];
let cropRatio = 0;

function cropControls(): HTMLElement[] {
  const crop = history.doc.crop ?? fullRect();
  const full = { x: fullRect().width, y: fullRect().height };
  const change = (next: Rect) => {
    const before = history.doc;
    history.doc = { ...before, crop: m.normalizeCrop(next, full) };
    commit(before);
  };
  const buttons = RATIOS.map(([label, ratio]) => {
    const b = el('button', {
      textContent: label,
      onclick: () => {
        cropRatio = ratio;
        if (ratio) change(m.withRatio({ ...crop, width: Math.min(crop.width, crop.height * ratio), height: 1 }, ratio, crop, full));
        else render();
      },
    });
    b.setAttribute('aria-pressed', String(cropRatio === ratio));
    return b;
  });
  const field = (label: string, key: keyof Rect, min: number) =>
    numberField(label, `crop-${key}`, crop[key], min, (n) => {
      const next = { ...crop, [key]: n };
      if (cropRatio && key === 'width') next.height = n / cropRatio;
      if (cropRatio && key === 'height') next.width = n * cropRatio;
      change(next);
    });
  return [
    el('div', { className: 'group' }, el('div', { textContent: tr('縦横比') }), el('div', { className: 'segments' }, ...buttons)),
    el(
      'div',
      { className: 'group' },
      el('div', { textContent: tr('範囲（ピクセル）') }),
      el('div', { className: 'fields' }, field('X', 'x', 0), field('Y', 'y', 0), field(tr('幅'), 'width', 1), field(tr('高さ'), 'height', 1)),
    ),
  ];
}

let batchOpen = true;
function controls(type: m.ItemType, item: m.Item | null, batch?: m.Item[], mixed = false): HTMLElement[] {
  const valueOf = (i: m.Item, key: string) => key === 'stamp' && i.type === 'step' ? i.stamp ?? 'number' : Reflect.get(i, key);
  const varies = (key: string) => !!batch?.some((i) => valueOf(i, key) !== valueOf(batch[0]!, key));
  const caption = (label: string, key: string) => varies(key) ? label + tr('（混在）') : label;
  const current: Style = item
    ? (Object.fromEntries(
        Object.keys(styles[type]).map((k) => {
          const v = valueOf(item, k);
          return [k, LENGTHS.has(k) && typeof v === 'number' ? Math.round(v / unit()) : v];
        }),
      ) as Style)
    : styles[type];

  const set = (patch: Style, final = true) => applyStyle(type, patch, final);
  const swatches = (label: string, key: string, also: (color: string) => Style = () => ({})) => {
    const value = String(current[key]);
    const different = varies(key);
    const known = different || COLORS.some(([, c]) => c === value);
    const custom = el('input', { type: 'color', id: `c-${key}`, value, title: tr('ほかの色') });
    custom.setAttribute('aria-label', tr('{0}: ほかの色', label));
    custom.className = known ? 'any' : 'any chosen';
    if (!known) custom.style.background = value;
    custom.oninput = () => {
      custom.classList.add('chosen');
      custom.style.background = custom.value;
      set({ [key]: custom.value, ...(batch ? {} : also(custom.value)) }, false);
    };
    const apply = (color: string) => set({ [key]: color, ...(batch ? {} : also(color)) });
    custom.onchange = () => apply(custom.value);
    return el(
      'div',
      { className: 'group' },
      colorHeading(caption(label, key), key, different ? '' : value, apply, sampleColor, say),
      el(
        'div',
        { className: 'swatches' },
        ...COLORS.map(([name, color]) => {
          const b = el('button', { title: name, id: `c-${key}-${color}`, onclick: () => apply(color) });
          b.style.background = color;
          b.setAttribute('aria-label', `${label}: ${name}`);
          b.setAttribute('aria-pressed', String(!different && value === color));
          return b;
        }),
        custom,
      ),
    );
  };
  const slider = (label: string, key: string, min: number, max: number, suffix = '') => {
    const value = String(current[key]);
    const box = el('input', { type: 'number', id: `n-${key}`, min: String(min), max: String(max), value });
    const input = el('input', { type: 'range', id: `s-${key}`, min: String(min), max: String(max), value });
    if (varies(key)) {
      box.value = '';
      box.placeholder = '—';
    }
    box.setAttribute('aria-label', label);
    input.setAttribute('aria-label', label);
    input.oninput = () => {
      box.value = input.value;
      set({ [key]: input.valueAsNumber }, false);
    };
    input.onchange = () => set({ [key]: input.valueAsNumber });
    box.onchange = () => {
      const n = box.valueAsNumber;
      if (!Number.isFinite(n)) {
        box.value = varies(key) ? '' : value;
        return;
      }
      set({ [key]: Math.min(Math.max(Math.round(n), min), max) });
    };
    return el(
      'div',
      { className: 'group' },
      el('div', { className: 'row' }, el('span', { textContent: caption(label, key) }), el('span', { className: 'number' }, box, suffix)),
      input,
    );
  };
  const segments = (label: string, key: string, options: [string | number, string][]) =>
    el(
      'div',
      { className: 'group' },
      el('div', { textContent: caption(label, key) }),
      el(
        'div',
        { className: 'segments' },
        ...options.map(([value, text]) => {
          const b = el('button', { textContent: text, id: `g-${key}-${value}`, onclick: () => set({ [key]: value }) });
          b.setAttribute('aria-pressed', String(!varies(key) && current[key] === value));
          return b;
        }),
      ),
    );
  const toggle = (label: string, key: string, ...inner: HTMLElement[]) => {
    const b = el('button', { className: 'switch', id: `t-${key}`, onclick: () => set({ [key]: varies(key) || !current[key] }) });
    b.setAttribute('role', 'switch');
    b.setAttribute('aria-label', label);
    b.setAttribute('aria-checked', String(!varies(key) && current[key]));
    const row = el('div', { className: 'row' }, el('span', { textContent: caption(label, key) }), b);
    return current[key] && inner.length ? el('div', { className: 'nested' }, row, ...inner) : row;
  };
  const note = (text: string) => el('p', { textContent: text });
  const details = (...inner: HTMLElement[]) => {
    const box = el(
      'details',
      { open: detailsOpen, ontoggle: () => (detailsOpen = box.open) },
      el('summary', { textContent: tr('詳しい設定') }),
      ...inner,
      el('button', { textContent: tr('最初の設定に戻す'), id: 'reset', onclick: () => set({ ...INITIAL[type] }) }),
    );
    return box;
  };
  const opacity = () => slider(tr('不透明度'), 'opacity', 10, 100, '%');
  const shadow = () => toggle(tr('影'), 'shadow');
  const lines = () => [
    segments(tr('線の種類'), 'line', [['solid', tr('実線')], ['dashed', tr('破線')], ['dotted', tr('点線')], ['hand', tr('手描き')]]),
    ...(current.line === 'solid'
      ? []
      : [slider(current.line === 'hand' ? tr('揺れの大きさ') : tr('間隔'), 'detail', 20, 300, '%')]),
  ];
  const areaShape = () => [
    segments(tr('形'), 'shape', [['rect', tr('四角')], ['ellipse', tr('丸')]]),
    ...(current.shape === 'rect' ? [slider(tr('角の丸さ'), 'radius', 0, 80)] : []),
  ];

  if (mixed) {
    return [
      swatches(tr('色'), 'color'), opacity(), shadow(),
      ...(selected.size > (batch?.length ?? 0) ? [note(tr('モザイクと強調には適用されません。'))] : []),
    ];
  }
  switch (type) {
    case 'text':
    case 'bubble': {
      const background = [
        swatches(tr('背景の色'), 'boxColor'),
        slider(tr('余白'), 'boxPadding', 0, 60),
        slider(tr('角の丸さ'), 'boxRadius', 0, 80),
        slider(tr('背景の不透明度'), 'boxOpacity', 10, 100, '%'),
      ];
      return [
        ...(type === 'bubble' ? [note(tr('指したい場所から文字を置く場所までドラッグします。先端は丸いつまみで動かせます。'))] : []),
        // 縁の色を自分で選んでいなければ、文字の色に合わせて見やすい色に変える
        swatches(tr('色'), 'color', (c): Style =>
          current.outlineColor === m.outlineFor(String(current.color)) ? { outlineColor: m.outlineFor(c) } : {},
        ),
        fontPicker(String(current.font), (font) => set({ font })),
        slider(tr('大きさ'), 'size', 8, 200),
        toggle(tr('縁取り'), 'outline', swatches(tr('縁の色'), 'outlineColor'), slider(tr('縁の太さ'), 'outlineWidth', 1, 40)),
        ...(type === 'bubble' ? background : [toggle(tr('背景'), 'box', ...background)]),
        details(
          segments(tr('太さ'), 'weight', [[300, tr('細')], [400, tr('標準')], [700, tr('太')], [900, tr('極太')]]),
          toggle(tr('斜体'), 'italic'),
          segments(tr('そろえ方'), 'align', [['left', tr('左')], ['center', tr('中央')], ['right', tr('右')]]),
          slider(tr('行の高さ'), 'lineHeight', 80, 250, '%'),
          slider(tr('文字の間隔'), 'spacing', -10, 40),
          shadow(),
          opacity(),
        ),
      ];
    }
    case 'ruler':
      return [
        swatches(tr('色'), 'color'),
        slider(tr('線の太さ'), 'width', 1, 12),
        slider(tr('文字の大きさ'), 'size', 8, 72),
        details(shadow(), opacity()),
        note(tr('両端の距離を元画像のピクセルで表示します。Shift を押すと、45 度ずつ向きがそろいます。')),
      ];
    case 'arrow': {
      const heads: [HeadStyle, string][] = [
        ['triangle', tr('三角')], ['stealth', tr('鋭い三角')], ['open', tr('線')], ['circle', tr('丸')], ['bar', tr('棒')], ['none', tr('なし')],
      ];
      return [
        swatches(tr('色'), 'color'),
        slider(tr('太さ'), 'width', 1, 40),
        headPicker(tr('先の形'), String(current.head), heads, (head) => set({ head }), 'head'),
        headPicker(tr('元の形'), String(current.tail), heads, (tail) => set({ tail }), 'tail'),
        segments(tr('線の形'), 'body', [['line', tr('同じ太さ')], ['taper', tr('先が太い')]]),
        slider(tr('曲がり具合'), 'bend', -100, 100),
        details(
          slider(tr('先の大きさ'), 'headSize', 40, 250, '%'),
          ...(current.body === 'line' ? lines() : []),
          shadow(),
          opacity(),
        ),
      ];
    }
    case 'shape':
      return [
        segments(tr('形'), 'shape', [['rect', tr('四角')], ['ellipse', tr('丸')], ['triangle', tr('三角')], ['diamond', tr('ひし形')]]),
        swatches(tr('線の色'), 'color'),
        slider(tr('線の太さ'), 'lineWidth', 0, 40),
        ...(current.shape === 'ellipse' || current.line === 'hand' ? [] : [slider(tr('角の丸さ'), 'radius', 0, 120)]),
        toggle(tr('塗りつぶし'), 'fill', swatches(tr('塗りの色'), 'fillColor'), slider(tr('塗りの不透明度'), 'fillOpacity', 5, 100, '%')),
        details(...lines(), shadow(), opacity()),
      ];
    case 'pen':
      return [swatches(tr('色'), 'color'), slider(tr('太さ'), 'width', 1, 40), details(...lines(), shadow(), opacity())];
    case 'marker':
      return [
        swatches(tr('色'), 'color'),
        slider(tr('太さ'), 'width', 4, 100),
        slider(tr('濃さ'), 'opacity', 10, 100, '%'),
        details(segments(tr('端の形'), 'cap', [['round', tr('丸')], ['square', tr('四角')]])),
      ];
    case 'step': {
      const numbered = current.stamp === 'number' && !varies('stamp');
      return [
        segments(tr('スタンプ'), 'stamp', [['number', tr('連番')], ...Object.entries(m.MARKS)]),
        ...(numbered ? [segments(tr('番号の種類'), 'label', [['number', '1 2 3'], ['alphabet', 'A B C'], ['kana', tr('ア イ ウ')]])] : []),
        swatches(tr('色'), 'color', (c): Style =>
          current.textColor === m.readableOn(String(current.color)) ? { textColor: m.readableOn(c) } : {},
        ),
        slider(tr('大きさ'), 'size', 16, 160),
        ...(numbered ? [slider(tr('最初の番号'), 'start', 1, 99)] : []),
        details(
          segments(tr('形'), 'shape', [['circle', tr('丸')], ['square', tr('四角')]]),
          swatches(tr('文字の色'), 'textColor'),
          slider(tr('縁の太さ'), 'border', 0, 40, '%'),
          ...(current.border ? [swatches(tr('縁の色'), 'borderColor')] : []),
          shadow(),
          opacity(),
        ),
        note(numbered ? tr('クリックした順に番号が付きます。種類と最初の番号は、画像の中のすべての番号に反映されます。')
          : tr('記号は連番に数えません。N キーで連番に戻れます。')),
      ];
    }
    case 'picture':
      return [
        toggle(tr('縦横比を固定'), 'keepRatio'),
        slider(tr('角の丸さ'), 'radius', 0, 120),
        slider(tr('枠の太さ'), 'borderWidth', 0, 24),
        ...(current.borderWidth ? [swatches(tr('枠の色'), 'color')] : []),
        shadow(), opacity(),
        ...(item?.type === 'picture' && !batch ? [el('button', {
          textContent: tr('原寸に戻す（{0} × {1}）', item.naturalWidth, item.naturalHeight),
          onclick: () => changeSelection((d) => m.replaceItem(d, { ...item, width: item.naturalWidth, height: item.naturalHeight })),
        })] : []),
        note(tr('四隅をドラッグして大きさを変えます。Shift を押すと縦横比を自由に変えられます。隠す加工は画像の手前に表示されます。')),
      ];
    case 'loupe':
      return [
        slider(tr('倍率'), 'zoom', 110, 800, '%'),
        slider(tr('大きさ'), 'size', 40, 600),
        segments(tr('形'), 'shape', [['ellipse', tr('丸')], ['rect', tr('四角')]]),
        ...(current.shape === 'rect' ? [slider(tr('角の丸さ'), 'radius', 0, 120)] : []),
        swatches(tr('枠の色'), 'color'),
        slider(tr('枠の太さ'), 'borderWidth', 0, 24),
        details(
          slider(tr('縦の長さ'), 'aspect', 30, 200, '%'),
          ...(current.borderWidth ? [toggle(tr('元の場所に枠を付ける'), 'frame'), toggle(tr('元の場所と線でつなぐ'), 'link')] : []),
          toggle(tr('拡大をなめらかにする'), 'smooth'),
          shadow(),
          opacity(),
        ),
        note(tr('拡大したい場所から、レンズを置く場所へドラッグします。元の場所は、中央の丸いつまみで動かせます。')),
      ];
    case 'mosaic':
      return [
        segments(tr('隠し方'), 'mode', [['pixel', tr('モザイク')], ['blur', tr('ぼかし')], ['fill', tr('塗り')]]),
        current.mode === 'fill' ? swatches(tr('色'), 'color') : slider(tr('粗さ'), 'strength', 4, 80),
        ...(current.mode === 'fill' ? [toggle(tr('注釈の上まで隠す'), 'cover')] : []),
        ...(item ? [el('button', { id: 'match-background', textContent: tr('周囲の色で塗る'),
          onclick: () => changeSelection(doc => matchBackground(doc, selected)) })] : []),
        el('button', { id: 'hide-text', textContent: tr('文字を選んで隠す…'), onclick: () => run(() => recognize(true)) }),
        details(...areaShape()),
        note(tr('パスワードなど大事な情報は「塗り」で隠してください。') + (draft ? tr('コピー前に塗り残しを確認してください。') : tr('元の画像は、このパソコンの履歴には残ります。'))),
      ];
    case 'spot':
      return [
        slider(tr('まわりの暗さ'), 'dim', 10, 95, '%'),
        ...areaShape(),
        details(slider(tr('枠の太さ'), 'borderWidth', 0, 24), ...(current.borderWidth ? [swatches(tr('枠の色'), 'borderColor')] : [])),
        note(tr('見てほしい場所を囲むと、まわりが暗くなります。')),
      ];
  }
}

let detailsOpen = false;

/** 矢印の端の形を、実際の見た目で選ぶ */
function headPicker(
  label: string,
  value: string,
  options: [HeadStyle, string][],
  onPick: (style: HeadStyle) => void,
  key: string,
): HTMLElement {
  const paths: Record<HeadStyle, string> = {
    none: 'M3 8h26',
    triangle: 'M3 8h16M29 8L18 2.500v11z',
    stealth: 'M3 8h18M29 8L16 2l4 6-4 6z',
    open: 'M3 8h25M20 2l8 6-8 6',
    circle: 'M3 8h18M29 8a4.500 4.500 0 11-9 0 4.500 4.500 0 019 0z',
    bar: 'M3 8h25M28 2v12',
  };
  return el(
    'div',
    { className: 'group' },
    el('div', { textContent: label }),
    el(
      'div',
      { className: 'heads' },
      ...options.map(([style, name]) => {
        const b = el('button', { title: name, id: `h-${key}-${style}`, onclick: () => onPick(style) });
        b.innerHTML = `<svg viewBox="0 0 32 16" aria-hidden="true"><path d="${paths[style]}"/></svg>`;
        if (style === 'open' || style === 'none' || style === 'bar') b.classList.add('line');
        if (key === 'tail') b.classList.add('flip');
        b.setAttribute('aria-label', `${label}: ${name}`);
        b.setAttribute('aria-pressed', String(style === value));
        return b;
      }),
    ),
  );
}

let fonts: Font[] = [];
let loadingFonts = false;
let fontListOpen = false;
let fontQuery = '';
function fontPicker(value: string, onPick: (font: string) => void): HTMLElement {
  if (!loadingFonts && !fonts.length) {
    loadingFonts = true;
    void run(async () => {
      fonts = await api.listFonts();
      if (m.isText(selectedItem()) || tool === 'text' || tool === 'bubble') renderInspector();
    });
  }
  const nameOf = (family: string) => (family ? (fonts.find((f) => f.family === family)?.label ?? family) : tr('標準'));
  const open = el('button', {
    id: 'font',
    className: 'font',
    textContent: nameOf(value),
    onclick: () => {
      fontListOpen = !fontListOpen;
      fontQuery = '';
      renderInspector();
      document.getElementById('font-search')?.focus();
    },
  });
  open.style.fontFamily = fontFamily(value);
  open.setAttribute('aria-expanded', String(fontListOpen));
  const group = el('div', { className: 'group' }, el('div', { textContent: tr('フォント') }), open);
  if (!fontListOpen) return group;

  const list = el('div', { className: 'fonts' });
  const fill = () => {
    const words = fontQuery.normalize('NFKC').toLowerCase();
    const matches = [{ family: '', label: tr('標準') }, ...fonts].filter((f) =>
      `${f.label} ${f.family}`.normalize('NFKC').toLowerCase().includes(words),
    );
    list.replaceChildren(
      ...matches.map((f) => {
        const b = el('button', { textContent: f.label, title: f.family || f.label, onclick: () => onPick(f.family) });
        b.style.fontFamily = fontFamily(f.family);
        b.setAttribute('aria-pressed', String(f.family === value));
        return b;
      }),
    );
    if (!matches.length) list.append(el('p', { textContent: tr('見つかりません') }));
  };
  const input = el('input', { id: 'font-search', type: 'search', placeholder: tr('フォントを検索'), value: fontQuery });
  input.setAttribute('aria-label', tr('フォントを検索'));
  input.oninput = () => {
    fontQuery = input.value;
    fill();
  };
  fill();
  // 選ぶたびに作り直されるので、選択中のフォントが見える位置に合わせる
  requestAnimationFrame(() => {
    const chosen = list.querySelector<HTMLElement>('[aria-pressed=true]');
    if (chosen) list.scrollTop = chosen.offsetTop - list.clientHeight / 2;
  });
  group.append(input, list);
  return group;
}

function lockSelection() {
  if (!selected.size) return;
  const ids = selected;
  choose(null);
  tool = 'select';
  changeSelection((doc) => ({ ...doc, items: doc.items.map((i) => ids.has(i.id) ? { ...i, locked: true } : i) }));
  layers.show(true);
}

function removeSelected() {
  if (!selected.size) return;
  const remove = selected;
  choose(null);
  changeSelection((d) => ({ ...d, items: d.items.filter((i) => !remove.has(i.id)) }));
}

function copySelection() {
  copiedItems = selectedItems();
  const hint = draft ? tr('この画面内で貼り付けられます') : tr('別の画像にも貼り付けられます');
  say(tr('{0} 個の注釈をコピーしました。{1}', copiedItems.length, hint));
}

function paste(items: m.Item[]) {
  if (!items.length || !source) return;
  const target = source;
  if (items.some((i) => i.type === 'picture' && !target.pictures.has(i.asset))) {
    if (inserting) return;
    inserting = true;
    return void run(async () => {
      try {
        await (await import('./edit/picture')).loadPictures(target, items);
        if (source === target) paste(items);
      } finally {
        inserting = false;
      }
    });
  }
  const before = history.doc;
  if (tool === 'crop') setTool('select');
  tool = 'select';
  const result = pasteItems(before, items, region(), 16 * unit(), measureText);
  history.doc = result.doc;
  selected = result.ids;
  commit(before);
}

// ---------- 文字の入力
const textarea = el('textarea', { spellcheck: false });
textarea.setAttribute('aria-label', tr('文字'));
textarea.setAttribute('autocapitalize', 'off');
textarea.setAttribute('autocorrect', 'off');

const typingItem = () => history.doc.items.find((i): i is m.TextItem => i.id === typing?.id && m.isText(i));

function startText(item: m.TextItem, before: m.Doc) {
  typing = { id: item.id, before };
  choose(item.id);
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
  Object.assign(textarea.style, {
    left: `${at.x}px`,
    top: `${at.y}px`,
    // 変換中の文字は少し広いことがあるので余裕を持たせる
    width: `${(box.width + (item.align === 'left' ? item.size : 0)) * k}px`,
    height: `${box.height * k}px`,
    padding: `0 ${item.size * TEXT_PADDING * k}px`,
    fontFamily: fontFamily(item.font),
    fontSize: `${item.size * k}px`,
    fontWeight: String(item.weight),
    fontStyle: item.italic ? 'italic' : 'normal',
    lineHeight: `${(item.size * item.lineHeight * k) / 100}px`,
    letterSpacing: `${item.spacing * k}px`,
    textAlign: item.align,
    color: item.color,
    caretColor: '#0066e6',
  });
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
    choose(null);
  }
  commit(before);
}

// ---------- マウス操作
const GRAB = 9;
const near = (a: Point, p: Point) => Math.hypot(a.x - p.x, a.y - p.y) * view.scale <= GRAB;

function track(onMove: Drag, before: m.Doc, onEnd: () => void = () => undefined) {
  drag = (p, square, free) => {
    onMove(p, square, free);
    requestDraw();
  };
  endDrag = () => {
    onEnd();
    commit(before);
  };
}

function put(changed: m.Item) {
  const { doc } = history;
  const item = m.sourceInside(changed, fullRect());
  const exists = doc.items.some((i) => i.id === item.id);
  history.doc = exists ? m.replaceItem(doc, item) : { ...doc, items: [...doc.items, item] };
}

function toggleGuides() {
  snap = !snap;
  if (!draft) localStorage.setItem('pasharu.snap', snap ? 'on' : 'off');
  say(snap ? tr('位置合わせガイドをオンにしました') : tr('位置合わせガイドをオフにしました'));
  renderInspector();
}

function startMove(from: Point, before: m.Doc, duplicate = false) {
  let origin = history.doc;
  let targets: ReturnType<typeof guideTargets> | undefined;
  track((p, straight, free) => {
    let [dx, dy] = [p.x - from.x, p.y - from.y];
    if (duplicate) {
      if (Math.hypot(dx, dy) * view.scale < 3) return;
      const copy = pasteItems(origin, selectedItems(), region(), 0, measureText);
      origin = copy.doc;
      selected = copy.ids;
      duplicate = false;
    }
    if (straight) {
      if (Math.abs(dx) >= Math.abs(dy)) dy = 0;
      else dx = 0;
    }
    guides = {};
    if (snap && !free && Math.hypot(dx, dy) * view.scale > 3) {
      if (targets === undefined) targets = guideTargets(origin, selected, region(), measureText);
      if (targets) ({ dx, dy, guides } = targets(dx, dy, 4 / view.scale));
    }
    history.doc = moveItems(origin, selected, dx, dy);
  }, before);
}

function startMarquee(from: Point, extend: boolean) {
  const initial = extend ? selected : new Set<number>();
  selected = initial;
  requestDraw();
  drag = (p) => {
    marquee = m.dragRect(from, p, false);
    selected = new Set([...initial, ...enclosed(history.doc, marquee, measureText)]);
    requestDraw();
  };
  endDrag = () => {
    marquee = null;
    render();
  };
}

function startCrop(p: Point) {
  const before = history.doc;
  const full = { x: fullRect().width, y: fullRect().height };
  const origin = before.crop ?? fullRect();
  const grip = m.rectGrips(origin).find((g) => near(g.at, p))?.grip;
  const within = p.x > origin.x && p.y > origin.y && p.x < origin.x + origin.width && p.y < origin.y + origin.height;
  const set = (crop: Rect) => (history.doc = { ...history.doc, crop });
  /** 縦横比を固定しているときは、動かしていない側を基準にそろえる */
  const shaped = (r: Rect, anchor: Point) => (cropRatio ? m.withRatio(r, cropRatio, anchor, full) : r);
  const opposite = (g: string): Point => ({
    x: g.includes('w') ? origin.x + origin.width : origin.x,
    y: g.includes('n') ? origin.y + origin.height : origin.y,
  });
  track(
    (to) => {
      const [dx, dy] = [to.x - p.x, to.y - p.y];
      if (grip) {
        const next = resize(origin, grip, dx, dy, full);
        // 辺のつまみでは、動かした向きの長さだけを基準にする
        if (cropRatio && (grip === 'n' || grip === 's')) next.width = 0;
        if (cropRatio && (grip === 'e' || grip === 'w')) next.height = 0;
        set(shaped(next, opposite(grip)));
      }
      else if (before.crop && within) set(move(origin, dx, dy, full));
      else set(shaped(m.dragRect(p, to, false), p));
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
  if ((e.button !== 0 && e.button !== 1) || !source || drag) return;
  (document.activeElement as HTMLElement | null)?.blur();
  if (typing) return finishText();
  canvas.setPointerCapture(e.pointerId);
  const p = toImage(e);
  if (panning || e.button === 1) {
    e.preventDefault();
    canvas.style.cursor = 'grabbing';
    drag = (to) => {
      view.x += (to.x - p.x) * view.scale;
      view.y += (to.y - p.y) * view.scale;
      fitted = false;
      requestDraw();
    };
    endDrag = () => { canvas.style.cursor = panning ? 'grab' : 'default'; };
    return;
  }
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
    if (!hit) return startMarquee(p, e.shiftKey);
    if (e.shiftKey) return toggleSelection(hit.id);
    if (!selected.has(hit.id)) select(hit.id);
    return startMove(p, before, e.altKey);
  }
  const type = tool === 'erase' ? 'mosaic' : tool;
  if (current && current.type === type && m.hits(current, p, tolerance, measureText)) {
    if (m.isText(current)) return startText(current, before);
    return startMove(p, before);
  }
  create(type, p, before);
});

function create(type: m.ItemType, from: Point, before: m.Doc) {
  const id = m.nextId(before);
  const base = { id, type, ...styleFor(type) };
  const erase = tool === 'erase' && type === 'mosaic';
  if (erase) Object.assign(base, { mode: 'fill', cover: true, color: '#1d1d1f', radius: 0, shape: 'rect' });
  if (type === 'bubble') {
    const item = { ...base, text: tr('文字を入力'), tip: from } as m.TextItem;
    const box = measureText(item);
    const r = region();
    const position = (p: Point) => {
      item.x = Math.max(r.x, Math.min(r.x + r.width - box.width, p.x - item.size * TEXT_PADDING));
      item.y = Math.max(r.y, Math.min(r.y + r.height - box.height, p.y - box.height / 2));
      put({ ...item });
      requestDraw();
    };
    const dy = from.y < r.y + r.height / 2 ? 1 : -1;
    position({ x: from.x + item.size, y: from.y + item.size * 3 * dy });
    drag = position;
    endDrag = () => {
      const blank = { ...item, text: '' };
      put(blank);
      startText(blank, before);
    };
    return;
  }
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
    const series = before.items.find((i) => i.type === 'step');
    if (series) Object.assign(item, { label: series.label, start: series.start });
    put(item);
    select(id);
    return startMove(from, before);
  }
  if (type === 'pen' || type === 'marker') {
    choose(null);
    let points = [from];
    const draw = () => put({ ...base, points } as m.StrokeItem);
    draw();
    requestDraw();
    return track((p, straight) => {
      const last = points[points.length - 1]!;
      if (straight) points = [from, m.snapAngle(from, p)];
      // ドラッグ完了まではこの線だけが点列を持っている。毎回全点をコピーしない
      else if (Math.hypot(p.x - last.x, p.y - last.y) * view.scale >= 1.5) points.push(p);
      draw();
    }, before);
  }
  choose(null);
  if (type === 'loupe') {
    const item = { ...base, sx: from.x, sy: from.y, x: from.x, y: from.y } as m.LoupeItem;
    const r = region();
    // クリックだけなら、元の場所の右上に、画像からはみ出さないように置く
    const half = m.lensRect(item);
    const inside = (v: number, start: number, length: number, size: number) =>
      size > length ? start + length / 2 : Math.min(Math.max(v, start + size / 2), start + length - size / 2);
    const right = from.x + item.size < r.x + r.width;
    const up = from.y - half.height > r.y;
    const x = inside(from.x + item.size * (right ? 0.9 : -0.9), r.x, r.width, item.size);
    const y = inside(from.y + half.height * (up ? -0.9 : 0.9), r.y, r.height, half.height);
    put({ ...item, x, y });
    choose(id);
    requestDraw();
    return track((p) => {
      if (Math.hypot(p.x - from.x, p.y - from.y) * view.scale >= 6) put({ ...item, x: p.x, y: p.y });
    }, before);
  }
  let far = false;
  track(
    (p, square) => {
      far ||= Math.hypot(p.x - from.x, p.y - from.y) * view.scale >= 4;
      if (!far) return;
      if (type === 'arrow' || type === 'ruler') {
        const to = square ? m.snapAngle(from, p) : p;
        put({ ...base, x1: from.x, y1: from.y, x2: to.x, y2: to.y } as m.ArrowItem | m.RulerItem);
      } else put({ ...base, ...m.dragRect(from, p, square) } as m.Item);
    },
    before,
    () => {
      choose(far ? id : null);
      if (erase && far) history.doc = matchBackground(history.doc, selected);
    },
  );
}

canvas.addEventListener('pointermove', (e) => {
  const p = toImage(e);
  if (drag) return drag(p, e.shiftKey, e.metaKey || e.ctrlKey);
  canvas.style.cursor = cursorAt(p);
});
function finishDrag() {
  guides = {};
  const end = endDrag;
  drag = endDrag = null;
  end?.();
  if (dirty) markDirty();
}
canvas.addEventListener('pointerup', finishDrag);
canvas.addEventListener('pointercancel', finishDrag);
canvas.addEventListener('dblclick', (e) => {
  const hit = m.itemAt(history.doc, toImage(e), 0, measureText);
  if (tool === 'select' && m.isText(hit) && !typing) startText(hit, history.doc);
});

const GRIP_CURSORS: Record<m.Grip, string> = {
  nw: 'nwse-resize', se: 'nwse-resize', ne: 'nesw-resize', sw: 'nesw-resize',
  n: 'ns-resize', s: 'ns-resize', e: 'ew-resize', w: 'ew-resize', start: 'pointer', end: 'pointer',
  bend: 'pointer', source: 'move', tip: 'move',
};
function cursorAt(p: Point): string {
  if (panning) return 'grab';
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
function showKeys() {
  const command = document.body.classList.contains('mac') ? '⌘' : 'Ctrl';
  const list = (heading: string, entries: string[][]) => el('section', {},
    el('h3', { textContent: heading }),
    ...entries.map(([name, keys]) => el('div', { className: 'row' }, name!, el('kbd', { textContent: keys })) ));
  const dialog = el('dialog', { id: 'keys' },
    el('div', { className: 'row' },
      el('h2', { textContent: tr('キーボードショートカット') }),
      el('button', { textContent: tr('閉じる'), onclick: () => dialog.close() })),
    el('div', { className: 'shortcuts' },
      list(tr('道具'), [...TOOLS.map(([, name, key]) => [name, key]), [tr('チェックスタンプ'), 'X'], ...(draft ? [] : [[tr('画像を重ねる'), 'I']])]),
      list(tr('編集と表示'), [
        [tr('複数選択'), tr('Shift + クリック')], [tr('すべて選択'), command + ' A'], [tr('複製'), command + ' D'],
        ...(draft ? [] : [[tr('注釈の一覧'), 'Q']]), [tr('ロック'), command + ' L'], [tr('奥へ・手前へ'), '[ / ]'],
        [tr('位置合わせガイド'), 'G'], [tr('一時的に自由に移動'), command + tr(' + ドラッグ')],
        [tr('注釈をコピー'), command + ' Shift C'], [tr('注釈を貼り付け'), command + ' V'],
        ...(draft ? [] : [[tr('画像を貼り付け'), command + ' Shift V']]),
        [tr('元に戻す'), command + ' Z'], [tr('やり直す'), command + ' Shift Z'],
        [tr('キャンバスの移動'), tr('Space + ドラッグ')], [tr('全体を表示'), command + ' 0'],
        [tr('拡大・縮小'), command + ' ＋ / −'], [copyButton.textContent!, command + ' C'],
        ...(draft ? [] : [[tr('PNG で保存'), command + ' S'], [tr('JPEG で保存'), command + ' Shift S'],
          [tr('最前面にピン留め'), command + ' P'], [tr('中抜き・回転・連結'), 'K']]),
        [tr('文字を抽出'), command + ' Shift T'],
        [tr('色をコピー'), 'Y'],
      ])),
  );
  dialog.setAttribute('aria-label', tr('キーボードショートカット'));
  dialog.onclose = () => dialog.remove();
  document.body.append(dialog);
  dialog.showModal();
}

const ARROWS: Record<string, [number, number]> = {
  ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1],
};
addEventListener('keydown', (e) => {
  if (e.isComposing || drag || (draft && copyButton.disabled) || document.querySelector('dialog[open]')) return;
  // 数値や検索の入力中は、1 文字のショートカットや削除を効かせない
  if (e.target instanceof HTMLInputElement && e.target.type !== 'range' && e.target.type !== 'color') return;
  const command = e.metaKey || e.ctrlKey;
  const key = e.key.toLowerCase();
  const middle = { x: stage.clientWidth / 2, y: stage.clientHeight / 2 };
  const arrow = ARROWS[e.key];
  if (command) {
    if (key === 'z') e.shiftKey ? redo() : undo();
    else if (key === 'y') redo();
    else if (key === 'a') {
      setTool('select');
      selected = new Set(history.doc.items.filter(m.editable).map((i) => i.id));
      render();
    } else if (key === 'c' && e.shiftKey) {
      // 未選択のまま注釈のコピーを押しても、一時編集を確定して閉じない。
      if (selected.size) copySelection();
      else say(tr('コピーする注釈を選択してください'));
    } else if (key === 'c') void copy();
    else if (key === 'p') pinButton.click();
    else if (key === 'l' && selected.size) lockSelection();
    else if (key === 't' && e.shiftKey) ocrButton.click();
    else if (key === 'v' && copiedItems.length && !e.shiftKey) paste(copiedItems);
    else if (key === 'v') void run(() => insertPicture({ kind: 'clipboard' }));
    else if (key === 's') (e.shiftKey ? jpegButton : saveButton).click();
    else if (key === '0') fit();
    else if (key === '=' || key === '+' || key === ';') zoomAt(middle, 1.25);
    else if (key === '-') zoomAt(middle, 0.8);
    else if (key === 'd' && selected.size) paste(selectedItems());
    else return;
  } else if (key === ' ' && !(e.target instanceof HTMLInputElement) && !(e.target instanceof HTMLButtonElement && e.target.matches(':focus-visible'))) {
    panning = true;
    canvas.style.cursor = 'grab';
  } else if (key === '?') showKeys();
  else if (key === 'q' && !draft) layers.toggle();
  else if (key === 'y' && !e.altKey) copyColor();
  else if ((key === 'n' || key === 'x') && !e.altKey) {
    styles.step.stamp = key === 'n' ? 'number' : 'check';
    setTool('step');
  }
  else if (key === 'k' && !e.altKey) void run(transform);
  else if (key === 'i' && !e.altKey) void run(choosePicture);
  else if (key === 'g') toggleGuides();
  else if ((key === '[' || key === ']') && selected.size) {
    changeSelection((d) => m.reorder(d, selected, key === ']' ? 'up' : 'down'));
  }
  else if (key === 'escape') {
    if (selected.size) select(null);
    else setTool('select');
  } else if (key === 'enter' && tool === 'crop') setTool('select');
  else if ((key === 'backspace' || key === 'delete') && selected.size) removeSelected();
  else if (arrow && selected.size && !(e.target instanceof HTMLInputElement)) {
    const step = (e.shiftKey ? 10 : 1) * unit();
    changeSelection((d) => moveItems(d, selected, arrow[0] * step, arrow[1] * step));
  } else {
    const next = TOOLS.find(([, , letter]) => letter.toLowerCase() === key);
    if (!next || e.altKey) return;
    setTool(next[0]);
  }
  e.preventDefault();
});

function releasePan() {
  if (!panning) return;
  panning = false;
  if (!drag) canvas.style.cursor = 'default';
}
addEventListener('keyup', (e) => { if (e.key === ' ') releasePan(); });
addEventListener('blur', releasePan);

// ---------- 画像を開く
function renderRecent(shots: Shot[]) {
  const existing = new Map(Array.from(recent.querySelectorAll('button'), (b) => [b.dataset.key, b]));
  recent.replaceChildren(
    ...shots.filter((s) => !s.trashed && !s.video).slice(0, 12).map((s) => {
      const key = `${s.id}:${s.editedAt}:${s.name}`;
      const b = existing.get(key) ?? el(
        'button',
        { title: s.name, onclick: () => run(() => open(s.id)) },
        el('img', { alt: s.name, src: imageUrl('thumb', s.id, s.editedAt) }),
      );
      b.dataset.key = key;
      b.setAttribute('aria-current', String(s.id === shot?.id));
      return b;
    }),
  );
  renderHeader();
}

let refreshing = 0;
async function refreshRecent() {
  if (!shot) return;
  const turn = ++refreshing;
  const shots = await api.listShots(shot.id);
  if (turn !== refreshing) return;
  shot = shots.find((s) => s.id === shot?.id) ?? shot;
  renderRecent(shots);
}

let opening = 0;
async function open(id: number) {
  const turn = ++opening;
  if (id === shot?.id) return;
  // 保存できなければ、失わないように今の画像を開いたままにする
  await flush();
  const image = new Image();
  image.crossOrigin = 'anonymous';
  image.src = imageUrl('original', id);
  const [json, shots] = await Promise.all([api.loadEdits(id), api.listShots(id), image.decode()]);
  if (turn !== opening) return;
  const doc = m.parseDoc(json);
  const nextSource = sourceOf(image);
  if (doc.items.some((i) => i.type === 'picture')) {
    await (await import('./edit/picture')).loadPictures(nextSource, doc.items);
    if (turn !== opening) return;
  }
  await flush();
  if (turn !== opening) return;
  const next = shots.find((s) => s.id === id);
  if (!next) throw new Error(tr('画像が見つかりません'));
  if (next.trashed) throw new Error(tr('ごみ箱の画像は元に戻してから編集してください'));
  document.querySelector<HTMLDialogElement>('#transform[open]')?.close();
  document.querySelector<HTMLDialogElement>('#color-picker[open]')?.close();
  document.querySelector<HTMLDialogElement>('#pictures[open]')?.close();
  document.querySelector<HTMLDialogElement>('#redact[open]')?.close();
  document.querySelector<HTMLDialogElement>('dialog.ocr[open]')?.close();
  refreshing++;
  shot = next;
  source = nextSource;
  history = new m.History(doc);
  tool = 'select';
  choose(null);
  fit();
  render();
  renderRecent(shots);
}

async function openTarget() {
  const id = await api.editorTarget();
  if (id !== null) await open(id);
}

new ResizeObserver(() => (fitted ? fit() : requestDraw())).observe(stage);
if (draft) {
  title.textContent = tr('画像を読み込んでいます…');
  await run(async () => {
    const image = new Image();
    const url = URL.createObjectURL(new Blob([await api.takeDraft()], { type: 'image/png' }));
    try {
      image.src = url;
      await image.decode();
    } finally {
      URL.revokeObjectURL(url);
    }
    source = sourceOf(image);
    fit();
    render();
    copyButton.disabled = false;
  });
  if (!source) title.textContent = tr('画像を開けませんでした。もう一度撮影してください');
} else {
  void listen('shots-changed', () => run(refreshRecent));
  void listen('editor-open', () => run(openTarget));
  void listen<[number, number | null]>('editor-flush', async ({ payload: [request, target] }) => {
    let saved = false;
    await run(async () => {
      if (target === null || target === shot?.id) await flush();
      saved = true;
    });
    await api.editorFlushed(request, saved, shot?.id ?? null);
  });
  void editorWindow.onCloseRequested(async (e) => {
    try {
      await flush();
    } catch (error) {
      e.preventDefault();
      say(String(error));
    }
  });
  await run(openTarget);
}
