import { followLanguage, tr, type Message } from './i18n.ts';
import { emit, listen } from '@tauri-apps/api/event';
import { api, find, imageUrl, type Overlay, type PhotoOutput, type PhotoPreferences, type RecordingAudio, type Region, type WindowTarget } from './api';
import { icon } from './dom';
import { showOcr } from './ocr';
import { showQr } from './qr';
import { HANDLES, between, isUsable, move, recordingSize, rescaleRect, resize, type Handle, type Point, type Rect } from './selection';

const index = Number(new URLSearchParams(location.search).get('index'));

const shot = find<HTMLImageElement>('#shot');
const dim = find('#dim');
const box = find('#selection');
const size = find<HTMLButtonElement>('#size');
const precise = find<HTMLButtonElement>('#precise');
const loupe = find('#loupe');
const lens = find<HTMLCanvasElement>('canvas', loupe);
const swatch = find('i', loupe);
const colorText = find('span', loupe);
const bar = find('#bar');
const shoot = find<HTMLButtonElement>('#shoot');
const copy = find<HTMLButtonElement>('#copy');
const editCopy = find<HTMLButtonElement>('#edit-copy');
const edit = find<HTMLButtonElement>('#edit');
const ocr = find<HTMLButtonElement>('#ocr');
const qr = find<HTMLButtonElement>('#qr');
const regionMode = find<HTMLButtonElement>('#region');
const windowMode = find<HTMLButtonElement>('#window');
const video = find<HTMLButtonElement>('#video');
const scrollMode = find<HTMLButtonElement>('#scroll');
const fps = find<HTMLButtonElement>('#fps');
const quality = find<HTMLButtonElement>('#quality');
const limit = find<HTMLSelectElement>('#limit');
const cursor = find<HTMLSelectElement>('#cursor');
const audio = find<HTMLSelectElement>('#audio');
const full = find<HTMLButtonElement>('#full');
const hint = find('#hint');
const pen = lens.getContext('2d', { willReadFrequently: true })!;

regionMode.prepend(icon('region'));
windowMode.prepend(icon('window'));
full.prepend(icon('screen'));
qr.prepend(icon('qr'));

box.append(
  ...HANDLES.map((h) => {
    const dot = document.createElement('i');
    dot.dataset.handle = h;
    return dot;
  }),
);

let rect: Rect | null = null;
let drag: { from: Point; origin: Rect | null; handle: Handle | null; quick: boolean } | null = null;
let color = '';
let session = 0;
let picking = false;
let windowOutput: PhotoOutput | null = null;
let recording = false;
let scrolling = false;
let mac = false;
const defaultPhoto: PhotoPreferences = { output: 'copyAndSave', quick: false, preview: true };
let photo = defaultPhoto;
const shootLabel: Record<PhotoOutput, Message> = {
  copyAndSave: '撮影', historyOnly: '履歴に保存', edit: '撮影して編集', copyOnly: 'コピーのみ', editCopy: '編集してコピー',
};
const resultLabel: Record<PhotoOutput, Message> = {
  copyAndSave: 'コピーして履歴に保存', historyOnly: '履歴に保存', edit: '履歴に保存して編集',
  copyOnly: 'コピー（履歴なし）', editCopy: '編集してコピー（履歴なし）',
};
const actions = [[copy, 'copyOnly'], [editCopy, 'editCopy'], [edit, 'edit'], [shoot, null]] as const;
let rate: 15 | 30 = 30;
let maxHeight: 720 | 1080 = 1080;
let targets: WindowTarget[] | null = null;
let target: number | null = null;
let locked = false;
let pointer: Point | null = null;
let modal: HTMLDialogElement | undefined;
/** 撮影か中止を伝えたあと、または待機中 */
let done = true;

