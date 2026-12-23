import type { Region } from '../api.ts';
import type { Rect } from '../selection.ts';
import { layout } from './layout.ts';
import { nextId, type Doc, type MosaicItem } from './model.ts';

/** OCR の行は仕上がりの画像に対する割合。余白と切り抜きを戻し、境界を外側の画素に揃える。 */
export function redact(doc: Doc, full: Rect, regions: Region[]): Doc {
  const { content, outer, width, height } = layout(doc, full);
  const masks: MosaicItem[] = [];
  const first = nextId(doc);
  for (const r of regions) {
    if (![r.x, r.y, r.width, r.height].every(Number.isFinite) || r.width <= 0 || r.height <= 0) continue;
    const margin = Math.max(2, Math.ceil(height * r.height * 0.18));
    const x = Math.max(content.x, Math.floor(outer.x + outer.width * (r.x - margin / width)));
    const y = Math.max(content.y, Math.floor(outer.y + outer.height * (r.y - margin / height)));
    const right = Math.min(content.x + content.width, Math.ceil(outer.x + outer.width * (r.x + r.width + margin / width)));
    const bottom = Math.min(content.y + content.height, Math.ceil(outer.y + outer.height * (r.y + r.height + margin / height)));
    if (right <= x || bottom <= y) continue;
    masks.push({
      type: 'mosaic', id: first + masks.length, x, y, width: right - x, height: bottom - y,
      shape: 'rect', radius: 0, mode: 'fill', cover: true, strength: 12, color: '#1d1d1f', opacity: 100, shadow: false,
    });
  }
  return masks.length ? { ...doc, items: [...doc.items, ...masks] } : doc;
}
