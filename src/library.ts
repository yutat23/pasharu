import { followLanguage, locale, tr, type Message } from './i18n.ts';
import { listen } from '@tauri-apps/api/event';
import { api, audioLabel, find, imageUrl, keyLabel, type CaptureMode, type Shot, type Status, type UpdateStatus } from './api';
import { el, icon, toaster } from './dom';
import { showOcr } from './ocr';
import { showQr } from './qr';
import { gallery } from './gallery';
import { dropImages } from './drop-images';
import { comparisonIds } from './compare-layout';
import { showPlayer } from './player';
import { durationLabel, filterShots, ShotSelection, timeLabel, type View } from './shots';
import appIcon from '../src-tauri/icons/icon.svg';

const VIEWS: Record<View, Message> = { all: 'すべて', favorite: 'お気に入り', edited: '編集済み', videos: '録画一覧', trash: 'ごみ箱' };

let shots: Shot[] = [];
let status: Status | null = null;
let update: UpdateStatus | null = null;
/** 「あとで」を押したバージョン。次に起動するまでお知らせを出さない */
let postponed = '';
const recording = Number(new URLSearchParams(location.search).get('recording'));
let view: View = recording ? 'videos' : 'all';
let query = '';
const selection = new ShotSelection();
selection.only(recording || null);
let suspended = false;
let refreshing = 0;
let savedScroll = 0;

const nav = el('nav');
const title = el('h1');
const search = el('input', { type: 'search' });
const notices = el('div');
const grid = el('div', { id: 'grid' });
const aside = el('aside');
function shortcut(mode: CaptureMode) {
  const key = status?.shortcuts.find((b) => b.action === mode && b.active)?.key;
  return key ? keyLabel(key, !!status?.mac) : '';
}
const menu = el('div', { className: 'capture-menu', hidden: true });
const delay = el('select');
const toggle = el('button', { className: 'primary', onclick: () => setMenu(!!menu.hidden) }, icon('down'));
toggle.setAttribute('aria-expanded', 'false');
const regionButton = el('button', { className: 'primary', onclick: () => shoot('region') });
const capture = el('div', { className: 'capture' }, regionButton, toggle, menu);
const scrollInfo = el('button', { onclick: () => shoot('scroll') });
const record = el('button', { className: 'record', onclick: () => shoot('record') });

function renderHeader() {
  search.placeholder = tr('名前で検索');
  search.setAttribute('aria-label', tr('履歴を検索'));
  delay.replaceChildren(...[0, 3, 5, 10].map(n =>
    el('option', { value: String(n), textContent: n === 0 ? tr('なし') : n + tr(' 秒後') })));
  delay.setAttribute('aria-label', tr('静止画タイマー'));
  toggle.title = tr('撮影方法を選ぶ');
  toggle.setAttribute('aria-label', toggle.title);
  regionButton.title = tr('範囲を撮影');
  regionButton.textContent = tr('撮影');
  scrollInfo.textContent = tr('スクロール撮影中');
}

function renderCapture() {
  const active = !!status?.recording;
  capture.hidden = active || !!status?.scrolling;
  record.hidden = !!status?.scrolling;
  scrollInfo.hidden = !status?.scrolling;
  if (active) setMenu(false);
  record.classList.toggle('active', active);
  const key = shortcut('record');
  record.title = (active ? tr('録画を停止') : tr('画面を録画')) + (key ? tr('（{0}）', key) : '');
  record.setAttribute('aria-label', active ? tr('録画を停止') : tr('画面を録画'));
  record.replaceChildren(icon(active ? 'stop' : 'record'), active ? tr('停止') : tr('録画'));
}

function shoot(mode: CaptureMode) {
  const seconds = menu.hidden || mode === 'record' || mode === 'scroll' ? 0 : Number(delay.value);
  setMenu(false);
  void run(() => api.startCapture(mode, seconds));
}

