import { tr } from './i18n.ts';
import { api, type OcrLanguage, type OcrLine, type OcrSource } from './api';
import { el, icon } from './dom';
import './ocr.css';

/** 認識された文字はコピー前に直せる。ダイアログを閉じたら破棄する。 */
export function showOcr(source: OcrSource, onCopy?: () => void,
  pick?: (lines: OcrLine[], done: () => void) => void, pickFirst = false) {
  if (document.querySelector('dialog[open]')) return;
  const status = el('p', { role: 'status' });
  const output = el('textarea', { spellcheck: false });
  output.setAttribute('aria-label', tr('読み取った文字'));
  const language = el('select', {},
    el('option', { value: 'auto', textContent: tr('自動') }),
    el('option', { value: 'japanese', textContent: tr('日本語') }),
    el('option', { value: 'english', textContent: 'English' }),
  );
  language.setAttribute('aria-label', tr('読み取り言語'));
  const copy = el('button', { className: 'primary', disabled: true }, icon('copy'), tr('コピーして閉じる'));
  const choose = el('button', { textContent: tr('行を隠す…'), hidden: !pick, disabled: true });
  const close = el('button', { textContent: tr('閉じる') });
  const dialog = el('dialog', { className: 'ocr' },
    el('div', {}, el('h2', { textContent: tr('文字を抽出') }), language),
    output, status, el('div', {}, close, choose, copy),
  );
  // 言語を切り替えて読み比べても、修正した内容を失わないようにする。
  const results = new Map<string, { text: string; lines: OcrLine[] }>();
  dialog.setAttribute('aria-label', tr('文字を抽出'));
  dialog.onclose = () => {
    output.value = '';
    dialog.remove();
  };
  close.onclick = () => dialog.close();
  choose.onclick = () => {
    const result = results.get(language.value);
    if (result?.lines.length) pick?.(result.lines, () => dialog.close());
  };
  const update = () => { copy.disabled = !output.value.trim(); };
  output.oninput = () => {
    const result = results.get(language.value);
    if (result) result.text = output.value;
    update();
  };
  copy.onclick = async () => {
    copy.disabled = true;
    try {
      await api.copyText(output.value);
      if (!dialog.open) return;
      dialog.close();
      onCopy?.();
    } catch (e) {
      status.textContent = String(e);
      update();
    }
  };
  dialog.onkeydown = (e) => {
    e.stopPropagation();
    if (!e.isComposing && (e.ctrlKey || e.metaKey) && e.key === 'Enter') {
      e.preventDefault();
      copy.click();
    }
  };
  const recognize = async () => {
    status.textContent = tr('この端末で文字を読み取っています…');
    language.disabled = choose.disabled = copy.disabled = output.disabled = true;
    output.value = '';
    try {
      const key = language.value as OcrLanguage;
      let result = results.get(key);
      if (!result) {
        const lines = await api.recognizeText(source, key);
        result = { text: lines.map((line) => line.text).join('\n'), lines };
      }
      if (!dialog.open) return;
      results.set(key, result);
      output.value = result.text;
      choose.disabled = !result.lines.length;
      status.textContent = result.lines.length ? tr('コピーする前に文字を修正できます。') : tr('文字が見つかりません。言語や範囲を変えてお試しください。');
    } catch (e) {
      status.textContent = String(e);
    } finally {
      language.disabled = output.disabled = false;
      update();
      if (dialog.open) output.focus();
      if (dialog.open && pickFirst && !choose.disabled) {
        pickFirst = false;
        choose.click();
      }
    }
  };
  language.onchange = recognize;
  document.body.append(dialog);
  dialog.showModal();
  void recognize();
  return dialog;
}
