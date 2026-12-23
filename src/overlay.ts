import { emit, listen } from '@tauri-apps/api/event';
import { api, find, imageUrl } from './api';
import { HANDLES, between, isUsable, move, resize, type Handle, type Point, type Rect } from './selection';

const index = Number(new URLSearchParams(location.search).get('index'));

const shot = find<HTMLImageElement>('#shot');
const dim = find('#dim');
const box = find('#selection');
const size = find('#size');
const loupe = find('#loupe');
const lens = find<HTMLCanvasElement>('canvas', loupe);
const swatch = find('i', loupe);
const colorText = find('span', loupe);
const bar = find('#bar');
const shoot = find<HTMLButtonElement>('#shoot');
const hint = find('span', bar);
const pen = lens.getContext('2d', { willReadFrequently: true })!;

box.append(
  ...HANDLES.map((h) => {
    const dot = document.createElement('i');
    dot.dataset.handle = h;
    return dot;
  }),
);

let rect: Rect | null = null;
let drag: { from: Point; origin: Rect | null; handle: Handle | null } | null = null;
let color = '';
let session = 0;
/** 撮影か中止を伝えたあと、または待機中 */
let done = true;

const bounds = (): Point => ({ x: innerWidth, y: innerHeight });
const at = (e: PointerEvent): Point => ({ x: e.clientX, y: e.clientY });

function render() {
  const visible = !!rect && (rect.width > 0 || rect.height > 0);
  dim.hidden = visible;
  box.hidden = size.hidden = !visible;
  shoot.disabled = !isUsable(rect);
  bar.hidden = !!drag;
  hint.textContent = isUsable(rect) ? 'Enter で撮影　Esc で中止' : 'ドラッグで選択　Esc で中止';
  if (!rect) return;
  const { x, y, width, height } = rect;
  Object.assign(box.style, { left: `${x}px`, top: `${y}px`, width: `${width}px`, height: `${height}px` });
  const pixels = (v: number) => Math.round((v * shot.naturalWidth) / innerWidth);
  size.textContent = `${pixels(width)} × ${pixels(height)}`;
  size.style.left = `${Math.min(Math.max(x + width / 2, 60), innerWidth - 60)}px`;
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
  colorText.textContent = `${color}　C でコピー`;

  loupe.hidden = false;
  const gap = 24;
  const left = x + gap + 140 > innerWidth ? x - gap - 132 : x + gap;
  const top = y + gap + 180 > innerHeight ? y - gap - 170 : y + gap;
  loupe.style.transform = `translate(${left}px, ${top}px)`;
}

async function finish() {
  if (done || !isUsable(rect)) return;
  done = true;
  await api.finishRegion(index, {
    x: rect.x / innerWidth,
    y: rect.y / innerHeight,
    width: rect.width / innerWidth,
    height: rect.height / innerHeight,
  });
}

function cancel() {
  if (done) return;
  done = true;
  void api.cancelRegion();
}

addEventListener('pointerdown', (e) => {
  const target = e.target as Element;
  if (e.button !== 0 || bar.contains(target)) return;
  const inside = box.contains(target);
  drag = {
    from: at(e),
    origin: inside ? rect : null,
    handle: ((target as HTMLElement).dataset.handle as Handle | undefined) ?? null,
  };
  if (!inside) rect = null;
  document.body.setPointerCapture(e.pointerId);
  // 選択は全モニターで 1 つだけにする
  void emit('selection-started', index);
  render();
});

addEventListener('pointermove', (e) => {
  const p = at(e);
  if (drag) {
    const dx = p.x - drag.from.x;
    const dy = p.y - drag.from.y;
    if (!drag.origin) rect = between(drag.from, p, bounds());
    else if (drag.handle) rect = resize(drag.origin, drag.handle, dx, dy, bounds());
    else rect = move(drag.origin, dx, dy, bounds());
    render();
  }
  if (bar.contains(e.target as Element)) loupe.hidden = true;
  else renderLoupe(p);
});

function endDrag() {
  if (!drag) return;
  drag = null;
  if (!isUsable(rect)) rect = null;
  render();
}
addEventListener('pointerup', endDrag);
addEventListener('pointercancel', endDrag);
document.documentElement.addEventListener('pointerleave', () => (loupe.hidden = true));
box.addEventListener('dblclick', () => void finish());
addEventListener('contextmenu', (e) => {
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
  const arrow = ARROWS[e.key];
  if (e.key === 'Escape') cancel();
  else if (e.key === 'Enter' && document.activeElement?.id !== 'cancel') void finish();
  else if (e.key.toLowerCase() === 'c' && color) {
    void api.copyText(color).then(() => (colorText.textContent = `${color}　コピーしました`));
  } else if (arrow && rect) {
    const step = e.shiftKey ? 10 : 1;
    rect = move(rect, arrow[0] * step, arrow[1] * step, bounds());
    render();
  } else return;
  e.preventDefault();
});

shoot.addEventListener('click', () => void finish());
find('#cancel').addEventListener('click', cancel);
void listen<number>('selection-started', ({ payload }) => {
  if (payload === index) return;
  rect = null;
  loupe.hidden = true;
  render();
});

function reset() {
  rect = null;
  drag = null;
  color = '';
  loupe.hidden = true;
  (document.activeElement as HTMLElement | null)?.blur();
  render();
}

/** このウィンドウは使い回すので、撮影のたびに状態を戻して新しい静止画を読み込む */
async function begin(id: number) {
  if (id === session) return;
  session = id;
  done = false;
  reset();
  shot.src = `${imageUrl('frame', index)}?session=${id}`;
  try {
    await shot.decode();
    if (id === session) await api.overlayReady(id, index);
  } catch (e) {
    // 読み込み中に中止されたか、次の撮影が始まった場合は何もしない
    if (id !== session || done) return;
    console.error(e);
    cancel();
  }
}

shot.crossOrigin = 'anonymous';
await listen<number>('overlay-begin', ({ payload }) => void begin(payload));
await listen('overlay-end', () => {
  done = true;
  reset();
  // 大きな静止画をメモリに残さない
  shot.removeAttribute('src');
});
const current = await api.overlaySession();
if (current !== null) void begin(current);