function setMenu(open: boolean) {
  toggle.setAttribute('aria-expanded', String(open));
  menu.hidden = !open;
  if (!open) return;
  delay.value = '0';
  const buttons = (status?.shortcuts ?? []).flatMap(({ action: mode, label }) => mode === 'library' || mode === 'pause' ? [] : [el('button', {
    className: 'mode-' + mode,
    disabled: mode === 'repeat' && !status?.canRepeat || mode === 'repeatWindow' && !status?.canRepeatWindow,
    title: mode === 'activeWindow' ? tr('手前のウィンドウを履歴に残さずコピーします') : label,
    onclick: () => shoot(mode),
  }, icon(mode), label, el('kbd', { textContent: shortcut(mode) }))]);
  menu.replaceChildren(el('label', {}, tr('静止画タイマー'), delay), ...buttons);
  menu.querySelector('button')?.focus();
}
addEventListener('pointerdown', (e) => { if (!menu.hidden && !capture.contains(e.target as Node)) setMenu(false); });
capture.addEventListener('keydown', (e) => {
  if (menu.hidden) return;
  if (e.target === delay && e.key !== 'Escape') {
    e.stopPropagation();
    return;
  }
  if (e.key === 'Escape') {
    setMenu(false);
    toggle.focus();
  } else if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
    const buttons = [...menu.querySelectorAll<HTMLButtonElement>('button:not(:disabled)')];
    const i = buttons.indexOf(document.activeElement as HTMLButtonElement);
    buttons[(i + (e.key === 'ArrowDown' ? 1 : -1) + buttons.length) % buttons.length]?.focus();
  } else return;
  e.stopPropagation();
  e.preventDefault();
});
addEventListener('focusin', (e) => { if (!menu.hidden && !capture.contains(e.target as Node)) setMenu(false); });
const header = el(
  'header',
  {},
  title,
  el('label', { className: 'search' }, icon('search'), search),
  record,
  scrollInfo,
  capture,
);
header.dataset.tauriDragRegion = '';
nav.dataset.tauriDragRegion = '';
find('#app').append(nav, el('main', {}, header, notices, grid), aside);
const { run, say } = toaster();

async function preferences(keysFirst = false) {
  if (suspended || document.querySelector('dialog[open]')) return;
  await api.openPreferences(keysFirst);
}

let filtered: Shot[] = [];
const cards = gallery(grid, card, (id) => selection.ids.has(id));

function renderNav() {
  nav.replaceChildren(
    ...(Object.keys(VIEWS) as View[]).map((v) => {
      const button = el(
        'button',
        {
          onclick: () => {
            if (view !== v) selection.only(selection.current);
            view = v;
            render(true);
          },
        },
        icon(v),
        tr(VIEWS[v]),
        el('small', { textContent: String(filterShots(shots, v, '').length) }),
      );
      button.setAttribute('aria-current', String(v === view));
      return button;
    }),
    el('div', { className: 'imports' },
      el('button', { title: tr('PNG または JPEG を開く（履歴へのドロップも可能）'), onclick: () => importImage(false) }, icon('open'), tr('画像を開く')),
      el('button', { title: tr('クリップボードの画像を開く'), onclick: () => importImage(true) }, icon('paste'), tr('クリップボードから')),
      el('button', { id: 'preferences', onclick: () => run(preferences) }, icon('settings'), tr('設定'))),
    updateFooter(),
  );
}

/** 左下に出す、バージョンと更新の確認 */
function updateFooter() {
  if (!update) return '';
  const now = update;
  const { current, auto, phase } = now;
  const news: Partial<Record<UpdateStatus['phase'], string>> = {
    checking: tr('確認しています…'),
    latest: tr('最新のバージョンです'),
    checkFailed: tr('確認できませんでした'),
    downloading: tr('更新しています…'),
    installing: tr('更新しています…'),
  };
  const ready = now.phase === 'available' || now.phase === 'installFailed' ? now.version : '';
  const line = el('p', { textContent: news[phase] ?? (ready && tr('{0} に更新できます', ready)) });
  line.setAttribute('role', 'status');
  if (now.phase === 'checkFailed') line.title = now.message;
  const box = el('input', { type: 'checkbox', checked: auto, onchange: () => run(() => api.setAutoUpdate(box.checked).then(refreshUpdate)) });
  return el(
    'footer',
    {},
    el('div', { textContent: tr('バージョン {0}', current) }),
    line,
    el('button', {
      textContent: ready ? tr('更新する') : tr('更新を確認'),
      disabled: phase === 'checking' || phase === 'downloading' || phase === 'installing',
      onclick: () => run(ready ? api.installUpdate : api.checkUpdate),
    }),
    el('label', {}, box, tr('自動で確認')),
  );
}

