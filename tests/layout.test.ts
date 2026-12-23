import assert from 'node:assert/strict';
import { test } from 'node:test';
import { layout } from '../src/edit/layout.ts';
import { emptyDoc, isEmpty, parseDoc, History } from '../src/edit/model.ts';

const full = { x: 0, y: 0, width: 1024, height: 768 };
const frame = { color: '#123456', end: '#fefefe', padding: 31, radius: 7, shadow: 35 };

test('仕上がりサイズは切り抜き、余白、出力倍率の順に計算する', () => {
  const crop = { x: 21, y: 48, width: 401, height: 302 };
  const d = { ...emptyDoc(), frame, crop, scale: 0.5 };
  const out = layout(d, full);
  assert.deepEqual(out.outer, { x: -10, y: 17, width: 463, height: 364 });
  assert.deepEqual([out.width, out.height], [232, 182]);
  assert.deepEqual(out.content, crop);
  assert.deepEqual(parseDoc(JSON.stringify(d)), d);
});

test('背景だけ、サイズだけでも編集として記録し、元に戻せる', () => {
  const before = emptyDoc();
  assert.ok(isEmpty(before));
  assert.ok(!isEmpty({ ...before, frame }));
  assert.ok(!isEmpty({ ...before, scale: 0.75 }));
  const h = new History(before);
  h.doc = { ...before, frame, scale: 2 };
  assert.ok(h.commit(before) && h.undo());
  assert.deepEqual(layout(h.doc, full).outer, full);
  assert.ok(h.redo());
  assert.equal(layout(h.doc, full).width, 2172);
});

test('切り抜きを解除しても拡大しすぎず、細い範囲でも 1 ピクセルは残す', () => {
  const d = { ...emptyDoc(), scale: 4 };
  const large = layout(d, { ...full, width: 5120, height: 2880 });
  assert.ok(large.width * large.height <= 32_010_000);
  const thin = layout({ ...d, scale: 0.01 }, { ...full, width: 1, height: 11 });
  assert.deepEqual([thin.width, thin.height], [1, 1]);
  assert.equal(layout(emptyDoc(), { ...full, width: 8192, height: 8192 }).width, 8192);
});
