import { tr } from './i18n.ts';
import { el, icon } from './dom';
import { drawArea, finishArea, type Drawing, type Grip, type Regions } from './clip-model';
import { HANDLES, type Point, type Rect } from './selection';

/** 再生中の映像にだけ重ねる。上下・左右に入る黒帯を座標に含めない。 */
export function clipRegions(screen: HTMLElement, size: Point, changed: () => void) {
  const area = el('div', { className: 'clip-area' });
  const hint = el('span', { className: 'hint' });
  const crop = el('button', { id: 'clip-crop', onclick: () => select('crop') }, icon('crop'), tr('切り抜き'));
  const mask = el('button', { id: 'clip-mask', onclick: () => select('mask') }, icon('mosaic'), tr('塗りつぶし'));
  const remove = el('button', { title: tr('選択した範囲を削除（Delete）'), onclick: erase }, icon('trash'));
  const undo = el('button', { title: tr('範囲を元に戻す'), onclick: restore }, icon('undo'));
  const controls = el('div', { className: 'clip-tools' }, crop, mask, hint, undo, remove);
  screen.before(controls);
  screen.append(area);
  let regions: Regions = { crop: null, masks: [] };
  const past: Regions[] = [];
  let mode: Drawing = 'crop';
  let index: number | null = null;
  let drawing: { node: HTMLElement; original?: { rect: Rect; grip: Grip }; from: Point; id: number } | null = null;
  const place = () => {
    const scale = Math.min(screen.clientWidth / size.x, screen.clientHeight / size.y);
    area.style.width = size.x * scale + 'px';
    area.style.height = size.y * scale + 'px';
  };
  const observer = new ResizeObserver(place);
  observer.observe(screen);
  place();

  function select(next: Drawing) {
    if (drawing) return;
    mode = next;
    index = next === 'mask' && regions.masks.length ? regions.masks.length - 1 : null;
    render();
  }
  function remember() {
    past.push(regions);
    if (past.length > 100) past.shift();
  }
  function erase() {
    if (drawing || remove.disabled) return;
    remember();
    if (mode === 'crop') regions = { ...regions, crop: null };
    else regions = { ...regions, masks: regions.masks.filter((_, i) => i !== index) };
    select(mode);
  }
  function restore() {
    if (!past.length || drawing) return;
    regions = past.pop()!;
    select(mode);
  }

  const position = (node: HTMLElement, r: Rect) => {
    node.style.left = (r.x / size.x) * 100 + '%';
    node.style.top = (r.y / size.y) * 100 + '%';
    node.style.width = (r.width / size.x) * 100 + '%';
    node.style.height = (r.height / size.y) * 100 + '%';
  };
  function box(type: Drawing, r: Rect, i: number | null) {
    const node = el('div', { className: 'clip-box ' + type });
    if (i !== null) node.dataset.index = String(i);
    position(node, r);
    if (type === mode) {
      node.classList.add('movable');
      if (index === i) {
        node.classList.add('selected');
        for (const h of HANDLES) {
          const dot = el('i', { className: h });
          dot.dataset.grip = h;
          node.append(dot);
        }
      }
    }
    area.append(node);
    return node;
  }

  function render() {
    area.replaceChildren();
    regions.masks.forEach((r, i) => box('mask', r, i));
    if (regions.crop) box('crop', regions.crop, null);
    crop.setAttribute('aria-pressed', String(mode === 'crop'));
    mask.setAttribute('aria-pressed', String(mode === 'mask'));
    remove.disabled = mode === 'crop' ? !regions.crop : index === null;
    undo.disabled = !past.length;
    hint.textContent = mode === 'crop'
      ? tr('映像をドラッグして残す範囲を指定')
      : tr('ドラッグした場所を書き出す映像の全場面で隠します');
    changed();
  }

  function point(e: PointerEvent) {
    const b = area.getBoundingClientRect();
    return { x: (e.clientX - b.left) * size.x / b.width, y: (e.clientY - b.top) * size.y / b.height };
  }
  area.onpointerdown = (e) => {
    if (drawing || e.button || !e.isPrimary) return;
    const target = e.target as HTMLElement;
    const active = target.closest<HTMLElement>('.movable');
    if (mode === 'mask' && !active && regions.masks.length >= 32) {
      hint.textContent = tr('塗りつぶしは 32 か所までです');
      return;
    }
    const from = point(e);
    const rect = mode === 'crop' ? regions.crop : regions.masks[Number(active?.dataset.index)];
    const grip = (target.dataset.grip ?? 'move') as Grip;
    screen.querySelector('video')!.pause();
    area.setPointerCapture(e.pointerId);
    e.preventDefault();
    if (mode === 'mask') index = active ? Number(active.dataset.index) : regions.masks.length;
    if (!active && mode === 'crop') area.querySelector('.crop')?.remove();
    const node = active ?? box(mode, { ...from, width: 0, height: 0 }, index);
    drawing = { from, node, id: e.pointerId, original: active && rect ? { rect, grip } : undefined };
  };
  area.onpointermove = (e) => {
    if (!drawing || drawing.id !== e.pointerId) return;
    const r = drawArea(size, drawing.from, point(e), drawing.original);
    position(drawing.node, r);
    const actual = finishArea(r, mode) ?? r;
    hint.textContent = Math.round(actual.width) + ' × ' + Math.round(actual.height) + ' px';
  };
  area.onpointerup = (e) => {
    if (!drawing || drawing.id !== e.pointerId) return;
    const { from, original } = drawing;
    drawing = null;
    const r = finishArea(drawArea(size, from, point(e), original), mode);
    if (r && JSON.stringify(r) !== JSON.stringify(original?.rect)) {
      remember();
      if (mode === 'crop') regions = { ...regions, crop: r };
      else if (index !== null) {
        const masks = regions.masks.slice();
        masks[index] = r;
        regions = { ...regions, masks };
      }
    }
    if (index !== null && index >= regions.masks.length) index = null;
    render();
    if (!r) hint.textContent = mode === 'crop' ? tr('幅・高さともに 64 px 以上で選択してください') : tr('隠す範囲をドラッグしてください');
  };
  area.onlostpointercapture = () => {
    if (!drawing) return;
    drawing = null;
    select(mode);
  };
  return {
    controls, render, erase, restore,
    get value() { return regions; },
    get dragging() { return !!drawing; },
    close() { observer.disconnect(); area.remove(); controls.remove(); },
  };
}
