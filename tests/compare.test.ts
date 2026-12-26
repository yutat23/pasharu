import assert from 'node:assert/strict';
import test from 'node:test';
import { comparisonIds, comparisonLayout } from '../src/compare-layout.ts';
import type { Shot } from '../src/api.ts';

const shot = (id: number, createdAt = id): Shot => ({
  id, name: '静止画', width: 320, height: 200, editedAt: null, trashed: false, favorite: false, createdAt, video: null,
});

test('静止画が 2 枚のときだけ古い順で比較する。同時刻は登録順を使う', () => {
  assert.deepEqual(comparisonIds([shot(1, 9), shot(2, 8)]), [2, 1]);
  assert.deepEqual(comparisonIds([shot(2, 1), shot(1, 1)]), [1, 2]);
  assert.equal(comparisonIds([shot(1)]), null);
  assert.equal(comparisonIds([shot(1), shot(1)]), null);
  assert.equal(comparisonIds([shot(1), shot(2), shot(3)]), null);
  assert.equal(comparisonIds([shot(1), { ...shot(2), trashed: true }]), null);
  assert.equal(comparisonIds([shot(1), { ...shot(2), video: { durationMs: 150, bytes: 20, fps: 30, audio: 'none' } }]), null);
});

const a = { width: 100, height: 160 };
const b = { width: 201, height: 90 };

test('左右に並べたときは元の寸法を維持し、画像の間に余白を入れる', () => {
  const frame = comparisonLayout('side', a, b, 0.5);
  assert.equal(frame.width, a.width + frame.gap + b.width);
  assert.equal(frame.offset, a.width + frame.gap);
  assert.equal(frame.height, a.height);
  assert.deepEqual([frame.leftEnd, frame.rightStart], [100, 0]);
  assert.deepEqual([frame.copyWidth, frame.copyHeight], [303, 160]);
});

test('境界は画像の外に出さず、違う寸法の画像も同じ画素位置で分割する', () => {
  for (const [ratio, position] of [[-1, 0], [0, 0], [0.5, 101], [1, 201], [2, 201]] as const) {
    const f = comparisonLayout('wipe', a, b, ratio);
    assert.equal(f.width, 201);
    assert.equal(f.height, 160);
    assert.equal(f.split, position);
    assert.equal(f.leftEnd, Math.min(a.width, position));
    assert.equal(f.rightStart, position);
  }
  const frame = comparisonLayout('diff', a, b, 0);
  assert.deepEqual([frame.width, frame.height], [201, 160]);
});

test('大きな比較画像はクリップボード用にだけ縮小する', () => {
  const large = { width: 16384, height: 2000 };
  for (const mode of ['wipe', 'side', 'diff'] as const) {
    const f = comparisonLayout(mode, large, large, 0.5);
    assert.ok(f.copyWidth * f.copyHeight <= 32_000_000);
    assert.ok(f.copyWidth <= 16384 && f.copyHeight <= 16384);
    assert.ok(Math.abs(f.copyHeight - f.height * f.copyWidth / f.width) < 1);
    assert.equal(f.height, 2000);
  }
});
