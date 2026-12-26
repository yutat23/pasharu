//! 一時編集と比較は画像を履歴に保存せず、テスト用のコピー先にだけ渡す。
use super::{lock, AppState, Clipboard, Result};
use image::{Rgba, RgbaImage};
use std::{sync::mpsc, time::Duration};
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder};

const DRAFT: &str = r#"
addEventListener('DOMContentLoaded', async () => {
  const ipc = window.__TAURI_INTERNALS__;
  const report = payload => ipc.invoke('plugin:event|emit', {event: 'edit-test', payload});
  const query = selector => document.querySelector(selector);
  try {
    const start = performance.now();
    while (!query('header small')?.textContent.includes('640')) {
      if (performance.now() - start > 12000) throw Error('読み込み失敗 ' + document.body.innerText.slice(0, 260));
      await new Promise(resolve => setTimeout(resolve, 50));
    }
    if (query('nav img,header .jpeg') || !query('h1').textContent.includes('履歴なし'))
      throw Error('一時編集ではありません');
    if (await ipc.invoke('take_draft').then(() => true, () => false)) throw Error('原画が残っています');
    const canvas = query('#stage canvas');
    canvas.setPointerCapture = () => {};
    const r = canvas.getBoundingClientRect();
    const at = (type, offset) => canvas.dispatchEvent(new PointerEvent(type, {
      bubbles: true, clientX: r.left + (r.width - 264) / 2 + offset, clientY: r.top + (r.height - 76) / 2 + offset
    }));
    query('[data-tool=mosaic]').click();
    query('#g-mode-fill').click();
    at('pointerdown', -46);
    at('pointermove', 46);
    at('pointerup', 46);
    if (!query('#layers .layer')) throw Error('塗りつぶしを追加できません');
    await new Promise(resolve => setTimeout(resolve, 750));
    await report('draft');
  } catch (e) { await report(String(e)); }
});
"#;

pub(super) fn check_draft(app: &AppHandle, wait: &mpsc::Receiver<String>) -> Result<()> {
    let state = app.state::<AppState>();
    let count = state.store.list()?.len();
    let name = "draft-900";
    let source = RgbaImage::from_pixel(640, 400, Rgba([210, 80, 40, 255]));
    lock(&state.drafts).insert(name.into(), crate::store::encode_frame(&source)?);
    let builder = WebviewWindowBuilder::new(app, name, WebviewUrl::App("editor.html".into()))
        .inner_size(1120., 740.)
        .visible(false)
        .incognito(true)
        .initialization_script(DRAFT);
    #[cfg(windows)]
    let profile = tempfile::tempdir()?;
    #[cfg(windows)]
    let builder = builder.data_directory(profile.path().to_owned());
    #[cfg(target_os = "macos")]
    let builder = builder.background_throttling(tauri::utils::config::BackgroundThrottlingPolicy::Disabled);
    let window = builder.build()?;
    let result = serde_json::from_str::<String>(&wait.recv_timeout(Duration::from_secs(20))?)?;
    if result != "draft" {
        return Err(format!("一時編集の準備に失敗: {result}").into());
    }
    let clipboard = app.state::<Clipboard>();
    if lock(&clipboard.0).is_some() || !lock(&state.drafts).is_empty() {
        return Err("確定前に画像がコピーされたか、原画が残っています".into());
    }
    window.eval("document.querySelector('header .primary').click()")?;
    for _ in 0..200 {
        if app.get_webview_window(name).is_none() {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let image = lock(&clipboard.0).take().ok_or("一時編集結果がありません")?;
    if app.get_webview_window(name).is_some()
        || state.store.list()?.len() != count
        || image.dimensions() != source.dimensions()
        || image.get_pixel(0, 0) != source.get_pixel(0, 0)
        || image.get_pixel(320, 200).0 != [29, 29, 31, 255]
    {
        return Err(format!(
            "一時編集の履歴・終了・塗りつぶしを確認できません: {:?}",
            image.get_pixel(320, 200)
        )
        .into());
    }
    println!("WebView: 一時編集の原画の解放、塗りつぶし、履歴を残さないコピーと終了に成功");
    Ok(())
}
