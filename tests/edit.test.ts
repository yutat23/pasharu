import assert from 'node:assert/strict';
import { test } from 'node:test';
import * as m from '../src/edit/model.ts';

const measure = (t: m.TextItem) => ({ width: t.text.length * t.size, height: t.size });
const step = (id: number, label: m.StepItem['label'] = 'number'): m.StepItem => ({ id, type: 'step', x: id * 100, y: 50, size: 30, color: '#e5342b', label });
const shape = (id: number, extra: Partial<m.ShapeItem> = {}): m.ShapeItem => ({
  id, type: 'shape', shape: 'rect', x: 100, y: 100, width: 200, height: 100, color: '#e5342b', lineWidth: 4, line: 'solid', fill: false, ...extra,
});
const arrow: m.ArrowItem = { id: 1, type: 'arrow', x1: 0, y1: 0, x2: 100, y2: 0, color: '#e5342b', width: 6, line: 'solid' };
const doc = (...items: m.Item[]): m.Doc => ({ ...m.emptyDoc(), items });
const labels = (d: m.Doc) => d.items.map((i) => m.stepLabel(d, i as m.StepItem));

test('番号は途中を消すと詰まり、重ね順を変えても入れ替わらない', () => {
  const d = doc(step(1), step(2), step(3));
  assert.deepEqual(labels(d), ['1', '2', '3']);
  assert.deepEqual(labels(m.removeItem(d, 2)), ['1', '2']);
  assert.deepEqual(labels(m.reorder(d, 1, 'front')), ['2', '3', '1']);
});
test('英字は Z の次が AA、カナは五十音順になる', () => {
  const many = (label: m.StepItem['label']) => labels(doc(...Array.from({ length: 28 }, (_, i) => step(i + 1, label))));
  assert.deepEqual(many('alphabet').slice(24), ['Y', 'Z', 'AA', 'AB']);
  assert.deepEqual(many('kana').slice(0, 6), ['ア', 'イ', 'ウ', 'エ', 'オ', 'カ']);
});
test('塗りつぶさない図形は、線の上でだけ選べる', () => {
  const at = (x: number, y: number, extra = {}) => m.hits(shape(1, extra), { x, y }, 3, measure);
  assert.equal(at(100, 150), true);
  assert.equal(at(200, 150), false);
  assert.equal(at(200, 150, { fill: true }), true);
  assert.equal(at(102, 102, { shape: 'ellipse' }), false);
  assert.equal(at(100, 150, { shape: 'ellipse' }), true);
  assert.equal(at(200, 150, { shape: 'ellipse' }), false);
});
test('重なっているときは手前を選び、モザイクは最後にする', () => {
  const mosaic: m.MosaicItem = { id: 9, type: 'mosaic', x: 0, y: 0, width: 400, height: 400, mode: 'pixel', strength: 12 };
  const d = doc(shape(1, { fill: true }), shape(2, { fill: true }), mosaic);
  assert.equal(m.itemAt(d, { x: 150, y: 150 }, 0, measure)?.id, 2);
  assert.equal(m.itemAt(d, { x: 10, y: 10 }, 0, measure)?.id, 9);
  assert.equal(m.itemAt(d, { x: 900, y: 10 }, 0, measure), null);
});
test('矢印は線の近くで選べ、端を動かせる', () => {
  assert.equal(m.hits(arrow, { x: 50, y: 5 }, 3, measure), true);
  assert.equal(m.hits(arrow, { x: 50, y: 20 }, 3, measure), false);
  const moved = m.dragGrip(arrow, 'end', { x: 100, y: 0 }, { x: 80, y: 78 }, true, measure) as m.ArrowItem;
  assert.ok(Math.abs(moved.x2 - moved.y2) < 1e-6);
});
test('図形は画像の外へはみ出しても大きさを変えられる', () => {
  const r = m.dragGrip(shape(1), 'nw', { x: 100, y: 100 }, { x: -50, y: 90 }, false, measure) as m.ShapeItem;
  assert.deepEqual([r.x, r.y, r.width, r.height], [-50, 90, 350, 110]);
});
test('切り抜きは整数にそろえ、全体なら解除する', () => {
  const size = { x: 300, y: 200 };
  assert.deepEqual(m.normalizeCrop({ x: -5, y: 10.4, width: 100.2, height: 500 }, size), { x: 0, y: 10, width: 95, height: 190 });
  assert.equal(m.normalizeCrop({ x: 0, y: 0, width: 300, height: 200 }, size), null);
});
test('元に戻す、やり直す', () => {
  const h = new m.History(m.emptyDoc());
  const change = (d: m.Doc) => {
    const before = h.doc;
    h.doc = d;
    return h.commit(before);
  };
  assert.equal(change({ ...h.doc }), false);
  change(doc(step(1)));
  change(doc(step(1), step(2)));
  assert.equal(h.undo() && h.doc.items.length, 1);
  assert.equal(h.redo() && h.doc.items.length, 2);
  h.undo();
  change(doc(arrow));
  assert.equal(h.canRedo, false);
});
test('新しい版の編集内容は開かない', () => {
  assert.throws(() => m.parseDoc('{"version":2,"items":[]}'));
  assert.deepEqual(m.parseDoc(null), m.emptyDoc());
});
