import assert from 'node:assert/strict';
import { test } from 'node:test';
import { averageColors, bandHeight } from '../src/edit/mosaic.ts';

test('4K と長いページではマスを分割せず読み込み面積を抑える', () => {
  for (const [w, h, size] of [[3840, 2160, 12], [1600, 16384, 80], [12791, 1255, 4]]) {
    const band = bandHeight(w, h, size);
    assert.ok(band * w <= 1024 * 1024);
    assert.equal(band % size, 0);
    assert.ok(band > 0 && band < h);
  }
  assert.equal(bandHeight(16384, 200, 80), 80);
  assert.equal(bandHeight(120, 15, 80), 15);
});

test('透明な箇所と半端なマスを含む帯の連結は全画素をまとめて平均した結果と一致する', () => {
  for (const [w, h, size] of [[3, 3, 2], [13, 15, 57], [1301, 963, 11], [1290, 910, 10]]) {
    const data = new Uint8ClampedArray(w * h * 4);
    for (let i = 0; i < data.length; i++) data[i] = (i * 37 + (i >>> 5)) % 255;
    const cols = Math.ceil(w / size);
    const expected = new Uint8ClampedArray(cols * Math.ceil(h / size) * 4);
    const sums = new Uint32Array(expected.length);
    for (let y = 0; y < h; y++) for (let x = 0; x < w; x++) {
      const i = 4 * (Math.floor(y / size) * cols + Math.floor(x / size));
      for (let c = 0; c < 3; c++) sums[i + c] += data[4 * (y * w + x) + c];
      sums[i + 3]++;
    }
    for (let i = 0; i < sums.length; i += 4) {
      for (let c = 0; c < 3; c++) expected[i + c] = sums[i + c] / sums[i + 3];
      expected[i + 3] = 255;
    }
    const actual = new Uint8ClampedArray(expected.length);
    const band = bandHeight(w, h, size);
    for (let y = 0; y < h; y += band) {
      const rows = Math.min(band, h - y);
      averageColors(data.subarray(4 * y * w, 4 * (y + rows) * w), w, rows, size,
        actual.subarray(4 * (y / size) * cols));
    }
    assert.deepEqual(actual, expected);
  }
});