const bounds = (): Point => ({ x: innerWidth, y: innerHeight });
const at = (e: PointerEvent): Point => ({ x: e.clientX, y: e.clientY });
const normalized = (r: Rect): Region => ({
  x: r.x / innerWidth, y: r.y / innerHeight, width: r.width / innerWidth, height: r.height / innerHeight,
});
const sourceSize = () => recording && mac ? bounds() : { x: shot.naturalWidth, y: shot.naturalHeight };
function videoSize(r: Rect) {
  const size = picking && targets?.find(([n]) => n === target)?.[2];
  return size
    ? recordingSize({ x: 0, y: 0, width: 1, height: 1 }, { x: size[0], y: size[1] }, maxHeight)
    : recordingSize(normalized(r), sourceSize(), maxHeight);
}
const entireDisplay = () => rect?.width === innerWidth && rect.height === innerHeight;

function photoHint(modifier: string) {
  const output = windowOutput ?? photo.output;
  const label = tr(resultLabel[output]);
  if (picking) {
    if (targets === null) return tr('ウィンドウを確認中…');
    if (!targets.length) return tr('対象がありません　Space で範囲選択');
    const copy = output === 'copyOnly' ? '' : tr('　{0}＋クリックでコピーのみ', modifier);
    const edit = output === 'edit' ? '' : tr('　Shift＋クリックで編集');
    return tr('クリックで{0}{1}{2}', label, copy, edit);
  }
  if (isUsable(rect)) {
    const copy = output === 'copyOnly' ? '' : tr('　{0}＋Enter でコピーのみ', modifier);
    return tr('Enter で{0}{1}　Esc で中止', label, copy);
  }
  if (!photo.quick) return tr('ドラッグで選択　Space でウィンドウ選択　Esc で中止');
  const quick = output === 'copyOnly' ? '' : tr('　{0}＋ドラッグでコピーのみ', modifier);
  return tr('ドラッグで{0}{1}　Shift で調整', label, quick);
}

function renderBar() {
  const still = !recording && !scrolling;
  const modifier = mac ? '⌘' : 'Ctrl';
  const copyKey = mac ? '⌘C' : 'Ctrl+C';
  const fullSelected = !picking && entireDisplay();
  regionMode.hidden = windowMode.hidden = scrolling;
  full.hidden = scrolling;
  regionMode.setAttribute('aria-pressed', String(!picking && !fullSelected));
  windowMode.setAttribute('aria-pressed', String(picking));
  full.setAttribute('aria-pressed', String(fullSelected));
  full.title = tr('この画面全体を選択（{0}）', mac ? '⌘A' : 'Ctrl+A');
  for (const [button, output] of actions) {
    button.hidden = output !== null && (!still || photo.output === output);
    button.disabled = picking ? !targets?.length || (recording && !locked) : !isUsable(rect);
    button.classList.toggle('primary', windowOutput === output);
    if (picking && still) button.setAttribute('aria-pressed', String(windowOutput === output));
    else button.removeAttribute('aria-pressed');
  }
  copy.dataset.key = copyKey;
  editCopy.dataset.key = mac ? '⇧E' : 'Shift+E';
  const subject = picking ? tr('次にクリックしたウィンドウを') : '';
  copy.title = tr('{0}履歴に残さずコピー（{1}）', subject, copyKey);
  editCopy.title = tr('{0}履歴に残さず編集してコピー（{1}）', subject, editCopy.dataset.key);
  edit.title = tr('{0}履歴に保存して編集（E）', subject);
  qr.disabled = ocr.disabled = !isUsable(rect);
  qr.hidden = ocr.hidden = picking || recording || scrolling;
  scrollMode.hidden = picking || recording;
  scrollMode.textContent = scrolling ? tr('静止画') : tr('スクロール');
  video.hidden = scrolling;
  video.textContent = recording ? tr('静止画') : tr('録画');
  precise.hidden = picking;
  fps.hidden = cursor.hidden = audio.hidden = quality.hidden = limit.hidden = !recording;
  quality.textContent = tr('最大 {0}p', maxHeight);
  fps.textContent = `${rate} fps`;
  shoot.textContent = recording ? tr('録画を開始') : scrolling ? tr('スクロール撮影を開始') : tr(shootLabel[photo.output]);
  shoot.title = !still ? tr('Enter で開始') : picking ? subject + tr(resultLabel[photo.output])
    : photo.output === 'copyOnly' ? copy.title : tr('{0}（{1}＋クリックでコピーのみ）', tr(resultLabel[photo.output]), modifier);
  document.body.classList.toggle('photo', still);
  document.body.classList.toggle('video', recording);
  document.body.classList.toggle('scroll', scrolling);
  document.body.classList.toggle('windows', picking);
  bar.classList.toggle('above', !picking && !!rect && rect.y + rect.height > innerHeight - 110 && rect.y > 110);
  if (still) hint.textContent = photoHint(modifier);
  if (scrolling) hint.textContent = tr('固定の見出しを除いて、縦に動く範囲を選択');
  if (recording) {
    const start = picking
      ? targets === null ? tr('ウィンドウを確認中…') : !targets.length ? tr('対象がありません　Space で範囲選択')
        : locked ? tr('このウィンドウだけを録画　開始は 3 秒後') : tr('録画するウィンドウをクリック')
      : isUsable(rect) ? tr('3 秒後に開始') : tr('ドラッグで選択');
    const source = audio.value === 'microphone' ? tr('既定のマイクを使用')
      : audio.value === 'both' || audio.value === 'system' ? tr('範囲外のアプリの音も含みます') : '';
    audio.classList.toggle('enabled', audio.value !== 'none');
    hint.textContent = source ? start + ' · ' + source : start;
  }
}

