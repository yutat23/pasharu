//! リリース用の画面を非表示の WebView2 で動かし、実際の IPC と SQLite を通して検証する。
//! 通常の履歴、クリップボード、画面取得、グローバルショートカットは使わない。

use std::{sync::mpsc, time::Duration};
use tauri::{Listener, Manager, WebviewUrl, WebviewWindowBuilder};

use crate::{
    bridge,
    idle::{self, Group},
    lock, store, windows, AppState, Result,
};

const PLAY: &str = r#"
addEventListener('DOMContentLoaded', async () => {
  const report = payload => window.__TAURI_INTERNALS__.invoke('plugin:event|emit', {
    event: 'play-test', payload
  });
  try {
    const query = selector => document.querySelector(selector);
    const wait = async (test, describe) => {
      const start = performance.now();
      while (!test()) {
        const error = query('video')?.error;
        if (error) throw Error(error.code + ' ' + error.message);
        if (performance.now() - start > 12000) throw Error('時間切れ ' + describe);
        await new Promise(r => setTimeout(r, 50));
      }
    };
    await wait(() => query('.card em'), '履歴');
    if (query('main h1').textContent !== '録画') throw Error('録画の選択に失敗');
    query('aside .primary').click();
    const video = query('video');
    video.pause();
    await wait(() => video.readyState >= 1, '動画の読み込み');
    video.currentTime = 1.5;
    await wait(() => !video.seeking && !query('#extract-frame').disabled, 'シーク');
    const canvas = document.createElement('canvas');
    const ctx = canvas.getContext('2d');
    ctx.drawImage(video, 0, 0);
    const color = ctx.getImageData(20, 20, 1, 1).data;
    if (color[2] < 150 || color[0] > 100) throw Error('再生位置が不正 ' + color);
    query('#player .close').click();
    await report('ready');
  } catch (e) { await report(String(e)); }
});
"#;

// 先頭の 1 秒が赤で後半が青。余白を加えて、一括で受け取れない大きさにする。
fn clip(store: &store::Store) -> Result<i64> {
    use std::io::{Read, Write};
    let dir = store.recording_dir()?;
    let path = dir.path().join("clip.mp4");
    let preview = image::RgbaImage::from_pixel(320, 180, image::Rgba([224, 60, 10, 255]));
    let blue = image::RgbaImage::from_pixel(320, 180, image::Rgba([16, 52, 220, 255]));
    let mut encoder = crate::recording::encoder::Encoder::open(&path, 320, 180, 30)?;
    for frame in 1..=60 {
        let pixels = if frame > 30 { &blue } else { &preview };
        encoder.write(pixels.as_raw(), Duration::from_secs_f64(f64::from(frame) / 30.0))?;
    }
    encoder.finish()?;
    let mut file = std::fs::OpenOptions::new().append(true).open(&path)?;
    let padding = 3 * 1024 * 1024_u32;
    file.write_all(&padding.to_be_bytes())?;
    file.write_all(b"free")?;
    std::io::copy(&mut std::io::repeat(0).take(u64::from(padding - 8)), &mut file)?;
    drop(file);
    store.insert_video(&path, &preview, (320, 180), chrono::Local::now(), 2000, 30)
}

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
    let recording = clip(&store)?;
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
            let (played, playback) = mpsc::channel();
            app.listen("play-test", move |e| {
                let _ = played.send(e.payload().to_string());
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
                    let value = playback.recv_timeout(Duration::from_secs(30))?;
                    let message = serde_json::from_str::<String>(&value)?;
                    if message != "ready" {
                        return Err(format!("録画の再生: {message}").into());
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
            WebviewWindowBuilder::new(
                app,
                "library",
                WebviewUrl::App(format!("index.html?recording={recording}").into()),
            )
            .visible(false)
            .data_directory(profile.clone())
            .initialization_script(PLAY)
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
