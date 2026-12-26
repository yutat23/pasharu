import { tr, type Language } from './i18n.ts';
import { listen } from '@tauri-apps/api/event';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { api, find, keyLabel, type PhotoOutput, type Status } from './api';
import { el, icon, toaster, type ICONS } from './dom';
import './preferences.css';

const options: [PhotoOutput, keyof typeof ICONS, string, string][] = [
  ['copyAndSave', 'copy', tr('コピーと履歴'), tr('すぐに貼り付けて、あとから編集できます。')],
  ['edit', 'edited', tr('すぐに編集'), tr('履歴に保存し、コピーせずに編集画面を開きます。')],
  ['historyOnly', 'all', tr('履歴のみ'), tr('クリップボードの内容を変えずに保存します。')],
  ['copyOnly', 'paste', tr('コピーのみ'), tr('履歴に残しません。クリップボードには画像が残ります。')],
  ['editCopy', 'pen', tr('編集してコピー'), tr('元画像も編集内容も履歴に残しません。完成した画像をコピーして閉じます。')],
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
    const prefix = select(label + tr('の修飾キー'), modifiers, tr('単独'));
    const code = select(label + tr('のキー'), values, tr('使わない'));
    const controls = el('div', { className: 'binding' }, el('span', { textContent: label }), prefix, code);
    controls.dataset.action = action;
    function set(value: string) {
      const [mod, letter] = parts(value || initial || (mac ? 'Alt+Shift+' : 'Ctrl+Alt+Shift+'));
      prefix.value = mod;
      code.value = value ? letter : '';
    }
    set(key);
    const value = () => !code.value ? '' : (prefix.value ? prefix.value + '+' : '') + code.value;
    const update = (invalid: boolean) => {
      prefix.disabled = !code.value;
      const failed = !active && !!key && key === value();
      controls.classList.toggle('invalid', invalid || failed);
      controls.title = failed ? tr('このショートカットは登録できませんでした') : '';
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
    changed(duplicates.some(Boolean) ? tr('同じキーが複数の操作に設定されています。')
      : unmodified.some(Boolean) ? tr('英数字には修飾キーを組み合わせてください。') : '');
  }
  const reset = el('button', { textContent: tr('標準に戻す'), onclick: () => { rows.forEach((r) => r.reset()); validate(); } });
  const panel = el('div', { className: 'key-page' },
    el('p', { textContent: tr('ほかのアプリを使っているときも有効です。解除するには「使わない」を選びます。') }),
    ...rows.map((r) => r.controls), reset);
  validate();
  return { panel, keys };
}

const settings = find('#settings');
const preferencesWindow = getCurrentWindow();
const { run } = toaster();

