import { locale, tr } from './i18n.ts';
import { api, imageUrl, type Shot } from './api';
import { comparisonLayout, type CompareMode } from './compare-layout';
import { el, icon } from './dom';
import './compare.css';

interface Picture { shot: Shot; image: HTMLImageElement }
interface Difference { image: HTMLImageElement; changed: number; total: number }
type Layout = ReturnType<typeof comparisonLayout>;

async function read(shot: Shot): Promise<Picture> {
  const image = el('img', { crossOrigin: 'anonymous', alt: shot.name, draggable: false });
  image.src = imageUrl('image', shot.id, shot.editedAt);
  await image.decode();
  if (image.naturalWidth !== shot.width || image.naturalHeight !== shot.height) {
    throw Error(tr('画像の大きさが変わりました。比較を開き直してください。'));
  }
  return { shot, image };
}

async function difference(left: Shot, right: Shot): Promise<Difference> {
  const bytes = await api.comparisonDiff(left, right);
  const counts = new DataView(bytes, 0, 8);
  const image = el('img', { alt: tr('異なる画素を赤で表示'), draggable: false });
  const url = URL.createObjectURL(new Blob([new Uint8Array(bytes, 8)], { type: 'image/png' }));
  try {
    image.src = url;
    await image.decode();
  } finally {
    URL.revokeObjectURL(url);
  }
  return { image, changed: counts.getUint32(0, true), total: counts.getUint32(4, true) };
}

/** 比較に使った画像だけを合成する。操作用のつまみやファイル名は含めない。 */
async function copyView(frame: Layout, left: Picture, right: Picture, diff: Difference | null) {
  const canvas = el('canvas', { width: frame.copyWidth, height: frame.copyHeight });
  try {
    const ctx = canvas.getContext('2d');
    if (!ctx) throw Error(tr('画像を合成できません。'));
    ctx.scale(canvas.width / frame.width, canvas.height / frame.height);
    if (diff) ctx.drawImage(diff.image, 0, 0);
    else {
      const { leftEnd, rightStart, offset, gap, height } = frame;
      const a = left.shot;
      const b = right.shot;
      if (leftEnd) ctx.drawImage(left.image, 0, 0, leftEnd, a.height, 0, 0, leftEnd, a.height);
      if (rightStart < b.width) ctx.drawImage(right.image, rightStart, 0, b.width - rightStart, b.height,
        offset + rightStart, 0, b.width - rightStart, b.height);
      if (gap) {
        ctx.fillStyle = '#e6e8ed';
        ctx.fillRect(a.width, 0, gap, height);
      }
    }
    const png = await new Promise<Blob | null>(resolve => canvas.toBlob(resolve, 'image/png'));
    if (!png) throw Error(tr('比較画像を作成できませんでした。'));
    await api.copyRendered(new Uint8Array(await png.arrayBuffer()));
  } finally {
    canvas.width = 0;
  }
}

