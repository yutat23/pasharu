# pasharu

常駐型のスクリーンショットアプリ（macOS / Windows）。Tauri 2、Rust、TypeScript で作っています。

## できること

| 操作 | macOS | Windows |
|---|---|---|
| 範囲を撮影 | ⌥1 | Ctrl+Alt+1 |
| 全画面を撮影（カーソルのある画面） | ⌥3 | Ctrl+Alt+3 |
| 履歴を開く | ⌥H | Ctrl+Alt+H |

- 撮影した画像は自動でクリップボードにコピーされ、履歴に残ります。
- 範囲選択では、ドラッグのあと、つまみや矢印キー（Shift で 10 倍）で調整できます。Enter で撮影、Esc で中止、C でカーソル位置の色をコピーします。
- 編集では、文字、矢印、図形、ペン、マーカー、番号、ルーペ、モザイク、強調、切り抜きを使えます。編集は自動で保存され、あとから直せます。
- 文字のフォントと縁取り、矢印の先の形と曲がり具合、図形の角の丸さなどは、右のパネルで調整できます。細かい項目は「詳しい設定」にあり、最後に使った設定を次回も使います。
- ルーペは、モザイクで隠した部分を隠したまま拡大します。
- 履歴では、検索、お気に入り、名前の変更、コピー、ファイルへの保存、ごみ箱を使えます。
- 新しいバージョンが出ると、履歴の画面とメニューで知らせます。「更新する」を押すと、編集中の内容を保存してから入れ替え、再起動します。自動の確認は、履歴の左下でオフにできます。

## 開発

Node.js 22.18 以上、pnpm、Rust 1.93 以上が必要です。

```sh
pnpm install
pnpm tauri dev      # 起動
pnpm tauri build    # 配布用のビルド
pnpm test           # 画面側のテスト
cd src-tauri && cargo test
```

macOS では「システム設定 > プライバシーとセキュリティ > 画面収録」の許可が必要です。署名していないビルドは、作り直すたびに許可が外れることがあります。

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

- `src-tauri/src/capture.rs`: 画面の取得と切り抜き
- `src-tauri/src/store.rs`: 画像と履歴の保存
- `src-tauri/src/windows.rs`: 履歴、範囲選択、プレビューの各ウィンドウ
- `src-tauri/src/platform.rs`: OS ごとの処理
- `src-tauri/src/update.rs`: 自動アップデート
- `src/edit/model.ts`: 編集内容のデータと計算
- `src/edit/render.ts`: 編集内容の描画と書き出し
- `src/edit/encode.ts`: 書き出しの PNG への変換（別スレッド）
- `src/library.ts`、`src/editor.ts`、`src/overlay.ts`、`src/preview.ts`: 各ウィンドウの画面

編集しても元の画像は `images` に残ります。モザイクで隠した部分も含まれるので、人に渡すときは `images` のファイルではなく、アプリの「コピー」か「保存」を使ってください。

画像と履歴は、OS のアプリデータフォルダ（macOS は `~/Library/Application Support/com.yutat23.pasharu`）に保存されます。