function updateNotice(): HTMLElement[] {
  if (!update) return [];
  if (update.phase === 'downloading' || update.phase === 'installing') {
    const progress = update.phase === 'downloading' ? update.progress : null;
    const bar = el('progress', progress === null ? {} : { value: progress });
    bar.setAttribute('aria-label', tr('更新の進み具合'));
    const text = update.phase === 'installing' ? tr('入れ替えています。終わると自動で再起動します。') : tr('バージョン {0} をダウンロードしています。', update.version);
    return [el('div', { className: 'notice update' }, el('p', { textContent: text }), bar)];
  }
  if (update.phase !== 'available' && update.phase !== 'installFailed') return [];
  const { version } = update;
  if (update.phase === 'available' && postponed === version) return [];
  const text =
    update.phase === 'available'
      ? tr('新しいバージョン {0} があります。更新すると、pasharu が再起動します。', version)
      : tr('更新できませんでした: {0}', update.message);
  const later = () => {
    postponed = version;
    renderNotices();
  };
  return [
    el(
      'div',
      { className: 'notice update' },
      el('p', { textContent: text }),
      ...(update.phase === 'available' ? [el('button', { textContent: tr('あとで'), onclick: later })] : []),
      el('button', {
        className: 'primary',
        textContent: update.phase === 'available' ? tr('更新する') : tr('もう一度試す'),
        onclick: () => run(api.installUpdate),
      }),
    ),
  ];
}

async function refreshUpdate() {
  update = await api.updateStatus();
  renderNav();
  renderNotices();
}

function renderNotices() {
  const list: HTMLElement[] = updateNotice();
  if (status && !status.canCapture) {
    list.push(
      el(
        'div',
        { className: 'notice' },
        el('p', {
          textContent:
            tr('撮影するには画面収録の許可が必要です。設定で pasharu をオンにしてから、再起動してください。'),
        }),
        el('button', { textContent: tr('設定を開く'), onclick: () => run(api.requestAccess) }),
        el('button', { textContent: tr('再起動'), onclick: () => run(api.restart) }),
      ),
    );
  }
  const failed = status?.shortcuts.filter((s) => s.key && !s.active) ?? [];
  if (failed.length) {
    list.push(
      el(
        'div',
        { className: 'notice' },
        el('p', {
          textContent: tr('{0} のショートカットを登録できませんでした。', failed.map(s => tr('「{0}」', s.label)).join(tr('、'))),
        }),
        el('button', { textContent: tr('キーを変更'), onclick: () => run(() => preferences(true)) }),
      ),
    );
  }
  notices.replaceChildren(...list);
}

function card(shot: Shot) {
  const image = el('img', { alt: '', loading: 'lazy', src: imageUrl('thumb', shot.id, shot.editedAt) });
  const tick = el('i', { title: tr('選択に追加・選択を解除') });
  tick.setAttribute('aria-hidden', 'true');
  const button = el(
    'button',
    { className: 'card',
      onclick: (e: MouseEvent) => select(shot.id, e.shiftKey, e.ctrlKey || e.metaKey || e.target === tick),
      ondblclick: (e: MouseEvent) => {
        if (!e.shiftKey && !e.ctrlKey && !e.metaKey && e.target !== tick) openShot(shot);
      },
    },
    el('span', {}, image, tick, ...(shot.video ? [el('em', {}, icon('play'), durationLabel(Math.ceil(shot.video.durationMs / 1000)))] : [])),
    el('b', { textContent: shot.name }),
    el('small', { textContent: timeLabel(shot.createdAt) + (shot.editedAt ? tr('　編集済み') : '') }),
  );
  button.dataset.id = String(shot.id);
  button.dataset.version = String(shot.editedAt);
  return button;
}

