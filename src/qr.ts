import { api, type ScanSource } from './api';
import { el, icon } from './dom';
import { tr } from './i18n.ts';
import './ocr.css';

/** URL や連絡先も文字列として表示し、利用者が選んだ内容だけをコピーする。 */
export function showQr(source: ScanSource, onCopy?: () => void) {
  if (document.querySelector('dialog[open]')) return;
  const heading = tr('QR コードを読み取る');
  const status = el('p', { role: 'status', textContent: tr('この端末で QR コードを読み取っています…') });
  const select = el('select', { hidden: true });
  select.setAttribute('aria-label', tr('読み取ったコードを選択'));
  const output = el('textarea', { readOnly: true, spellcheck: false, hidden: true });
  output.setAttribute('aria-label', tr('QR コードの内容'));
  const close = el('button', { textContent: tr('閉じる') });
  const copy = el('button', { className: 'primary', disabled: true }, icon('copy'), tr('コピーして閉じる'));
  const dialog = el('dialog', { className: 'ocr qr' },
    el('div', {}, el('h2', { textContent: heading }), select),
    output, status, el('div', {}, close, copy),
  );
  dialog.setAttribute('aria-label', heading);
  let values: string[] = [];
  dialog.onclose = () => {
    values = [];
    output.value = '';
    dialog.remove();
  };
  close.onclick = () => dialog.close();
  select.onchange = () => { output.value = values[select.selectedIndex] ?? ''; };
  copy.onclick = async () => {
    const value = values[select.selectedIndex];
    if (value === undefined) return;
    copy.disabled = select.disabled = true;
    try {
      await api.copyText(value);
      if (!dialog.open) return;
      dialog.close();
      onCopy?.();
    } catch (error) {
      status.textContent = String(error);
      copy.disabled = select.disabled = false;
    }
  };
  dialog.onkeydown = (e) => {
    e.stopPropagation();
    if (!e.isComposing && (e.ctrlKey || e.metaKey) && e.key === 'Enter') {
      e.preventDefault();
      copy.click();
    }
  };
  document.body.append(dialog);
  dialog.showModal();
  void api.readQr(source).then(results => {
    if (!dialog.open) return;
    if (!results.length) {
      status.textContent = tr('QR コードを読み取れません。コードの周りに少し余白を入れてお試しください。');
      return;
    }
    values = results;
    select.append(...values.map((_, i) => el('option', { textContent: tr('コード {0} / {1}', i + 1, values.length) })));
    select.hidden = values.length === 1;
    output.value = values[0]!;
    output.hidden = copy.disabled = false;
    status.textContent = tr('リンクは自動で開きません。コピーする内容を確認してください。');
    output.focus();
  }).catch(error => { if (dialog.open) status.textContent = String(error); });
  return dialog;
}
