import { tr } from './i18n.ts';
import { listen } from '@tauri-apps/api/event';
import { api, find, keyLabel } from './api';

type Progress = { count: number; width: number; height: number; mac: boolean; key: string | null; message: string; automatic: boolean; error: boolean };
const id = Number(new URLSearchParams(location.search).get('session'));
const size = find('header span');
const message = find('p');
const add = find<HTMLButtonElement>('#add');
const auto = find<HTMLButtonElement>('#auto');
const finish = find<HTMLButtonElement>('#finish');
const cancel = find<HTMLButtonElement>('#cancel');
const undo = find<HTMLButtonElement>('#undo');
let pages = 0;
let busy = false;
let automatic = false;
let confirmation = 0;

function reset() {
  clearTimeout(confirmation);
  confirmation = 0;
  cancel.textContent = tr('中止');
  cancel.classList.remove('confirm');
}

function enable(enabled: boolean) {
  busy = !enabled;
  cancel.disabled = !enabled || automatic;
  auto.disabled = !enabled || !pages;
  add.disabled = finish.disabled = !enabled || !pages || automatic;
  undo.disabled = !enabled || pages < 2 || automatic;
}

async function send(action: Parameters<typeof api.scrollControl>[1]) {
  if (busy) return;
  reset();
  enable(false);
  if (action === 'finish') message.textContent = tr('保存しています…');
  if (action === 'stopAuto') message.textContent = tr('停止しています…');
  try {
    await api.scrollControl(id, action);
  } catch (e) {
    message.textContent = String(e);
    enable(true);
  }
}

function dismiss() {
  if (busy) return;
  if (automatic) return void send('stopAuto');
  if (pages < 2 || confirmation) return void send('cancel');
  cancel.textContent = tr('破棄する');
  cancel.classList.add('confirm');
  confirmation = setTimeout(reset, 3500);
}

cancel.onclick = dismiss;
add.onclick = () => void send('add');
auto.onclick = () => void send(automatic ? 'stopAuto' : 'auto');
finish.onclick = () => void send('finish');
undo.onclick = () => void send('undo');
addEventListener('keydown', (e) => {
  if (e.repeat) return;
  if (e.key === 'Escape') dismiss();
  if (e.key === 'z' && (e.metaKey || e.ctrlKey)) undo.click();
});
await listen('scroll-dismiss', dismiss);
await listen('scroll-remind', () => {
  message.textContent = tr('ほかの操作に移る前に、スクロール撮影を完了または中止してください。');
});
await listen<Progress>('scroll-progress', ({ payload: state }) => {
  reset();
  pages = state.count;
  automatic = state.automatic;
  size.textContent = tr('{0} 枚　{1} × {2} px', pages, state.width, state.height);
  const key = state.key ? keyLabel(state.key, state.mac) : '';
  add.textContent = !automatic && key && key.length <= 12 ? tr('追加　') + key : tr('追加');
  add.title = !automatic && key ? tr('追加（{0}）', key) : tr('追加');
  auto.textContent = automatic ? tr('停止') : tr('自動撮影');
  auto.classList.toggle('running', automatic);
  message.classList.toggle('error', state.error);
  message.textContent = state.message || (automatic
    ? key ? tr('自動撮影中です。画面を動かさずにお待ちください。「停止」または {0} で止められます。', key)
      : tr('自動撮影中です。画面を動かさずにお待ちください。「停止」で止められます。')
    : tr('「自動撮影」で下へスクロールしながら撮影します。手動で動かす場合は半画面ずつ「追加」を押し、最後に「完了」を押します。'));
  enable(true);
});
await send('ready');
