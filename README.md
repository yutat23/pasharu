# pasharu

macOS と Windows のメニューバー・通知領域に常駐するスクリーンショット・画面録画アプリです。範囲を決めたら、すぐ貼り付ける、書き込む、文字を抽出する、縦に長いページをつなぐ、動画で残す、といった使い分けができます。

## 最初の撮影

| 操作 | macOS | Windows |
|---|---|---|
| 範囲を撮影 | ⌥1 | Ctrl+Alt+1 |
| ウィンドウを撮影 | ⌥2 | Ctrl+Alt+2 |
| ポインターがある画面全体を撮影 | ⌥3 | Ctrl+Alt+3 |
| 前回の範囲をもう一度撮影 | ⌥4 | Ctrl+Alt+4 |
| 録画の範囲を選択・録画を停止 | ⌥5 | Ctrl+Alt+5 |
| スクロール撮影を開始・次の画面を追加 | ⌥6 | Ctrl+Alt+6 |
| 履歴を開く | ⌥H | Ctrl+Alt+H |

範囲をドラッグして Enter で確定します。標準ではクリップボードにコピーし、履歴にも残します。機密情報を隠してから貼り付けるときは、確定時に **E** を押すと、撮影直後の画像をコピーせずに編集を始められます。

- macOS では初回に画面収録の許可が必要です。履歴の「設定を開く」から許可し、アプリを再起動してください。
- 履歴の「撮影の設定」で保存方法、撮影後のプレビュー、ドラッグ直後の確定、ショートカットを変更できます。他のアプリと競合するキーは変更または解除できます。
- 常駐時のメモリを抑えたいときは「撮影の設定 → 常駐」で「起動時に履歴を開かない」「非表示の画面を早めに解放」をオンにします。次回の表示に少し時間がかかります。

[使い方とキー操作](docs/guide.md) ・ [動作確認と負荷の測り方](docs/verification.md)

## 画像と録画の扱い

- 静止画は切り抜き、文字、図形、矢印、吹き出し、番号、寸法線、ルーペ、背景色での消去などをあとから直せます。履歴から画像を選ぶか、PNG・JPEG ファイルやクリップボードの画像を開きます。
- 録画のたびに「音声なし」「マイクのみ」「PCの音のみ」「PCの音＋マイク」を選べます。初期値は「音声なし」です。音声付きの MP4 は映像を H.264、音声を AAC で保存します。PC の音には録画範囲外のアプリの音も含まれます。
- [録画の編集](docs/guide.md#録画から画像や短い動画を作る)では静止画の取り出し、区間の切り出し・中抜き、画面の切り抜き、塗りつぶし、無音の MP4 や短い GIF の作成ができます。
- 文字認識は端末上で実行します。認識結果を検索し、隠したい行を選ぶこともできます。認識漏れや位置のずれがないか、出力を確認してください。
- 履歴は OS のアプリデータフォルダーに保存されます。macOS では `~/Library/Application Support/com.yutat23.pasharu`、Windows では `%APPDATA%\com.yutat23.pasharu` が保存先です。

**共有するファイルに注意してください。** 元画像、挿入した画像の控え、編集前の動画には、切り抜いた部分や隠した文字、消した音声が残ります。画像はアプリの「コピー」「保存」を使い、動画は加工後に作成した方を選んでください。履歴に保存したくない静止画には「コピーのみ」が使えます。クリップボードには画像が残ります。

## 開発

Tauri 2、Rust、TypeScript を使用しています。Node.js 22.18 以上、pnpm、Rust 1.93 以上と、対象 OS の Tauri ビルド環境を用意してください。動画の処理には macOS の AVFoundation と Windows の Media Foundation を使います。FFmpeg の同梱は不要です。

```sh
pnpm install --frozen-lockfile
pnpm tauri dev
```

テスト用の画面も本番と同じフロントエンドを読み込みます。Rust 側を検証する前に `pnpm build` で生成してください。

```sh
pnpm test
pnpm build
cargo test --manifest-path src-tauri/Cargo.toml --lib --locked
cargo test --manifest-path src-tauri/Cargo.toml --locked --features webview-test --test webview
pnpm tauri build
```

Tauri 2.13 に合わせた `tauri-plugin-dialog` 2.9 は Rust 1.94 以上が必要なため、Tauri は Rust 側も npm 側も 2.12 系に揃えています。

## リリース

1. バージョンを上げます。`package.json`、`Cargo.toml`、`Cargo.lock` を書き換え、コミットと `v<バージョン>` のタグを作ります。

   ```sh
   npm version patch    # minor、major、1.2.3 のような指定もできる
   ```

2. コミットとタグを push します。

   ```sh
   git push --follow-tags
   ```

3. [release.yml](.github/workflows/release.yml) が Windows 版と macOS 版を作り、両方そろうとリリースを公開します。使用中のアプリには、ここから更新が届きます。

### 自動アップデート

- アプリは、GitHub の最新リリースにある `latest.json` を、起動の直後と 6 時間ごとに確認します。`tauri.conf.json` の `pubkey` に対応する鍵で署名したものだけを受け付けます。
- 署名鍵は `~/.tauri/pasharu.key` です。中身を、リポジトリのシークレット `TAURI_SIGNING_PRIVATE_KEY` に登録します。**なくすと、配布済みのアプリに更新を届けられなくなります。** 必ず控えを取ってください。リポジトリには入れないでください。
- リリースのファイルを誰でもダウンロードできる必要があるので、リポジトリは公開にします。
- macOS では、配布元の証明書で署名していない間は、更新のたびに画面収録の許可が外れることがあります。履歴の画面の「設定を開く」から許可し直せます。

## 構成

| 場所 | 主な役割 |
|---|---|
| `src-tauri/src/capture.rs`、`photo.rs`、`scroll/` | 静止画、ウィンドウ撮影、スクロール連結 |
| `src-tauri/src/recording/`、`playback.rs` | 画面取得、動画の変換、再生、切り出し、GIF |
| `src-tauri/src/ocr/` | macOS Vision と Windows の文字認識 |
| `src-tauri/src/store.rs`、`store/`、`batch.rs` | SQLite、画像と動画の保存、一括書き出し |
| `src-tauri/src/windows.rs`、`idle.rs`、`settings.rs` | 画面の作成と解放、常駐、キー設定 |
| `src/editor.ts`、`src/edit/` | 注釈の操作、描画、書き出し |
| `src/library.ts`、`src/gallery.ts`、`src/player.ts`、`src/clip.ts` | 履歴の一覧、再生、動画編集 |
| `src/overlay.ts`、`src/region-size.ts` | 撮影範囲の選択と数値指定 |
