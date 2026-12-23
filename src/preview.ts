import { listen } from '@tauri-apps/api/event';
import { api, find, imageUrl } from './api';

const CLOSE_AFTER = 6000;

const image = find<HTMLImageElement>('img');
const message = find('#message');
let id = 0;
let timer = 0;

if (navigator.userAgent.includes('Mac')) document.body.classList.add('mac');

const stopTimer = () => clearTimeout(timer);
function startTimer() {
  stopTimer();
  timer = setTimeout(() => void api.closePreview(), CLOSE_AFTER);
}

async function show() {
  const preview = await api.currentPreview();
  if (!preview) return;
  id = preview.shot.id;
  message.textContent = preview.copied
    ? 'コピーして履歴に保存しました'
    : '履歴に保存しました（コピーはできませんでした）';
  image.src = imageUrl('thumb', id);
  await image.decode().catch(() => undefined);
  await api.previewReady();
  startTimer();
}

document.documentElement.addEventListener('pointerenter', stopTimer);
document.documentElement.addEventListener('pointerleave', startTimer);
find('#close').addEventListener('click', () => void api.closePreview());
find('#edit').addEventListener('click', () => {
  void api.openEditor(id);
  void api.closePreview();
});
find('#history').addEventListener('click', () => {
  void api.openLibrary();
  void api.closePreview();
});
find('#pin').addEventListener('click', async () => {
  stopTimer();
  const current = id;
  try {
    await api.pin(current);
    if (current === id) await api.closePreview();
  } catch (e) {
    message.textContent = String(e);
    startTimer();
  }
});
find('#save').addEventListener('click', async () => {
  stopTimer();
  try {
    if (await api.save(id)) message.textContent = 'ファイルに保存しました';
  } catch (e) {
    message.textContent = `保存できませんでした: ${String(e)}`;
  }
  startTimer();
});

void listen('preview-changed', () => void show());
void show();
