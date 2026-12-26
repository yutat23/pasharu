import type { Shot } from './api';

export type CompareMode = 'side' | 'wipe' | 'diff';
type Size = Pick<Shot, 'width' | 'height'>;

/** 画面とコピーで同じ配置を使う。寸法が異なっても左右を別々の倍率にしない。 */
export function comparisonLayout(mode: CompareMode, a: Size, b: Size, fraction: number) {
  const gap = mode === 'side' ? Math.max(2, Math.round((a.width + b.width) / 180)) : 0;
  const offset = mode === 'side' ? a.width + gap : 0;
  const width = Math.max(a.width, offset + b.width);
  const height = Math.max(a.height, b.height);
  const split = Math.min(width, Math.max(0, Math.round(width * fraction)));
  const scale = Math.min(1, 16384 / width, 16384 / height, Math.sqrt(32_000_000 / (width * height)));
  return {
    width, height, offset, gap, split,
    leftEnd: mode === 'wipe' ? Math.min(split, a.width) : a.width,
    rightStart: mode === 'wipe' ? Math.min(split, b.width) : 0,
    copyWidth: Math.max(1, Math.floor(width * scale)),
    copyHeight: Math.max(1, Math.floor(height * scale)),
  };
}

export function comparisonIds(shots: Shot[]): [number, number] | null {
  const [a, b] = shots;
  if (shots.length !== 2 || !a || !b || a.id === b.id || a.trashed || b.trashed || a.video || b.video) return null;
  const aFirst = a.createdAt === b.createdAt ? a.id < b.id : a.createdAt < b.createdAt;
  return aFirst ? [a.id, b.id] : [b.id, a.id];
}
