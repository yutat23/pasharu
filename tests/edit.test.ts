import assert from 'node:assert/strict';
import { test } from 'node:test';
import * as m from '../src/edit/model.ts';
import { restyle } from '../src/edit/appearance.ts';
import { redact } from '../src/edit/redact.ts';
import { guideTargets } from '../src/edit/guides.ts';
import { align, enclosed, moveItems, pasteItems, type Alignment } from '../src/edit/arrange.ts';

const measure = (t: m.TextItem) => ({ width: t.text.length * t.size, height: t.size });
const common = { opacity: 100, shadow: false };
const step = (id: number, label: m.StepItem['label'] = 'number'): m.StepItem => ({ id, type: 'step', x: id * 100, y: 50, size: 30, color: '#e5342b', label,
  shape: 'circle', textColor: '#ffffff', border: 16, borderColor: '#ffffff', start: 1, ...common,
});
const shape = (id: number, extra: Partial<m.ShapeItem> = {}): m.ShapeItem => ({
  id, type: 'shape', shape: 'rect', x: 100, y: 100, width: 200, height: 100, color: '#e5342b', lineWidth: 4, line: 'solid', detail: 100, radius: 0,
  fill: false, fillColor: '#ffcc00', fillOpacity: 100, ...common, ...extra,
});
const arrow: m.ArrowItem = { id: 1, type: 'arrow', x1: 0, y1: 0, x2: 100, y2: 0, color: '#e5342b', width: 6, line: 'solid', detail: 100,
  body: 'line', head: 'triangle', tail: 'none', headSize: 100, bend: 0, ...common };
const doc = (...items: m.Item[]): m.Doc => ({ ...m.emptyDoc(), items });
const labels = (d: m.Doc) => d.items.map((i) => m.stepLabel(d, i as m.StepItem));

test('文字の塗りつぶしは余白、切り抜き、縮小を反映し、認識結果を保存しない', () => {
  const full = { x: 0, y: 0, width: 800, height: 500 };
  const base: m.Doc = { ...doc(step(8)), crop: { x: 100, y: 50, width: 360, height: 160 },
    frame: { padding: 20, radius: 12, shadow: 30, color: '#fff', end: '' }, scale: 0.5 };
  const line = { x: 0.25, y: 0.25, width: 0.5, height: 0.1, text: 'テスト' };
  const next = redact(base, full, [line, { x: 0, y: 0, width: 0.01, height: 0.01 }]);
  assert.equal(next.items.length, 2);
  assert.equal(next.items[1]!.id, 9);
  assert.deepEqual(m.boundsOf(next.items[1]!, measure), { x: 176, y: 76, width: 208, height: 28 });
  assert.ok(!JSON.stringify(next).includes('テスト'));
  assert.equal(redact(base, full, [{ ...line, height: NaN }]), base);
});

