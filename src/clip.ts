import { tr } from './i18n.ts';
import { api, type Shot } from './api';
import { el, icon } from './dom';
import { durationLabel } from './shots';
import { limitTime, previewTime, retained, type Boundary, type Interval } from './clip-model';
import { clipRegions } from './clip-regions';
import './clip.css';

const clock = (ms: number) => durationLabel(ms / 1000) + '.' + String(ms % 1000).padStart(3, '0');

/** 再生中の video を使う。編集画面を開いただけでは復号用のプロセスもファイルも作らない。 */
export function editClip(dialog: HTMLDialogElement, screen: HTMLElement, video: HTMLVideoElement, shot: Shot, back: () => void) {
  const total = shot.video!.durationMs;
  const size = { x: shot.width, y: shot.height };
  let range: Interval = { startMs: 0, endMs: total };
  let parts = [range];
  let ticket = 0;
  let raf = 0;
  let scrubbing: { id: number; edge?: Boundary } | null = null;
  const speed = video.playbackRate;
  const muted = video.muted;
  const hasAudio = !!shot.video!.audio && shot.video!.audio !== 'none';
  const keep = el('input', { type: 'checkbox', id: 'clip-audio', checked: hasAudio });
  const sound = el('label', { hidden: !hasAudio, title: tr('チェックを外すと音声のない MP4 を作ります。GIF は常に無音です。') },
    keep, tr('音声を残す'));
  keep.onchange = () => {
    video.muted = muted || !keep.checked;
    render();
  };
  video.playbackRate = 1;
  video.controls = false;
  dialog.classList.add('cutting');
  const play = el('button', { id: 'clip-play', title: tr('残す区間を再生（Space）'), onclick: toggle });
  const now = el('output');
  const timeline = el('div', { className: 'clip-track' });
  const bar = el('div', { className: 'clip-bar' });
  const cursor = el('i');
  const seconds = (ms: number) => String(ms / 1000);
  function edge(key: Boundary, name: string, shortcut: string) {
    const handle = el('button', { className: key, title: tr('{0}位置をドラッグ', name) });
    handle.dataset.edge = key;
    handle.setAttribute('role', 'slider');
    handle.setAttribute('aria-label', tr('{0}位置', name));
    handle.onkeydown = (e) => {
      if (e.key !== 'ArrowLeft' && e.key !== 'ArrowRight') return;
      e.preventDefault();
      e.stopPropagation();
      change(key, range[key] + (e.shiftKey ? 1000 : 100) * (e.key === 'ArrowLeft' ? -1 : 1));
    };
    const input = el('input', { type: 'number', id: 'clip-' + key, step: '0.001', min: '0', max: seconds(total) });
    input.setAttribute('aria-label', tr('{0}時刻（秒）', name));
    input.onchange = () => change(key, input.valueAsNumber * 1000);
    input.onkeydown = (e) => { if (e.key === 'Enter') input.blur(); };
    const mark = el('button', { textContent: tr('ここを{0}', name), title: tr('再生位置を{0}にする（{1}）', name, shortcut),
      onclick: () => change(key, current()) });
    return { handle, input, field: el('div', { className: 'edge' }, mark, input, tr('秒')) };
  }
  const start = edge('startMs', tr('開始'), 'I');
  const end = edge('endMs', tr('終了'), 'O');
  timeline.append(bar, start.handle, end.handle, cursor);
  const label = el('output', { className: 'summary' });
  const mode = el('select', { id: 'clip-mode' },
    el('option', { value: 'keep', textContent: tr('選択区間を残す') }),
    el('option', { value: 'exclude', textContent: tr('選択区間を除く') }));
  mode.setAttribute('aria-label', tr('区間の編集方法'));
  mode.onchange = () => {
    video.pause();
    render();
    if (parts.length) seek(parts[0]!.startMs);
    mode.blur();
  };
  const reset = el('button', { textContent: tr('全区間'), onclick: () => {
    mode.value = 'keep';
    range = { startMs: 0, endMs: total };
    render();
    seek(0);
  } });
  const gif = el('button', { id: 'clip-gif', textContent: tr('GIF で保存…'), onclick: () => saveClip(true) });
  const save = el('button', { id: 'clip-save', className: 'primary', textContent: tr('新しい MP4 を作成'), onclick: () => saveClip(false) });
  const done = el('button', { id: 'clip-back', textContent: tr('再生に戻る'), onclick: back });
  const warning = el('span', { role: 'status' });
  const progress = el('progress', { max: 100, value: 0, hidden: true });
  progress.setAttribute('aria-label', tr('書き出しの進み具合'));
  const cancel = el('button', { id: 'clip-cancel', hidden: true, textContent: tr('中止'), onclick: () => {
    cancel.disabled = true;
    warning.textContent = tr('中止しています…');
    void api.cancelExport(ticket).catch(() => { cancel.disabled = false; });
  } });
  const panel = el('div', { className: 'clip-panel' },
    el('div', { className: 'clip-timeline' }, play, now, timeline, mode, reset),
    el('div', { className: 'clip-fields' }, start.field, end.field, label),
    el('div', { className: 'clip-footer' }, sound, warning, progress, cancel, done, gif, save));
  dialog.append(panel);
  const regions = clipRegions(screen, size, render);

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
    play.setAttribute('aria-label', video.paused ? tr('残す区間を再生') : tr('一時停止'));
    play.replaceChildren(icon(video.paused ? 'play' : 'pause'));
    cancelAnimationFrame(raf);
    if (!video.paused) tick();
    else showTime();
  }
  function tick() {
    showTime();
    const ms = current();
    const next = previewTime(parts, ms);
    if (next === null || video.ended) {
      video.pause();
      return;
    }
    if (!video.seeking && next !== ms) video.currentTime = next / 1000;
    if (!video.paused) raf = requestAnimationFrame(tick);
  }
  function toggle() {
    if (ticket || regions.dragging || play.disabled) return;
    if (!video.paused) return video.pause();
    const ms = current();
    // つまみを動かした後に除外区間から再生するときは、継ぎ目の少し前から見せる。
    const next = previewTime(parts, ms);
    if (parts.length === 2 && next !== null && next > ms) video.currentTime = Math.max(0, range.startMs - 2000) / 1000;
    else if (next !== ms || ms >= parts.at(-1)!.endMs - 1) video.currentTime = parts[0]!.startMs / 1000;
    void video.play().catch(() => { warning.textContent = tr('動画を再生できませんでした'); });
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
    const exclude = mode.value === 'exclude';
    timeline.classList.toggle('excluding', exclude);
    parts = retained(range, total, exclude);
    const duration = parts.reduce((sum, r) => sum + r.endMs - r.startMs, 0);
    const tooShort = duration < Math.min(total, 100);
    const { crop, masks } = regions.value;
    label.value = tr('仕上がり ') + clock(duration) + '　' + (crop?.width ?? size.x) + ' × ' + (crop?.height ?? size.y);
    play.disabled = tooShort;
    const mute = hasAudio && !keep.checked;
    save.disabled = tooShort || (!mute && !crop && !masks.length && duration === total);
    save.textContent = mute ? tr('無音の MP4 を作成') : tr('新しい MP4 を作成');
    gif.disabled = tooShort || duration > 30_000;
    gif.textContent = duration > 30_000 ? tr('GIF（30 秒以内）') : tr('GIF で保存…');
    gif.title = duration > 30_000 ? tr('仕上がり時間を 30 秒以内にしてください') : tr('ループ GIF として保存（音声なし・長辺 800 px まで・最大 10 fps）');
    warning.textContent = tooShort ? tr('映像を 0.1 秒以上残してください')
      : exclude ? tr('斜線の区間を除きます。元の録画は残ります') : tr('元の録画も履歴に残ります');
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
    sound.hidden = true;
    regions.controls.inert = true;
    timeline.parentElement!.inert = true;
    panel.querySelector<HTMLElement>('.clip-fields')!.inert = true;
    screen.inert = true;
    progress.hidden = cancel.hidden = false;
    cancel.disabled = false;
    save.hidden = gif.hidden = done.hidden = true;
    progress.value = 0;
    warning.textContent = tr('書き出しを準備しています…');
    try {
      const edit = { ...range, ...regions.value, exclude: mode.value === 'exclude', mute: asGif || (hasAudio && !keep.checked) };
      const saved = await api.makeClip(shot.id, edit, ticket, asGif, (n) => {
        if (!ticket || cancel.disabled) return;
        progress.value = n;
        warning.textContent = n >= 98 ? tr('保存しています…') : tr('書き出し中　') + n + '%';
      });
      if (!saved) warning.textContent = tr('保存をキャンセルしました');
      else if (asGif) warning.textContent = tr('GIF を保存しました');
      else dialog.close();
    } catch (e) {
      warning.textContent = e instanceof Error ? e.message : String(e);
    } finally {
      ticket = 0;
      dialog.classList.remove('writing');
      close.disabled = false;
      sound.hidden = !hasAudio;
      regions.controls.inert = screen.inert = false;
      timeline.parentElement!.inert = false;
      panel.querySelector<HTMLElement>('.clip-fields')!.inert = false;
      progress.hidden = cancel.hidden = true;
      save.hidden = gif.hidden = done.hidden = false;
    }
  }
  const keys = (e: KeyboardEvent) => {
    if (ticket || regions.dragging || scrubbing || e.target instanceof HTMLInputElement || e.target === mode || e.isComposing) return;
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
    video.muted = muted;
    video.controls = true;
    dialog.oncancel = null;
    dialog.classList.remove('cutting');
    panel.remove();
    regions.close();
  };
}
