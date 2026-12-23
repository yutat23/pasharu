import { convertFileSrc, invoke } from '@tauri-apps/api/core';

export interface Shot {
  id: number;
  name: string;
  createdAt: number;
  width: number;
  height: number;
  favorite: boolean;
  trashed: boolean;
  /** 最後に編集した時刻。編集していなければ null */
  editedAt: number | null;
}

export interface Font {
  family: string;
  label: string;
}

export interface Preview {
  shot: Shot;
  copied: boolean;
}

export interface Status {
  canCapture: boolean;
  failedShortcuts: string[];
  regionShortcut: string;
  mac: boolean;
}

/** 位置と大きさは、画面全体に対する割合（0〜1） */
export interface Region {
  x: number;
  y: number;
  width: number;
  height: number;
}

export const api = {
  listShots: () => invoke<Shot[]>('list_shots'),
  rename: (id: number, name: string) => invoke<void>('rename_shot', { id, name }),
  setFavorite: (id: number, on: boolean) => invoke<void>('set_favorite', { id, on }),
  setTrashed: (id: number, on: boolean) => invoke<void>('set_trashed', { id, on }),
  deleteForever: (id: number) => invoke<void>('delete_forever', { id }),
  copy: (id: number) => invoke<void>('copy_shot', { id }),
  save: (id: number) => invoke<boolean>('save_shot', { id }),
  loadEdits: (id: number) => invoke<string | null>('load_edits', { id }),
  saveEdits: (id: number, json: string, png: Uint8Array) => invoke<void>('save_edits', packEdits(id, json, png)),
  clearEdits: (id: number) => invoke<void>('clear_edits', { id }),
  openEditor: (id: number) => invoke<void>('open_editor', { id }),
  listFonts: () => invoke<Font[]>('list_fonts'),
  editorTarget: () => invoke<number | null>('editor_target'),
  editorFlushed: () => invoke<void>('editor_flushed'),
  copyText: (value: string) => invoke<void>('copy_text', { value }),
  startCapture: () => invoke<void>('start_capture'),
  status: () => invoke<Status>('status'),
  requestAccess: () => invoke<void>('request_access'),
  restart: () => invoke<void>('restart'),
  overlaySession: () => invoke<number | null>('overlay_session'),
  overlayReady: (session: number, index: number) => invoke<void>('overlay_ready', { session, index }),
  finishRegion: (index: number, region: Region) => invoke<void>('finish_region', { index, region }),
  cancelRegion: () => invoke<void>('cancel_region'),
  currentPreview: () => invoke<Preview | null>('current_preview'),
  previewReady: () => invoke<void>('preview_ready'),
  closePreview: () => invoke<void>('close_preview'),
  openLibrary: () => invoke<void>('open_library'),
};

/** 並びは commands.rs の save_edits を参照 */
function packEdits(id: number, json: string, png: Uint8Array): Uint8Array {
  const text = new TextEncoder().encode(json);
  const body = new Uint8Array(12 + text.length + png.length);
  const view = new DataView(body.buffer);
  view.setBigInt64(0, BigInt(id), true);
  view.setUint32(8, text.length, true);
  body.set(text, 12);
  body.set(png, 12 + text.length);
  return body;
}

/**
 * アプリ内の画像の URL。OS によって形式が違うので Tauri に作らせる。
 * `version` に編集時刻を渡すと、編集後に古い画像が残らない
 */
export const imageUrl = (kind: 'frame' | 'thumb' | 'image' | 'original', id: number, version: number | null = null) =>
  `${convertFileSrc('', 'shot')}${kind}/${id}${version ? `?v=${version}` : ''}`;

export function find<T extends Element = HTMLElement>(selector: string, root: ParentNode = document): T {
  const element = root.querySelector<T>(selector);
  if (!element) throw new Error(`${selector} が見つかりません`);
  return element;
}
