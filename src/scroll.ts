import { listen } from '@tauri-apps/api/event';
import { api, find, keyLabel } from './api';

type Progress = { count: number; width: number; height: number; mac: boolean; key: string | null; message: string };
const id = Number(new URLSearchParams(location.search).get('session'));
const size = find('header span');
const message = find('p');
const add = find<HTMLButtonElement>('#add');
const finish = find<HTMLButtonElement>('#finish');
const cancel = find<HTMLButtonElement>('#cancel');
const undo = find<HTMLButtonElement>('#undo');
let pages = 0;
let busy = false;
let confirmation = 0;

function reset() {
  clearTimeout(confirmation);
  confirmation = 0;
  cancel.textContent = '中止';
  cancel.classList.remove('confirm');
}

function enable(enabled: boolean) {
  busy = !enabled;
  cancel.disabled = !enabled;
  add.disabled = finish.disabled = !enabled || !pages;
  undo.disabled = !enabled || pages < 2;
}

async function send(action: Parameters<typeof api.scrollControl>[1]) {
  if (busy) return;
  reset();
  enable(false);
  if (action === 'finish') message.textContent = '保存しています…';
  try {
    await api.scrollControl(id, action);
  } catch (e) {
    message.textContent = String(e);
    enable(true);
  }
}

function dismiss() {
  if (busy) return;
  if (pages < 2 || confirmation) return void send('cancel');
  cancel.textContent = '破棄する';
  cancel.classList.add('confirm');
  confirmation = setTimeout(reset, 3500);
}

cancel.onclick = dismiss;
add.onclick = () => void send('add');
finish.onclick = () => void send('finish');
undo.onclick = () => void send('undo');
addEventListener('keydown', (e) => {
  if (e.repeat) return;
  if (e.key === 'Escape') dismiss();
  if (e.key === 'z' && (e.metaKey || e.ctrlKey)) undo.click();
});
await listen('scroll-dismiss', dismiss);
await listen('scroll-remind', () => {
  message.textContent = 'ほかの操作に移る前に、スクロール撮影を完了または中止してください。';
});
await listen<Progress>('scroll-progress', ({ payload: state }) => {
  reset();
  pages = state.count;
  size.textContent = `${pages} 枚　${state.width} × ${state.height} px`;
  const key = state.key ? keyLabel(state.key, state.mac) : '';
  add.textContent = key && key.length <= 12 ? '追加　' + key : '追加';
  add.title = key ? `追加（${key}）` : '追加';
  message.classList.toggle('error', !!state.message);
  message.textContent = state.message || '半画面ほど下へスクロールし、画面が止まったら「追加」を押します。「完了」で編集画面が開きます。';
  enable(true);
});
await send('ready');
