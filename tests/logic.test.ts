import assert from 'node:assert/strict';
import { test } from 'node:test';
import { between, isUsable, move, placeRegion, recordingSize, rescaleRect, resize } from '../src/selection.ts';
import { dayLabel, durationLabel, filterShots, groupByDay, ShotSelection } from '../src/shots.ts';

const screen = { x: 1000, y: 800 };
const rect = { x: 100, y: 100, width: 200, height: 100 };

test('録画の表示寸法は内側にそろえ、縦画面でも縦横比を保って縮小する', () => {
  const full = { x: 0, y: 0, width: 1, height: 1 };
  const area = { x: 0.1001, y: 0.1234, width: 0.3, height: 0.4 };
  const display = { x: 3840, y: 2160 };
  assert.deepEqual(recordingSize(area, display), { x: 1150, y: 862 });
  assert.deepEqual(recordingSize(full, display), { x: 1920, y: 1080 });
  assert.deepEqual(recordingSize(full, { x: 1440, y: 2560 }), { x: 1080, y: 1920 });
  assert.deepEqual(recordingSize(full, { x: 991, y: 555 }), { x: 990, y: 554 });
  assert.deepEqual(recordingSize(full, display, 720), { x: 1280, y: 720 });
  assert.deepEqual(recordingSize(full, { x: 1440, y: 2560 }, 720), { x: 720, y: 1280 });
  assert.deepEqual(recordingSize(full, { x: 800, y: 560 }, 720), { x: 800, y: 560 });
});

test('どの向きにドラッグしても同じ範囲になる', () => {
  assert.deepEqual(between({ x: 300, y: 200 }, { x: 100, y: 100 }, screen), rect);
});
test('範囲は画面の外に出ない', () => {
  assert.deepEqual(between({ x: 900, y: 700 }, { x: 1200, y: 900 }, screen), { x: 900, y: 700, width: 100, height: 100 });
  assert.deepEqual(move(rect, -500, 5000, screen), { x: 0, y: 700, width: 200, height: 100 });
});
test('つまみは反対側を越えると入れ替わる', () => {
  assert.deepEqual(resize(rect, 'e', -300, 50, screen), { x: 0, y: 100, width: 100, height: 100 });
  assert.deepEqual(resize(rect, 'nw', 10, 20, screen), { x: 110, y: 120, width: 190, height: 80 });
});
test('クリックだけでは撮影できない', () => {
  assert.equal(isUsable(null), false);
  assert.equal(isUsable({ ...rect, width: 1 }), false);
});

const now = new Date(2026, 0, 1, 9);
const shot = (id: number, date: Date, extra = {}) => ({
  id, name: `画像 ${id}`, createdAt: date.getTime(), width: 1, height: 1, favorite: false, trashed: false, editedAt: null, video: null, ...extra,
});
test('履歴選択は表示順に伸縮し、絞り込みで見えなくなった項目を操作しない', () => {
  const list = [5, 2, 8, 3, 4].map(id => shot(id, now));
  const choice = new ShotSelection();
  choice.reconcile(list);
  assert.equal(choice.current, 5);
  choice.only(3);
  choice.extend(list, 5);
  assert.deepEqual([...choice.ids], [5, 2, 8, 3]);
  choice.extend(list, 8);
  assert.deepEqual([...choice.ids], [8, 3]);
  choice.toggle(4);
  choice.toggle(8);
  assert.deepEqual([...choice.ids], [3, 4]);
  assert.ok(choice.reconcile(list.slice(0, 4)));
  assert.equal(choice.current, 3);
  choice.toggle(3);
  assert.deepEqual([...choice.ids], [3]);
  choice.all(list);
  choice.reconcile(list.slice(1,3));
  assert.deepEqual([...choice.ids], [2, 8]);
  choice.extend(list.slice(1, 3), 8);
  assert.deepEqual([...choice.ids], [2, 8]);
  choice.reconcile([]);
  assert.equal(choice.current, null);
  assert.equal(choice.ids.size, 0);
});
test('録画の絞り込みと経過時間の表示', () => {
  const video = { durationMs: 3602000, fps: 30, bytes: 2345, audio: 'none' as const };
  const list = [shot(1, now), shot(2, now, { video, trashed: true }), shot(3, now, { video })];
  assert.deepEqual(filterShots(list, 'videos', '').map((s) => s.id), [3]);
  assert.deepEqual(filterShots(list, 'videos', '別名'), []);
  assert.equal(durationLabel(0), '00:00');
  assert.equal(durationLabel(59.999), '00:59');
  assert.equal(durationLabel(60), '01:00');
  assert.equal(durationLabel(3602), '1:00:02');
});
test('年をまたいでも昨日を判定できる', () => {
  assert.equal(dayLabel(new Date(2026, 0, 1, 0, 0).getTime(), now), '今日');
  assert.equal(dayLabel(new Date(2025, 11, 31, 23, 59).getTime(), now), '昨日');
  assert.equal(dayLabel(new Date(2025, 11, 30).getTime(), now), '2025年12月30日');
});
test('ごみ箱の画像はほかの一覧に出ない', () => {
  const list = [shot(1, now), shot(2, now, { favorite: true, trashed: true }), shot(3, now, { favorite: true })];
  const ids = (v: 'all' | 'favorite' | 'trash', q = '') => filterShots(list, v, q).map((s) => s.id);
  assert.deepEqual(ids('all'), [1, 3]);
  assert.deepEqual(ids('favorite'), [3]);
  assert.deepEqual(ids('trash'), [2]);
  assert.deepEqual(ids('all', '画像 ３'), [3]);
  assert.equal(groupByDay(list, now).length, 1);
});

test('任意の解像度や表示倍率で四辺を元の画素位置に戻せる', () => {
  const rect = { x: 213, y: 91, width: 829, height: 455 };
  for (const screen of [{ x: 1504, y: 846 }, { x: 1920, y: 1080 }, { x: 1024, y: 700 }]) {
    const source = { x: 2560, y: 1600 };
    const css = rescaleRect(rect, source, screen);
    assert.deepEqual(rescaleRect(css, screen, source, true), rect);
  }
});
test('画面の端でも指定した大きさで収め、中央にも配置できる', () => {
  const display = { x: 1920, y: 1080 };
  assert.deepEqual(placeRegion(1280, 720, display), { x: 320, y: 180, width: 1280, height: 720 });
  assert.deepEqual(placeRegion(1280, 720, display, { x: 1420, y: 500 }), { x: 640, y: 360, width: 1280, height: 720 });
});