function renderGrid(seek: boolean, scroll: number) {
  if (filtered.length) return cards.update(filtered, selection.current, scroll, seek);
  cards.clear();
  const key = shortcut('region');
  const [head, body] = query
    ? [tr('見つかりません'), tr('別の名前で検索してください。')]
    : view === 'favorite'
      ? [tr('お気に入りはまだありません'), tr('画像や録画を選び、星を押すとここに並びます。')]
      : view === 'videos'
        ? [tr('録画はまだありません'), tr('「録画」で範囲、ウィンドウ、全画面を選べます。')]
      : view === 'edited'
        ? [tr('編集した画像はまだありません'), tr('画像を選び、「編集」を押すと文字や矢印を入れられます。')]
      : view === 'trash'
        ? [tr('ごみ箱は空です'), '']
        : [tr('まだ撮影していません'), tr('{0} を押すと、範囲を選んで撮影できます。', key || tr('「撮影」'))];
  const empty = el('div', { className: 'empty' }, el('strong', { textContent: head }), el('div', { textContent: body }));
  if (view === 'all' && !query) {
    empty.prepend(el('img', { src: appIcon, alt: '', width: 88, height: 88, draggable: false }));
  }
  grid.replaceChildren(empty);
}

function renderDetail() {
  grid.classList.toggle('multiple', selection.ids.size > 1);
  if (selection.ids.size > 1) {
    aside.dataset.id = '';
    renderMultiple(filtered.filter(s => selection.ids.has(s.id)));
    return;
  }
  const shot = filtered.find((s) => s.id === selection.current);
  aside.dataset.id = String(shot?.id ?? '');
  if (!shot) {
    aside.replaceChildren();
    return;
  }
  const { id } = shot;
  const name = el('input', { id: 'name', value: shot.name });
  name.setAttribute('aria-label', tr('名前'));
  name.addEventListener('change', () => {
    if (name.value.trim()) void run(() => api.rename(id, name.value));
    else name.value = shot.name;
  });
  name.addEventListener('keydown', (e) => {
    // 日本語入力の確定の Enter では閉じない
    if (e.isComposing) return;
    if (e.key === 'Escape') name.value = shot.name;
    if (e.key === 'Enter' || e.key === 'Escape') name.blur();
  });

  const star = el(
    'button',
    { onclick: () => run(() => api.setFavorite([id], !shot.favorite)) },
    icon('favorite'),
    tr('お気に入り'),
  );
  star.setAttribute('aria-pressed', String(shot.favorite));
  const tools = el(
    'div',
    { className: 'tools' },
    el('button', { title: shot.video ? tr('MP4 ファイルをコピー') : tr('画像をコピー'), onclick: () => copy(id) }, icon('copy'), tr('コピー')),
    el('button', { onclick: () => run(() => api.save(id), tr('保存しました')) }, icon('save'), tr('保存')),
    star,
  );
  const removal = shot.trashed
    ? [
        el('button', { textContent: tr('復元'), onclick: () => run(() => api.setTrashed([id], false)) }),
        confirmButton(tr('完全に削除'), tr('もう一度押すと削除します'), () => run(() => api.deleteForever(id), tr('削除しました'))),
      ]
    : [el('button', { textContent: tr('ごみ箱に入れる'), onclick: () => trash([id]) })];
  const row = (k: string, v: string) =>
    el('div', {}, el('dt', { textContent: k }), el('dd', { textContent: v }));
  aside.replaceChildren(
    el('div', { className: 'picture' }, el('img', { alt: shot.name, src: imageUrl('thumb', id, shot.editedAt) })),
    name,
    ...(shot.trashed
      ? []
      : [el('div', { className: 'open' },
        el('button', { className: 'primary', textContent: shot.video ? tr('再生') : shot.editedAt ? tr('編集を続ける') : tr('編集'), onclick: () => openShot(shot) }),
        ...(shot.video ? [] : [
          el('button', { title: tr('画像を最前面にピン留め'), onclick: () => run(() => api.pin(id)) }, icon('pin')),
          el('button', { className: 'ocr-button', title: tr('文字を抽出（OCR）'), onclick: () => showOcr({ kind: 'shot', id }) }, icon('ocr')),
          el('button', { className: 'qr-button', title: tr('QR コードを読み取る'), onclick: () => showQr({ kind: 'shot', id }) }, icon('qr')),
        ]))]),
    tools,
    el(
      'dl',
      {},
      row(tr('撮影日時'), new Date(shot.createdAt).toLocaleString(locale, { dateStyle: 'medium', timeStyle: 'short' })),
      row(tr('大きさ'), `${shot.width} × ${shot.height}`),
      ...(shot.video ? [
        row(tr('長さ'), durationLabel(Math.ceil(shot.video.durationMs / 1000))),
        row(tr('形式'), tr('MP4 · 最大 {0} fps', shot.video.fps)),
        row(tr('音声'), tr(audioLabel[shot.video.audio] ?? audioLabel.none)),
        row(tr('容量'), shot.video.bytes < 1_000_000 ? `${Math.ceil(shot.video.bytes / 1000)} KB` : `${(shot.video.bytes / 1_000_000).toFixed(1)} MB`),
      ] : []),
    ),
    ...removal,
    el('small', { className: 'selection-hint', textContent: tr('{0}＋クリックで複数選択、Shift で範囲選択', status?.mac ? '⌘' : 'Ctrl') }),
  );
}

