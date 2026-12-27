# 動作確認と負荷の測り方

## まず実行するテスト

リポジトリのルートから実行します。WebView テストは `dist/` を実行ファイルに含めるため、画面を変更したら先に `pnpm build` を実行してください。

```sh
pnpm install --frozen-lockfile
pnpm test
pnpm build
cargo test --manifest-path src-tauri/Cargo.toml --locked --lib
cargo clippy --manifest-path src-tauri/Cargo.toml --locked --all-targets --features webview-test -- -D warnings
```

TypeScript のテストでは座標計算、整列、複数選択、比較画像の配置と縮小、モザイクの平均色、旧形式の読み込み、録画の時間と範囲などを確認します。Rust は保存に失敗したときの復元、履歴とショートカットの移行、一時編集での原画の扱い、透明度や寸法が異なる画像の差分、スクロールの継ぎ目、動画の読み出しなどを確認します。

## OS の機能を使うテスト

macOS または Windows のデスクトップで実行します。テスト用の一時フォルダーに履歴を作ります。

```sh
cargo test --manifest-path src-tauri/Cargo.toml --locked --lib -- --ignored --nocapture --skip screen_fixture
cargo test --manifest-path src-tauri/Cargo.toml --locked --features webview-test --test webview
cargo test --manifest-path src-tauri/Cargo.toml --locked --features webview-test --test overlay
```

- 1 行目は合成データで OS の文字認識と H.264 / AAC の圧縮・復号を検証します。可変間隔の録画を切り出し、中間部分を除き、塗りつぶしを重ね、時刻・寸法・色・サムネイルを照合します。音声には目印として固定値を入れ、合成、一時停止、停止直前の遅延、編集後の位置、無音のコピーから音声トラックがなくなることを確認します。GIF の再生時間と変換中止時の既存ファイルも確認します。
- 2 行目は非表示の WKWebView / WebView2 に実際の画面を読み込みます。画像の編集、保存、中抜き、動画のシーク、静止画の取り出しと再編集、音声付き MP4 の切り出し、無音での中抜き、設定の保存、履歴の解放を確認します。ファイルのドロップは OS から届くイベントを合成します。通常の履歴、クリップボード、デスクトップ画面、マイク、PC の再生音は使いません。
- 同じテストで一時編集の原画を一度だけ受け取り、塗りつぶしてコピーすると画面が閉じることを確認します。比較では編集済みの画像を含む 2 枚で、左右の入れ替え、スライドの境界、差分の割合を検証します。テスト専用のコピー先でそれぞれの画素を照合し、履歴が増えていないことも確認します。
- 履歴で QR ボタンを押すテストでは、別のコードに置き換えた画像を使い、編集後の内容だけが表示されて履歴が増えないことを確認します。
- 3 行目は非表示の撮影バーにテスト画像と仮のウィンドウを渡します。撮影範囲、ウィンドウの識別番号、保存方法に加え、ウィンドウ録画の対象をクリックしてから開始すること、QR の結果を選んでコピーできることを照合します。実際の画面取得やクリップボードへの書き込みは行いません。

設定のテストでは、専用画面から静止画・常駐・表示言語を保存し、履歴の表示と設定の再読み込みを確認します。ログイン時の自動起動はテスト専用の状態を切り替えるため、実際の OS のログイン項目は変わりません。

必要な項目だけ環境変数を設定し、2 行目を再実行できます。表示言語は 3 行目の撮影バーでも指定できます。

| 環境変数 | 追加される検証 |
|---|---|
| `PASHARU_TEST_LANG=en` | 英語で開始し、設定の保存で履歴を日本語に変更。指定を省略すると日本語で開始し、英語に変更 |
| `PASHARU_TEST_OCR=1` | 日本語と英語を含む画像を認識し、日本語の行だけを塗りつぶす。通常の編集で保存した画像と、一時編集からコピーした画像の両方で画素を確認。Windows は該当言語の文字認識機能が必要 |
| `PASHARU_TEST_KEYS=1` | Ctrl+Alt+Shift+F19 / F20 を一時的にグローバル登録し、入れ替え・解除を確認。割り当て済みの環境では省略 |
| `PASHARU_TEST_TRANSFER=1` | 4K PNG のフィルター別に、アプリの画像配信から WebView のデコード完了までを比較 |
| `PASHARU_TEST_RESIDENT=1` | 通常の統合テストの代わりに空の履歴を開き、アプリアイコンの読み込みを確認。開く前・開いた後・解放した後の使用量を測定 |

