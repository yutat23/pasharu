import { tr } from '../i18n.ts';
import { imageUrl, type PictureSource, type Shot } from '../api';
import { el, icon } from '../dom';
import type { Item, PictureItem } from './model';
import type { Source } from './render';
import './picture.css';

/** 同じ素材は取り消し、複製、再描画で共有する。未読込の状態では編集も書き出しも始めない。 */
export async function loadPictures(target: Source, items: Item[]) {
  const missing = new Map<number, PictureItem>();
  for (const item of items) {
    if (item.type === 'picture' && !target.pictures.has(item.asset)) missing.set(item.asset, item);
  }
  if (!missing.size) return;
  let pixels = 0;
  for (const image of target.pictures.values()) pixels += image.naturalWidth * image.naturalHeight;
  for (const item of missing.values()) pixels += item.naturalWidth * item.naturalHeight;
  if (pixels > 24_000_000) throw new Error(tr('重ねる画像が大きすぎます。不要な画像を外し、開き直してから追加してください'));
  const loaded = new Map<number, HTMLImageElement>();
  for (const [id, item] of missing) {
    const image = new Image();
    image.crossOrigin = 'anonymous';
    image.src = imageUrl('picture', id);
    try {
      await image.decode();
    } catch {
      throw new Error(tr('重ねた画像を読み込めませんでした'));
    }
    if (image.naturalWidth !== item.naturalWidth || image.naturalHeight !== item.naturalHeight) {
      throw new Error(tr('重ねた画像のサイズが変わっています'));
    }
    loaded.set(id, image);
  }
  for (const [id, image] of loaded) target.pictures.set(id, image);
}

export function choosePicture(current: number, shots: Shot[], insert: (from: PictureSource) => Promise<boolean>) {
  if (document.querySelector('dialog[open]')) return;
  const dialog = el('dialog', { id: 'pictures' });
  const message = el('span', { role: 'status' });
  const cancel = el('button', { textContent: tr('キャンセル'), onclick: () => dialog.close() });
  let busy = false;
  async function pick(from: PictureSource) {
    if (busy) return;
    busy = true;
    for (const b of dialog.querySelectorAll('button')) b.disabled = true;
    message.textContent = tr('画像を読み込んでいます…');
    try {
      if (await insert(from)) dialog.close();
      message.textContent = '';
    } catch (e) {
      message.textContent = e instanceof Error ? e.message : String(e);
    } finally {
      busy = false;
      for (const b of dialog.querySelectorAll('button')) b.disabled = false;
    }
  }
  dialog.setAttribute('aria-label', tr('画像を重ねる'));
  dialog.append(
    el('h2', { textContent: tr('画像を重ねる') }),
    el('div', { className: 'actions' },
      el('button', { id: 'picture-file', onclick: () => pick({ kind: 'file' }) }, icon('open'), tr('PNG・JPEG を開く')),
      el('button', { id: 'picture-paste', onclick: () => pick({ kind: 'clipboard' }) }, icon('paste'), tr('クリップボードから'))),
  );
  const others = shots.filter((s) => s.id !== current && !s.trashed && !s.video);
  if (others.length) {
    const list = el('div', { className: 'images' });
    for (const { id, name, editedAt } of others) {
      const button = el('button', { title: name, onclick: () => pick({ kind: 'history', shot: { id, editedAt } }) },
        el('img', { src: imageUrl('thumb', id, editedAt), alt: '', draggable: false }),
        el('span', { textContent: name }));
      button.dataset.shot = String(id);
      list.append(button);
    }
    dialog.append(el('h3', { textContent: tr('最近の画像から選ぶ') }), list);
  }
  dialog.append(el('p', { textContent: tr('追加した画像は後から移動・拡大できます。元の画像を編集しても、ここでの見た目は変わりません。') }),
    el('div', { className: 'row' }, message, cancel));
  dialog.oncancel = (e) => { if (busy) e.preventDefault(); };
  dialog.onclose = () => dialog.remove();
  document.body.append(dialog);
  dialog.showModal();
}
