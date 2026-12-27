#!/bin/bash
# テスト用のウィンドウ内だけを取得する。macOS の画面収録許可が必要。
set -euo pipefail
cd "$(dirname "$0")/../.."
test_name=recording::worker::tests::screen_fixture
source_file=pattern.m
target=(--lib)
if [[ "${1:-}" == --window ]]; then
  test_name=recording::worker::tests::window_screen_fixture
  export PASHARU_TEST_WINDOW=1
elif [[ "${1:-}" == --auto-scroll ]]; then
  source_file=scroll-pattern.m
  target=(--features webview-test --test webview)
  export PASHARU_TEST_PANEL=auto
fi
if ioreg -n Root -d1 | grep -F 'CGSSessionScreenIsLocked"=Yes' >/dev/null; then
  echo 'テスト用の画面がロックされています' >&2
  exit 1
fi
cargo test --manifest-path src-tauri/Cargo.toml --locked "${target[@]}" --no-run
fixture=$(mktemp -d)
cleanup() {
  if [[ -n "${pid:-}" ]]; then
    kill "$pid" 2>/dev/null || true
    wait "$pid" 2>/dev/null || true
  fi
  rm -f "$fixture/pattern"
  rmdir "$fixture"
}
trap cleanup EXIT
clang -fobjc-arc -fblocks -framework AppKit -framework Foundation "scripts/recording/$source_file" -o "$fixture/pattern"
"$fixture/pattern" &
pid=$!
sleep 1
export PASHARU_TEST_PATTERN_PID="$pid"
if [[ "${1:-}" == --auto-scroll ]]; then
  cargo test --manifest-path src-tauri/Cargo.toml --locked "${target[@]}"
else
  cargo test --manifest-path src-tauri/Cargo.toml --locked "${target[@]}" "$test_name" -- --exact --ignored --nocapture
fi
