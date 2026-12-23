//! リリース用の画面を非表示の WebView2 で動かし、実際の IPC と SQLite を通して検証する。
//! 通常の履歴、クリップボード、画面取得、グローバルショートカットは使わない。

use std::{sync::mpsc, time::Duration};
use tauri::{Listener, Manager, WebviewUrl, WebviewWindowBuilder};

use crate::{
    bridge,
    idle::{self, Group},
    lock, store, windows, AppState, Result,
};

const EDIT: &str = r#"
addEventListener('DOMContentLoaded', async () => {
  const report = payload => window.__TAURI_INTERNALS__.invoke('plugin:event|emit', {
    event: 'edit-test', payload
  });
  try {
    const query = selector => document.querySelector(selector);
    const start = performance.now();
    while (!query('header small')?.textContent.includes('640')) {
      if (performance.now() - start > 12000) throw Error('読み込み失敗 ' + document.body.innerText.slice(0, 200));
      await new Promise(resolve => setTimeout(resolve, 50));
    }
    window.dispatchEvent(new KeyboardEvent('keydown', { key: 'a', ctrlKey: true }));
    query('#g-mode-fill').click();
    query('[data-tool="select"]').click();
    const width = query('#output-width');
    width.value = '320';
    width.dispatchEvent(new Event('change'));
    await report('ready');
  } catch (e) {
    await report(String(e));
  }
});
"#;

#[test]
#[ignore = "pnpm build の後に Windows で scripts/check-webview.ps1 を実行"]
fn webview_fixture() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let store = store::Store::open(dir.path())?;
    let original = image::RgbaImage::from_pixel(640, 400, image::Rgba([224, 60, 10, 255]));
    let id = store.insert(&original, "保存のテスト", 1)?.id;
    let doc = serde_json::json!({"version":3, "crop":null, "items":[{
        "id":1, "type":"mosaic", "x":100, "y":100, "width":200, "height":120,
        "shape":"rect", "radius":0, "opacity":100, "shadow":false,
        "mode":"pixel", "strength":12, "color":"#1d1d1f"
    }]});
    store.save_edits(id, &doc.to_string(), &store::encode_png(&original)?)?;
    let state = AppState::new(store);
    *lock(&state.editing) = Some(id);
    let profile = dir.path().join("profile");
    let (tx, rx) = mpsc::channel();
    let app = bridge(tauri::Builder::default().any_thread())
        .manage(state)
        .setup(move |app| {
            let (event, wait) = mpsc::channel();
            app.listen("edit-test", move |e| {
                let _ = event.send(e.payload().to_string());
            });
            let handle = app.handle().clone();
            std::thread::spawn(move || {
                let result = (|| -> Result<()> {
                    let value = wait.recv_timeout(Duration::from_secs(25))?;
                    let message = serde_json::from_str::<String>(&value)?;
                    if message != "ready" {
                        return Err(message.into());
                    }
                    windows::save_editor(&handle, Some(id))?;
                    let state = handle.state::<AppState>();
                    let image = image::open(state.store.output_path(id)?)?.to_rgba8();
                    let saved = state.store.edits(id)?.ok_or("編集内容がありません")?;
                    let saved = serde_json::from_str::<serde_json::Value>(&saved)?;
                    if saved["items"][0]["mode"] != "fill" || image.dimensions() != (320, 200) {
                        return Err(format!("編集が反映されていません {saved}").into());
                    }
                    if image.get_pixel(95, 80).0 != [29, 29, 31, 255]
                        || image.get_pixel(10, 10).0 != [224, 60, 10, 255]
                    {
                        return Err("出力 PNG の画素が一致しません".into());
                    }
                    if image::open(state.store.original_path(id))?.to_rgba8() != original {
                        return Err("元画像が変わりました".into());
                    }
                    // 再表示したときは古いタイマーを無効にする。隠れている編集画面は常に残す。
                    let short = Duration::from_millis(120);
                    idle::after(&handle, Group::Library, short);
                    idle::reuse(&handle, Group::Library);
                    std::thread::sleep(short * 2);
                    if handle.get_webview_window("library").is_none() {
                        return Err("再利用する履歴が破棄されました".into());
                    }
                    idle::after(&handle, Group::Library, short);
                    let deadline = std::time::Instant::now() + Duration::from_secs(5);
                    while handle.get_webview_window("library").is_some() {
                        if std::time::Instant::now() >= deadline {
                            return Err("非表示の履歴が解放されません".into());
                        }
                        std::thread::sleep(short);
                    }
                    if handle.get_webview_window("editor").is_none() {
                        return Err("使用中の編集画面が破棄されました".into());
                    }
                    Ok(())
                })();
                let _ = tx.send(result);
                handle.exit(0);
            });
            WebviewWindowBuilder::new(app, "library", WebviewUrl::App("index.html".into()))
                .visible(false)
                .data_directory(profile.clone())
                .build()?;
            WebviewWindowBuilder::new(app, "editor", WebviewUrl::App("editor.html".into()))
                .visible(false)
                .data_directory(profile)
                .initialization_script(EDIT)
                .build()?;
            Ok(())
        })
        .build(tauri::generate_context!())?;
    app.run_return(|_, _| {});
    rx.recv_timeout(Duration::from_secs(1))?
}