export async function showComparison(ids: [number, number]) {
  if (document.querySelector('dialog[open]')) return;
  const modes = [['side', tr('並べる'), 'compare'], ['wipe', tr('スライド'), 'wipe'], ['diff', tr('差分'), 'diff']] as const;
  const buttons = modes.map(([value, name, symbol]) => el('button', {
    id: 'compare-' + value, disabled: true, onclick: () => void show(value),
  }, icon(symbol), name));
  const close = el('button', { title: tr('閉じる（Esc）'), className: 'close' }, icon('close'));
  close.setAttribute('aria-label', tr('閉じる'));
  const swap = el('button', { id: 'compare-swap', title: tr('左右を入れ替え'), disabled: true }, icon('swap'));
  swap.setAttribute('aria-label', swap.title);
  const zoom = el('select', { disabled: true },
    ...[['fit', tr('全体表示')], ['1', '100%'], ['2', '200%']].map(([value, name]) =>
      el('option', { value, textContent: name })));
  zoom.setAttribute('aria-label', tr('表示倍率'));
  const label = (side: string) => el('div', { className: 'name' },
    el('b', { textContent: side }), el('span'), el('small'));
  const a = label('A');
  const b = label('B');
  const line = el('div', { className: 'divider' }, icon('swap'));
  const handle = el('div', { tabIndex: 0, role: 'slider', className: 'wipe-handle', hidden: true }, line);
  handle.setAttribute('aria-label', tr('画像 A を表示する範囲'));
  handle.setAttribute('aria-valuemin', '0');
  const picture = el('div', { className: 'picture' });
  const separator = el('div', { className: 'gap' });
  const viewport = el('div', { className: 'viewport' }, picture);
  const message = el('p', { role: 'status', textContent: tr('画像を読み込んでいます…') });
  const dimensions = el('small');
  const copy = el('button', { id: 'compare-copy', className: 'primary', disabled: true }, icon('copy'), tr('比較結果をコピー'));
  const dialog = el('dialog', { id: 'compare' },
    el('div', { className: 'top' }, el('h2', { textContent: tr('画像を比較') }),
      el('div', { className: 'modes' }, ...buttons), zoom, close),
    el('div', { className: 'names' }, a, swap, b),
    viewport, el('div', { className: 'bottom' }, message, dimensions, copy));
  dialog.setAttribute('aria-label', tr('画像を比較'));
  let left: Picture, right: Picture;
  let mode: CompareMode = 'side';
  let diff: Difference | null = null;
  let fraction = 0.5;
  let turn = 0;
  let ready = false;
  let copying = false;
  let summary = '';
  let feedback: number | undefined;
  const layout = () => comparisonLayout(mode, left.shot, right.shot, fraction);

  function describe(node: HTMLElement, { shot }: Picture) {
    node.querySelector('span')!.textContent = node.title = shot.name;
    node.querySelector('small')!.textContent = `${shot.width} × ${shot.height}`;
  }

  function position() {
    const { split, width, leftEnd, rightStart } = layout();
    left.image.style.clipPath = `inset(0 ${100 - leftEnd / left.shot.width * 100}% 0 0)`;
    right.image.style.clipPath = `inset(0 0 0 ${rightStart / right.shot.width * 100}%)`;
    line.style.left = split / width * 100 + '%';
    handle.setAttribute('aria-valuemax', String(width));
    handle.setAttribute('aria-valuenow', String(split));
    handle.setAttribute('aria-valuetext', tr('A が {0}%', Math.round(split / width * 100)));
  }

  function resize() {
    if (!ready) return;
    const { width, height, offset, gap } = layout();
    const scale = zoom.value === 'fit'
      ? Math.min(viewport.clientWidth / width, viewport.clientHeight / height, 2)
      : Number(zoom.value);
    picture.style.width = width * scale + 'px';
    picture.style.height = height * scale + 'px';
    for (const { image, shot } of [left, right]) {
      image.style.width = shot.width / width * 100 + '%';
      image.style.height = shot.height / height * 100 + '%';
    }
    left.image.style.left = '0';
    right.image.style.left = offset / width * 100 + '%';
    separator.style.left = left.shot.width / width * 100 + '%';
    separator.style.width = gap / width * 100 + '%';
  }

  async function show(next: CompareMode) {
    if (copying) return;
    clearTimeout(feedback);
    const current = ++turn;
    mode = next;
    buttons.forEach((button, index) => button.setAttribute('aria-pressed', String(modes[index]![0] === mode)));
    const frame = layout();
    ready = false;
    copy.disabled = true;
    picture.hidden = true;
    dimensions.textContent = '';
    message.textContent = tr('差分を調べています…');
    try {
      if (mode === 'diff') {
        if (!diff) {
          // 大きな画像を重複して展開しない。計算中も並べる・スライドには戻れる。
          buttons[2]!.disabled = swap.disabled = true;
          try {
            diff = await difference(left.shot, right.shot);
          } finally {
            buttons[2]!.disabled = swap.disabled = false;
          }
        }
        if (!dialog.open || current !== turn) return;
        picture.replaceChildren(diff.image);
        const { changed, total } = diff;
        const ratio = changed / total * 100;
        summary = changed
          ? tr('赤い部分が差分です　{0} px（{1}）', changed.toLocaleString(locale), ratio < 0.01 ? tr('0.01% 未満') : ratio.toFixed(2) + '%')
          : tr('差分はありません');
      } else {
        handle.hidden = mode !== 'wipe';
        picture.replaceChildren(left.image, right.image, mode === 'side' ? separator : handle);
        position();
        summary = mode === 'wipe' ? tr('境界をドラッグ、または ← → で調整')
          : left.shot.width !== right.shot.width || left.shot.height !== right.shot.height
            ? tr('倍率をそろえて上端を合わせています') : tr('左右を入れ替えて見比べられます');
      }
      message.textContent = summary;
      const reduced = frame.copyWidth !== frame.width || frame.copyHeight !== frame.height;
      dimensions.textContent = `${reduced ? tr('縮小してコピー　') : ''}${frame.copyWidth} × ${frame.copyHeight} px`;
      ready = true;
      copy.disabled = picture.hidden = false;
      resize();
      if (mode === 'wipe') handle.focus({ preventScroll: true });
    } catch (error) {
      if (turn === current) message.textContent = String(error);
    }
  }

  const move = (event: PointerEvent) => {
    const box = picture.getBoundingClientRect();
    fraction = Math.min(1, Math.max(0, (event.clientX - box.left) / box.width));
    position();
  };
  handle.onpointerdown = e => {
    if (e.button !== 0 || copying) return;
    handle.setPointerCapture(e.pointerId);
    move(e);
  };
  handle.onpointermove = e => { if (!copying && handle.hasPointerCapture(e.pointerId)) move(e); };
  handle.onkeydown = e => {
    const { width, split } = layout();
    const step = e.shiftKey ? 10 : 1;
    const target = { ArrowLeft: split - step, ArrowRight: split + step, Home: 0, End: width }[e.key];
    if (target === undefined || copying) return;
    e.preventDefault();
    fraction = Math.max(0, Math.min(width, target)) / width;
    position();
  };
  swap.onclick = () => {
    [left, right] = [right, left];
    diff = null;
    describe(a, left);
    describe(b, right);
    void show(mode);
  };
  zoom.onchange = resize;
  close.onclick = () => dialog.close();
  dialog.oncancel = e => { if (copying) e.preventDefault(); };
  // 差分の計算中にボタンを無効にすると、キー入力の送り先が body に戻ることがある。
  const onKey = (e: KeyboardEvent) => {
    if (!dialog.open || e.isComposing || e.shiftKey || e.altKey) return;
    if (!(e.metaKey || e.ctrlKey) || e.key.toLowerCase() !== 'c') return;
    e.preventDefault();
    if (!e.repeat && !copying) copy.click();
  };
  copy.onclick = async () => {
    if (copying || !ready) return;
    clearTimeout(feedback);
    const focus = document.activeElement;
    copying = true;
    dialog.inert = true;
    message.textContent = tr('コピーしています…');
    try {
      const current = await api.comparisonShots([left.shot.id, right.shot.id]);
      if (current[0].editedAt !== left.shot.editedAt || current[1].editedAt !== right.shot.editedAt) {
        throw Error(tr('画像が変更されました。比較を開き直してください。'));
      }
      await copyView(layout(), left, right, mode === 'diff' ? diff : null);
      message.textContent = tr('比較結果をコピーしました');
      feedback = window.setTimeout(() => { message.textContent = summary; }, 2000);
    } catch (error) {
      message.textContent = String(error);
    } finally {
      copying = dialog.inert = false;
      if (focus instanceof HTMLElement) focus.focus({ preventScroll: true });
    }
  };
  const observer = new ResizeObserver(resize);
  dialog.onclose = () => {
    ++turn;
    clearTimeout(feedback);
    window.removeEventListener('keydown', onKey);
    observer.disconnect();
    dialog.remove();
  };
  document.body.append(dialog);
  dialog.showModal();
  window.addEventListener('keydown', onKey);
  observer.observe(viewport);
  try {
    const [first, second] = await api.comparisonShots(ids);
    if (!dialog.open) return;
    [left, right] = await Promise.all([read(first), read(second)]);
    if (!dialog.open) return;
    describe(a, left);
    describe(b, right);
    for (const control of [...buttons, swap, zoom]) control.disabled = false;
    await show('side');
  } catch (e) {
    message.textContent = String(e);
  }
}