function renderMultiple(list: Shot[]) {
  const ids = list.map(s => s.id);
  const comparison = comparisonIds(list);
  const videos = list.filter(s => s.video).length;
  const allFavorite = list.every(s => s.favorite);
  const jpeg = el('input', { type: 'checkbox' });
  const button = (label: string, symbol: 'save' | 'favorite' | 'trash' | 'undo', action: () => void) =>
    el('button', { onclick: action }, icon(symbol), label);
  const save = button(tr('まとめて保存'), 'save', () => void run(() => saveMultiple(ids, jpeg.checked)));
  save.className = 'primary';
  const toggle = () => void run(() => api.setFavorite(ids, !allFavorite),
    allFavorite ? tr('お気に入りから外しました') : tr('お気に入りに追加しました'));
  const restore = () => void run(() => api.setTrashed(ids, false), tr('元に戻しました'));
  const pictures = list.slice(0, 4).map(s => el('img', { alt: '', src: imageUrl('thumb', s.id, s.editedAt) }));
  aside.replaceChildren(
    el('div', { className: 'batch' },
      el('div', { className: 'samples' }, ...pictures),
      el('h2', { textContent: tr('{0} 件を選択中', list.length) }),
      el('small', { textContent: [list.length > videos ? tr('画像 {0} 枚', list.length - videos) : '', videos ? tr('録画 {0} 本', videos) : ''].filter(Boolean).join(tr(' ・ ')) }),
      ...(comparison ? [el('button', { id: 'compare-images', onclick: () => run(async () => {
        const { showComparison } = await import('./compare');
        await showComparison(comparison);
      }) }, icon('compare'), tr('2 枚を比較'))] : []),
      save,
      ...(list.length === videos ? [] : [el('label', {}, jpeg, tr('画像を JPEG で保存'))]),
      el('small', { textContent: tr('表示順に連番を付けます。同名のファイルは上書きしません。') }),
      el('hr'),
      ...(view === 'trash' ? [button(tr('復元'), 'undo', restore)] : [
        button(allFavorite ? tr('お気に入りから外す') : tr('お気に入りに追加'), 'favorite', toggle),
        button(tr('ごみ箱に入れる'), 'trash', () => trash(ids)),
      ]),
      el('button', { className: 'clear', textContent: tr('複数選択を解除　Esc'), onclick: () => select(selection.current!) }),
    ),
  );
}

