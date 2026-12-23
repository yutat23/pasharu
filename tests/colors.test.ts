import assert from 'node:assert/strict';
import { test } from 'node:test';
import { backgroundColor, borders, normalizeColor } from '../src/edit/colors.ts';

test('3 桁と 6 桁のカラーコードを受け付け、透明色や無効な入力は拒否する', () => {
  assert.equal(normalizeColor(' #A09 '), '#aa0099');
  assert.equal(normalizeColor('9455B2'), '#9455b2');
  assert.equal(normalizeColor('#00000F'), '#00000f');
  for (const value of ['', '#fff0', 'red', 'fff;', '#xyz', '##fff', '11223300']) {
    assert.equal(normalizeColor(value), null);
  }
});

test('背景の判定には囲った内側や切り抜きの外側を使わない', () => {
  const crop = { x: 7, y: 8, width: 120, height: 60 };
  assert.deepEqual(borders(crop, crop), []);
  assert.deepEqual(borders({ x: 6, y: 52, width: 10, height: 38 }, crop), [
    { x: 7, y: 51, width: 9, height: 1 },
    { x: 16, y: 52, width: 1, height: 16 },
  ]);
  assert.deepEqual(borders({ x: 500, y: 32, width: 30, height: 18 }, crop), []);
  assert.deepEqual(borders({ x: 16.3, y: 10.5, width: 4, height: 3 }, crop), [
    { x: 16, y: 9, width: 5, height: 1 }, { x: 16, y: 14, width: 5, height: 1 },
    { x: 15, y: 10, width: 1, height: 4 }, { x: 21, y: 10, width: 1, height: 4 },
  ]);
});

test('周囲の単色部分だけを使い、透明な画素や色が散らばった背景からは推測しない', () => {
  const line = new Uint8ClampedArray([10, 123, 0, 255, 11, 22, 33, 255, 10, 123, 0, 255]);
  assert.equal(backgroundColor([line, new Uint8ClampedArray(200)]), '#0a7b00');
  assert.equal(backgroundColor([new Uint8ClampedArray(200)]), null);
  const varied = new Uint8ClampedArray([1, 1, 1, 255, 2, 2, 2, 255, 3, 3, 3, 255, 4, 4, 4, 255]);
  assert.equal(backgroundColor([varied]), null);
});
