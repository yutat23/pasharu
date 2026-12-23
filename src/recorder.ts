import { listen } from '@tauri-apps/api/event';
import { api, find, type Recording } from './api';
import { icon } from './dom';
import { durationLabel } from './shots';

const id = Number(new URLSearchParams(location.search).get('session'));
const timer = find('#timer span');
const pause = find<HTMLButtonElement>('#pause');
const stop = find<HTMLButtonElement>('#stop');
let phase: Recording['phase'] | undefined;

function render(state: Recording) {
  if (state.id !== id) return;
  const { seconds, limitSeconds } = state;
  timer.textContent = state.phase === 'countdown' ? `${seconds} 秒後に開始`
    : state.phase === 'starting' ? '開始中…' : state.phase === 'resuming' ? '再開中…'
    : state.phase === 'saving' ? '保存中…'
    : limitSeconds ? '残り ' + durationLabel(Math.max(0, limitSeconds - seconds)) : durationLabel(seconds);
  timer.title = limitSeconds && state.phase !== 'countdown' ? `録画時間 ${durationLabel(seconds)} / ${durationLabel(limitSeconds)}` : '';
  if (phase === state.phase) return;
  phase = state.phase;
  document.body.dataset.phase = phase;
  const paused = phase === 'paused';
  const cancel = phase === 'countdown' || phase === 'starting';
  pause.title = paused ? '録画を再開' : '一時停止';
  pause.setAttribute('aria-label', pause.title);
  pause.replaceChildren(icon(paused ? 'play' : 'pause'));
  pause.disabled = phase !== 'recording' && !paused;
  stop.disabled = phase === 'saving';
  stop.title = cancel ? '録画を中止' : '録画を停止して保存';
  stop.replaceChildren(icon('stop'), cancel ? '中止' : '停止');
}

pause.onclick = () => api.recordingControl(id, phase === 'paused' ? 'resume' : 'pause');
stop.onclick = () => api.recordingControl(id, 'stop');
addEventListener('keydown', (event) => {
  if (event.key === 'Escape') stop.click();
});
await listen<Recording>('recording-changed', ({ payload }) => render(payload));
await api.recordingControl(id, 'ready');