async function saveMultiple(ids: number[], jpeg: boolean) {
  const ticket = Date.now();
  const bar = el('progress', { max: ids.length, value: 0 });
  const status = el('p', { textContent: tr('保存先のフォルダーを選んでください') });
  const stop = el('button', { textContent: tr('中止'), disabled: true });
  const dialog = el('dialog', { className: 'writing batch-save' }, el('h2', { textContent: tr('まとめて保存') }), status, bar, stop);
  stop.onclick = () => {
    stop.disabled = true;
    void api.cancelExport(ticket).catch(() => { stop.disabled = false; });
  };
  dialog.oncancel = e => { e.preventDefault(); stop.click(); };
  document.body.append(dialog);
  dialog.showModal();
  try {
    const done = await api.saveBatch(ids, jpeg, ticket, n => {
      if (n === 0) stop.disabled = false;
      status.textContent = tr('{0} / {1} 件を保存しました', n, ids.length);
      bar.value = n;
    });
    if (done !== null) say(done === ids.length ? tr('{0} 件を保存しました', done) : tr('{0} 件を保存して中止しました', done));
  } finally {
    dialog.close();
    dialog.remove();
  }
}

/** 取り消せない操作は 2 回押して実行する */
function confirmButton(label: string, confirm: string, action: () => void) {
  const button = el('button', { className: 'danger', textContent: label });
  let armed = false;
  button.onclick = () => {
    if (armed) return action();
    armed = true;
    button.textContent = confirm;
    setTimeout(() => {
      armed = false;
      button.textContent = label;
    }, 3000);
  };
  return button;
}

const openShot = (shot: Shot) => {
  if (shot.trashed) return;
  if (shot.video) showPlayer(shot, openImported);
  else void run(() => api.openEditor(shot.id));
};
const copy = (id: number) => run(() => api.copy(id), tr('コピーしました'));
const trash = (ids: number[]) => run(() => api.setTrashed(ids, true), tr('{0} 件をごみ箱に入れました', ids.length));

const importImage = (clipboard: boolean) => run(async () => {
  const id = await api.importImage(clipboard);
  if (id !== null) await openImported(id);
});

dropImages(say, async ({ ticket, count, progress }) => {
  const { ids, error } = await api.importDropped(ticket, progress);
  if (ids.length === 0) return say(error ?? tr('画像を読み込めませんでした'));
  if (count === 1) return openImported(ids[0]!);
  view = 'all';
  search.value = query = '';
  selection.only(ids[ids.length - 1]!);
  selection.ids = new Set(ids);
  grid.scrollTop = savedScroll = 0;
  await refresh();
  say(tr('{0} 枚追加しました', ids.length) + (error ? tr('（{0} 件を読み込めませんでした）', count - ids.length) : ''));
});

async function openImported(id: number) {
  view = 'all';
  search.value = query = '';
  selection.only(id);
  await refresh();
  await api.openEditor(id);
}

function select(id: number, extend = false, toggle = false) {
  if (extend) selection.extend(filtered, id);
  else if (toggle) selection.toggle(id);
  else selection.only(id);
  if (selection.current !== null) cards.focus(selection.current, filtered.findIndex(s => s.id === selection.current));
  renderDetail();
}

function render(seek = false, scroll = grid.scrollTop) {
  filtered = filterShots(shots, view, query);
  if (selection.reconcile(filtered)) seek = true;
  title.textContent = tr(VIEWS[view]);
  renderNav();
  renderDetail();
  renderGrid(seek, scroll);
}

async function refresh() {
  if (suspended) return;
  const turn = ++refreshing;
  const before = shots[0]?.id;
  const next = await api.listShots();
  if (turn !== refreshing || suspended) return;
  shots = next;
  // 新しく撮影した画像を選んだ状態にする
  const added = shots[0] && shots[0].id !== before && !shots[0].trashed;
  if (added && selection.ids.size < 2 && (before !== undefined || !selection.current)) selection.only(shots[0]!.id);
  render(false, added && selection.current === shots[0]?.id ? 0 : savedScroll || grid.scrollTop);
  savedScroll = 0;
}

async function refreshStatus() {
  status = await api.status();
  document.body.classList.toggle('mac', status.mac);
  renderCapture();
  renderNotices();
}

