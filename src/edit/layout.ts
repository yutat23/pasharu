/** 元のピクセル座標は変えずに、切り抜き、余白、出力倍率の順に適用する */
import type { Rect } from '../selection.ts';
import type { Doc } from './model.ts';

export interface Frame {
  padding: number;
  radius: number;
  shadow: number;
  color: string;
  /** 単色のときは空文字 */
  end: string;
}

export function layout(doc: Doc, full: Rect) {
  const content = doc.crop ?? full;
  const pad = doc.frame?.padding ?? 0;
  const outer = {
    x: content.x - pad,
    y: content.y - pad,
    width: content.width + pad * 2,
    height: content.height + pad * 2,
  };
  // 大きく拡大した小さい切り抜きを元に戻しても、巨大なキャンバスを確保しない
  const max = Math.max(1, Math.min(4, 16384 / Math.max(outer.width, outer.height), Math.sqrt(32_000_000 / (outer.width * outer.height))));
  const scale = Math.min(max, Math.max(1 / Math.max(outer.width, outer.height), doc.scale ?? 1));
  const width = Math.max(1, Math.round(outer.width * scale));
  const height = Math.max(1, Math.round(outer.height * scale));
  return { outer, content, scale, width, height, max };
}