test('文字から追加した塗りは注釈の手前で選択でき、まとめて一度で取り消せる', () => {
  const full = { x: 0, y: 0, width: 400, height: 200 };
  const base = doc();
  const next = redact(base, full, [
    { x: 0.2, y: 0.2, width: 0.1, height: 0.1 },
    { x: 0.6, y: 0.5, width: 0.4, height: 0.5 },
  ]);
  assert.equal(next.items.length, 2);
  const overlap = doc(...next.items, { ...step(3), x: 100 });
  assert.equal(m.itemAt(overlap, { x: 100, y: 50 }, 0, measure), next.items[0]);
  const h = new m.History(base);
  h.doc = next;
  assert.ok(h.commit(base));
  assert.ok(h.undo());
  assert.equal(h.doc.items.length, 0);
  assert.ok(h.redo());
  assert.equal(h.doc.items.length, 2);
});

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
  const mosaic: m.MosaicItem = { id: 9, type: 'mosaic', x: 0, y: 0, width: 400, height: 400, mode: 'pixel', strength: 12, shape: 'rect', radius: 0, color: '#1d1d1f', ...common };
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
  assert.throws(() => m.parseDoc('{"version":5,"crop":null,"items":[]}'));
  assert.deepEqual(m.parseDoc('{"version":3,"crop":null,"items":[]}'), m.emptyDoc());
  assert.throws(() => m.parseDoc('{"version":3,"items":[]}'));
  assert.deepEqual(m.parseDoc(null), m.emptyDoc());
});
test('細かい設定がなかった版の編集を、同じ見た目で引き継ぐ', () => {
  const old = {
    version: 1,
    crop: null,
    items: [
      { id: 1, type: 'text', x: 0, y: 0, text: 'a', color: '#ffffff', size: 40, outline: true, outlineWidth: 6, outlineColor: '#e5342b', decoration: 'box' },
      { id: 2, type: 'shape', shape: 'rect', x: 0, y: 0, width: 9, height: 9, color: '#0066e6', lineWidth: 4, line: 'solid', fill: true },
      { id: 3, type: 'marker', points: [], color: '#ffcc00', width: 20 },
      { id: 4, type: 'step', x: 0, y: 0, size: 30, color: '#ffcc00', label: 'number' },
      { id: 5, type: 'spot', x: 0, y: 0, width: 9, height: 9, dim: 50 },
    ],
  };
  const { version, items } = m.parseDoc(JSON.stringify(old));
  const [text, shape, marker, step, spot] = items as any[];
  assert.equal(version, 4);
  assert.deepEqual([text.box, text.boxColor, text.outline, text.boxRadius, text.lineHeight, 'decoration' in text], [true, '#e5342b', false, 10, 140, false]);
  assert.deepEqual([shape.radius, shape.fillColor, shape.fillOpacity], [8, '#0066e6', 100]);
  assert.equal(marker.opacity, 45);
  assert.deepEqual([step.textColor, step.shadow, step.start], ['#1d1d1f', true, 1]);
  assert.deepEqual([spot.radius, spot.borderWidth], [12, 0]);
});
test('番号は途中から始められる', () => {
  assert.deepEqual(labels(doc({ ...step(1), start: 5 }, { ...step(2), start: 5 })), ['5', '6']);
});
test('記号を追加・複製しても連番が飛ばず、以前の番号データも使える', () => {
  const d = doc(step(1, 'alphabet'), { ...step(2), stamp: 'check' }, step(3, 'alphabet'), { ...step(4), stamp: 'star' });
  assert.deepEqual(labels(m.parseDoc(JSON.stringify(d))), ['A', '✓', 'B', '★']);
  const copy = pasteItems(d, [d.items[1]!, d.items[2]!], { x: 0, y: 0, width: 800, height: 600 }, 15, measure);
  assert.deepEqual(labels(copy.doc), ['A', '✓', 'B', '★', '✓', 'C']);
  const next = restyle(copy.doc, new Set([1, 4]), 'step', { stamp: 'cross' }, { width: 800, height: 600 });
  assert.deepEqual(labels(next), ['×', '✓', 'A', '×', '✓', 'B']);
});
test('矢印は真ん中のつまみで曲げられ、曲がった線の上で選べる', () => {
  const bent = m.dragGrip(arrow, 'bend', { x: 50, y: 0 }, { x: 50, y: -30 }, false, measure) as m.ArrowItem;
  assert.equal(bent.bend, 30);
  assert.deepEqual(m.arrowMiddle(bent), { x: 50, y: -30 });
  assert.equal(m.hits(bent, { x: 50, y: -30 }, 2, measure), true);
  assert.equal(m.hits(bent, { x: 50, y: 0 }, 2, measure), false);
  assert.equal((m.dragGrip(bent, 'bend', { x: 50, y: -30 }, { x: 50, y: 2 }, false, measure) as m.ArrowItem).bend, 0);
});
test('ルーペは倍率に応じた範囲を拡大し、レンズと元の場所を別々に動かせる', () => {
  const loupe: m.LoupeItem = {
    id: 1, type: 'loupe', sx: 50, sy: 60, x: 300, y: 200, size: 200, aspect: 50, zoom: 400, shape: 'rect', radius: 0,
    smooth: true, color: '#e5342b', borderWidth: 4, frame: true, link: true, ...common,
  };
  assert.deepEqual(m.lensRect(loupe), { x: 200, y: 150, width: 200, height: 100 });
  assert.deepEqual(m.lensSource(loupe), { x: 25, y: 47.5, width: 50, height: 25 });
  const lens = m.translate(loupe, 10, 0) as m.LoupeItem;
  assert.deepEqual([lens.x, lens.sx], [310, 50]);
  const from = m.dragGrip(loupe, 'source', { x: 0, y: 0 }, { x: 5, y: 6 }, false, measure) as m.LoupeItem;
  assert.deepEqual([from.sx, from.sy, from.x], [55, 66, 300]);
  const edge = m.sourceInside({ ...loupe, sx: 3, sy: 199 }, { width: 400, height: 200 });
  assert.deepEqual([edge.sx, edge.sy, edge.x], [25, 187.5, 300]);
  const wide = m.sourceInside(loupe, { width: 40, height: 200 });
  assert.deepEqual([wide.sx, wide.sy], [20, 60]);
});
test('三角とひし形は形に沿って選べる', () => {
  const at = (s: m.ShapeItem['shape'], x: number, y: number, fill: boolean) => m.hits(shape(1, { shape: s, fill }), { x, y }, 1, measure);
  assert.equal(at('triangle', 105, 105, true), false);
  assert.equal(at('triangle', 200, 170, true), true);
  assert.equal(at('triangle', 200, 170, false), false);
  assert.equal(at('diamond', 150, 125, false), true);
});
test('縦横比を固定した切り抜きは、画像からはみ出さない', () => {
  const limit = { x: 300, y: 200 };
  assert.deepEqual(m.withRatio({ x: 100, y: 100, width: 200, height: 10 }, 1, { x: 100, y: 100 }, limit), { x: 100, y: 100, width: 100, height: 100 });
  assert.deepEqual(m.withRatio({ x: 50, y: 50, width: 50, height: 50 }, 2, { x: 100, y: 100 }, limit), { x: 0, y: 50, width: 100, height: 50 });
});