search.addEventListener('input', () => {
  query = search.value;
  render(true);
});

addEventListener('keydown', (e) => {
  if (e.isComposing || !menu.hidden || document.querySelector('dialog[open]')) return;
  const command = e.metaKey || e.ctrlKey;
  if (command && e.key === ',') {
    e.preventDefault();
    if (!e.repeat) void run(preferences);
    return;
  }
  if (command && e.key === 'f') {
    e.preventDefault();
    search.select();
    return;
  }
  if (e.target instanceof HTMLInputElement && e.target.type !== 'checkbox') return;
  if (command && (e.key === 'o' || e.key === 'v')) {
    e.preventDefault();
    if (!e.repeat) void importImage(e.key === 'v');
    return;
  }
  const list = filtered;
  const index = list.findIndex((s) => s.id === selection.current);
  const current = list[index];
  if (!current) return;
  const multiple = selection.ids.size > 1;
  if (command && e.key === 'a') {
    selection.all(list);
    cards.focus(current.id, index);
    renderDetail();
  }
  else if (multiple && e.key === 'Escape') select(current.id);
  else if (multiple && command && e.key.toLowerCase() === 's') {
    const jpeg = e.shiftKey || !!aside.querySelector('.batch input:checked');
    if (!e.repeat) void run(() => saveMultiple(list.filter(s => selection.ids.has(s.id)).map(s => s.id), jpeg));
  }
  else if (multiple && command && ['c','t','p'].includes(e.key.toLowerCase())) say(tr('1 件だけ選択してください'));
  else if (command && e.key === 'c') void copy(current.id);
  else if (command && e.shiftKey && e.key.toLowerCase() === 't' && !current.trashed && !current.video) showOcr({ kind: 'shot', id: current.id });
  else if (command && e.key === 'p' && !current.trashed && !current.video) void run(() => api.pin(current.id));
  else if (command && e.key.toLowerCase() === 's') void run(() => api.save(current.id, e.shiftKey), tr('保存しました'));
  else if (e.key === 'Enter' && !(e.target instanceof HTMLButtonElement && !e.target.matches('.card'))) {
    if (!multiple) openShot(current);
  }
  else if ((e.key === 'Backspace' || e.key === 'Delete') && !current.trashed) {
    if (!e.repeat) void trash([...selection.ids]);
  }
  else if (['ArrowRight', 'ArrowLeft', 'ArrowDown', 'ArrowUp', 'Home', 'End'].includes(e.key)) {
    const to = e.key === 'Home' ? 0 : e.key === 'End' ? list.length - 1
      : e.key === 'ArrowRight' ? index + 1 : e.key === 'ArrowLeft' ? index - 1
      : cards.adjacent(index, e.key === 'ArrowDown' ? 1 : -1);
    const next = list[to];
    if (next) select(next.id, e.shiftKey);
  } else return;
  e.preventDefault();
});

void listen('shots-changed', () => run(refresh));
void listen<number>('recording-finished', ({ payload: id }) => {
  view = 'videos';
  search.value = query = '';
  selection.only(id);
  savedScroll = grid.scrollTop = 0;
  void run(refresh);
});
void listen<boolean>('library-visible', ({ payload: visible }) => {
  if (visible === !suspended) return;
  suspended = !visible;
  if (suspended) {
    document.querySelector<HTMLDialogElement>('dialog[open]:not(.writing)')?.close();
    savedScroll = grid.scrollTop;
    cards.clear();
    grid.replaceChildren();
    aside.replaceChildren();
  } else void run(refresh);
});
void listen('status-changed', () => run(async () => {
  await refreshStatus();
  if (!suspended && !shots.length) renderGrid(false, 0);
}));
void listen('update-changed', () => run(refreshUpdate));
void listen('update-requested', () => (postponed = ''));
addEventListener('focus', () => void run(refreshStatus));
renderHeader();
await followLanguage(() => run(async () => {
  setMenu(false);
  renderHeader();
  await refreshStatus();
  if (!suspended) render();
}));
await run(refreshStatus);
await run(refresh);
await run(refreshUpdate);
