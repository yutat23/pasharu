import type { Rect } from '../selection.ts';

export function normalizeColor(input: string): string | null {
  const hex = input.trim().replace(/^#/, '').toLowerCase();
  if (/^[0-9a-f]{6}$/.test(hex)) return '#' + hex;
  if (/^[0-9a-f]{3}$/.test(hex)) return '#' + hex.replace(/./g, '$&$&');
  return null;
}

export const hexColor = (rgb: number) => '#' + rgb.toString(16).padStart(6, '0');

/** 塗る範囲のすぐ外側 1 px だけを使う。切り抜きで隠れた側からは色を取らない。 */
export function borders(area: Rect, content: Rect): Rect[] {
  const left = Math.max(Math.ceil(content.x), Math.floor(area.x));
  const top = Math.max(Math.ceil(content.y), Math.floor(area.y));
  const right = Math.min(Math.floor(content.x + content.width), Math.ceil(area.x + area.width));
  const bottom = Math.min(Math.floor(content.y + content.height), Math.ceil(area.y + area.height));
  if (right <= left || bottom <= top) return [];
  return [
    { x: left, y: top - 1, width: right - left, height: 1 },
    { x: left, y: bottom, width: right - left, height: 1 },
    { x: left - 1, y: top, width: 1, height: bottom - top },
    { x: right, y: top, width: 1, height: bottom - top },
  ].filter(r => r.x >= content.x && r.y >= content.y &&
    r.x + r.width <= content.x + content.width && r.y + r.height <= content.y + content.height);
}

/** 単色の背景を想定。写真や模様のように色が散らばる場所では推測しない。 */
export function backgroundColor(bands: Uint8ClampedArray[]): string | null {
  let total = 0, best = 0, color = 0;
  const count = new Map<number, number>();
  for (const data of bands) {
    for (let i = 0; i < data.length; i += 4) {
      if (data[i + 3] !== 255) continue;
      const rgb = data[i]! * 65536 + data[i + 1]! * 256 + data[i + 2]!;
      const n = (count.get(rgb) ?? 0) + 1;
      count.set(rgb, n);
      total++;
      if (n > best) {
        color = rgb;
        best = n;
      }
    }
  }
  return best && best * 3 >= total ? hexColor(color) : null;
}