test('従来の版で作成した注釈と切り抜きを引き継ぐ', () => {
  const d = { ...doc(arrow, shape(2)), crop: { x: 2, y: 3, width: 10, height: 20 } };
  assert.deepEqual(m.parseDoc(JSON.stringify({ ...d, version: 2 })), d);
});
test('寸法線は傾きと向きにかかわらず元の距離を表示し、中央のラベルから選択できる', () => {
  const ruler: m.RulerItem = { ...common, type: 'ruler', id: 1, x1: 60, y1: 80, x2: 0, y2: 0, size: 16, color: '#0066e6', width: 2 };
  assert.equal(m.rulerLabel(ruler), '100 px');
  assert.equal(m.hits(ruler, { x: 54, y: 40 }, 0, measure), true);
  assert.equal(m.hits(ruler, { x: 0, y: 80 }, 0, measure), false);
  assert.deepEqual(m.gripsOf(ruler, measure).map((g) => g.grip), ['start', 'end']);
  const moved = m.dragGrip(ruler, 'end', { x: 0, y: 0 }, { x: 60, y: 20 }, false, measure);
  assert.equal(m.rulerLabel(moved as m.RulerItem), '60 px');
  assert.deepEqual(m.parseDoc(JSON.stringify(doc(ruler))), doc(ruler));
});
test('吹き出しの先端は四方を指せて、文字と一緒にも単独でも動かせる', () => {
  const text: m.TextItem = { type: 'bubble', id: 1, x: 100, y: 100, size: 20, text: '録画を開始', box: true, boxPadding: 10,
    tip: { x: 150, y: 200 } } as m.TextItem;
  const box = m.textBox(text, measure);
  assert.deepEqual(box, { x: 90, y: 90, width: 120, height: 40 });
  for (const tip of [{ x: 60, y: 120 }, { x: 140, y: 20 }, { x: 230, y: 100 }, text.tip]) {
    const [a, b, c] = m.bubbleTail(box, tip, text.size);
    assert.ok(a && b && c && b === tip);
    assert.ok((b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x) > 0);
  }
  assert.deepEqual(m.bubbleTail(box, { x: 110, y: 110 }, 20), []);
  assert.equal(m.hits(text, { x: 150, y: 170 }, 0, measure), true);
  const to = { x: 160, y: 220 };
  assert.deepEqual(m.dragGrip(text, 'tip', text.tip, to, false, measure), { ...text, tip: to });
  assert.deepEqual(m.translate(text, 10, 20), { ...text, x: 110, y: 120, tip: to });
});