function render() {
  const visible = !!rect && (rect.width > 0 || rect.height > 0);
  dim.hidden = visible;
  box.hidden = size.hidden = !visible;
  size.disabled = picking || !!drag;
  bar.hidden = !!drag;
  if (!drag) renderBar();
  if (!rect) return;
  const { x, y, width, height } = rect;
  Object.assign(box.style, { left: `${x}px`, top: `${y}px`, width: `${width}px`, height: `${height}px` });
  const w = (v: number) => Math.round((v * shot.naturalWidth) / innerWidth);
  const h = (v: number) => Math.round((v * shot.naturalHeight) / innerHeight);
  if (recording) {
    const out = videoSize(rect);
    size.textContent = `${picking ? tr('ウィンドウ全体') + ' · ' : ''}${out.x} × ${out.y} · MP4`;
    if (!drag && Math.min(out.x, out.y) < 64) {
      shoot.disabled = true;
      hint.textContent = tr('幅・高さは 64 px 以上');
    }
  } else size.textContent = picking ? tr('ウィンドウ全体') : `${w(x + width) - w(x)} × ${h(y + height) - h(y)}`;
  if (scrolling && !drag && (w(x + width) - w(x) < 64 || h(y + height) - h(y) < 96)) {
    shoot.disabled = true;
    hint.textContent = tr('幅 64 px、高さ 96 px 以上');
  }
  size.style.left = `${Math.min(Math.max(x + width / 2, 92), innerWidth - 92)}px`;
  size.style.top = `${y > 44 ? y - 38 : y + 12}px`;
}

const LENS_PIXELS = 11;

