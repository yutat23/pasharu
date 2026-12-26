import assert from 'node:assert/strict';
import { readdirSync, readFileSync } from 'node:fs';
import { test } from 'node:test';
import { english } from '../src/english.ts';
import { translate } from '../src/i18n.ts';

test('日英で引数を入れ替えても、画像名や抽出した文字列を解釈しない', () => {
  const name = 'コピーのみ {0} $&';
  assert.equal(translate('ja', '{0} をコピーしました', name), name + ' をコピーしました');
  assert.equal(translate('en', '{0} をコピーしました', name), 'Copied ' + name);
  assert.equal(translate('en', '{0}を{1}', name, 'Copy'), 'Copy ' + name);
});

test('翻訳は日本語の原文と同じ引数を過不足なく使う', () => {
  const slots = (value: string) => (value.match(/\{\d+\}/g) ?? []).sort();
  for (const [key, value] of Object.entries(english)) {
    assert.ok(value.trim(), key);
    assert.deepEqual(slots(value), slots(key), key);
  }
});

test('静的な画面の見出し、ボタン名、読み上げ用のラベルに英語を用意する', () => {
  const root = new URL('../', import.meta.url);
  for (const file of readdirSync(root).filter((name) => name.endsWith('.html'))) {
    const html = readFileSync(new URL(file, root), 'utf8');
    for (const [, attribute, text] of html.matchAll(/(?:title|aria-label|placeholder|alt)="([^"]+)"|>([^<>]+)</g)) {
      const value = attribute ?? text;
      if (/[ぁ-んァ-ヶ一-龠]/.test(value)) assert.ok(Object.hasOwn(english, value), file + ' ' + value);
    }
  }
});
