/** マスの途中で分割せず、おおむね 100 万画素ずつ読み取る。 */
export function bandHeight(width: number, height: number, size: number) {
  const groups = Math.max(1, Math.floor(1024 * 1024 / (width * size)));
  return Math.min(height, groups * size);
}

/** 端のマスは実際に含む画素だけで平均を取る。透明な部分も従来どおり不透明な色で隠す。 */
export function averageColors(input: Uint8ClampedArray, width: number, height: number,
  size: number, output: Uint8ClampedArray) {
  let o = 0;
  for (let top = 0; top < height; top += size) {
    const bottom = Math.min(top + size, height);
    for (let left = 0; left < width; left += size) {
      const right = Math.min(left + size, width);
      let r = 0, g = 0, b = 0;
      for (let y = top; y < bottom; y++) {
        const end = (y * width + right) * 4;
        for (let i = (y * width + left) * 4; i < end; i += 4) {
          r += input[i]!;
          g += input[i + 1]!;
          b += input[i + 2]!;
        }
      }
      const count = (right - left) * (bottom - top);
      output[o++] = r / count;
      output[o++] = g / count;
      output[o++] = b / count;
      output[o++] = 255;
    }
  }
}