function renderLoupe({ x, y }: Point) {
  const px = Math.min(Math.floor((x * shot.naturalWidth) / innerWidth), shot.naturalWidth - 1);
  const py = Math.min(Math.floor((y * shot.naturalHeight) / innerHeight), shot.naturalHeight - 1);
  const half = (LENS_PIXELS - 1) / 2;
  const cell = lens.width / LENS_PIXELS;
  pen.imageSmoothingEnabled = false;
  pen.fillStyle = '#000';
  pen.fillRect(0, 0, lens.width, lens.height);
  pen.drawImage(shot, px - half, py - half, LENS_PIXELS, LENS_PIXELS, 0, 0, lens.width, lens.height);
  const [r = 0, g = 0, b = 0] = pen.getImageData(lens.width / 2, lens.height / 2, 1, 1).data;
  color = `#${[r, g, b].map((v) => v.toString(16).padStart(2, '0')).join('')}`.toUpperCase();
  pen.lineWidth = 2;
  pen.strokeStyle = r * 0.3 + g * 0.6 + b * 0.1 > 140 ? '#000' : '#fff';
  pen.strokeRect(half * cell, half * cell, cell, cell);
  swatch.style.background = color;
  colorText.textContent = tr('{0}　C でコピー', color);

  loupe.hidden = false;
  const gap = 24;
  const left = x + gap + 140 > innerWidth ? x - gap - 132 : x + gap;
  const top = y + gap + 180 > innerHeight ? y - gap - 170 : y + gap;
  loupe.style.transform = `translate(${left}px, ${top}px)`;
}

function highlight(p: Point) {
  const x = p.x / innerWidth;
  const y = p.y / innerHeight;
  const hit = targets?.find(([, r]) => x >= r.x && y >= r.y && x < r.x + r.width && y < r.y + r.height);
  if ((hit?.[0] ?? null) === target) return;
  target = hit?.[0] ?? null;
  const r = hit?.[1];
  rect = r ? { x: r.x * innerWidth, y: r.y * innerHeight, width: r.width * innerWidth, height: r.height * innerHeight } : null;
  render();
}

async function setPicking(on: boolean) {
  if (drag || done) return;
  picking = on;
  locked = false;
  windowOutput = null;
  target = rect = null;
  loupe.hidden = true;
  render();
  if (!picking) return;
  const id = session;
  if (!targets) {
    const list = await api.windowTargets(session, index).catch(() => []);
    if (done || id !== session) return;
    targets = list;
    render();
  }
  if (picking && pointer) highlight(pointer);
}

function chooseMode(mode: 'region' | 'window') {
  if (drag || done || scrolling) return;
  const current = picking ? 'window' : entireDisplay() ? 'screen' : 'region';
  if (mode !== current) void emit('overlay-mode', { session, picking: mode === 'window' });
}

function toggleSpecial(kind: 'record' | 'scroll') {
  if (drag || done) return;
  const active = kind === 'record' ? recording : scrolling;
  void emit('overlay-special', { session, mode: active ? 'region' : kind });
}

function selectDisplay() {
  if (drag || done) return;
  if (picking) void setPicking(false);
  loupe.hidden = true;
  rect = { x: 0, y: 0, width: innerWidth, height: innerHeight };
  void emit('selection-started', { session, index });
  render();
}

function copyModifier(e: MouseEvent | KeyboardEvent) {
  // Windows の撮影開始キー（Ctrl+Alt+数字）を放す前のクリックは通常どおり扱う。
  return mac ? e.metaKey : e.ctrlKey && !e.altKey;
}

function confirmSelection(e: MouseEvent | KeyboardEvent) {
  void finish(copyModifier(e) ? 'copyOnly' : windowOutput);
}

async function finish(output: PhotoOutput | null = null) {
  if (done || drag || !isUsable(rect) || shoot.disabled || (picking && (target === null || (recording && !locked)))) return;
  done = true;
  if (scrolling) await api.startScroll(session, index, normalized(rect));
  else if (recording) await api.startRecording(session, index, normalized(rect), target, {
    fps: rate, cursor: cursor.value !== 'off', highlight: cursor.value === 'ring',
    maxHeight, limitSeconds: Number(limit.value) || null, audio: audio.value as RecordingAudio,
  });
  else await api.finishRegion(session, index, normalized(rect), target, output);
}

function cancel() {
  if (done) return;
  done = true;
  void api.cancelRegion(session);
}