## アイコンを更新・確認する

アプリ用の原画は [icon.svg](../src-tauri/icons/icon.svg)、常駐用は [tray.svg](../src-tauri/icons/tray.svg) です。変更したらルートで `pnpm icons` を実行し、生成された PNG・ICO・ICNS も一緒に更新します。

- アプリ本体と空の履歴にはカラーのアイコンが表示されます。Mac のメニューバーと Windows の通知領域では、明るい背景と暗い背景の両方でモノクロの線だけが見えることを確認します。Windows はアプリとタスクバーの配色を別々にした場合も確認します。
- 「コピーのみ」を含む撮影に成功すると、最後の撮影から約 0.65 秒間だけ片目を閉じます。キャンセルしたときやコピーに失敗したときはウィンクしません。

## ウィンドウの撮影と再撮影を確認する

1. テスト用のウィンドウを手前に出し、⌥7（Windows は Ctrl+Alt+7）を押します。対象だけを貼り付けられ、履歴が増えていないことを確認します。
2. ウィンドウを移動し、内容とサイズを変え、別のウィンドウを手前に出します。⌥8（Windows は Ctrl+Alt+8）で最初のウィンドウが新しい内容とサイズでコピーされることを確認します。
3. 対象を閉じて再撮影し、別のウィンドウがコピーされないことを確認します。ウィンドウ選択で「編集してコピー」を選んだ場合は、再撮影でも一時編集が開くことを確認します。

## 入力機器を使わずに音声処理を確認する

Mac は Core Media のサンプルを作り、モノラル・ステレオ・左右別バッファーの変換、時刻、キューの上限を検証します。

```sh
out=$(mktemp -d)
clang -fobjc-arc -fblocks -mmacosx-version-min=13.0 -framework Foundation \
  -framework AVFoundation -framework CoreMedia -framework ScreenCaptureKit \
  scripts/recording/pcm.m -o "$out/pcm" && "$out/pcm"
```

Windows は Visual Studio の Developer PowerShell で実行します。テスト用の `IAudioCaptureClient` から固定値を渡し、無音、時刻エラー、切断、バッファーの解放を検証します。

```powershell
$out = New-Item -ItemType Directory -Path (Join-Path $env:TEMP ([guid]::NewGuid()))
cl /std:c++17 /EHsc /utf-8 /Fo:"$out\pcm.obj" /Fe:"$out\pcm.exe" scripts\recording\pcm.cpp ole32.lib
if ($LASTEXITCODE -eq 0) { & "$out\pcm.exe" }
```

これらは入力機器を開きません。実機の許可ダイアログ、既定の入出力機器、ドライバーの違い、声の聞こえ方は確認範囲外です。

## Mac のウィンドウ録画と自動スクロールを画面取得なしで確認する

Core Media でサンプルを生成し、最新フレームの保持、画素と行の並び、待ち時間、寸法違い、取得中断を確認します。ウィンドウの縦横比が変わった場合に、映像が中央に配置されて余白に古い画素が残らないことも確認します。

録画と自動スクロールが共用するウィンドウ判定では、クリック先と権限をテスト用の値に置き換えます。照会中に対象が移動・非表示・終了したときや、メインスレッドから応答がないときは対象を選ばないことを確認します。スクロールではイベントの送信先、位置、方向と移動量も確認します。実際の画面収録やイベント送信、権限の要求は行いません。

```sh
out=$(mktemp -d)
clang -fobjc-arc -fblocks -mmacosx-version-min=13.0 -Wno-deprecated-declarations \
  -framework Foundation -framework ScreenCaptureKit -framework CoreGraphics \
  -framework CoreMedia -framework CoreVideo scripts/recording/window.m -o "$out/window" && "$out/window"
clang -fobjc-arc -fblocks -mmacosx-version-min=13.0 -framework Foundation \
  -framework AppKit -framework CoreGraphics scripts/recording/scroll.m -o "$out/scroll" && "$out/scroll"
```

### Mac の配布用バイナリを確認する

新しい OS での単体テストだけでは、macOS 13 向けのバージョン判定に必要な Clang ランタイムのリンク漏れを検出できないことがあります。Apple シリコンと Intel の Rust ターゲットを用意し、配布と同じ最小対応バージョンで両方をリンクします。インストーラーの作成と更新用の署名は行いません。