async function showPreferences() {
  const [status, version] = await Promise.all([api.status(), api.updateStatus()]);
  document.body.classList.toggle('mac', status.mac);
  const prefs = { ...status.photo };
  const quick = el('input', { type: 'checkbox', checked: prefs.quick });
  const preview = el('input', { type: 'checkbox', checked: prefs.preview });
  preview.onchange = () => { prefs.preview = preview.checked; };
  const previewRow = el('label', { className: 'option' }, el('b', { textContent: tr('撮影後にプレビューを表示') }), preview);
  const update = () => {
    preview.disabled = prefs.output !== 'copyAndSave' && prefs.output !== 'historyOnly';
    preview.checked = !preview.disabled && prefs.preview;
    previewRow.classList.toggle('inactive', preview.disabled);
  };
  const choices = el('div', { className: 'choices' }, ...options.map(([output, symbol, title, description]) => {
    const radio = el('input', { type: 'radio', name: 'output', value: output, checked: prefs.output === output });
    radio.onchange = () => { prefs.output = output; update(); };
    return el('label', {}, el('b', {}, icon(symbol), title, radio), el('small', { textContent: description }));
  }));
  const message = el('div', { role: 'alert', hidden: true });
  const cancel = el('button', { textContent: tr('キャンセル') });
  const apply = el('button', { className: 'primary', textContent: tr('設定を保存') });
  const photos = el('div', { className: 'photo-page' },
    el('p', { textContent: tr('範囲・ウィンドウ・全画面の撮影に適用されます。「アクティブウィンドウをコピー」は常にコピーのみです。') }),
    choices,
    el('label', { className: 'option' }, el('div', {},
      el('b', { textContent: tr('ドラッグを終えたらすぐ撮影') }),
      el('small', { textContent: tr('{0} を押しながら離すとコピーのみ、Shift で範囲を調整できます。', status.mac ? '⌘' : 'Ctrl') })), quick),
    previewRow,
    el('p', { className: 'hint' }, icon('keys'),
      tr('選択中は E で編集、Shift＋E で編集してコピー、{0} でコピーのみ。', status.mac ? '⌘C' : 'Ctrl+C')));
  const shortcuts = shortcutEditor(status, (issue) => {
    message.textContent = issue;
    message.hidden = !issue;
    apply.disabled = !!issue;
  });
  const background = el('input', { type: 'checkbox', checked: status.resident.background });
  const releaseEarly = el('input', { type: 'checkbox', checked: status.resident.releaseEarly });
  const login = el('input', { id: 'launch-at-login', type: 'checkbox', disabled: true });
  const loginNote = el('small');
  let registered = false;
  async function readLogin() {
    if (login.checked !== registered || settings.inert) return;
    try {
      const state = await api.loginStatus();
      if (login.checked !== registered) return;
      login.disabled = false;
      login.checked = registered = state === 'on' || state === 'approval';
      loginNote.textContent = state === 'approval' ? tr('システム設定の「ログイン項目」で許可してください。')
        : state === 'notFound' ? tr('ログイン項目が見つかりません。オンにして保存すると登録を試みます。')
        : status.mac ? tr('この Mac にログインすると pasharu を起動します。')
        : tr('Windows にサインインすると pasharu を起動します。スタートアップの設定も確認してください。');
    } catch (e) {
      login.disabled = true;
      loginNote.textContent = String(e);
    }
  }
  await readLogin();
  addEventListener('focus', () => void readLogin());
  const language = el('select', { id: 'language' },
    el('option', { value: 'system', textContent: tr('システムに合わせる') }),
    el('option', { value: 'ja', lang: 'ja', textContent: '日本語' }),
    el('option', { value: 'en', lang: 'en', textContent: 'English' }));
  language.value = status.language;
  const resident = el('div', { className: 'resident-page' },
    el('h3', { textContent: tr('言語') }),
    el('label', { className: 'option' }, el('div', {},
      el('b', { textContent: tr('表示言語') }),
      el('small', { textContent: tr('開いている編集画面には、次に開いたときに反映されます。') })), language),
    el('h3', { textContent: tr('起動と常駐') }),
    el('label', { className: 'option' }, el('div', {},
      el('b', { textContent: tr('ログイン時に自動起動') }), loginNote), login),
    el('label', { className: 'option' }, el('div', {},
      el('b', { textContent: tr('起動時に履歴を開かない') }),
      el('small', { textContent: tr('起動すると{0}に常駐します。アイコンやショートカットから撮影や履歴の表示ができます。', status.mac ? tr('メニューバー') : tr('通知領域')) })), background),
    el('label', { className: 'option' }, el('div', {},
      el('b', { textContent: tr('非表示の画面を早めに解放') }),
      el('small', { textContent: tr('履歴・範囲選択・プレビューを閉じた3秒後にメモリを節約します。次に開くときに少し時間がかかります。') })), releaseEarly));
  const header = el('h2');
  const content = el('div', { className: 'content' });
  const pages = ([
    { title: tr('一般'), symbol: 'settings', panel: resident, id: 'general' },
    { title: tr('静止画'), symbol: 'screen', panel: photos, id: 'photo' },
    { title: tr('ショートカット'), symbol: 'keys', panel: shortcuts.panel, id: 'keys' },
  ] as const).map(({ title, symbol, panel, id }) => ({
    title, panel, tab: el('button', { id: 'tab-' + id, onclick: () => show(panel) }, icon(symbol), title),
  }));
  const nav = el('nav', {}, el('h1', { textContent: tr('設定') }), ...pages.map(page => page.tab),
    el('small', { textContent: 'pasharu ' + version.current }));
  const banner = el('header', {}, header);
  for (const region of [nav, nav.firstElementChild!, banner, header]) region.setAttribute('data-tauri-drag-region', '');
  content.append(...pages.map(page => page.panel));
  settings.append(nav, el('main', {}, banner, content,
    el('footer', {}, message, cancel, apply)));
  function show(target: HTMLElement) {
    for (const { title, tab, panel } of pages) {
      panel.hidden = panel !== target;
      tab.setAttribute('aria-current', String(panel === target));
      if (!panel.hidden) header.textContent = title;
    }
    content.scrollTop = 0;
  }
  show(new URLSearchParams(location.search).get('tab') === 'keys' ? shortcuts.panel : resident);
  await listen('settings-shortcuts', () => show(shortcuts.panel));
  cancel.onclick = () => run(() => preferencesWindow.destroy());
  apply.onclick = async () => {
    if (settings.inert) return;
    settings.inert = true;
    try {
      await api.setPreferences({ ...prefs, quick: quick.checked }, shortcuts.keys(),
        { background: background.checked, releaseEarly: releaseEarly.checked },
        login.disabled || login.checked === registered ? null : login.checked, language.value as Language);
      await preferencesWindow.destroy();
    } catch (e) {
      message.textContent = String(e);
      message.hidden = false;
      settings.inert = false;
    }
  };
  addEventListener('keydown', (event) => {
    if (event.isComposing || settings.inert) return;
    if (event.key === 'Escape') cancel.click();
    else if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 's') apply.click();
    else return;
    event.preventDefault();
  });
  update();
}

await run(showPreferences);