function readSelection(show: typeof showQr) {
  if (done || modal?.open || drag || picking || recording || scrolling || !isUsable(rect)) return;
  const id = session;
  loupe.hidden = true;
  modal = show({ kind: 'region', session, index, region: normalized(rect) }, () => {
    if (session === id) cancel();
  });
}

async function specifySize() {
  if (done || drag || picking || modal?.open || !shot.naturalWidth) return;
  const id = session;
  loupe.hidden = true;
  const { specifyRegion } = await import('./region-size');
  if (session !== id || done || drag || picking || modal?.open) return;
  const source = sourceSize();
  const min = recording ? { x: 64, y: 64 } : scrolling ? { x: 64, y: 96 }
    : { x: Math.ceil(3 * source.x / innerWidth), y: Math.ceil(3 * source.y / innerHeight) };
  const initial = rect && rescaleRect(rect, bounds(), source, true);
  modal = specifyRegion(recording ? 'record' : scrolling ? 'scroll' : 'region',
    source, min, initial, maxHeight, (r) => {
      if (id !== session || done) return;
      rect = rescaleRect(r, source, bounds());
      void emit('selection-started', { session, index });
      render();
    });
}

addEventListener('pointerdown', (e) => {
  const target = e.target as Element;
  if (done || modal?.open || e.button !== 0 || bar.contains(target) || target === size) return;
  if (picking) {
    highlight(at(e));
    return;
  }
  const inside = box.contains(target);
  drag = {
    from: at(e),
    origin: inside ? rect : null,
    handle: ((target as HTMLElement).dataset.handle as Handle | undefined) ?? null,
    quick: photo.quick && !inside && !recording && !scrolling && !e.shiftKey,
  };
  if (!inside) rect = null;
  // 選択枠内でのダブルクリックは枠自身に届ける。
  (inside && !drag.handle ? box : document.body).setPointerCapture(e.pointerId);
  // 選択は全モニターで 1 つだけにする
  void emit('selection-started', { session, index });
  render();
});

function clearPointer() {
  pointer = null;
  loupe.hidden = true;
  if (picking && !locked && target !== null) {
    target = rect = null;
    render();
  }
}

addEventListener('pointermove', (e) => {
  if (done || modal?.open) return;
  if (bar.contains(e.target as Element)) return clearPointer();
  const p = at(e);
  pointer = p;
  if (picking) {
    if (!locked) highlight(p);
    return;
  }
  if (drag) {
    const dx = p.x - drag.from.x;
    const dy = p.y - drag.from.y;
    if (!drag.origin) rect = between(drag.from, p, bounds());
    else if (drag.handle) rect = resize(drag.origin, drag.handle, dx, dy, bounds());
    else rect = move(drag.origin, dx, dy, bounds());
    render();
  }
  if (e.target === size) loupe.hidden = true;
  else renderLoupe(p);
});

function endDrag(e: PointerEvent) {
  if (!drag) return;
  const quick = drag.quick && !e.shiftKey && e.type === 'pointerup' && e.button === 0;
  drag = null;
  loupe.hidden = true;
  if (!isUsable(rect)) rect = null;
  render();
  if (quick) confirmSelection(e);
}
addEventListener('pointerup', endDrag);
addEventListener('pointercancel', endDrag);
document.documentElement.addEventListener('pointerleave', clearPointer);
box.addEventListener('dblclick', (e) => { if (!picking) confirmSelection(e); });
addEventListener('click', (e) => {
  if (done || !picking || bar.contains(e.target as Node)) return;
  if (recording) {
    // クリックで対象を固定し、音声やサイズを選んでから明示的に開始する。
    locked = target !== null;
    if (locked) void emit('selection-started', { session, index, window: true });
    render();
    return;
  }
  if (e.shiftKey) void finish('edit');
  else confirmSelection(e);
});
addEventListener('contextmenu', (e) => {
  if (modal?.open) return;
  e.preventDefault();
  cancel();
});

