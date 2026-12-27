//! 一時編集と比較は画像を履歴に保存せず、テスト用のコピー先にだけ渡す。
use super::{lock, AppState, Clipboard, Result};
use image::{Rgba, RgbaImage};
use std::{sync::mpsc, time::Duration};
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindowBuilder};

const DRAFT: &str = r#"
(async () => {
  const ipc = window.__TAURI_INTERNALS__;
  const report = payload => ipc.invoke('plugin:event|emit', {event: 'edit-test', payload});
  const query = selector => document.querySelector(selector);
  try {
    const start = performance.now();
    while (!query('header small')?.textContent.includes('640')) {
      if (performance.now() - start > 12000) throw Error('読み込み失敗 ' + document.body.innerText.slice(0, 260));
      await new Promise(resolve => setTimeout(resolve, 50));
    }
    if (query('nav img,header .jpeg') || !query('h1').textContent.includes(document.documentElement.lang === 'en' ? 'no history' : '履歴なし'))
      throw Error('一時編集ではありません');
    if (await ipc.invoke('take_draft').then(() => true, () => false)) throw Error('原画が残っています');
    window.dispatchEvent(new KeyboardEvent('keydown', {key:'C', ctrlKey:true, shiftKey:true}));
    if (query('header .primary').disabled) throw Error('注釈のコピーで一時編集を確定しています');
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
})();
"#;

pub(super) fn copy_draft(
    app: &AppHandle,
    wait: &mpsc::Receiver<String>,
    name: &str,
    source: &RgbaImage,
    script: &str,
    expected: &str,
) -> Result<RgbaImage> {
    let state = app.state::<AppState>();
    let count = state.store.list()?.len();
    lock(&state.drafts).insert(name.into(), crate::store::encode_frame(source)?);
    let builder = WebviewWindowBuilder::new(app, name, WebviewUrl::App("editor.html".into()))
        .inner_size(1120., 740.)
        .visible(false)
        .incognito(true)
        .initialization_script(format!(
            "addEventListener('DOMContentLoaded', () => {{ {script} }});"
        ));
    #[cfg(windows)]
    let profile = tempfile::tempdir()?;
    #[cfg(windows)]
    let builder = builder.data_directory(profile.path().to_owned());
    #[cfg(target_os = "macos")]
    let builder = builder.background_throttling(tauri::utils::config::BackgroundThrottlingPolicy::Disabled);
    let window = builder.build()?;
    let result = serde_json::from_str::<String>(&wait.recv_timeout(Duration::from_secs(65))?)?;
    if result != expected {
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
    if app.get_webview_window(name).is_some() || state.store.list()?.len() != count {
        return Err("一時編集が閉じていないか、履歴が変わっています".into());
    }
    Ok(image)
}

pub(super) fn check_draft(app: &AppHandle, wait: &mpsc::Receiver<String>) -> Result<()> {
    let source = RgbaImage::from_pixel(640, 400, Rgba([210, 80, 40, 255]));
    let image = copy_draft(app, wait, "draft-900", &source, DRAFT, "draft")?;
    if image.dimensions() != source.dimensions()
        || image.get_pixel(0, 0) != source.get_pixel(0, 0)
        || image.get_pixel(320, 200).0 != [29, 29, 31, 255]
    {
        return Err("一時編集の塗りつぶしが一致しません".into());
    }
    println!("WebView: 一時編集の原画の解放、塗りつぶし、履歴を残さないコピーと終了に成功");
    Ok(())
}

pub(super) fn check_qr(app: &AppHandle, wait: &mpsc::Receiver<String>) -> Result<()> {
    let state = app.state::<AppState>();
    let library = app.get_webview_window("library").ok_or("履歴がありません")?;
    let code = |data| image::DynamicImage::ImageLuma8(crate::ocr::qr::code(data)).into_rgba8();
    let original = code(b"https://example.org/original");
    let edited = code(b"https://example.org/finished");
    let id = state
        .store
        .insert(&original, "QR", chrono::Local::now().timestamp_millis())?
        .id;
    state.store.save_edits(
        id,
        r#"{"version":3,"items":[]}"#,
        &crate::store::encode_png(&edited)?,
    )?;
    let count = state.store.list()?.len();
    app.emit("shots-changed", ())?;
    library.eval(r#"
        (async () => {
          const query = selector => document.querySelector(selector);
          const report = payload => window.__TAURI_INTERNALS__.invoke('plugin:event|emit', {event:'edit-test', payload});
          const wait = async selector => {
            const start = performance.now();
            while (!query(selector)) {
              if (performance.now() - start > 10000) throw Error(selector);
              await new Promise(resolve => setTimeout(resolve, 40));
            }
            return query(selector);
          };
          try {
            query('nav > button').click();
            (await wait('.card[data-id="$ID"]')).click();
            (await wait('aside[data-id="$ID"] .qr-button')).click();
            const result = await wait('dialog.qr[open] textarea:not([hidden])');
            if (!result.readOnly || result.value !== 'https://example.org/finished' ||
                !query('dialog.qr select').hidden || query('dialog.qr .primary').disabled)
              throw Error('編集後のコードだけが表示されていません');
            query('dialog.qr button:not(.primary)').click();
            await report('qr');
          } catch (error) { await report(String(error)); }
        })();
    "#.replace("$ID", &id.to_string()))?;
    let message = wait.recv_timeout(Duration::from_secs(25))?;
    if message != "\"qr\"" || state.store.list()?.len() != count {
        return Err(format!("QR コードの読み取りに失敗: {message}").into());
    }
    println!("WebView: 履歴の QR ボタンから編集後のコードだけを読み取り、履歴件数が変わらないことを確認");
    Ok(())
}

const COMPARE: &str = r#"
  (async () => {
    const query = selector => document.querySelector(selector);
    const report = payload => window.__TAURI_INTERNALS__.invoke('plugin:event|emit', {event:'edit-test', payload});
    const wait = async (check) => {
      const start = performance.now();
      while (!check()) {
        if (performance.now() - start > 10000) throw Error(query('#compare .bottom p')?.textContent || '比較の準備');
        await new Promise(resolve => setTimeout(resolve, 30));
      }
    };
    try {
      $ACTION
      await wait(() => query('#compare-copy:enabled'));
      if (query('#compare-diff').getAttribute('aria-pressed') === 'true') {
        window.dispatchEvent(new KeyboardEvent('keydown', {key:'c', ctrlKey:true}));
      } else {
        query('#compare-copy').click();
      }
      await wait(() => query('#compare .bottom p').textContent.includes('$RESULT'));
      await report('compared');
    } catch (e) { await report(String(e)); }
  })();
"#;

pub(super) fn check_comparison(app: &AppHandle, wait: &mpsc::Receiver<String>) -> Result<()> {
    let state = app.state::<AppState>();
    let clipboard = app.state::<Clipboard>();
    let library = app.get_webview_window("library").ok_or("履歴がありません")?;
    let red = Rgba([213, 34, 23, 255]);
    let blue = Rgba([11, 96, 210, 255]);
    let base = RgbaImage::from_pixel(320, 180, red);
    let edited = RgbaImage::from_fn(320, 180, |x, _| if x < 160 { red } else { blue });
    let now = chrono::Local::now().timestamp_millis();
    let a = state.store.insert(&base, "比較前", now)?.id;
    let b = state.store.insert(&base, "比較後", now + 1)?.id;
    state.store.save_edits(
        b,
        r#"{"version":3,"items":[]}"#,
        &crate::store::encode_png(&edited)?,
    )?;
    app.emit("shots-changed", ())?;
    let count = state.store.list()?.len();
    let copy = |script: &str, result: &str| -> Result<Option<RgbaImage>> {
        library.eval(COMPARE.replace("$ACTION", script).replace("$RESULT", result))?;
        let message = serde_json::from_str::<String>(&wait.recv_timeout(Duration::from_secs(25))?)?;
        if message != "compared" {
            return Err(format!("比較結果をコピーできません: {message}").into());
        }
        Ok(lock(&clipboard.0).take())
    };
    let check = |script: &str| -> Result<RgbaImage> {
        copy(script, tr!("コピーしました", "Comparison copied"))?.ok_or_else(|| "コピー先が空です".into())
    };
    let side = check(&format!(
        r#"
      query('nav > button').click();
      await wait(() => query('.card[data-id="{a}"]') && query('.card[data-id="{b}"]'));
      query('.card[data-id="{b}"]').click();
      query('.card[data-id="{a}"] i').click();
      query('#compare-images').click();
    "#
    ))?;
    if side.dimensions() != (644, 180) || *side.get_pixel(310, 45) != red || *side.get_pixel(630, 45) != blue
    {
        return Err("左右の配置か編集済みの画素が一致しません".into());
    }
    let wipe = check(
        r#"
      for (let i = 0; i < 2; i++) {
        query('#compare-swap').click();
        const [left, right] = [...document.querySelectorAll('#compare .picture img')].map(img => img.getBoundingClientRect());
        if (left.width <= 0 || right.width <= 0 || left.right > right.left)
          throw Error('入れ替え後の配置が不正です ' + JSON.stringify({left, right}));
      }
      query('#compare-wipe').click();
      const line = query('.wipe-handle');
      line.dispatchEvent(new KeyboardEvent('keydown', {key:'ArrowRight', shiftKey:true}));
      if (line.getAttribute('aria-valuenow') !== '170') throw Error('境界を移動できません');
    "#,
    )?;
    if wipe.dimensions() != (320, 180) || *wipe.get_pixel(169, 45) != red || *wipe.get_pixel(170, 45) != blue
    {
        return Err("スライドで指定した境界とコピー結果が一致しません".into());
    }
    let diff = check(
        r#"
      query('#compare-swap').click();
      if (query('#compare .name span').textContent !== '比較後') throw Error('左右の入れ替えに失敗');
      query('#compare-diff').click();
      await wait(() => query('#compare .bottom p').textContent.includes('50.00%'));
    "#,
    )?;
    let unchanged = diff.get_pixel(15, 45);
    let changed = diff.get_pixel(200, 45);
    if unchanged[0] != unchanged[1]
        || changed[0] < 200
        || changed[1] > 70
        || state.store.list()?.len() != count
    {
        return Err("差分の画素または比較後の履歴が一致しません".into());
    }
    state.store.clear_edits(b)?;
    if copy("", tr!("開き直してください", "Reopen the comparison"))?.is_some() {
        return Err("編集の取り消し後に古い比較結果がコピーされました".into());
    }
    library.eval("document.querySelector('#compare .close').click()")?;
    println!("WebView: 左右・スライド・差分の各コピー結果の画素と、画像変更時のコピー中止を確認");
    Ok(())
}
