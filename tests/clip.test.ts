import assert from 'node:assert/strict';
import { test } from 'node:test';
import { drawArea, finishArea, limitTime, previewTime, retained } from '../src/clip-model.ts';

test('中抜きの試し再生は除外する区間を飛ばし、前後の両方を残す', () => {
  const range = { startMs: 800, endMs: 4310 };
  const parts = retained(range, 5400, true);
  assert.deepEqual(parts, [{ startMs: 0, endMs: 800 }, { startMs: 4310, endMs: 5400 }]);
  assert.deepEqual([799, 800, 4309, 4310, 5399, 5400].map(ms => previewTime(parts, ms)),
    [799, 4310, 4310, 4310, 5399, null]);
  assert.deepEqual(retained(range, 5400, false), [range]);
  assert.equal(previewTime([range], 4), 800);
  assert.equal(previewTime([range], 4310), null);
  assert.deepEqual(retained({ startMs: 0, endMs: 20 }, 20, true), []);
  assert.deepEqual(retained({ startMs: 10, endMs: 200 }, 200, true), [{ startMs: 0, endMs: 10 }]);
});

test('動画の区間は開始と終了を逆転させず元の長さの内側に収める', () => {
  const r = { startMs: 280, endMs: 1320 };
  assert.equal(limitTime(r, 'startMs', -10, 1800).startMs, 0);
  assert.equal(limitTime(r, 'startMs', 1467, 1800).startMs, 1220);
  assert.equal(limitTime(r, 'endMs', 50, 1800).endMs, 380);
  assert.equal(limitTime(r, 'endMs', 1830, 1800).endMs, 1800);
  assert.equal(limitTime(r, 'startMs', NaN, 1800), r);
  assert.deepEqual(limitTime({ startMs: 0, endMs: 32 }, 'endMs', 6, 32), { startMs: 0, endMs: 32 });
});
test('切り抜きは内側の偶数幅に、塗りは選んだ領域全体を覆うようにする', () => {
  const rect = { x: 7.8, y: 18.2, width: 136.6, height: 116.5 };
  assert.deepEqual(finishArea(rect, 'crop'), { x: 8, y: 19, width: 136, height: 114 });
  assert.deepEqual(finishArea(rect, 'mask'), { x: 7, y: 18, width: 138, height: 117 });
  assert.equal(finishArea({ ...rect, width: 64 }, 'crop'), null);
  assert.equal(finishArea({ ...rect, height: 0 }, 'mask'), null);
});
test('動画の端付近でも移動・逆方向のドラッグ・つまみの反転を画面内に保つ', () => {
  const size = { x: 320, y: 180 };
  const rect = drawArea(size, { x: 64, y: 70 }, { x: -30, y: -15 });
  assert.deepEqual(rect, { x: 0, y: 0, width: 64, height: 70 });
  const from = { x: 12, y: 40 };
  assert.deepEqual(drawArea(size, from, { x: 342, y: 245 }, { rect, grip: 'move' }), { ...rect, x: 256, y: 110 });
  assert.deepEqual(drawArea(size, from, { x: 112, y: 180 }, { rect, grip: 'nw' }), { x: 64, y: 70, width: 36, height: 70 });
});