test('囲んだ注釈だけをまとめて移動し、元に戻せる', () => {
  const original = doc(shape(1), step(2), { ...arrow, id: 3 });
  const ids = new Set(enclosed(original, { x: 90, y: 20, width: 250, height: 230 }, measure));
  assert.deepEqual([...ids], [1, 2]);
  const h = new m.History(original);
  h.doc = moveItems(h.doc, ids, 5, 10);
  assert.ok(h.commit(original));
  assert.deepEqual(h.doc.items, [m.translate(shape(1), 5, 10), m.translate(step(2), 5, 10), original.items[2]]);
  assert.equal(h.undo(), true);
  assert.equal(h.doc, original);
});

test('整列と均等配置では両端の幅を考慮して選択外は動かさない', () => {
  const d = doc(shape(1, { x: 10, width: 10 }), shape(2, { x: 110, width: 30 }), shape(3, { x: 35, width: 20 }), step(4));
  const ids = new Set([1, 2, 3]);
  const positions = (mode: Alignment) => align(d, ids, mode, measure).items.map((i) => m.boundsOf(i, measure).x);
  assert.deepEqual(positions('horizontal'), [10, 110, 55, 385]);
  assert.deepEqual(positions('right'), [130, 110, 120, 385]);
  assert.deepEqual(positions('center'), [70, 60, 65, 385]);
  assert.deepEqual(positions('left'), [10, 10, 10, 385]);
  const vertical = align(doc(step(1), shape(2)), ids, 'middle', measure);
  assert.deepEqual(vertical.items.map((i) => m.boundsOf(i, measure).y), [102.5, 67.5]);
  assert.equal(align(d, new Set([1, 2]), 'vertical', measure), d);
});

test('重ね順の異なる番号をまとめて複製しても採番順を保つ', () => {
  const d = doc(step(1), step(2), step(3));
  const reordered = m.reorder(d, new Set([2, 3]), 'back');
  assert.deepEqual(labels(reordered), ['2', '3', '1']);
  const copy = pasteItems(reordered, reordered.items, { x: 0, y: 0, width: 1000, height: 200 }, 15, measure);
  assert.deepEqual(labels(copy.doc), ['2', '3', '1', '5', '6', '4']);
  assert.deepEqual([...copy.ids], [4, 5, 6]);
});

test('小さい画像への貼り付けで外にはみ出すのを防ぎ、既存の番号に続ける', () => {
  const copy = pasteItems(doc(step(1, 'alphabet')), [step(4), step(5)], { x: 50, y: 0, width: 200, height: 50 }, 15, measure);
  assert.deepEqual(labels(copy.doc), ['A', 'B', 'C']);
  assert.deepEqual(copy.doc.items.slice(1).map((i) => m.boundsOf(i, measure)), [
    { x: 120, y: 20, width: 30, height: 30 }, { x: 220, y: 20, width: 30, height: 30 },
  ]);
});

