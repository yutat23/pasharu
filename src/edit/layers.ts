import { tr } from '../i18n.ts';
import { el, icon } from '../dom';
import { editable, isText, layer, numbered, rulerLabel, stepLabel, type Doc, type Item, type ItemType } from './model';

type Action = 'select' | 'extend' | 'lock' | 'hide';

/** 左端を履歴と共有する。閉じている間は長い注釈一覧を組み立てない。 */
export function layerList(recent: HTMLElement, name: (type: ItemType) => string,
  onAction: (id: number, action: Action) => void) {
  const list = el('div', { id: 'layers', hidden: true });
  const images = el('button', { textContent: tr('最近'), onclick: () => show(false) });
  const layers = el('button', { textContent: tr('注釈'), title: tr('注釈の一覧（Q）'), onclick: () => show(true) });
  const tabs = el('div', { className: 'segments tabs' }, images, layers);
  let doc: Doc;
  let selected: ReadonlySet<number>;
  let scroll = 0;
  function show(on: boolean) {
    if (!list.hidden) scroll = list.scrollTop;
    list.hidden = !on;
    recent.hidden = on;
    document.body.classList.toggle('layers', on);
    images.setAttribute('aria-pressed', String(!on));
    layers.setAttribute('aria-pressed', String(on));
    if (!on) list.replaceChildren();
    else if (doc) {
      render();
      list.scrollTop = scroll;
      list.querySelector('[aria-pressed=true]')?.scrollIntoView({ block: 'nearest' });
    }
  }

  function row(item: Item) {
    const { id, type } = item;
    const label = isText(item) ? item.text.trim().split('\n')[0] || name(type)
      : type === 'step' && !item.hidden ? (numbered(item) ? tr('番号 ') : tr('スタンプ ')) + stepLabel(doc, item)
      : type === 'ruler' ? rulerLabel(item)
      : type === 'mosaic' ? { fill: tr('塗り'), pixel: tr('モザイク'), blur: tr('ぼかし') }[item.mode]
      : name(type);
    const glyph = icon(type);
    if ('color' in item && type !== 'picture' && (type !== 'mosaic' || item.mode === 'fill')) glyph.style.color = item.color;
    const select = el('button', {
      id: 'layer-' + id, className: 'pick', disabled: !editable(item),
      title: item.locked ? tr('ロック中') : item.hidden ? tr('非表示') : label,
      onclick: (e) => onAction(id, e.shiftKey ? 'extend' : 'select'),
    }, glyph, el('span', { textContent: label }));
    select.setAttribute('aria-pressed', String(selected.has(id)));
    const button = (action: 'lock' | 'hide', title: string, disabled: boolean) => {
      const symbol = action === 'lock' ? item.locked ? 'lock' : 'unlock' : item.hidden ? 'hidden' : 'eye';
      const b = el('button', {
        id: `${action}-${id}`, title, disabled, onclick: () => onAction(id, action),
      }, icon(symbol));
      b.className = symbol;
      b.setAttribute('aria-label', tr('{0}を{1}', label, title));
      return b;
    };
    const hide = type === 'mosaic' ? el('span', { title: tr('隠し加工は常に表示します') })
      : button('hide', item.hidden ? tr('表示') : tr('非表示'), !!item.locked);
    return el('div', { className: 'layer' }, select, hide, button('lock', item.locked ? tr('ロック解除') : tr('ロック'), !!item.hidden));
  }

  function render() {
    const focus = list.contains(document.activeElement) ? document.activeElement?.id : '';
    const top = list.scrollTop;
    const items = doc.items.slice().reverse().sort((a, b) => layer(b) - layer(a));
    list.replaceChildren(...items.map(row));
    if (!items.length) list.append(el('p', { textContent: tr('文字や図形を描くと、ここに一覧が表示されます。') }));
    list.scrollTop = top;
    if (focus) document.getElementById(focus)?.focus({ preventScroll: true });
  }

  show(false);
  return {
    tabs, list, show, toggle: () => show(!!list.hidden),
    update(next: Doc, ids: ReadonlySet<number>) {
      doc = next;
      selected = ids;
      if (!list.hidden) render();
    },
  };
}
