import { api, type Shot } from './api';
import { el, icon } from './dom';
import { durationLabel } from './shots';
import { limitTime, type Boundary, type Interval } from './clip-model';
import { clipRegions } from './clip-regions';
import './clip.css';

const clock = (ms: number) => durationLabel(ms / 1000) + '.' + String(ms % 1000).padStart(3, '0');

/** 再生中の video を使う。編集画面を開いただけでは復号用のプロセスもファイルも作らない。 */
export function editClip(dialog: HTMLDialogElement, screen: HTMLElement, video: HTMLVideoElement, shot: Shot, back: () => void) {
  const total = shot.video!.durationMs;
  const size = { x: shot.width, y: shot.height };
  let range: Interval = { startMs: 0, endMs: total };
  let ticket = 0;
  let raf = 0;
  let scrubbing: { id: number; edge?: Boundary } | null = null;
  const speed = video.playbackRate;
  video.playbackRate = 1;
  video.controls = false;
  dialog.classList.add('cutting');
  const play = el('button', { id: 'clip-play', title: '選んだ区間を再生（Space）', onclick: toggle });
  const now = el('output');
  const timeline = el('div', { className: 'clip-track' });
  const bar = el('div', { className: 'clip-bar' });
  const cursor = el('i');
  const seconds = (ms: number) => String(ms / 1000);
  function edge(key: Boundary, name: string, shortcut: string) {
    const handle = el('button', { className: key, title: name + '位置をドラッグ' });
    handle.dataset.edge = key;
    handle.setAttribute('role', 'slider');
    handle.setAttribute('aria-label', name + '位置');
    handle.onkeydown = (e) => {
      if (e.key !== 'ArrowLeft' && e.key !== 'ArrowRight') return;
      e.preventDefault();
      e.stopPropagation();
      change(key, range[key] + (e.shiftKey ? 1000 : 100) * (e.key === 'ArrowLeft' ? -1 : 1));
    };
    const input = el('input', { type: 'number', id: 'clip-' + key, step: '0.001', min: '0', max: seconds(total) });
    input.setAttribute('aria-label', name + '時刻（秒）');
    input.onchange = () => change(key, input.valueAsNumber * 1000);
    input.onkeydown = (e) => { if (e.key === 'Enter') input.blur(); };
    const mark = el('button', { textContent: 'ここを' + name, title: '再生位置を' + name + 'にする（' + shortcut + '）',
      onclick: () => change(key, current()) });
    return { handle, input, field: el('div', { className: 'edge' }, mark, input, '秒') };
  }
  const start = edge('startMs', '開始', 'I');
  const end = edge('endMs', '終了', 'O');
  timeline.append(bar, start.handle, end.handle, cursor);
  const label = el('output', { className: 'summary' });
  const reset = el('button', { textContent: '全区間', onclick: () => {
    range = { startMs: 0, endMs: total };
    render();
    seek(0);
  } });
  const gif = el('button', { id: 'clip-gif', textContent: 'GIF で保存…', onclick: () => saveClip(true) });
  const save = el('button', { id: 'clip-save', className: 'primary', textContent: '新しい MP4 を作成', onclick: () => saveClip(false) });
  const done = el('button', { id: 'clip-back', textContent: '再生に戻る', onclick: back });
  const warning = el('span', { role: 'status' });
  const progress = el('progress', { max: 100, value: 0, hidden: true });
  progress.setAttribute('aria-label', '書き出しの進み具合');
  const cancel = el('button', { id: 'clip-cancel', hidden: true, textContent: '中止', onclick: () => {
    cancel.disabled = true;
    warning.textContent = '中止しています…';
    void api.cancelClip(ticket).catch(() => { cancel.disabled = false; });
  } });
  const panel = el('div', { className: 'clip-panel' },
    el('div', { className: 'clip-timeline' }, play, now, timeline, reset),
    el('div', { className: 'clip-fields' }, start.field, end.field, label),
    el('div', { className: 'clip-footer' }, warning, progress, cancel, done, gif, save));
  dialog.append(panel);
  const regions = clipRegions(screen, size, render);
  screen.before(regions.controls);

  function current() {
    return Math.round(Math.max(0, Math.min(total, video.currentTime * 1000)));
  }
  function seek(ms: number) {
    video.pause();
    video.currentTime = Math.max(0, Math.min(total, ms)) / 1000;
    showTime();
  }
  function change(key: Boundary, ms: number) {
    range = limitTime(range, key, ms, total);
    seek(key === 'endMs' ? range.endMs - 1 : range.startMs);
    render();
  }
  function showTime() {
    const ms = current();
    now.value = clock(ms);
    cursor.style.left = ms / total * 100 + '%';
  }
  function showPlay() {
    play.setAttribute('aria-label', video.paused ? '選んだ区間を再生' : '一時停止');
    play.replaceChildren(icon(video.paused ? 'play' : 'pause'));
    cancelAnimationFrame(raf);
    if (!video.paused) tick();
    else showTime();
  }
  function tick() {
    showTime();
    if (current() >= range.endMs || video.ended) {
      video.pause();
      return;
    }
    if (!video.paused) raf = requestAnimationFrame(tick);
  }
  function toggle() {
    if (ticket || regions.dragging) return;
    if (!video.paused) return video.pause();
    if (current() < range.startMs || current() >= range.endMs - 1) video.currentTime = range.startMs / 1000;
    void video.play().catch(() => { warning.textContent = '動画を再生できませんでした'; });
  }
  function render() {
    start.input.value = seconds(range.startMs);
    end.input.value = seconds(range.endMs);
    for (const key of ['startMs', 'endMs'] as const) {
      const { handle } = key === 'startMs' ? start : end;
      handle.style.left = range[key] / total * 100 + '%';
      handle.setAttribute('aria-valuemin', String(limitTime(range, key, 0, total)[key]));
      handle.setAttribute('aria-valuemax', String(limitTime(range, key, total, total)[key]));
      handle.setAttribute('aria-valuenow', String(range[key]));
      handle.setAttribute('aria-valuetext', clock(range[key]));
    }
    bar.style.left = start.handle.style.left;
    bar.style.width = (range.endMs - range.startMs) / total * 100 + '%';
    const { crop, masks } = regions.value;
    label.value = clock(range.endMs - range.startMs) + '　' + (crop?.width ?? size.x) + ' × ' + (crop?.height ?? size.y);
    save.disabled = !crop && !masks.length && range.startMs === 0 && range.endMs === total;
    gif.disabled = range.endMs - range.startMs > 30_000;
    gif.textContent = gif.disabled ? 'GIF（30 秒以内）' : 'GIF で保存…';
    gif.title = gif.disabled ? '30 秒以内の区間を選んでください' : 'ループ GIF として保存（長辺 800 px まで・最大 10 fps）';
    warning.textContent = '元の録画も履歴に残ります';
    showTime();
  }
  function scrub(e: PointerEvent) {
    if (!scrubbing || scrubbing.id !== e.pointerId) return;
    const r = timeline.getBoundingClientRect();
    const ms = (e.clientX - r.left) / r.width * total;
    if (scrubbing.edge) change(scrubbing.edge, ms);
    else seek(Math.round(ms));
  }
  timeline.onpointerdown = (e) => {
    if (e.button || !e.isPrimary || scrubbing || ticket) return;
    const edge = (e.target as HTMLElement).dataset.edge as Boundary | undefined;
    scrubbing = { id: e.pointerId, edge };
    timeline.setPointerCapture(e.pointerId);
    e.preventDefault();
    if (!edge) scrub(e);
    else video.pause();
  };
  timeline.onpointermove = scrub;
  timeline.onlostpointercapture = () => { scrubbing = null; };

  async function saveClip(asGif: boolean) {
    if (ticket || regions.dragging || scrubbing) return;
    video.pause();
    ticket = Date.now();
    dialog.classList.add('writing');
    const close = dialog.querySelector<HTMLButtonElement>('.close')!;
    close.disabled = true;
    regions.controls.inert = true;
    timeline.parentElement!.inert = true;
    panel.querySelector<HTMLElement>('.clip-fields')!.inert = true;
    screen.inert = true;
    progress.hidden = cancel.hidden = false;
    cancel.disabled = false;
    save.hidden = gif.hidden = done.hidden = true;
    progress.value = 0;
    warning.textContent = '書き出しを準備しています…';
    try {
      const saved = await api.makeClip(shot.id, { ...range, ...regions.value }, ticket, asGif, (n) => {
        if (!ticket || cancel.disabled) return;
        progress.value = n;
        warning.textContent = n >= 98 ? '保存しています…' : '書き出し中　' + n + '%';
      });
      if (!saved) warning.textContent = '保存をキャンセルしました';
      else if (asGif) warning.textContent = 'GIF を保存しました';
      else dialog.close();
    } catch (e) {
      warning.textContent = e instanceof Error ? e.message : String(e);
    } finally {
      ticket = 0;
      dialog.classList.remove('writing');
      close.disabled = false;
      regions.controls.inert = screen.inert = false;
      timeline.parentElement!.inert = false;
      panel.querySelector<HTMLElement>('.clip-fields')!.inert = false;
      progress.hidden = cancel.hidden = true;
      save.hidden = gif.hidden = done.hidden = false;
    }
  }
  const keys = (e: KeyboardEvent) => {
    if (ticket || regions.dragging || scrubbing || e.target instanceof HTMLInputElement || e.isComposing) return;
    const key = e.key.toLowerCase();
    if (key === 'arrowleft' || key === 'arrowright') seek(current() + (e.shiftKey ? 5000 : 100) * (key === 'arrowleft' ? -1 : 1));
    else if (key === ' ' && !(e.target instanceof HTMLButtonElement && e.target.matches(':focus-visible'))) toggle();
    else if (key === 'delete' || key === 'backspace') regions.erase();
    else if (key === 'z' && (e.ctrlKey || e.metaKey)) regions.restore();
    else if (key === 'i' && !e.ctrlKey && !e.metaKey) change('startMs', current());
    else if (key === 'o' && !e.ctrlKey && !e.metaKey) change('endMs', current());
    else return;
    e.preventDefault();
  };
  dialog.oncancel = (e) => {
    e.preventDefault();
    if (!ticket) back();
  };
  video.addEventListener('play', showPlay);
  video.addEventListener('pause', showPlay);
  video.addEventListener('timeupdate', showTime);
  dialog.addEventListener('keydown', keys);
  regions.render();
  showPlay();
  play.focus();

  return () => {
    cancelAnimationFrame(raf);
    video.removeEventListener('play', showPlay);
    video.removeEventListener('pause', showPlay);
    video.removeEventListener('timeupdate', showTime);
    dialog.removeEventListener('keydown', keys);
    video.pause();
    video.playbackRate = speed;
    video.controls = true;
    dialog.oncancel = null;
    dialog.classList.remove('cutting');
    panel.remove();
    regions.close();
  };
}
