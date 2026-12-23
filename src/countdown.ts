import { listen } from '@tauri-apps/api/event';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { api, find } from './api';

const timer = find('#timer span');
const cancel = () => getCurrentWindow().destroy();
find('#stop').onclick = cancel;
addEventListener('keydown', (e) => { if (e.key === 'Escape') void cancel(); });
await listen<number>('countdown', ({ payload }) => { timer.textContent = `${payload} 秒後に撮影`; });
await api.timerReady();
