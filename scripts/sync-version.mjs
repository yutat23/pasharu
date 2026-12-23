// package.json のバージョンを Rust 側（Cargo.toml と Cargo.lock）に反映する。`npm version` の途中で実行される。
// tauri.conf.json は package.json を直接参照しているので、書き換えなくてよい。
import { readFileSync, writeFileSync } from 'node:fs';

const root = new URL('../', import.meta.url);
const { name, version } = JSON.parse(readFileSync(new URL('package.json', root), 'utf8'));

function replaceOnce(file, pattern) {
  const url = new URL(file, root);
  const before = readFileSync(url, 'utf8');
  if (!pattern.test(before)) throw new Error(`${file} のバージョンが見つかりません`);
  writeFileSync(url, before.replace(pattern, `$1${version}$2`));
}

replaceOnce('src-tauri/Cargo.toml', /(\[package\][^[]*?\nversion = ")[^"]+(")/);
replaceOnce('src-tauri/Cargo.lock', new RegExp(`(\\[\\[package\\]\\]\\nname = "${name}"\\nversion = ")[^"]+(")`));
console.log(`バージョンを ${version} に揃えました`);
