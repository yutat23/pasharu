import assert from 'node:assert/strict';
import { test } from 'node:test';
import { drawArea, finishArea, limitTime } from '../src/clip-model.ts';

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
