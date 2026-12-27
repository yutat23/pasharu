import { tr, type Language, type Message } from './i18n.ts';
import { Channel, convertFileSrc, invoke } from '@tauri-apps/api/core';
import type { Clip } from './clip-model';

export type RecordingAudio = 'none' | 'microphone' | 'system' | 'both';

export const audioLabel: Record<RecordingAudio, Message> = {
  none: '音声なし', microphone: 'マイク', system: 'PCの音', both: 'PCの音＋マイク',
};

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
  video: { durationMs: number; fps: number; bytes: number; audio: RecordingAudio } | null;
}

export interface Font {
  family: string;
  label: string;
}

export interface Preview {
  shot: Shot;
  /** null は「履歴のみ」でコピーしなかったとき */
  copied: boolean | null;
}

export type PhotoOutput = 'copyAndSave' | 'edit' | 'editCopy' | 'historyOnly' | 'copyOnly';
export interface PhotoPreferences {
  output: PhotoOutput;
  quick: boolean;
  preview: boolean;
}

export interface ResidentPreferences {
  background: boolean;
  releaseEarly: boolean;
}

export interface Status {
  language: Language;
  resident: ResidentPreferences;
  canCapture: boolean;
  photo: PhotoPreferences;
  shortcuts: Binding[];
  canRepeat: boolean;
  canRepeatWindow: boolean;
  recording: Recording | null;
  scrolling: boolean;
  mac: boolean;
}

export type CaptureMode = 'region' | 'window' | 'screen' | 'repeat' | 'record' | 'scroll' | 'activeWindow' | 'repeatWindow';
export interface Binding {
  action: CaptureMode | 'library' | 'pause';
  label: string;
  key: string;
  initial: string;
  active: boolean;
}

export function keyLabel(key: string, mac: boolean) {
  if (!mac) return key.replace('PrintScreen', 'PrtSc');
  return key.replace('Ctrl', '⌃').replace('Alt', '⌥').replace('Shift', '⇧').replace('Cmd', '⌘').replaceAll('+', '');
}
export interface Overlay {
  id: number;
  mode: CaptureMode;
  mac: boolean;
  photo: PhotoPreferences;
}

export interface Recording {
  id: number;
  audio: RecordingAudio;
  phase: 'countdown' | 'starting' | 'recording' | 'paused' | 'resuming' | 'saving';
  seconds: number;
  limitSeconds: number | null;
}

export interface RecordingOptions {
  fps: 15 | 30;
  audio: RecordingAudio;
  cursor: boolean;
  highlight: boolean;
  maxHeight: 720 | 1080;
  limitSeconds: number | null;
}

/** セッション内の番号、画面上で見える部分、ウィンドウ全体の寸法。 */
export type WindowTarget = [number, Region, [number, number]];

export type UpdateStatus = {
  /** いま使っているバージョン */
  current: string;
  /** 自動で確認するか */
  auto: boolean;
} & (
  | { phase: 'idle' | 'checking' | 'latest' }
  | { phase: 'available'; version: string }
  | { phase: 'installing'; version: string }
  /** 進み具合は 0〜1。大きさが分からなければ null */
  | { phase: 'downloading'; version: string; progress: number | null }
  | { phase: 'checkFailed'; message: string }
  | { phase: 'installFailed'; version: string; message: string }
);

/** 位置と大きさは、画面全体に対する割合（0〜1） */
export interface Region {
  x: number;
  y: number;
  width: number;
  height: number;
}

export type ScanSource = { kind: 'shot'; id: number } | { kind: 'region'; session: number; index: number; region: Region };
export type OcrSource = ScanSource | { kind: 'draft'; png: Uint8Array };
export type OcrLanguage = 'auto' | 'japanese' | 'english';
export interface OcrLine {
  text: string;
  region: Region;
}

export type ImageInput = Pick<Shot, 'id' | 'editedAt'>;
export type PictureSource = { kind: 'clipboard' | 'file' } | { kind: 'history'; shot: ImageInput }
  | { kind: 'dropped'; ticket: number };
export interface Picture { id: number; width: number; height: number; reduced: boolean }
export type Transform =
  | { kind: 'cut'; rows: boolean; start: number; end: number }
  | { kind: 'left' | 'right' | 'flipX' | 'flipY' }
  | { kind: 'join'; other: ImageInput; vertical: boolean; reverse: boolean; gap: number };