```sh
MACOSX_DEPLOYMENT_TARGET=13.0 pnpm tauri build --target universal-apple-darwin \
  --config src-tauri/tauri.release.conf.json --no-bundle --ci
lipo "${CARGO_TARGET_DIR:-src-tauri/target}/universal-apple-darwin/release/pasharu" -verify_arch arm64 x86_64
```

## 実画面を使うテスト

ロックされていないテスト用デスクトップで 1 本ずつ実行します。専用ウィンドウの内側を使うため、実行中はウィンドウを動かしたりほかの画面を重ねたりしないでください。macOS は実行元の画面収録の許可が必要です。

```sh
bash scripts/recording/check-macos.sh
bash scripts/recording/check-macos.sh --window
bash scripts/recording/check-macos.sh --auto-scroll
```

Windows PowerShell では次のように実行します。

```powershell
.\scripts\recording\check.ps1
.\scripts\recording\check.ps1 -Panel
.\scripts\recording\check.ps1 -Window
.\scripts\recording\check.ps1 -Scroll
.\scripts\recording\check.ps1 -AutoScroll
```

各コマンドに `-Release` を加えると最適化したテストを実行できます。別の CPU 向けにビルドできる環境では、環境変数 `CARGO_BUILD_TARGET` で対象を指定できます。

- 通常の検証では赤と青の背景に緑の帯が動く 400 × 220 の領域を録画します。途中で 450 ミリ秒間一時停止し、録画時間が 2 秒になった時点で保存します。動画と GIF を残す場合は環境変数 `PASHARU_TEST_PATTERN_VIDEO` と `PASHARU_TEST_PATTERN_GIF` に新規ファイルの絶対パスを指定します。
- `-Panel` では実際の録画パネルを見本の上に置き、2 本の音量メーターが反応したら一時停止ボタンを押します。メニューと同じ処理で再開し、指定時間での停止、履歴への追加、再生時の色と動き、パネルの背後の画素を確認します。このテストの音源は左右別の固定値で、マイクや PC の音は取得しません。保存後に AAC を復号し、再開の前後に両方の目印があるかを確認します。
- `--window` / `-Window` では録画対象を動かし、手前に別のウィンドウを重ねます。保存した MP4 を復号し、対象の色と動きが保たれ、手前のウィンドウが写り込まないことを確認します。Windows ではさらに、録画中に対象を正方形に変えて最小化し、左右の余白と中断前の映像を確認します。
- `-Scroll` では専用ウィンドウを撮影し、さらに 4 回の範囲撮影結果を 400 × 364 に連結して、元の見本と全画素を比較します。
- `--auto-scroll` / `-AutoScroll` では撮影パネルの「自動撮影」を押し、専用ウィンドウにだけホイール操作を送ります。下端での自動停止と、再開後の「停止」を確認します。Mac では実行元にアクセシビリティの許可も必要です。クリックを透過する透明なウィンドウを標準のスクロールビューの上に重ね、4 枚を連結した 400 × 521（Retina は 800 × 1,042）の全画素を白黒の見本と照合します。Windows では最後に 13 行だけ動いた分を含め、6 枚を連結した 400 × 521 の全画素を色見本と照合します。

配布前に、ウィンドウ録画中に対象を縦長・横長に変えても黄色い輪がポインターに重なること、最小化や終了の直前まで映像が保存されることを確認します。自動撮影中は「停止」と撮影キーで止められること、対象を移動すると入力が止まり、撮影済みの画像は残ることを確認します。Mac では「アクセシビリティ」の許可がないときも手動の追加が使えること、許可後に「自動撮影」を押してからスクロールが始まることを確認します。

## 開発時の計測例

以下は実装時の個別測定です。1 回の撮影が終わるまでの総時間や、本番利用のメモリ量は環境・内容によって変わります。

### 音声の同期とバッファー

「OS の機能を使うテスト」の 1 行目に含まれる `静止画面でも入力のずれを補正して未処理の音声をため込まない` で、1 分相当のデータを処理しました。320 × 180 の静止画を 1 秒に 1 枚、音声を 40 ms ごとに渡し、マイクと PC 音の時計をそれぞれ 1 分間に約 6 ms ずつ逆方向にずらしました。PC 音は途中の 35 秒間だけ入力を止めました。

