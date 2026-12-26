import { followLanguage, tr } from './i18n.ts';
import { listen } from '@tauri-apps/api/event';
import { api, find, imageUrl } from './api';

const CLOSE_AFTER = 6000;

const image = find<HTMLImageElement>('img');
const message = find('#message');
let id = 0;
let timer = 0;
let request = 0;
let hovering = false;
let saving = 0;

if (navigator.userAgent.includes('Mac')) document.body.classList.add('mac');

const stopTimer = () => clearTimeout(timer);
function startTimer() {
  stopTimer();
  const current = id;
  if (current && !hovering && saving !== current) {
    timer = setTimeout(() => void api.closePreview(current), CLOSE_AFTER);
  }
}

async function show() {
  stopTimer();
  const turn = ++request;
  const preview = await api.currentPreview();
  if (turn !== request || !preview) return;
  hovering = false;
  id = preview.shot.id;
  message.textContent = preview.copied === null ? tr('履歴に保存しました') : preview.copied
    ? tr('コピーして履歴に保存しました')
    : tr('履歴に保存しました（コピーはできませんでした）');
  image.src = imageUrl('thumb', id);
  await image.decode().catch(() => undefined);
  if (turn !== request) return;
  await api.previewReady(id);
  if (turn === request) startTimer();
}

document.documentElement.addEventListener('pointerenter', () => {
  hovering = true;
  stopTimer();
});
document.documentElement.addEventListener('pointerleave', () => {
  hovering = false;
  startTimer();
});
find('#close').addEventListener('click', () => void api.closePreview(id));
find('#edit').addEventListener('click', () => {
  void api.openEditor(id);
  void api.closePreview(id);
});
find('#history').addEventListener('click', () => {
  void api.openLibrary();
  void api.closePreview(id);
});
find('#pin').addEventListener('click', async () => {
  stopTimer();
  const current = id;
  try {
    await api.pin(current);
    if (current === id) await api.closePreview(current);
  } catch (e) {
    if (current !== id) return;
    message.textContent = String(e);
    startTimer();
  }
});
find('#save').addEventListener('click', async () => {
  stopTimer();
  const current = saving = id;
  try {
    if (await api.save(current) && current === id) message.textContent = tr('ファイルに保存しました');
  } catch (e) {
    if (current === id) message.textContent = tr('保存できませんでした: {0}', String(e));
  } finally {
    if (saving === current) saving = 0;
    if (current === id) startTimer();
  }
});

await followLanguage(() => { if (!saving) void show(); });
await listen('preview-changed', () => void show());
void show();