export const api = {
  listShots: (current?: number) => invoke<Shot[]>('list_shots', { current }),
  rename: (id: number, name: string) => invoke<void>('rename_shot', { id, name }),
  setFavorite: (ids: number[], on: boolean) => invoke<void>('set_favorite', { ids, on }),
  setTrashed: (ids: number[], on: boolean) => invoke<void>('set_trashed', { ids, on }),
  deleteForever: (id: number) => invoke<void>('delete_forever', { id }),
  copy: (id: number) => invoke<void>('copy_shot', { id }),
  save: (id: number, jpeg = false) => invoke<boolean>('save_shot', { id, jpeg }),
  saveBatch: (ids: number[], jpeg: boolean, ticket: number, report: (n: number) => void) =>
    invoke<number | null>('save_batch', { ids, jpeg, ticket, progress: new Channel<number>(report) }),
  importImage: (clipboard: boolean) => invoke<number | null>('import_image', { clipboard }),
  importDropped: (ticket: number, report: (n: number) => void) =>
    invoke<{ ids: number[]; error: string | null }>('import_dropped', { ticket, progress: new Channel<number>(report) }),
  addPicture: (source: PictureSource) => invoke<Picture | null>('add_picture', { source }),
  transform: (input: ImageInput, op: Transform) => invoke<number>('transform_image', { input, op }),
  loadEdits: (id: number) => invoke<string | null>('load_edits', { id }),
  saveEdits: (id: number, json: string, png: Uint8Array) => invoke<void>('save_edits', packEdits(id, json, png)),
  clearEdits: (id: number) => invoke<void>('clear_edits', { id }),
  openEditor: (id: number) => invoke<void>('open_editor', { id }),
  playVideo: (id: number) => invoke<void>('play_video', { id }),
  extractFrame: (data: Uint8Array) => invoke<number>('extract_frame', data),
  makeClip: (id: number, edit: Clip, ticket: number, gif: boolean, report: (n: number) => void) =>
    invoke<boolean>('make_clip', { id, edit, ticket, gif, progress: new Channel<number>(report) }),
  cancelExport: (ticket: number) => invoke<void>('cancel_export', { ticket }),
  pin: (id: number) => invoke<void>('pin_shot', { id }),
  pinnedShot: () => invoke<Shot>('pinned_shot'),
  sizePin: (scale: number | null) => invoke<number>('size_pin', { scale }),
  listFonts: () => invoke<Font[]>('list_fonts'),
  editorTarget: () => invoke<number | null>('editor_target'),
  takeDraft: () => invoke<ArrayBuffer>('take_draft'),
  copyRendered: (png: Uint8Array) => invoke<void>('copy_rendered', png),
  comparisonShots: (ids: [number, number]) => invoke<[Shot, Shot]>('comparison_shots', { ids }),
  comparisonDiff: (left: ImageInput, right: ImageInput) => invoke<ArrayBuffer>('comparison_diff', { left, right }),
  editorFlushed: (request: number, saved: boolean, current: number | null) =>
    invoke<void>('editor_flushed', { request, saved, current }),
  updateStatus: () => invoke<UpdateStatus>('update_status'),
  checkUpdate: () => invoke<void>('check_update'),
  installUpdate: () => invoke<void>('install_update'),
  setAutoUpdate: (on: boolean) => invoke<void>('set_auto_update', { on }),
  copyText: (value: string) => invoke<void>('copy_text', { value }),
  readQr: (source: ScanSource) => invoke<string[]>('read_qr', { source }),
  recognizeText: (source: OcrSource, language: OcrLanguage) => source.kind === 'draft'
    ? invoke<OcrLine[]>('recognize_rendered', source.png, { headers: { 'x-ocr-language': language } })
    : invoke<OcrLine[]>('recognize_text', { source, language }),
  startCapture: (mode: CaptureMode = 'region', delay = 0) => invoke<void>('start_capture', { mode, delay }),
  openPreferences: (shortcuts = false) => invoke<void>('open_preferences', { shortcuts }),
  loginStatus: () => invoke<'on' | 'off' | 'approval' | 'notFound'>('login_status'),
  setPreferences: (prefs: PhotoPreferences, keys: string[], resident: ResidentPreferences, launch: boolean | null, language: Language) =>
    invoke<void>('set_preferences', { prefs, keys, resident, launch, language }),
  timerReady: () => invoke<void>('timer_ready'),
  status: () => invoke<Status>('status'),
  requestAccess: () => invoke<void>('request_access'),
  restart: () => invoke<void>('restart'),
  overlaySession: () => invoke<Overlay | null>('overlay_session'),
  windowTargets: (session: number, index: number) => invoke<WindowTarget[]>('window_targets', { session, index }),
  overlayReady: (session: number, index: number) => invoke<void>('overlay_ready', { session, index }),
  finishRegion: (session: number, index: number, region: Region, target: number | null, output: PhotoOutput | null) =>
    invoke<void>('finish_region', { session, index, region, target, output }),
  startScroll: (session: number, index: number, region: Region) =>
    invoke<void>('start_scroll', { session, index, region }),
  scrollControl: (session: number, control: 'ready' | 'add' | 'auto' | 'stopAuto' | 'undo' | 'finish' | 'cancel') =>
    invoke<void>('scroll_control', { session, control }),
  startRecording: (session: number, index: number, region: Region, target: number | null, options: RecordingOptions) =>
    invoke<void>('start_recording', { session, index, region, target, options }),
  recordingControl: (session: number, control: 'ready' | 'pause' | 'resume' | 'stop') =>
    invoke<void>('recording_control', { session, control }),
  cancelRegion: (session: number) => invoke<void>('cancel_region', { session }),
  currentPreview: () => invoke<Preview | null>('current_preview'),
  previewReady: (id: number) => invoke<void>('preview_ready', { id }),
  closePreview: (id: number) => invoke<void>('close_preview', { id }),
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
export const imageUrl = (kind: 'frame' | 'thumb' | 'image' | 'original' | 'video' | 'picture', id: number, version: number | null = null) =>
  `${convertFileSrc('', 'shot')}${kind}/${id}${version ? `?v=${version}` : ''}`;

export function find<T extends Element = HTMLElement>(selector: string, root: ParentNode = document): T {
  const element = root.querySelector<T>(selector);
  if (!element) throw new Error(tr('{0} が見つかりません', selector));
  return element;
}