test('ロックと非表示はクリック、囲み選択、まとめて移動の対象から外れる', () => {
  const d = doc(shape(1, { fill: true }), shape(2, { fill: true, locked: true }), shape(3, { fill: true, hidden: true }));
  assert.equal(m.itemAt(d, { x: 125, y: 130 }, 0, measure)?.id, 1);
  assert.deepEqual(enclosed(d, { x: 0, y: 0, width: 500, height: 500 }, measure), [1]);
  const moved = moveItems(d, new Set([1, 2, 3]), 40, 30);
  assert.deepEqual(moved.items.map((i) => m.boundsOf(i, measure).x), [140, 100, 100]);
  assert.deepEqual(m.parseDoc(JSON.stringify(d)), d);
});

test('塗りは重なるぼかしより手前で、非表示の対象にしない', () => {
  const fill: m.MosaicItem = { id: 9, type: 'mosaic', x: 0, y: 0, width: 400, height: 400, mode: 'fill', strength: 12, shape: 'rect', radius: 0, color: '#1d1d1f', ...common };
  const d = doc(fill, { ...fill, id: 10, mode: 'blur' });
  assert.equal(m.itemAt(d, { x: 125, y: 130 }, 0, measure)?.id, 9);
  assert.equal(m.visible({ ...fill, hidden: true }), true);
});

test('まとめて一段移動しても選択中の順番や番号は変わらず、非表示の番号は詰まる', () => {
  const d = doc(step(1), step(2), step(3), step(4), step(5));
  const ids = new Set([2, 3, 5]);
  const up = m.reorder(d, ids, 'up');
  assert.deepEqual(labels(up), ['1', '4', '2', '3', '5']);
  const down = m.reorder(d, ids, 'down');
  assert.deepEqual(labels(down), ['2', '3', '1', '5', '4']);
  assert.equal(m.stepLabel(doc(step(1), { ...step(2), hidden: true }, step(3)), step(3)), '2');
});

test('同じ種類の色と大きさをまとめて変更しても、手動で決めた文字色は保つ', () => {
  const d = doc(step(1), { ...step(2), textColor: '#123456' }, step(3));
  const next = restyle(d, new Set([1, 2]), 'step', { color: '#ffffff', size: 42 }, { width: 400, height: 300 });
  assert.equal((next.items[0] as m.StepItem).textColor, '#1d1d1f');
  assert.equal((next.items[1] as m.StepItem).textColor, '#123456');
  assert.deepEqual(next.items.map((i) => (i as m.StepItem).size), [42, 42, 30]);
  assert.equal(next.items[2], d.items[2]);
  assert.equal((d.items[0] as m.StepItem).color, '#e5342b');
});

test('異なる種類の一括設定では図形の幅も塗りによる隠し加工も変えない', () => {
  const fill: m.MosaicItem = { id: 3, type: 'mosaic', x: 0, y: 0, width: 100, height: 40, mode: 'fill', strength: 12, shape: 'rect', radius: 0, color: '#1d1d1f', ...common };
  const d = doc(arrow, shape(2), fill);
  const next = restyle(d, new Set([1, 2, 3]), 'arrow', { color: '#ffffff', opacity: 20, width: 3 }, { width: 400, height: 300 });
  assert.deepEqual(next.items.map((i) => i.opacity), [20, 20, 100]);
  assert.equal((next.items[1] as m.ShapeItem).width, 200);
  assert.equal(next.items[2], fill);
});

test('番号の種類をリセットしても選択外の色や大きさは変えない', () => {
  const d = doc(step(1), { ...step(2), size: 80, color: '#222222' });
  const next = restyle(d, new Set([1]), 'step', { label: 'kana', color: '#ffcc00', size: 44 }, { width: 400, height: 300 });
  assert.deepEqual(next.items[1], { ...d.items[1], label: 'kana' });
});

