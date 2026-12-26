import { tr } from '../i18n.ts';
import type { OcrLine, Region } from '../api';
import { el } from '../dom';
import './line-picker.css';

const key = (text: string) => text.normalize('NFKC').toLowerCase().replace(/\s+/g, '');

/** 誤認識された文字を見分けられるよう、画像と行を対応させて選択する。 */
export function showLinePicker(url: string, lines: OcrLine[], apply: (regions: Region[]) => void) {
  if (document.querySelector('#redact[open]')) return;
  const image = el('img', { alt: tr('塗りつぶす行を確認'), draggable: false });
  const sheet = el('div', { className: 'sheet' }, image);
  const stage = el('div', { className: 'area' }, sheet);
  const search = el('input', { type: 'search', placeholder: tr('読み取った行を検索') });
  search.setAttribute('aria-label', search.placeholder);
  const list = el('div', { className: 'results' });
  const check = el('button', { textContent: tr('表示中を選択') });
  const clear = el('button', { textContent: tr('すべて解除') });
  const panel = el('div', { className: 'panel' }, search, el('div', { className: 'pair' }, check, clear), list);
  const status = el('span', { role: 'status', textContent: tr('認識漏れや範囲のずれがないか、画像を確認してください。') });
  const cancel = el('button', { textContent: tr('戻る') });
  const submit = el('button', { className: 'primary', disabled: true });
  const dialog = el('dialog', { id: 'redact' }, el('h2', { textContent: tr('塗りつぶす行を選択') }),
    el('div', { className: 'body' }, stage, panel), el('div', { className: 'actions' }, status, cancel, submit));
  dialog.setAttribute('aria-label', tr('塗りつぶす行を選択'));
  const ready = () => image.complete && image.naturalWidth > 0;
  const selected = new Set<number>();
  function update() {
    clear.disabled = !selected.size;
    submit.disabled = !selected.size || !ready();
    submit.textContent = selected.size ? tr('{0} 行を塗りつぶす', selected.size) : tr('塗りつぶす');
  }
  const entries = lines.map(({ region: r, text }, i) => {
    const checkbox = el('input', { type: 'checkbox' });
    const label = el('label', {}, checkbox, el('span', { textContent: text }));
    const box = el('button', { title: text, tabIndex: -1 });
    box.setAttribute('aria-label', text);
    Object.assign(box.style, {
      left: r.x * 100 + '%', top: r.y * 100 + '%', width: r.width * 100 + '%', height: r.height * 100 + '%',
    });
    const set = (on: boolean) => {
      if (on) selected.add(i);
      else selected.delete(i);
      checkbox.checked = on;
      box.setAttribute('aria-pressed', String(on));
    };
    checkbox.onchange = () => { set(checkbox.checked); update(); };
    box.onclick = () => {
      checkbox.click();
      label.scrollIntoView({ block: 'nearest' });
    };
    label.onpointerenter = checkbox.onfocus = () => box.classList.add('pointed');
    label.onpointerleave = checkbox.onblur = () => box.classList.remove('pointed');
    box.onpointerenter = () => label.classList.add('pointed');
    box.onpointerleave = () => label.classList.remove('pointed');
    sheet.append(box);
    list.append(label);
    return { label, box, set, key: key(text) };
  });
  const empty = el('p', { textContent: tr('一致する行がありません'), hidden: true });
  list.append(empty);
  search.oninput = () => {
    const value = key(search.value);
    let found = 0;
    for (const entry of entries) {
      entry.label.hidden = !entry.key.includes(value);
      entry.box.classList.toggle('filtered', entry.label.hidden);
      if (!entry.label.hidden) found++;
    }
    empty.hidden = found > 0;
    check.disabled = !found;
  };
  check.onclick = () => {
    for (const e of entries) if (!e.label.hidden) e.set(true);
    update();
  };
  clear.onclick = () => {
    for (const e of entries) e.set(false);
    update();
  };
  const fit = () => {
    if (!dialog.open || !ready()) return;
    const scale = Math.min((stage.clientWidth - 28) / image.naturalWidth, (stage.clientHeight - 28) / image.naturalHeight, 2);
    sheet.style.width = image.naturalWidth * scale + 'px';
    sheet.style.height = image.naturalHeight * scale + 'px';
    update();
  };
  const observer = new ResizeObserver(fit);
  image.onload = fit;
  image.onerror = () => { if (dialog.open) status.textContent = tr('画像を読み取れませんでした。'); };
  cancel.onclick = () => dialog.close();
  submit.onclick = () => {
    const regions = Array.from(selected, (i) => lines[i]!.region);
    dialog.close();
    apply(regions);
  };
  dialog.onclose = () => {
    observer.disconnect();
    image.removeAttribute('src');
    dialog.remove();
  };
  document.body.append(dialog);
  dialog.showModal();
  update();
  observer.observe(stage);
  image.src = url;
}
