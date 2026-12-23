/** 履歴の絞り込みと日付ごとのまとめ */
import type { Shot } from './api';

export type View = 'all' | 'favorite' | 'edited' | 'videos' | 'trash';

export function filterShots(shots: Shot[], view: View, query: string): Shot[] {
  const words = query.normalize('NFKC').toLowerCase().split(/\s+/).filter(Boolean);
  return shots.filter((s) => {
    if (s.trashed !== (view === 'trash')) return false;
    if (view === 'favorite' && !s.favorite) return false;
    if (view === 'edited' && !s.editedAt) return false;
    if (view === 'videos' && !s.video) return false;
    const name = s.name.normalize('NFKC').toLowerCase();
    return words.every((w) => name.includes(w));
  });
}

export function durationLabel(seconds: number): string {
  const unit = (v: number) => String(Math.floor(v) % 60).padStart(2, '0');
  const hours = Math.floor(seconds / 3600);
  return (hours ? `${hours}:` : '') + unit(seconds / 60) + ':' + unit(seconds);
}

export function dayLabel(time: number, now: Date): string {
  const day = new Date(time);
  const daysAgo = (n: number) => new Date(now.getFullYear(), now.getMonth(), now.getDate() - n).toDateString();
  if (day.toDateString() === daysAgo(0)) return '今日';
  if (day.toDateString() === daysAgo(1)) return '昨日';
  const label = `${day.getMonth() + 1}月${day.getDate()}日`;
  return day.getFullYear() === now.getFullYear() ? label : `${day.getFullYear()}年${label}`;
}

export function groupByDay(shots: Shot[], now: Date): [string, Shot[]][] {
  const groups = new Map<string, Shot[]>();
  for (const shot of shots) {
    const label = dayLabel(shot.createdAt, now);
    const group = groups.get(label);
    if (group) group.push(shot);
    else groups.set(label, [shot]);
  }
  return [...groups];
}

export function timeLabel(time: number): string {
  const d = new Date(time);
  return `${d.getHours()}:${String(d.getMinutes()).padStart(2, '0')}`;
}