const ARROWS: Record<string, [number, number]> = {
  ArrowLeft: [-1, 0],
  ArrowRight: [1, 0],
  ArrowUp: [0, -1],
  ArrowDown: [0, 1],
};

addEventListener('keydown', (e) => {
  if (done || modal?.open || e.target instanceof HTMLSelectElement) return;
  const arrow = ARROWS[e.key];
  if (e.key === 'Escape') cancel();
  else if (e.key.toLowerCase() === 'w' && !e.altKey && !e.metaKey && !e.ctrlKey) void specifySize();
  else if (e.key.toLowerCase() === 'r') {
    if (!e.repeat) toggleSpecial('record');
  } else if (e.key.toLowerCase() === 's') {
    if (!e.repeat) toggleSpecial('scroll');
  }
  else if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'a') selectDisplay();
  else if (e.key === ' ' && !scrolling && !(document.activeElement instanceof HTMLButtonElement)) {
    if (!e.repeat) chooseMode(picking ? 'region' : 'window');
  }
  else if (e.key === 'Enter') {
    // 通常の Enter はフォーカス中のボタンに渡す。コピーのショートカットは選択全体に適用する。
    if (document.activeElement instanceof HTMLButtonElement && (recording || scrolling || !copyModifier(e))) return;
    confirmSelection(e);
  }
  else if (!recording && !scrolling && e.key.toLowerCase() === 'e') void finish(e.shiftKey ? 'editCopy' : 'edit');
  else if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'c') {
    if (!recording && !scrolling) void finish('copyOnly');
  }
  else if (e.key.toLowerCase() === 't') readSelection(showOcr);
  else if (e.key.toLowerCase() === 'q' && !e.metaKey && !e.ctrlKey && !e.altKey) readSelection(showQr);
  else if (!picking && e.key.toLowerCase() === 'c' && color) {
    void api.copyText(color).then(() => (colorText.textContent = tr('{0}　コピーしました', color)));
  } else if (!picking && arrow && rect) {
    // Retina や拡大表示でも 1 画素ずつ操作する。録画の幅と高さは偶数にする。
    const step = e.shiftKey ? 10 : recording && (e.metaKey || e.ctrlKey) ? 2 : 1;
    const source = sourceSize();
    const dx = arrow[0] * step * innerWidth / source.x;
    const dy = arrow[1] * step * innerHeight / source.y;
    if (e.metaKey || e.ctrlKey) {
      const next = resize(rect, 'se', dx, dy, bounds());
      if (rect.width + dx >= 3 && rect.height + dy >= 3) rect = next;
    } else rect = move(rect, dx, dy, bounds());
    render();
  } else return;
  e.preventDefault();
});

