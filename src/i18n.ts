import { listen } from '@tauri-apps/api/event';
import { invoke } from '@tauri-apps/api/core';
import { english } from './english.ts';

export type Locale = 'ja' | 'en';
export type Language = 'system' | Locale;
export type Message = keyof typeof english;

/** 変数の値はそのまま埋め込む。画像名や OCR の結果を翻訳しない。 */
export function translate(language: Locale, message: Message, ...values: unknown[]): string {
  const template = language === 'en' ? english[message] : message;
  if (!values.length) return template;
  return template.replace(/\{(\d+)\}/g, (_, index) => String(values[Number(index)]));
}

async function initialLanguage(): Promise<Locale> {
  if (typeof window === 'undefined') return 'ja';
  if ('__TAURI_INTERNALS__' in window) return invoke<Locale>('ui_language');
  return navigator.language.toLowerCase().startsWith('ja') ? 'ja' : 'en';
}

export let locale = await initialLanguage();
export const tr = (message: Message, ...values: unknown[]) => translate(locale, message, ...values);

// HTML に直接書いた初期表示だけを記録する。画像名や編集中の文字には触れない。
const markup: (() => void)[] = [];
function messageKey(value: string | null): value is Message {
  return value !== null && Object.hasOwn(english, value);
}
if (typeof document !== 'undefined') {
  const walker = document.createTreeWalker(document, NodeFilter.SHOW_TEXT);
  for (let node = walker.nextNode(); node; node = walker.nextNode()) {
    const text = node;
    const key = text.textContent;
    if (messageKey(key)) markup.push(() => { text.textContent = tr(key); });
  }
  for (const attr of ['aria-label', 'title', 'placeholder', 'alt']) {
    for (const el of document.querySelectorAll('[' + attr + ']')) {
      const key = el.getAttribute(attr);
      if (messageKey(key)) markup.push(() => el.setAttribute(attr, tr(key)));
    }
  }
  apply(locale);
}

function apply(next: Locale) {
  locale = next;
  document.documentElement.lang = next;
  for (const render of markup) render();
}

/** 使い回す画面だけが購読する。撮影や編集中の画面を再読み込みしない。 */
export function followLanguage(render: () => void) {
  return listen<Locale>('language-changed', ({ payload }) => {
    if (locale === payload) return;
    apply(payload);
    render();
  });
}
