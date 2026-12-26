import { tr } from '../i18n.ts';
import { api, imageUrl, type Shot, type Transform } from '../api';
import { el } from '../dom';
import './transform.css';

const input = ({ id, editedAt }: Shot) => ({ id, editedAt });
type Direction = 'left' | 'right' | 'flipX' | 'flipY';
type Page = 'cut' | 'turn' | 'join';
const clamp = (n: number, min: number, max: number) => Math.max(min, Math.min(max, Math.round(n)));

/** 加工する直前に保存した画像を表示する。画面には小さいプレビューだけを描き、加工は Rust 側で行う。 */
export function showTransform(shot: Shot, recent: Shot[], created: (id: number) => void) {
  if (document.querySelector('dialog[open]')) return;
  const { width: w, height: h } = shot;
  const others = recent.filter((s) => s.id !== shot.id && !s.trashed && !s.video);
  let page: Page = w > 1 || h > 1 ? 'cut' : 'turn';
  let rows = h > 1;
  let start = 0;
  let end = 0;
  let zoom = false;
  let preview = false;
  let direction: Direction = 'right';
  let vertical = true;
  let reverse = false;
  let gap = 0;
  let other = others[0];
  let saving = false;
  const axis = () => rows ? h : w;
  function initialRange() {
    start = Math.floor(axis() * 0.4);
    end = clamp(axis() * 0.6, start + 1, axis());
  }
  initialRange();

  const source = el('img', { alt: shot.name, draggable: false, crossOrigin: 'anonymous' });
  const second = new Image();
  second.crossOrigin = 'anonymous';
  const band = el('div', { className: 'band' }, el('i'), el('i'));
  const selection = el('div', { className: 'selection' }, source, band);
  const canvas = el('canvas');
  const stage = el('div', { className: 'area' }, selection, canvas);
  const panel = el('div', { className: 'settings' });
  const size = el('output');
  const message = el('span', { role: 'status' });
  const cancel = el('button', { textContent: tr('キャンセル') });
  const save = el('button', { className: 'primary', textContent: tr('新しい画像を作成') });
  const position = el('input', { type: 'number', min: '0', id: 'cut-start' });
  const length = el('input', { type: 'number', min: '1', id: 'cut-length' });

  function choices<T extends string>(labels: [T, string][], value: T, apply: (v: T) => void) {
    return el('div', { className: 'segments' }, ...labels.map(([key, textContent]) => {
      const b = el('button', { textContent, onclick: () => { apply(key); controls(); } });
      b.setAttribute('aria-pressed', String(value === key));
      return b;
    }));
  }
  const tabs = el('div');
  const dialog = el('dialog', { id: 'transform' },
    el('div', { className: 'row' }, el('h2', { textContent: tr('画像を加工') }), tabs),
    el('div', { className: 'body' }, stage, panel),
    el('div', { className: 'actions' }, size, message, cancel, save));
  dialog.setAttribute('aria-label', tr('画像を加工'));
  const selectOther = () => {
    if (other && page === 'join') {
      const url = imageUrl('thumb', other.id, other.editedAt);
      if (second.getAttribute('src') !== url) second.src = url;
    }
  };
  function controls() {
    tabs.replaceChildren(choices<Page>([['cut', tr('中抜き')], ['turn', tr('回転・反転')], ['join', tr('画像を連結')]], page, (p) => { page = p; }));
    panel.replaceChildren();
    if (page === 'cut') {
      const choicesAxis = choices([['rows', tr('縦を詰める')], ['columns', tr('横を詰める')]], rows ? 'rows' : 'columns',
        (v) => { rows = v === 'rows'; initialRange(); preview = false; });
      choicesAxis.querySelectorAll('button').forEach((b, i) => { b.disabled = (i === 0 ? h : w) < 2; });
      panel.append(choicesAxis,
        el('p', { textContent: tr('ドラッグした帯を取り除き、前後をつなげます。帯の両端で範囲を調整できます。') }),
        el('label', {}, rows ? tr('上から（px）') : tr('左から（px）'), position),
        el('label', {}, rows ? tr('省く高さ（px）') : tr('省く幅（px）'), length),
        el('button', { textContent: preview ? tr('範囲の調整に戻る') : tr('仕上がりを確認'), onclick: () => { preview = !preview; controls(); } }),
        el('button', { hidden: preview, textContent: zoom ? tr('全体表示') : tr('等倍で調整'), onclick: () => {
          zoom = !zoom;
          controls();
          if (zoom) {
            stage.scrollTop = (rows ? (start + end) / 2 : h / 2) - stage.clientHeight / 2;
            stage.scrollLeft = (rows ? w / 2 : (start + end) / 2) - stage.clientWidth / 2;
          }
        } }));
    } else if (page === 'turn') {
      const options: [Direction, string][] = [['right', tr('右に 90°')], ['left', tr('左に 90°')], ['flipX', tr('左右を反転')], ['flipY', tr('上下を反転')]];
      panel.append(el('div', { className: 'directions' }, ...options.map(([key, textContent]) => {
        const b = el('button', { textContent, onclick: () => { direction = key; controls(); } });
        b.setAttribute('aria-pressed', String(direction === key));
        return b;
      })));
    } else if (other) {
      const select = el('select', {}, ...others.map((s) => el('option', {
        value: String(s.id), textContent: s.name, selected: other?.id === s.id,
      })));
      select.setAttribute('aria-label', tr('連結する画像'));
      select.onchange = () => {
        other = others.find((s) => s.id === Number(select.value));
        selectOther();
        render();
      };
      const gapInput = el('input', { type: 'number', value: String(gap), min: '0', max: '256' });
      gapInput.onchange = () => {
        gap = clamp(gapInput.valueAsNumber || 0, 0, 256);
        gapInput.value = String(gap);
        render();
      };
      panel.append(el('div', { className: 'group' }, tr('最近の画像から選択'), select),
        choices([['vertical', tr('上下に並べる')], ['horizontal', tr('左右に並べる')]], vertical ? 'vertical' : 'horizontal', (v) => { vertical = v === 'vertical'; }),
        el('button', { textContent: tr('順序を入れ替え'), onclick: () => { reverse = !reverse; render(); } }),
        el('label', {}, tr('間隔（px）'), gapInput),
        el('p', { textContent: tr('元の大きさで中央に揃え、間隔と余白は透明にします。') }));
      selectOther();
    } else {
      panel.append(el('p', { textContent: tr('最近の履歴に、もう 1 枚の画像が必要です。') }));
    }
    panel.append(el('p', { className: 'note', textContent: tr('注釈を含めた仕上がりを別の画像にします。元の画像と編集内容は残ります。') }));
    render();
  }

  function dimensions() {
    if (page === 'cut') return { width: rows ? w : w - (end - start), height: rows ? h - (end - start) : h };
    if (page === 'turn' && (direction === 'right' || direction === 'left')) return { width: h, height: w };
    if (page === 'join' && other) return {
      width: vertical ? Math.max(w, other.width) : w + gap + other.width,
      height: vertical ? h + gap + other.height : Math.max(h, other.height),
    };
    return { width: w, height: h };
  }

  function render() {
    if (!dialog.open) return;
    message.textContent = '';
    const { width, height } = dimensions();
    const ready = (img: HTMLImageElement) => img.complete && img.naturalWidth > 0;
    const missing = !ready(source) || (page === 'join' && !ready(second));
    const invalid = !width || !height || Math.max(width, height) > 16384 || width * height > 40_000_000;
    const choosing = page === 'cut' && !preview;
    selection.hidden = !choosing;
    canvas.hidden = choosing || missing;
    save.disabled = saving || missing || invalid || (page === 'join' && !other);
    if (invalid) message.textContent = width && height ? tr('長辺 16,384 px、4,000 万画素まで') : tr('残す部分を指定してください');
    size.value = `${width} × ${height} px`;
    const fit = (x: number, y: number) => Math.min(2, (stage.clientWidth - 36) / x, (stage.clientHeight - 36) / y);
    if (page === 'cut') {
      position.max = String(axis() - 1);
      position.value = String(start);
      length.max = String(Math.min(axis() - start, axis() - 1));
      length.value = String(end - start);
      if (choosing) {
        const scale = zoom ? 1 : fit(w, h);
        selection.style.width = w * scale + 'px';
        selection.style.height = h * scale + 'px';
        selection.classList.toggle('rows', rows);
        const before = start / axis() * 100;
        const after = 100 - end / axis() * 100;
        band.style.inset = rows ? `${before}% 0 ${after}%` : `0 ${after}% 0 ${before}%`;
        return;
      }
    }
    if (missing || !width || !height) return;
    const scale = fit(width, height);
    const density = Math.min(scale * devicePixelRatio, 2048 / Math.max(width, height));
    canvas.width = Math.max(1, Math.round(width * density));
    canvas.height = Math.max(1, Math.round(height * density));
    canvas.style.width = width * scale + 'px';
    canvas.style.height = height * scale + 'px';
    const ctx = canvas.getContext('2d')!;
    ctx.scale(canvas.width / width, canvas.height / height);
    if (page === 'cut') {
      if (start) ctx.drawImage(source, 0, 0, rows ? w : start, rows ? start : h, 0, 0, rows ? w : start, rows ? start : h);
      const tail = axis() - end;
      if (tail) ctx.drawImage(source, rows ? 0 : end, rows ? end : 0, rows ? w : tail, rows ? tail : h,
        rows ? 0 : start, rows ? start : 0, rows ? w : tail, rows ? tail : h);
    } else if (page === 'join' && other) {
      const pair: [HTMLImageElement, Shot][] = [[source, shot], [second, other]];
      let offset = 0;
      for (const [img, s] of reverse ? pair.reverse() : pair) {
        ctx.drawImage(img, vertical ? Math.floor((width - s.width) / 2) : offset,
          vertical ? offset : Math.floor((height - s.height) / 2), s.width, s.height);
        offset += gap + (vertical ? s.height : s.width);
      }
    } else {
      ctx.translate(width / 2, height / 2);
      if (direction === 'flipX') ctx.scale(-1, 1);
      else if (direction === 'flipY') ctx.scale(1, -1);
      else ctx.rotate((direction === 'right' ? 1 : -1) * Math.PI / 2);
      ctx.drawImage(source, -w / 2, -h / 2, w, h);
    }
  }

  position.onchange = () => {
    const count = end - start;
    start = clamp(position.valueAsNumber || 0, 0, axis() - 1);
    end = Math.min(axis(), start + count);
    render();
  };
  length.onchange = () => {
    end = start + clamp(length.valueAsNumber || 1, 1, Number(length.max));
    render();
  };
  selection.onpointerdown = (e) => {
    if (e.button !== 0 || axis() < 2) return;
    e.preventDefault();
    const rect = selection.getBoundingClientRect();
    const scale = axis() / (rows ? rect.height : rect.width);
    const at = (ev: PointerEvent) => clamp((rows ? ev.clientY - rect.top : ev.clientX - rect.left) * scale, 0, axis());
    const from = at(e);
    const nearStart = Math.abs(from - start);
    const nearEnd = Math.abs(from - end);
    const grip = Math.min(nearStart, nearEnd) < 7 * scale;
    const move = !grip && from > start && from < end;
    const fixed = grip ? (nearStart < nearEnd ? end : start) : from;
    const prev = start;
    const count = end - start;
    selection.setPointerCapture(e.pointerId);
    selection.onpointermove = (ev) => {
      const next = at(ev);
      if (move) {
        start = clamp(prev + next - from, 0, axis() - count);
        end = start + count;
      } else if (next !== fixed) {
        start = Math.min(fixed, next);
        end = Math.max(fixed, next);
      }
      render();
    };
  };
  selection.onlostpointercapture = () => { selection.onpointermove = null; };
  const observer = new ResizeObserver(render);
  dialog.oncancel = (e) => { if (saving) e.preventDefault(); };
  dialog.onclose = () => {
    observer.disconnect();
    canvas.width = 0;
    source.removeAttribute('src');
    second.removeAttribute('src');
    dialog.remove();
  };
  cancel.onclick = () => dialog.close();
  save.onclick = async () => {
    let op: Transform;
    if (page === 'join') {
      if (!other) return;
      op = { kind: 'join', vertical, reverse, other: input(other), gap };
    } else if (page === 'cut') op = { kind: 'cut', rows, start, end };
    else op = { kind: direction };
    tabs.inert = panel.inert = stage.inert = cancel.disabled = save.disabled = saving = true;
    save.textContent = tr('作成中…');
    try {
      const id = await api.transform(input(shot), op);
      if (!dialog.open) return;
      dialog.close();
      created(id);
    } catch (error) {
      tabs.inert = panel.inert = stage.inert = cancel.disabled = save.disabled = saving = false;
      save.textContent = tr('新しい画像を作成');
      message.textContent = String(error);
    }
  };
  source.onload = second.onload = render;
  source.onerror = second.onerror = () => {
    if (dialog.open) message.textContent = tr('プレビューを読み込めません');
  };
  document.body.append(dialog);
  source.src = imageUrl('image', shot.id, shot.editedAt);
  dialog.showModal();
  controls();
  observer.observe(stage);
}
