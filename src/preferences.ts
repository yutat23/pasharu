import { keyLabel, type PhotoOutput, type PhotoPreferences, type Status } from './api';
import { el, icon, type ICONS } from './dom';
import './preferences.css';

const options: [PhotoOutput, keyof typeof ICONS, string, string][] = [
  ['copyAndSave', 'copy', 'コピーと履歴', 'すぐに貼り付けて、あとから編集できます。'],
  ['edit', 'edited', 'すぐに編集', '履歴に保存し、コピーせずに編集画面を開きます。'],
  ['historyOnly', 'all', '履歴のみ', 'クリップボードの内容を変えずに保存します。'],
  ['copyOnly', 'paste', 'コピーのみ', '履歴に残しません。クリップボードには画像が残ります。'],
];

function shortcutEditor({ shortcuts, mac }: Status, changed: (issue: string) => void) {
  const parts = (s: string) => {
    const index = s.lastIndexOf('+');
    return [index < 0 ? '' : s.slice(0, index), s.slice(index + 1)] as const;
  };
  const modifiers = ['Alt', 'Ctrl+Alt', 'Ctrl+Shift', 'Alt+Shift', 'Ctrl+Alt+Shift',
    ...(mac ? ['Cmd+Shift', 'Cmd+Alt', 'Ctrl+Cmd'] : []), ''];
  const values = ['', ...'1234567890ABCDEFGHIJKLMNOPQRSTUVWXYZ',
    ...Array.from({ length: 20 }, (_, i) => 'F' + (i + 1)), ...(mac ? [] : ['PrintScreen'])];
  const select = (name: string, choices: string[], empty: string) => {
    const input = el('select', {}, ...choices.map((v) => el('option', { value: v, textContent: keyLabel(v, mac) || empty })));
    input.setAttribute('aria-label', name);
    input.onchange = () => validate();
    return input;
  };
  const rows = shortcuts.map((binding) => {
    const { action, label, initial, key, active } = binding;
    const prefix = select(label + 'の修飾キー', modifiers, '単独');
    const code = select(label + 'のキー', values, '使わない');
    const controls = el('div', { className: 'binding' }, el('span', { textContent: label }), prefix, code);
    controls.dataset.action = action;
    function set(value: string) {
      const [mod, letter] = parts(value || initial);
      prefix.value = mod;
      code.value = value ? letter : '';
    }
    set(key);
    const value = () => !code.value ? '' : (prefix.value ? prefix.value + '+' : '') + code.value;
    const update = (invalid: boolean) => {
      prefix.disabled = !code.value;
      const failed = !active && !!key && key === value();
      controls.classList.toggle('invalid', invalid || failed);
      controls.title = failed ? 'このショートカットは登録できませんでした' : '';
      code.setAttribute('aria-invalid', String(invalid || failed));
    };
    return { controls, value, update, reset: () => set(initial) };
  });
  const keys = () => rows.map((r) => r.value());
  function validate() {
    const current = keys();
    const duplicates = current.map((k) => !!k && current.indexOf(k) !== current.lastIndexOf(k));
    const unmodified = current.map((k) => k.length === 1);
    rows.forEach((r, i) => r.update(!!duplicates[i] || !!unmodified[i]));
    changed(duplicates.some(Boolean) ? '同じキーが複数の操作に設定されています。'
      : unmodified.some(Boolean) ? '英数字には修飾キーを組み合わせてください。' : '');
  }
  const reset = el('button', { textContent: '標準に戻す', onclick: () => { rows.forEach((r) => r.reset()); validate(); } });
  const panel = el('div', { className: 'key-page' },
    el('p', { textContent: 'ほかのアプリを使っているときも有効です。解除するには「使わない」を選びます。' }),
    ...rows.map((r) => r.controls), reset);
  validate();
  return { panel, keys };
}

export function showPreferences(status: Status, keysFirst: boolean,
  save: (prefs: PhotoPreferences, keys: string[]) => Promise<void>) {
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
  const photos = el('div', { className: 'photo-page' },
    el('p', { textContent: '範囲・ウィンドウ・全画面・前回の範囲に適用されます。' }),
    choices,
    el('label', { className: 'option' }, el('div', {},
      el('b', { textContent: 'ドラッグを終えたらすぐ撮影' }),
      el('small', { textContent: 'Shift を押しながら選ぶと、確定前に範囲を調整できます。' })), quick),
    previewRow,
    el('p', { className: 'hint' }, icon('keys'),
      `範囲選択中は E ですぐに編集、${status.mac ? '⌘C' : 'Ctrl+C'} でコピーのみ。`));
  const shortcuts = shortcutEditor(status, (issue) => {
    message.textContent = issue;
    message.hidden = !issue;
    apply.disabled = !!issue;
  });
  const photoTab = el('button', { textContent: '静止画', onclick: () => show(false) });
  const keysTab = el('button', { textContent: 'ショートカット', onclick: () => show(true) });
  const dialog = el('dialog', { id: 'settings' },
    el('div', { className: 'heading' }, el('h2', { textContent: '撮影の設定' }),
      el('div', { className: 'segments' }, photoTab, keysTab)),
    photos,
    shortcuts.panel,
    message,
    el('div', { className: 'actions' }, cancel, apply),
  );
  function show(keys: boolean) {
    photos.hidden = keys;
    shortcuts.panel.hidden = !keys;
    photoTab.setAttribute('aria-pressed', String(!keys));
    keysTab.setAttribute('aria-pressed', String(keys));
  }
  show(keysFirst);
  dialog.setAttribute('aria-label', '撮影の設定');
  dialog.onclose = () => dialog.remove();
  cancel.onclick = () => dialog.close();
  apply.onclick = async () => {
    dialog.inert = true;
    try {
      await save({ ...prefs, quick: quick.checked }, shortcuts.keys());
      dialog.close();
    } catch (e) {
      message.textContent = String(e);
      message.hidden = false;
      dialog.inert = false;
      message.scrollIntoView({ block: 'nearest' });
    }
  };
  update();
  document.body.append(dialog);
  dialog.showModal();
}
