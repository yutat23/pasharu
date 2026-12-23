import { type PhotoOutput, type PhotoPreferences, type Status } from './api';
import { el, icon, type ICONS } from './dom';
import './preferences.css';

const options: [PhotoOutput, keyof typeof ICONS, string, string][] = [
  ['copyAndSave', 'copy', 'コピーと履歴', 'すぐに貼り付けて、あとから編集できます。'],
  ['edit', 'edited', 'すぐに編集', '履歴に保存し、コピーせずに編集画面を開きます。'],
  ['historyOnly', 'all', '履歴のみ', 'クリップボードの内容を変えずに保存します。'],
  ['copyOnly', 'paste', 'コピーのみ', '履歴に残しません。クリップボードには画像が残ります。'],
];

export function showPreferences(status: Status, save: (prefs: PhotoPreferences) => Promise<void>) {
  const prefs = { ...status.photo };
  const quick = el('input', { type: 'checkbox', checked: prefs.quick });
  const preview = el('input', { type: 'checkbox', checked: prefs.preview });
  preview.onchange = () => { prefs.preview = preview.checked; };
  const previewRow = el('label', { className: 'option' }, el('b', { textContent: '撮影後にプレビューを表示' }), preview);
  const update = () => {
    preview.disabled = prefs.output === 'edit' || prefs.output === 'copyOnly';
    preview.checked = !preview.disabled && prefs.preview;
    previewRow.classList.toggle('inactive', preview.disabled);
  };
  const choices = el('div', { className: 'choices' }, ...options.map(([output, symbol, title, description]) => {
    const radio = el('input', { type: 'radio', name: 'output', value: output, checked: prefs.output === output });
    radio.onchange = () => { prefs.output = output; update(); };
    return el('label', {}, el('b', {}, icon(symbol), title, radio), el('small', { textContent: description }));
  }));
  const message = el('div', { role: 'alert', hidden: true });
  const cancel = el('button', { textContent: 'キャンセル' });
  const apply = el('button', { className: 'primary', textContent: '設定を保存' });
  const dialog = el('dialog', { id: 'settings' },
    el('h2', { textContent: '撮影の設定' }),
    el('p', { textContent: '範囲・ウィンドウ・全画面・前回の範囲に適用されます。' }),
    choices,
    el('label', { className: 'option' }, el('div', {},
      el('b', { textContent: 'ドラッグを終えたらすぐ撮影' }),
      el('small', { textContent: 'Shift を押しながら選ぶと、確定前に範囲を調整できます。' })), quick),
    previewRow,
    el('p', { className: 'hint' }, icon('keys'),
      `範囲選択中は E ですぐに編集、${status.mac ? '⌘C' : 'Ctrl+C'} でコピーのみ。`),
    message,
    el('div', { className: 'actions' }, cancel, apply),
  );
  dialog.setAttribute('aria-label', '撮影の設定');
  dialog.onclose = () => dialog.remove();
  cancel.onclick = () => dialog.close();
  apply.onclick = async () => {
    apply.disabled = true;
    try {
      await save({ ...prefs, quick: quick.checked });
      dialog.close();
    } catch (e) {
      message.textContent = String(e);
      message.hidden = false;
      apply.disabled = false;
    }
  };
  update();
  document.body.append(dialog);
  dialog.showModal();
}
