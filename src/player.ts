import { tr } from './i18n.ts';
import { api, imageUrl, type Shot } from './api';
import { el, icon } from './dom';
import { durationLabel } from './shots';
import './player.css';

/** 動画は再生中だけ保持する。フレームの保存時は表示サイズではなく録画の寸法で取り出す。 */
export function showPlayer(shot: Shot, edit: (id: number) => Promise<void>) {
  if (!shot.video || document.querySelector('dialog[open]')) return;
  const { durationMs } = shot.video;
  const video = el('video', {
    controls: true, crossOrigin: 'anonymous', muted: shot.video.audio === 'none', playsInline: true,
  });
  video.setAttribute('aria-label', shot.name);
  const frame = el('button', { className: 'primary', id: 'extract-frame', disabled: true }, icon('edited'), tr('この場面を編集'));
  const time = el('output');
  const notice = el('p', { hidden: true });
  const close = el('button', { title: tr('閉じる'), className: 'close' }, icon('close'));
  close.setAttribute('aria-label', close.title);
  const external = el('button', { textContent: tr('外部で再生') });
  const trim = el('button', { id: 'trim-video', title: tr('区間の切り出し・中抜き・画面の切り抜き・塗りつぶし') }, icon('trim'), tr('動画を編集'));
  const screen = el('div', { className: 'screen' }, video);
  const speed = el('select', {}, ...[0.5, 1, 1.5, 2].map((n) =>
    el('option', { textContent: n === 1 ? tr('標準速度') : n + tr(' 倍速'), value: String(n), selected: n === 1 })));
  speed.setAttribute('aria-label', tr('再生速度'));
  speed.onchange = () => { video.playbackRate = Number(speed.value); };
  const seek = (seconds: number) => {
    if (!Number.isFinite(video.duration)) return;
    video.pause();
    video.currentTime = Math.max(0, Math.min(video.duration, video.currentTime + seconds));
  };
  const back = el('button', { title: tr('0.1 秒戻す（←）'), textContent: tr('−0.1 秒'), onclick: () => seek(-0.1) });
  const next = el('button', { title: tr('0.1 秒進む（→）'), textContent: tr('＋0.1 秒'), onclick: () => seek(0.1) });
  const dialog = el('dialog', { id: 'player' },
    el('div', { className: 'title' }, el('h2', { textContent: shot.name }), external, trim, close),
    screen, notice, el('div', { className: 'controls' }, time, back, next, speed, frame));
  dialog.setAttribute('aria-label', tr('録画を再生'));
  let saving = false;
  let finishClip: (() => void) | undefined;
  const showError = (error: unknown) => {
    notice.textContent = String(error);
    notice.hidden = false;
  };
  const update = () => {
    const ms = Math.min(durationMs, Math.round(video.currentTime * 1000));
    time.value = durationLabel(ms / 1000) + '.' + String(ms % 1000).padStart(3, '0');
    frame.disabled = saving || video.seeking || video.readyState < 2 || !!video.error;
    trim.disabled = saving || video.readyState < 1 || !!video.error;
    next.disabled = back.disabled = speed.disabled = saving || !Number.isFinite(video.duration);
  };
  trim.onclick = async () => {
    if (finishClip || saving) return;
    video.pause();
    notice.hidden = true;
    saving = true;
    update();
    try {
      const { editClip } = await import('./clip');
      if (dialog.open) finishClip = editClip(dialog, screen, video, shot, () => {
        finishClip?.();
        finishClip = undefined;
        trim.focus();
      });
    } catch (e) {
      showError(e);
    } finally {
      saving = false;
      update();
    }
  };
  video.onloadeddata = video.ontimeupdate = video.onseeking = video.onseeked = update;
  video.onerror = () => {
    if (!dialog.open) return;
    showError(tr('この画面で再生できません。「外部で再生」をお試しください。'));
    update();
  };
  frame.onclick = async () => {
    video.pause();
    video.controls = false;
    const position = video.currentTime;
    saving = true;
    update();
    const canvas = el('canvas', { width: video.videoWidth, height: video.videoHeight });
    try {
      const ctx = canvas.getContext('2d', { willReadFrequently: true })!;
      // WebKit では seeked 後も復号が間に合わず透明なことがある。録画には透明画素がない。
      const deadline = performance.now() + 1500;
      for (;;) {
        if (!dialog.open) return;
        if (video.seeking || video.currentTime !== position) throw Error(tr('再生位置が変わりました。もう一度お試しください。'));
        ctx.drawImage(video, 0, 0);
        if (ctx.getImageData(0, 0, 1, 1).data[3] === 255) break;
        if (performance.now() > deadline) throw Error(tr('この場面を読み取れませんでした。再生位置を変えてお試しください。'));
        await new Promise((resolve) => setTimeout(resolve, 50));
      }
      const { data } = ctx.getImageData(0, 0, canvas.width, canvas.height);
      const bytes = new Uint8Array(16 + data.byteLength);
      const header = new DataView(bytes.buffer);
      header.setBigInt64(0, BigInt(shot.id), true);
      header.setBigUint64(8, BigInt(Math.min(durationMs, Math.round(position * 1000))), true);
      bytes.set(data, 16);
      const id = await api.extractFrame(bytes);
      if (!dialog.open) return;
      await edit(id);
      dialog.close();
    } catch (e) {
      showError(e);
      saving = false;
      update();
    } finally {
      video.controls = true;
      canvas.width = 0;
    }
  };
  external.onclick = async () => {
    video.pause();
    try {
      await api.playVideo(shot.id);
      dialog.close();
    } catch (e) {
      showError(e);
    }
  };
  dialog.onkeydown = (e) => {
    if (saving || finishClip || e.target === speed || e.target === video) return;
    if (e.key === 'ArrowLeft' || e.key === 'ArrowRight') {
      e.preventDefault();
      seek((e.shiftKey ? 5 : 0.1) * (e.key === 'ArrowLeft' ? -1 : 1));
    }
  };
  close.onclick = () => dialog.close();
  dialog.onclose = () => {
    finishClip?.();
    video.pause();
    video.removeAttribute('src');
    video.load();
    dialog.remove();
  };
  document.body.append(dialog);
  dialog.showModal();
  update();
  video.src = imageUrl('video', shot.id);
  void video.play().catch(() => { /* 自動再生が制限されている場合は再生ボタンを使う */ });
}
