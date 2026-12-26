import { locale, tr } from './i18n.ts';
/** 履歴の絞り込みと日付ごとのまとめ */
import type { Shot } from './api';

export type View = 'all' | 'favorite' | 'edited' | 'videos' | 'trash';

/** 一覧のフォーカスと Shift の起点を分けて、キーボードでも範囲を伸縮できるようにする。 */
export class ShotSelection {
  ids = new Set<number>();
  current: number | null = null;
  private anchor: number | null = null;

  only(id: number | null) {
    this.current = this.anchor = id;
    this.ids = new Set(id === null ? [] : [id]);
  }

  toggle(id: number) {
    if (this.ids.has(id)) {
      if (this.ids.size === 1) return;
      this.ids.delete(id);
      if (this.current === id) this.current = this.ids.values().next().value ?? null;
    } else {
      this.ids.add(id);
      this.current = id;
    }
    this.anchor = this.current;
  }

  extend(list: Shot[], id: number) {
    const a = list.findIndex(s => s.id === this.anchor);
    const b = list.findIndex(s => s.id === id);
    if (b < 0) return;
    if (a < 0) return this.only(id);
    this.ids = new Set(list.slice(Math.min(a, b), Math.max(a, b) + 1).map(s => s.id));
    this.current = id;
  }

  all(list: Shot[]) {
    this.ids = new Set(list.map(s => s.id));
    if (!this.ids.has(this.current ?? -1)) this.current = list[0]?.id ?? null;
    this.anchor = this.current;
  }

  /** 絞り込みや更新で表示されなくなった項目は、保存やごみ箱の対象からも外す。 */
  reconcile(list: Shot[]) {
    const before = this.current;
    if (this.ids.size > 1) {
      const visible = new Set(list.map(s => s.id));
      for (const id of this.ids) if (!visible.has(id)) this.ids.delete(id);
      if (this.current !== null && !this.ids.has(this.current)) this.current = this.ids.values().next().value ?? null;
      if (this.anchor !== null && !this.ids.has(this.anchor)) this.anchor = this.current;
    }
    if (!this.ids.size || (this.ids.size === 1 && !list.some(s => s.id === this.current))) {
      this.only(list[0]?.id ?? null);
    }
    return before !== this.current;
  }
}

export function filterShots(shots: Shot[], view: View, query: string): Shot[] {
  const words = query.normalize('NFKC').toLowerCase().split(/\s+/).filter(Boolean);
  return shots.filter((s) => {
    if (s.trashed !== (view === 'trash')) return false;
    if (view === 'favorite' && !s.favorite) return false;
    if (view === 'edited' && !s.editedAt) return false;
    if (view === 'videos' && !s.video) return false;
    if (!words.length) return true;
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
  if (day.toDateString() === daysAgo(0)) return tr('今日');
  if (day.toDateString() === daysAgo(1)) return tr('昨日');
  return day.toLocaleDateString(locale, {
    year: day.getFullYear() === now.getFullYear() ? undefined : 'numeric',
    month: 'long', day: 'numeric',
  });
}

export function groupByDay(shots: Shot[], now: Date): [string, Shot[]][] {
  const groups: [string, Shot[]][] = [];
  let first = 0, next = 0;
  let group: Shot[] = [];
  for (const shot of shots) {
    if (shot.createdAt < first || shot.createdAt >= next) {
      const day = new Date(shot.createdAt);
      first = day.setHours(0, 0, 0, 0);
      next = day.setDate(day.getDate() + 1);
      group = [];
      groups.push([dayLabel(shot.createdAt, now), group]);
    }
    group.push(shot);
  }
  return groups;
}

export function timeLabel(time: number): string {
  const d = new Date(time);
  return `${d.getHours()}:${String(d.getMinutes()).padStart(2, '0')}`;
}
