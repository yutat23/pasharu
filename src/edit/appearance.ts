import { isText, outlineFor, readableOn, sourceInside, type Doc, type Item, type ItemType } from './model.ts';

export type Style = Record<string, string | number | boolean>;

/** まとめて編集するときは、それぞれの文字色に合わせた縁や番号の手動設定を尊重する。 */
function recolor(item: Item, color: string): Style {
  if (item.type === 'step' && item.textColor === readableOn(item.color)) return { textColor: readableOn(color) };
  if (isText(item) && item.outlineColor === outlineFor(item.color)) return { outlineColor: outlineFor(color) };
  return {};
}

export function restyle(before: Doc, ids: ReadonlySet<number>, type: ItemType, patch: Style,
  limit: { width: number; height: number }): Doc {
  const mixed = before.items.some((i) => ids.has(i.id) && i.type !== type);
  const items = before.items.map((item) => {
    const series = item.type === 'step' && type === 'step' && ('label' in patch || 'start' in patch);
    if (!ids.has(item.id)) {
      // 番号の種類と開始値だけは画像全体でそろえる。ほかの番号の色や形は変えない。
      if (!series) return item;
      return { ...item, label: patch.label ?? item.label, start: patch.start ?? item.start } as Item;
    }
    if (item.locked || item.hidden) return item;
    if (mixed && (item.type === 'mosaic' || item.type === 'spot')) return item;
    const values = mixed
      ? Object.fromEntries(Object.entries(patch).filter(([key]) => ['color', 'opacity', 'shadow'].includes(key)))
      : patch;
    const auto = typeof values.color === 'string' ? recolor(item, values.color) : {};
    return sourceInside({ ...item, ...auto, ...values } as Item, limit);
  });
  return { ...before, items };
}