| テスト環境 | 入力時刻と MP4 復号後の目印の最大差 | 合成用バッファーの最大容量 |
|---|---:|---:|
| Apple シリコン Mac | 2 ms | 544 KiB |
| 同じ Mac で Intel 版を Rosetta 経由で実行 | 2 ms | 544 KiB |
| Windows 11 ARM64 仮想マシン | 2 ms | 544 KiB |

時刻の差は入力機器の遅延を含みません。容量は 2 音源の待ち行列と作業用領域の合計です。OS やエンコーダー、画面取得のメモリは含みません。

2 秒の別のテスト動画では、両 OS とも H.264 と AAC（48 kHz、ステレオ）の開始時刻が 0 秒でした。Mac の音声は 2.000 秒、Windows では末尾の無音を含めて 2.005313 秒でした。履歴と編集画面は映像の長さを使います。

### 履歴の解放

「起動時に履歴を開かない」「非表示の画面を早めに解放」を有効にしたテスト用プロセスで、各段階から 4 秒待って測定しました。各列は 3 回の中央値です。トレイと更新確認を含みません。

| 測定範囲 | 作成前 | 空の履歴を読み込み後 | 解放後 | ウィンドウ解放まで |
|---|---:|---:|---:|---:|
| Windows 11 ARM64 仮想マシン、ホストとその WebView2 子孫プロセスのプライベートバイト合計 | 3.16 MiB | 117.85 MiB | 5.71 MiB | 3.12 秒 |
| Apple シリコン Mac、ホストの RSS | 78,800 KiB | 112,304 KiB | 112,528 KiB | 3.02 秒 |

Windows の対象プロセス数は 1 → 7 → 1 でした。macOS は WebKit の別プロセスを含めていません。ウィンドウは解放されましたが、測定したホストの RSS は減りませんでした。両 OS は集計方法が異なります。

### 描画と変換

- 合成した履歴 1 万件を Chromium の検証画面へ渡すと、初回に作るカードは 1 万枚から 18 枚になりました。初回レイアウトまでの参考値は約 320〜350 ms から約 9〜10 ms です。SQLite の検索や画像のデコードはこの測定に含めません。
- 同じく Chromium で 4K 画像のほぼ全面にモザイクを描く比較では、初回描画の中央値が 47.7 ms から 29.9 ms になりました。元画像の描画を含み、PNG の生成を除く 13 回の測定です。ぼかしや挿入画像との組み合わせを含め 6 条件で画素の一致を確認しました。
- 録画フレームの縮小は 3,840 × 2,160 の合成画像を使い、リリースビルドで従来の汎用処理と同じ画素になることを確認したうえで 17 回の中央値を比べました。圧縮やディスプレイの取得時間を含みません。

| 縮小先 | Mac 汎用 | Mac 専用 | Windows ARM64 仮想マシン 汎用 | 同 専用 |
|---|---:|---:|---:|---:|
| 1,920 × 1,080 | 11.64 ms | 3.81 ms | 14.03 ms | 3.59 ms |
| 1,280 × 720 | 8.22 ms | 3.62 ms | 10.13 ms | 3.76 ms |

縮小と PNG 生成の再測定には、次のコマンドを使います。ほかの重い処理を止め、同じ機器と設定で比較してください。

```sh
cargo test --manifest-path src-tauri/Cargo.toml --release --lib --locked -- --ignored --nocapture --skip screen_fixture --test-threads=1
```

範囲選択のため一時的に送る 4K 画像には、macOS で Up、Windows で Sub の PNG フィルターを使います。文字中心のサンプルでは自動選択に比べて転送サイズが約 1.3〜1.4 倍になる代わりに、生成とデコードの時間が短くなりました。履歴に保存する PNG の設定は従来どおりです。

## 既存データと配布前の確認

SQLite の履歴はバージョン 4 に移行し、動画の音源、動画情報と挿入画像の参照を管理します。バージョン 3 の動画は音声なしとして読み込み、元の MP4 は変更しません。画像の編集データはバージョン 1〜3 を読み込み、変更後はバージョン 4 で保存します。旧版に戻す可能性がある場合は、アプリを終了してから [アプリデータフォルダー](../README.ja.md#画像と録画の扱い) 全体を控えてください。旧版で新形式を再編集できる保証はありません。

配布前には実機で、画面収録の権限を拒否してからの再許可、倍率の違う複数画面、全画面録画、ファイルマネージャーからのドロップ、ほかのアプリへの貼り付け、長時間録画と空き容量不足時の挙動も確認してください。
