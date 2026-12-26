import { tr } from './i18n.ts';
import { listen } from '@tauri-apps/api/event';
import { api, find, type Recording } from './api';
import { el, icon } from './dom';
import { durationLabel } from './shots';

const id = Number(new URLSearchParams(location.search).get('session'));
const timer = find('#timer span');
const pause = find<HTMLButtonElement>('#pause');
const stop = find<HTMLButtonElement>('#stop');
const levels = find('#levels');
let phase: Recording['phase'] | undefined;

function meter(name: 'microphone' | 'speaker', label: string) {
  const fill = el('i');
  const row = el('div', { role: 'meter', title: label }, icon(name), el('div', {}, fill));
  row.setAttribute('aria-label', label);
  row.setAttribute('aria-valuemin', '0');
  row.setAttribute('aria-valuemax', '100');
  levels.append(row);
  return {
    row,
    set(value: number) {
      fill.style.transform = `scaleX(${value / 100})`;
      row.setAttribute('aria-valuenow', String(value));
    },
  };
}
const mic = meter('microphone', tr('マイクの入力レベル'));
const system = meter('speaker', tr('PCの音のレベル'));

function render(state: Recording) {
  if (state.id !== id) return;
  const { seconds, limitSeconds } = state;
  const useMic = state.audio === 'microphone' || state.audio === 'both';
  timer.textContent = state.phase === 'countdown' ? tr('{0} 秒後に開始', seconds)
    : state.phase === 'starting' ? (useMic ? tr('マイク確認中…') : tr('開始中…'))
    : state.phase === 'resuming' ? tr('再開中…')
    : state.phase === 'saving' ? tr('保存中…')
    : limitSeconds ? tr('残り {0}', durationLabel(Math.max(0, limitSeconds - seconds))) : durationLabel(seconds);
  timer.title = limitSeconds && state.phase !== 'countdown' ? tr('録画時間 {0} / {1}', durationLabel(seconds), durationLabel(limitSeconds)) : '';
  if (phase === state.phase) return;
  phase = state.phase;
  document.body.dataset.phase = phase;
  mic.row.hidden = !useMic;
  system.row.hidden = state.audio !== 'system' && state.audio !== 'both';
  levels.hidden = mic.row.hidden && system.row.hidden;
  mic.set(0);
  system.set(0);
  const paused = phase === 'paused';
  const cancel = phase === 'countdown' || phase === 'starting';
  pause.title = paused ? tr('録画を再開') : tr('一時停止');
  pause.setAttribute('aria-label', pause.title);
  pause.replaceChildren(icon(paused ? 'play' : 'pause'));
  pause.disabled = phase !== 'recording' && !paused;
  stop.disabled = phase === 'saving';
  stop.title = cancel ? tr('録画を中止') : tr('録画を停止して保存');
  stop.replaceChildren(icon('stop'), cancel ? tr('中止') : tr('停止'));
}

pause.onclick = () => api.recordingControl(id, phase === 'paused' ? 'resume' : 'pause');
stop.onclick = () => api.recordingControl(id, 'stop');
addEventListener('keydown', (event) => {
  if (event.key === 'Escape') stop.click();
});
await listen<Recording>('recording-changed', ({ payload }) => render(payload));
await listen<[number, number]>('recording-levels', ({ payload }) => {
  if (phase !== 'recording') return;
  mic.set(payload[0]);
  system.set(payload[1]);
});
await api.recordingControl(id, 'ready');
