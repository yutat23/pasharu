import { tr } from './i18n.ts';
import { listen } from '@tauri-apps/api/event';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { api, find, imageUrl, type Shot } from './api';
import { el, icon, toaster, type ICONS } from './dom';

const image = find<HTMLImageElement>('img');
const { run } = toaster();
const closePin = () => getCurrentWindow().destroy();
const button = (name: keyof typeof ICONS, label: string, action: () => void) => {
  const b = el('button', { title: label, onclick: action }, icon(name));
  b.setAttribute('aria-label', label);
  return b;
};
let shot: Shot | undefined;
let loading = 0;
let scale = 1;
let sizing = false;
const opacity = el('input', { type: 'range', min: '20', max: '100', value: '100', title: tr('不透明度') });
opacity.setAttribute('aria-label', opacity.title);
opacity.oninput = () => { image.style.opacity = String(Number(opacity.value) / 100); };
const copy = () => {
  const id = shot?.id;
  if (id !== undefined) void run(() => api.copy(id), tr('コピーしました'));
};
const edit = () => {
  const id = shot?.id;
  if (id !== undefined) void run(() => api.openEditor(id));
};
const reset = el('button', { className: 'scale', title: tr('初期サイズに戻す'), onclick: () => run(() => resize(null)) });
find('#actions').append(
  button('minus', tr('縮小'), () => zoom(0.8)),
  reset,
  button('plus', tr('拡大'), () => zoom(1.25)),
  opacity,
  button('copy', tr('コピー'), copy),
  button('edited', tr('編集'), edit),
  button('close', tr('ピン留めを解除（Esc）'), closePin),
);

function renderSize() {
  if (!shot) return;
  image.style.width = `${shot.width * scale / devicePixelRatio}px`;
  image.style.height = `${shot.height * scale / devicePixelRatio}px`;
  reset.textContent = `${Math.round(scale * 100)}%`;
}

async function resize(next: number | null) {
  if (sizing) return;
  sizing = true;
  try {
    scale = await api.sizePin(next);
    renderSize();
  } finally {
    sizing = false;
  }
}

function zoom(factor: number) {
  void run(() => resize(scale * factor));
}

async function reload() {
  const turn = ++loading;
  const next = await api.pinnedShot();
  if (turn !== loading) return;
  image.alt = next.name;
  const url = imageUrl('image', next.id, next.editedAt);
  if (shot && image.src === url && image.complete && image.naturalWidth && next.editedAt === shot.editedAt) {
    image.hidden = false;
    return;
  }
  // 編集済みの出力だけを使う。切り替え中に以前の画像を見せない。
  image.hidden = true;
  image.src = url;
  try {
    await image.decode();
  } catch (e) {
    if (turn !== loading) return;
    throw e;
  }
  if (turn !== loading) return;
  const refit = !shot || shot.width !== next.width || shot.height !== next.height;
  shot = next;
  if (refit) await resize(null);
  if (turn === loading) image.hidden = false;
}

addEventListener('resize', renderSize);
addEventListener('wheel', (e) => {
  if (e.target !== opacity && e.deltaY) zoom(e.deltaY < 0 ? 1.1 : 1 / 1.1);
  e.preventDefault();
}, { passive: false });
addEventListener('keydown', (e) => {
  const key = e.key.toLowerCase();
  if (e.key === 'Escape' || ((e.metaKey || e.ctrlKey) && key === 'w')) void closePin();
  else if (key === '+' || key === '=') zoom(1.25);
  else if (key === '-') zoom(0.8);
  else if (key === '0') reset.click();
  else if (key === '1') void run(() => resize(1));
  else if ((e.metaKey || e.ctrlKey) && key === 'c') void copy();
  else if (key === 'e') void edit();
  else return;
  e.preventDefault();
});
await listen('shots-changed', () => void reload().catch(closePin));
await reload().catch(closePin);