for (const [button, output] of actions) {
  button.addEventListener('click', (e) => {
    if (!picking || recording) {
      if (output) void finish(output);
      else confirmSelection(e);
      return;
    }
    // バーへ移動する間に別のウィンドウを通過するため、次にクリックした対象だけを撮る。
    button.blur();
    windowOutput = output;
    render();
    void emit('overlay-window-output', { session, index, output });
  });
}
void listen<{ session: number; index: number; output: PhotoOutput | null }>('overlay-window-output', ({ payload }) => {
  if (payload.session !== session || payload.index === index || done || !picking) return;
  windowOutput = payload.output;
  render();
});
for (const b of [precise, size]) b.onclick = () => { b.blur(); void specifySize(); };
ocr.addEventListener('click', () => readSelection(showOcr));
qr.addEventListener('click', () => readSelection(showQr));
regionMode.addEventListener('click', () => { regionMode.blur(); chooseMode('region'); });
windowMode.addEventListener('click', () => { windowMode.blur(); chooseMode('window'); });
video.addEventListener('click', () => { video.blur(); toggleSpecial('record'); });
scrollMode.addEventListener('click', () => { scrollMode.blur(); toggleSpecial('scroll'); });
full.addEventListener('click', () => { full.blur(); selectDisplay(); });
limit.onchange = () => limit.blur();
audio.onchange = () => {
  audio.blur();
  render();
  void emit('overlay-audio', { session, index, value: audio.value });
};
void listen<{ session: number; index: number; value: RecordingAudio }>('overlay-audio', ({ payload }) => {
  if (payload.session !== session || payload.index === index || done) return;
  audio.value = payload.value;
  if (!audio.value) audio.value = 'none';
  render();
});
quality.addEventListener('click', () => {
  quality.blur();
  maxHeight = maxHeight === 1080 ? 720 : 1080;
  localStorage.setItem('record-quality', String(maxHeight));
  render();
});
fps.addEventListener('click', () => {
  fps.blur();
  rate = rate === 15 ? 30 : 15;
  localStorage.setItem('record-fps', String(rate));
  render();
});
cursor.addEventListener('change', () => {
  cursor.blur();
  localStorage.setItem('record-cursor', cursor.value);
});
find('#cancel').addEventListener('click', cancel);
void listen<{ session: number; mode: string }>('overlay-special', ({ payload }) => {
  if (payload.session !== session || done) return;
  modal?.close();
  recording = payload.mode === 'record';
  scrolling = payload.mode === 'scroll';
  if (picking) void setPicking(!scrolling);
  else render();
});
void listen<{ session: number; picking: boolean }>('overlay-mode', ({ payload }) => {
  if (payload.session !== session || done || scrolling) return;
  modal?.close();
  void setPicking(payload.picking);
});
void listen<{ session: number; index: number; window?: boolean }>('selection-started', ({ payload }) => {
  if (payload.session !== session || payload.index === index) return;
  modal?.close();
  void setPicking(recording && !!payload.window);
});

function reset() {
  modal?.close();
  modal = undefined;
  rect = null;
  drag = null;
  picking = false;
  locked = false;
  windowOutput = null;
  targets = target = pointer = null;
  color = '';
  loupe.hidden = true;
  (document.activeElement as HTMLElement | null)?.blur();
  render();
}

/** このウィンドウは使い回すので、撮影のたびに状態を戻して新しい静止画を読み込む */
async function begin({ id, mode, mac: isMac, photo: settings }: Overlay) {
  if (id <= session) return;
  session = id;
  done = false;
  recording = mode === 'record';
  scrolling = mode === 'scroll';
  mac = isMac;
  photo = settings ?? defaultPhoto;
  rate = localStorage.getItem('record-fps') === '15' ? 15 : 30;
  maxHeight = localStorage.getItem('record-quality') === '720' ? 720 : 1080;
  // 録音は毎回明示的に選んだときだけ行う。前の録画の停止時間も持ち越さない。
  audio.value = 'none';
  limit.value = '0';
  const pointerMode = localStorage.getItem('record-cursor');
  cursor.value = pointerMode === 'off' || pointerMode === 'ring' ? pointerMode : 'on';
  reset();
  if (mode === 'window') void setPicking(true);
  shot.src = `${imageUrl('frame', index)}?session=${id}`;
  try {
    await shot.decode();
    if (id === session && !done) await api.overlayReady(id, index);
  } catch (e) {
    // 読み込み中に中止されたか、次の撮影が始まった場合は何もしない
    if (id !== session || done) return;
    console.error(e);
    cancel();
  }
}

shot.crossOrigin = 'anonymous';
await followLanguage(renderBar);
await listen<Overlay>('overlay-begin', ({ payload }) => void begin(payload));
await listen<number>('overlay-end', ({ payload }) => {
  if (session !== payload) return;
  done = true;
  reset();
  // 大きな静止画をメモリに残さない
  shot.removeAttribute('src');
});
const current = await api.overlaySession();
if (current !== null) void begin(current);
