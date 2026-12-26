// pnpm icons で、アプリ用と常駐用の SVG から配布に使うファイルだけを更新する。
import { execFileSync } from 'node:child_process';
import { copyFileSync, existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';

const icons = fileURLToPath(new URL('../src-tauri/icons/', import.meta.url));
const cli = fileURLToPath(import.meta.resolve('@tauri-apps/cli/tauri.js'));
const work = mkdtempSync(join(tmpdir(), 'pasharu-icons-'));

function generate(source, ...options) {
  execFileSync(process.execPath, [cli, 'icon', source, '-o', work, ...options], { stdio: 'pipe' });
}

// Tauri の ICNS は毎回サイズの格納順が変わる。同じ原画で余計な差分が出ないようにする。
function sortIcns(file) {
  const data = readFileSync(file);
  const entries = [];
  for (let pos = 8; pos < data.length;) {
    const size = data.readUInt32BE(pos + 4);
    if (size < 8 || pos + size > data.length) throw new Error('ICNS のデータ長が不正です');
    entries.push(data.subarray(pos, pos + size));
    pos += size;
  }
  writeFileSync(file, Buffer.concat([data.subarray(0, 8), ...entries.sort(Buffer.compare)]));
}

try {
  const outputs = ['32x32.png', '128x128.png', '128x128@2x.png', 'icon.png', 'icon.ico', 'icon.icns'];
  generate(join(icons, 'icon.svg'));
  sortIcns(join(work, 'icon.icns'));

  // 常駐時と撮影時は右目だけを切り替える。どちらも同じ透明な正方形に描く。
  const open = readFileSync(join(icons, 'tray.svg'), 'utf8');
  const wink = open.replace('href="#open"', 'href="#wink"');
  if (open === wink) throw new Error('tray.svg に右目の参照が見つかりません');
  for (const [name, svg] of [['tray', open], ['tray-wink', wink]]) {
    const source = join(work, name + '.svg');
    writeFileSync(source, svg);
    generate(source, '-p', '64');
    copyFileSync(join(work, '64x64.png'), join(work, name + '.png'));
    outputs.push(name + '.png');
  }
  for (const file of outputs) {
    const target = join(icons, file);
    const data = readFileSync(join(work, file));
    if (!existsSync(target) || !data.equals(readFileSync(target))) writeFileSync(target, data);
  }
} finally {
  rmSync(work, { recursive: true, force: true });
}