test('位置合わせは複数の外枠から最寄りの印を選び、固定した方向は動かさない', () => {
  const d = doc(step(1), step(2), { ...step(3), x: 302, y: 130, locked: true });
  const snap = guideTargets(d, new Set([1, 2]), { x: 0, y: 0, width: 800, height: 480 }, measure)!;
  assert.deepEqual(snap(252, 0, 4), { dx: 250, dy: 0, guides: { x: 400, y: undefined } });
  assert.equal(snap(100, 0, 4).dx, 102);
  assert.equal(snap(0, 79, 4).dy, 80);
  assert.equal(snap(0, 79, 0.5).dy, 79);
});

test('非表示の注釈に吸い付かず、隠す領域は手で決めた位置に置ける', () => {
  const fill: m.MosaicItem = { id: 9, type: 'mosaic', x: 0, y: 0, width: 50, height: 50, mode: 'fill', strength: 12, shape: 'rect', radius: 0, color: '#1d1d1f', ...common };
  const d = doc(step(1), { ...step(2), hidden: true }, fill);
  const area = { x: 0, y: 0, width: 800, height: 480 };
  assert.equal(guideTargets(d, new Set([9]), area, measure), null);
  assert.equal(guideTargets(d, new Set([1]), area, measure)!(98, 0, 4).dx, 98);
});

const picture = (id: number): m.PictureItem => ({
  id, type: 'picture', asset: 88, naturalWidth: 400, naturalHeight: 200,
  x: 80, y: 40, width: 200, height: 100, color: '#ffffff', borderWidth: 0, radius: 0, keepRatio: true, ...common,
});
test('挿入画像は対角を固定したまま比率を保ち、Shift で自由に変えられる', () => {
  const item = picture(11);
  const at = { x: 80, y: 40 };
  const to = { x: -20, y: 40 };
  assert.equal(m.gripsOf(item, measure).length, 4);
  assert.equal(m.gripsOf({ ...item, keepRatio: false }, measure).length, 8);
  const drag = (free: boolean) => m.boundsOf(m.dragGrip(item, 'nw', at, to, free, measure), measure);
  assert.deepEqual(drag(false), { x: 0, y: 0, width: 280, height: 140 });
  assert.deepEqual(drag(true), { x: -20, y: 40, width: 300, height: 100 });
  const tiny = m.boundsOf(m.dragGrip(item, 'nw', at, { x: 900, y: 900 }, false, measure), measure);
  assert.deepEqual(tiny, { x: 278, y: 139, width: 2, height: 1 });
});

test('挿入画像を手前に動かしても塗りは常に上に残り、元の参照を共有して貼り付けられる', () => {
  const fill: m.MosaicItem = { ...common, type: 'mosaic', id: 2, x: 100, y: 50, width: 20, height: 20,
    shape: 'rect', mode: 'fill', color: '#000000', strength: 12, radius: 0 };
  const before = doc(picture(1), fill, picture(3), step(4));
  const after = m.reorder(before, 1, 'front');
  assert.deepEqual(after.items.map(i => i.id), [3, 2, 1, 4]);
  assert.equal(m.itemAt(after, { x: 106, y: 54 }, 1, measure), fill);
  assert.equal(m.itemAt(after, { x: 152, y: 60 }, 1, measure)?.id, 1);
  const history = new m.History(before);
  history.doc = pasteItems(after, [picture(1)], { x: 0, y: 0, width: 800, height: 480 }, 16, measure).doc;
  assert.ok(history.commit(before));
  assert.ok(history.undo());
  assert.equal(history.doc, before);
  assert.ok(history.redo());
  const copy = m.parseDoc(JSON.stringify(history.doc)).items.at(-1) as m.PictureItem;
  assert.equal(copy.asset, 88);
  assert.equal(copy.id, 5);
});
