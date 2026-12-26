import { tr } from './i18n.ts';
import { listen } from '@tauri-apps/api/event';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { api, find } from './api';

const timer = find('#timer span');
const cancel = () => getCurrentWindow().destroy();
find('#stop').onclick = cancel;
addEventListener('keydown', (e) => { if (e.key === 'Escape') void cancel(); });
await listen<number>('countdown', ({ payload }) => { timer.textContent = tr('{0} 秒後に撮影', payload); });
await api.timerReady();
