import assert from 'node:assert/strict';
import { test } from 'node:test';
import { adjacent, firstRow, timeline } from '../src/timeline.ts';

test('履歴は日付が変わると改行し、最後の段は空いていても同じ幅で並べる', () => {
  const { columns, rows, height } = timeline([['今日', { length: 4 }], ['昨日', { length: 3 }]], 590);
  assert.equal(columns, 3);
  assert.deepEqual(rows.map((r) => [r.title, r.start, r.end]), [['今日', 0, 3], ['', 3, 4], ['昨日', 4, 7]]);
  assert.equal(height, rows.at(-1)?.bottom);
  assert.equal(adjacent(rows, 2, 1), 3);
  assert.equal(adjacent(rows, 5, -1), 3);
  assert.equal(adjacent(rows, 6, 1), 6);
});

test('スクロールの境界と末尾で同じ行を重複させずに探せる', () => {
  const { rows, height } = timeline([['今日', { length: 10000 }]], 590);
  assert.equal(firstRow(rows, 0, 'bottom'), 0);
  assert.equal(firstRow(rows, rows[0]!.bottom, 'bottom'), 1);
  assert.equal(firstRow(rows, 2, 'end'), 0);
  assert.equal(firstRow(rows, 3, 'end'), 1);
  assert.equal(firstRow(rows, 9999, 'end'), rows.length - 1);
  assert.equal(firstRow(rows, height, 'bottom'), rows.length);
  assert.equal(firstRow([], 0, 'bottom'), 0);
});

test('狭い表示でも 1 列確保し、列と列の余白を含めて幅を計算する', () => {
  for (const [width, count] of [[0, 1], [370, 1], [374, 2], [571, 2], [572, 3]]) {
    assert.equal(timeline([['昨日', { length: 23 }]], width!).columns, count);
  }
});
