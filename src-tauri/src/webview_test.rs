//! リリース用の画面を非表示の WebView で動かし、実際の IPC と SQLite を通して検証する。
//! 通常の履歴、クリップボード、画面取得は使わない。キー登録は明示的に指定した場合のみ。

use std::{sync::mpsc, time::Duration};
use tauri::{Emitter, Listener, Manager, WebviewUrl, WebviewWindowBuilder};

mod images;
#[cfg(windows)]
mod recorder;
mod resident;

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
    if (query('main h1').textContent !== (document.documentElement.lang === 'en' ? 'Recordings' : '録画一覧')) throw Error('録画の選択に失敗');
    query('aside .primary').click();
    const video = query('video');
    video.pause();
    await wait(() => video.readyState >= 1, '動画の読み込み');
    video.currentTime = 1.5;
    await wait(() => !video.seeking && !query('#extract-frame').disabled, 'シーク');
    const canvas = document.createElement('canvas');
    const ctx = canvas.getContext('2d');
    let color;
    await wait(() => {
      ctx.drawImage(video, 0, 0);
      color = ctx.getImageData(20, 20, 1, 1).data;
      return color[3] === 255;
    }, '復号 ' + [video.currentTime, video.readyState, video.videoWidth, video.videoHeight]);
    if (color[2] < 150 || color[0] > 100) throw Error('再生位置が不正 ' + color);
    // 保存要求の直後にダイアログを閉じて、エディターを前面に出さない。
    query('#extract-frame').click();
    query('#player .close').click();
    await report('ready');
  } catch (e) { await report(String(e)); }
});
"#;

const MAKE_CLIP: &str = r#"
(async () => {
  const report = payload => window.__TAURI_INTERNALS__.invoke('plugin:event|emit', {
    event: 'play-test', payload
  });
  const query = selector => document.querySelector(selector);
  const wait = async test => {
    const start = performance.now();
    while (!test()) {
      if (performance.now() - start > 20000) throw Error(document.body.innerText.slice(-250));
      await new Promise(resolve => setTimeout(resolve, 50));
    }
  };
  try {
    await wait(() => !query('#player') && query('.card em'));
    query('.card em').closest('button').click();
    query('aside .primary').click();
    await wait(() => query('#trim-video:not(:disabled)'));
    query('#trim-video').click();
    await wait(() => query('#clip-startMs'));
    const audio = query('#clip-audio');
    if (!audio.checked || audio.parentElement.hidden || query('video').muted || !query('#clip-save').disabled)
      throw Error('音声付き録画の初期設定が不正です');
    audio.click();
    if (!query('video').muted || query('#clip-save').disabled) throw Error('音声だけを外せません');
    audio.click();
    if (query('video').muted || !query('#clip-save').disabled) throw Error('音声を戻せません');
    for (const [selector, value] of [['#clip-startMs','1.1'], ['#clip-endMs','1.6']]) {
      const input = query(selector);
      input.value = value;
      input.dispatchEvent(new Event('change'));
    }
    query('#clip-save').click();
    await wait(() => !query('#player') && document.querySelectorAll('.card em').length === 2);
    const videos = [...document.querySelectorAll('.card em')].map(b => b.closest('button'));
    videos[0].click();
    videos[1].dispatchEvent(new MouseEvent('click', {bubbles: true, ctrlKey: true}));
    if (document.querySelectorAll('.card[aria-pressed=true]').length !== 2) throw Error('複数選択できません');
    const favorite = label => [...document.querySelectorAll('.batch button')].find(e => e.textContent === label);
    const english = document.documentElement.lang === 'en';
    favorite(english ? 'Add to Favorites' : 'お気に入りに追加').click();
    await wait(() => favorite(english ? 'Remove from Favorites' : 'お気に入りから外す'));
    query('.batch .clear').click();
    document.querySelectorAll('.card em')[1].closest('button').click();
    query('aside .primary').click();
    await wait(() => query('#trim-video:not(:disabled)'));
    query('#trim-video').click();
    await wait(() => query('#clip-mode'));
    const mode = query('#clip-mode');
    mode.value = 'exclude';
    mode.dispatchEvent(new Event('change'));
    if (!query('#clip-save').disabled || !query('#clip-gif').disabled) throw Error('全区間の除外を保存できます');
    for (const [selector, value] of [['#clip-startMs','0.45'], ['#clip-endMs','1.65']]) {
      const input = query(selector);
      input.value = value;
      input.dispatchEvent(new Event('change'));
    }
    if (!query('.clip-fields .summary').value.includes('00:00.800')) throw Error('中抜き後の長さが不正です');
    query('#clip-audio').click();
    query('#clip-save').click();
    await wait(() => !query('#player') && document.querySelectorAll('.card em').length === 3);
    await report('clip');
  } catch (e) { await report(String(e)); }
})();
"#;

// 先頭の 1 秒が赤で後半が青。余白を加えて、一括で受け取れない大きさにする。
fn clip(store: &store::Store) -> Result<i64> {
    use std::io::{Read, Write};
    let dir = store.recording_dir()?;
    let path = dir.path().join("clip.mp4");
    let preview = image::RgbaImage::from_pixel(320, 180, image::Rgba([224, 60, 10, 255]));
    let blue = image::RgbaImage::from_pixel(320, 180, image::Rgba([16, 52, 220, 255]));
    let mut encoder = crate::recording::encoder::Encoder::open_tracks(&path, 320, 180, 30, true)?;
    for frame in 1..=60 {
        let pixels = if frame > 30 { &blue } else { &preview };
        encoder.write(pixels.as_raw(), Duration::from_secs_f64(f64::from(frame) / 30.0))?;
        encoder.write_audio(&[[0; 2]; 1600])?;
    }
    encoder.finish()?;
    let mut file = std::fs::OpenOptions::new().append(true).open(&path)?;
    let padding = 3 * 1024 * 1024_u32;
    file.write_all(&padding.to_be_bytes())?;
    file.write_all(b"free")?;
    std::io::copy(&mut std::io::repeat(0).take(u64::from(padding - 8)), &mut file)?;
    drop(file);
    store.insert_video(&path, &preview, (320, 180), chrono::Local::now(), 2000, (30, crate::recording::Audio::Both))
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
    query('#match-background').click();
    if (query('#hex-color').value !== '#E03C0A') throw Error('背景色が一致しません');
    const hex = value => {
      const input = query('#hex-color');
      input.value = value;
      input.dispatchEvent(new Event('change'));
    };
    hex('#FFF');
    query('#pick-color').click();
    const area = query('#stage canvas').getBoundingClientRect();
    query('#color-picker[open]').dispatchEvent(new MouseEvent('click', {
      clientX: area.left + (area.width - 264) / 2, clientY: area.top + (area.height - 76) / 2
    }));
    if (query('#hex-color').value !== '#E03C0A') throw Error('スポイトの色が一致しません');
    hex('1d1d1f');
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

const CUT: &str = r#"
(async () => {
  const report = payload => window.__TAURI_INTERNALS__.invoke('plugin:event|emit', {
    event: 'edit-test', payload
  });
  const query = selector => document.querySelector(selector);
  const wait = async test => {
    const start = performance.now();
    while (!test()) {
      if (performance.now() - start > 10000) throw Error(document.body.innerText.slice(-200));
      await new Promise(resolve => setTimeout(resolve, 50));
    }
  };
  try {
    query('#transform-image').click();
    await wait(() => query('#transform .primary:not(:disabled)'));
    for (const [selector, value] of [['#cut-start','20'], ['#cut-length','10']]) {
      const input = query(selector);
      input.value = value;
      input.dispatchEvent(new Event('change'));
    }
    query('#transform .primary').click();
    await wait(() => query('header small').textContent.includes('320 × 190'));
    await report('cut');
  } catch (e) { await report(String(e)); }
})();
"#;

// 動画から取り出した静止画を重ね、いったん別の画像に切り替えてから編集を再開する。
const PICTURE: &str = r#"
(async () => {
  const report = payload => window.__TAURI_INTERNALS__.invoke('plugin:event|emit', {
    event: 'edit-test', payload
  });
  const query = selector => document.querySelector(selector);
  const wait = async test => {
    const start = performance.now();
    while (!test()) {
      if (performance.now() - start > 10000) throw Error(document.body.innerText.slice(-280));
      await new Promise(resolve => setTimeout(resolve, 50));
    }
  };
  try {
    query('#insert-picture').click();
    await wait(() => query('#pictures [data-shot="FRAME"]'));
    query('#pictures [data-shot="FRAME"]').click();
    await wait(() => query('#t-keepRatio'));
    query('nav button[title="保存のテスト"]').click();
    await wait(() => query('header small').textContent.includes('320 × 200'));
    query(document.documentElement.lang === 'en' ? 'nav button[title$=" (Cut)"]' : 'nav button[title$="（中抜き）"]').click();
    await wait(() => query('header small').textContent.includes('320 × 190'));
    window.dispatchEvent(new KeyboardEvent('keydown', { key: 'a', ctrlKey: true }));
    const width = query('#p-w');
    width.value = '160';
    width.dispatchEvent(new Event('change'));
    if (query('#p-h').value !== '90') throw Error('挿入画像の縦横比が変わりました');
    await report('picture');
  } catch (e) { await report(String(e)); }
})();
"#;

const MASK: &str = r#"
(async () => {
  const report = payload => window.__TAURI_INTERNALS__.invoke('plugin:event|emit', {
    event: 'edit-test', payload
  });
  const query = selector => document.querySelector(selector);
  const wait = async test => {
    const start = performance.now();
    while (!test()) {
      if (performance.now() - start > 45000) throw Error(document.body.innerText.slice(-240));
      await new Promise(resolve => setTimeout(resolve, 50));
    }
  };
  try {
    await wait(() => query('header small')?.textContent.includes('600 × 172'));
    query('[data-tool="mosaic"]').click();
    query('#hide-text').click();
    await wait(() => query('#redact .results label'));
    const row = [...document.querySelectorAll('#redact label')].find(e => e.textContent.includes('日本語'));
    if (!row) throw Error('日本語の行が見つかりません');
    row.querySelector('input').click();
    await wait(() => query('#redact .primary:not(:disabled)'));
    query('#redact .primary').click();
    await report('masked');
  } catch (e) { await report(String(e)); }
})();
"#;

// OS の日本語認識が使える環境でのみ実行する。選ばなかった英語の行も全画素を比較する。
fn check_mask(handle: &tauri::AppHandle, wait: &mpsc::Receiver<String>) -> Result<()> {
    let state = handle.state::<AppState>();
    let input = image::load_from_memory(include_bytes!("../../tests/fixtures/ocr.png"))?.into_rgba8();
    let id = state.store.insert(&input, "行の選択", 1)?.id;
    *lock(&state.editing) = Some(id);
    println!("WebView: 日本語を含むサンプルを開き、行を選択します");
    handle.emit_to("editor", "editor-open", ())?;
    handle
        .get_webview_window("editor")
        .ok_or("編集画面がありません")?
        .eval(MASK)?;
    let value = wait
        .recv_timeout(Duration::from_secs(65))
        .map_err(|_| "文字を塗りつぶせませんでした")?;
    let message = serde_json::from_str::<String>(&value)?;
    if message != "masked" {
        return Err(format!("文字認識: {message}").into());
    }
    windows::save_editor(handle, Some(id))?;
    let saved = state.store.edits(id)?.ok_or("塗りつぶしがありません")?;
    if saved.contains("日本語") || saved.contains("Sample") {
        return Err("認識した文字が履歴に残っています".into());
    }
    let output = image::open(state.store.output_path(id)?)?.to_rgba8();
    verify_mask(&input, &output)?;
    let draft = images::copy_draft(handle, wait, "draft-901", &input, MASK, "masked")?;
    verify_mask(&input, &draft)?;
    println!("WebView: 履歴と一時編集の両方で日本語の認識と塗りつぶし、選択しなかった英語の行の画素比較に成功");
    Ok(())
}

fn verify_mask(input: &image::RgbaImage, output: &image::RgbaImage) -> Result<()> {
    if output.dimensions() != input.dimensions() {
        return Err("塗りつぶし後の画像サイズが一致しません".into());
    }
    for (x, y, pixel) in input.enumerate_pixels() {
        let result = output.get_pixel(x, y);
        if (y < 90 && pixel.0[0] < 240 && result.0 != [29, 29, 31, 255]) || (y >= 90 && result != pixel) {
            return Err(format!("塗りつぶしの範囲が不正 ({x}, {y}): {result:?}").into());
        }
    }
    Ok(())
}

/// OS のドロップイベントを合成し、受取番号から画面の操作・保存までを通す。
fn check_drop(handle: &tauri::AppHandle, cut: i64) -> Result<()> {
    use tauri::{DragDropEvent, PhysicalPosition, WindowEvent};
    let state = handle.state::<AppState>();
    let dir = tempfile::tempdir()?;
    let green = dir.path().join("緑の見本.png");
    let blue = dir.path().join("青の見本.jpg");
    let color = [14, 210, 32, 255];
    image::RgbaImage::from_pixel(44, 42, image::Rgba(color)).save(&green)?;
    image::RgbImage::from_pixel(72, 84, image::Rgb([12, 20, 220])).save(&blue)?;
    let send = |label, paths| {
        let event = DragDropEvent::Drop {
            paths,
            position: PhysicalPosition::new(0., 0.),
        };
        crate::drops::on_event(handle, label, &WindowEvent::DragDrop(event));
    };
    // ツールバー上に置くと画像中央に配置される。
    send("editor", vec![green.clone()]);
    let start = std::time::Instant::now();
    loop {
        let output = image::open(state.store.output_path(cut)?)?.to_rgba8();
        if output.get_pixel(160, 95).0 == color {
            break;
        }
        if start.elapsed() > Duration::from_secs(12) {
            return Err("編集画面へのドロップが反映されません".into());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    send("library", vec![green, blue]);
    let start = std::time::Instant::now();
    loop {
        let shots = state.store.list()?;
        if shots.iter().any(|s| s.name == "青の見本" && s.width == 72)
            && shots.iter().any(|s| s.name == "緑の見本" && s.height == 42)
        {
            break;
        }
        if start.elapsed() > Duration::from_secs(12) {
            return Err("履歴へのドロップが反映されません".into());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    println!("WebView: ドロップイベントから挿入画像の保存と PNG・JPEG の同時取り込みに成功");
    Ok(())
}

fn check_photo(handle: &tauri::AppHandle, wait: &mpsc::Receiver<String>) -> Result<()> {
    use crate::{capture, i18n, photo, Action, Overlay, Session};
    let language = if i18n::english() {
        i18n::Language::Ja
    } else {
        i18n::Language::En
    };
    use std::sync::Arc;
    let state = handle.state::<AppState>();
    handle
        .get_webview_window("settings")
        .ok_or("設定画面がありません")?
        .eval(
            r#"
        (async () => {
          const report = payload => window.__TAURI_INTERNALS__.invoke('plugin:event|emit', {
            event: 'edit-test', payload
          });
          const query = selector => document.querySelector(selector);
          const wait = async test => {
            const start = performance.now();
            while (!test()) {
              if (performance.now() - start > 10000) throw Error(document.body.innerText.slice(-200));
              await new Promise(resolve => setTimeout(resolve, 50));
            }
          };
          try {
            await wait(() => query('#tab-photo'));
            query('#tab-keys').click();
            if (document.querySelectorAll('.binding').length !== 10) throw Error('キー設定が足りません');
            query('#tab-photo').click();
            query('#settings input[value=historyOnly]').click();
            for (const checkbox of document.querySelectorAll('#settings .photo-page [type=checkbox]')) checkbox.click();
            query('#tab-general').click();
            const english = document.documentElement.lang === 'en';
            if (query('#tab-general').textContent !== (english ? 'General' : '一般') ||
                query('.binding span').textContent !== (english ? 'Capture region' : '範囲を撮影'))
              throw Error('設定とショートカットの言語が一致しません');
            const login = query('#launch-at-login');
            if (login.disabled || login.checked) throw Error('自動起動の初期状態が不正です');
            query('#language').value = english ? 'ja' : 'en';
            for (const checkbox of document.querySelectorAll('#settings .resident-page [type=checkbox]')) checkbox.click();
            await report('prefs');
          } catch (e) { await report(String(e)); }
        })();
    "#,
        )?;
    let value = wait.recv_timeout(Duration::from_secs(25))?;
    let message = serde_json::from_str::<String>(&value)?;
    if message != "prefs" {
        return Err(format!("設定の変更に失敗: {message}").into());
    }
    handle.get_webview_window("settings").ok_or("設定画面がありません")?
        .eval("document.querySelector('#settings .primary').click()")?;
    for _ in 0..200 {
        if handle.get_webview_window("settings").is_none() {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let prefs = photo::Preferences {
        output: photo::Output::HistoryOnly,
        quick: true,
        preview: false,
    };
    let resident = crate::settings::Resident {
        background: true,
        release_early: true,
    };
    let restored = crate::settings::Settings::load(&state.store);
    if handle.get_webview_window("settings").is_some()
        || crate::login::login_status(handle.clone())? != crate::login::Status::On
        || state.settings.photo() != prefs
        || restored.photo() != prefs
        || state.settings.resident() != resident
        || restored.resident() != resident
        || restored.language() != language
        || i18n::english() != (language == i18n::Language::En)
    {
        return Err(format!("静止画・常駐の設定に失敗: {message}").into());
    }
    // 開いたままの履歴にも新しい言語が反映される。
    handle.get_webview_window("library").ok_or("履歴がありません")?.eval(
        r#"
        (async () => {
          const ipc = window.__TAURI_INTERNALS__;
          const language = await ipc.invoke('ui_language');
          const start = performance.now();
          const settings = language === 'en' ? 'Settings' : '設定';
          const selection = language === 'en' ? 'Add to or remove from selection' : '選択に追加・選択を解除';
          const ready = () => document.documentElement.lang === language &&
            document.querySelector('#preferences')?.textContent === settings &&
            document.querySelector('.card i')?.title === selection;
          while (!ready() && performance.now() - start < 5000) {
            await new Promise(resolve => setTimeout(resolve, 50));
          }
          await ipc.invoke('plugin:event|emit', {event: 'edit-test', payload: ready() ? settings : 'timeout'});
        })();
        "#,
    )?;
    let updated = wait.recv_timeout(Duration::from_secs(10))?;
    if serde_json::from_str::<String>(&updated)? != tr!("設定", "Settings") {
        return Err(format!("履歴の言語の更新に失敗: {updated}").into());
    }
    println!(
        "WebView: 言語の保存と履歴への反映に成功 ({})",
        i18n::ui_language()
    );
    // 設定値を確かめてから「履歴のみ」を実行。実画面・クリップボードは使わない。
    let image = image::RgbaImage::from_fn(400, 240, |x, y| image::Rgba([x as u8, y as u8, 10, 255]));
    let region = capture::Region {
        x: 0.25,
        y: 0.25,
        width: 0.5,
        height: 0.5,
    };
    let expected = capture::crop(&image, region)?;
    let display = capture::Display {
        id: 1,
        x: 0,
        y: 0,
        width: 400,
        height: 240,
    };
    let info = Overlay {
        id: 999,
        mode: Action::Region,
        mac: cfg!(target_os = "macos"),
        photo: prefs,
    };
    *lock(&state.session) = Some(Session {
        info,
        frames: vec![Arc::new(capture::Frame { image, display })],
        targets: Arc::default(),
        previous_app: None,
        from_library: false,
    });
    crate::commands::finish_region(handle.clone(), info.id, 0, region, None, None)?;
    let last = lock(&state.last_region).ok_or("再撮影の設定がありません")?;
    let shot = state
        .store
        .list()?
        .into_iter()
        .max_by_key(|s| s.id)
        .ok_or("履歴が空です")?;
    if last.output != prefs.output
        || handle.get_webview_window("preview").is_some()
        || image::open(state.store.output_path(shot.id)?)?.into_rgba8() != expected
    {
        return Err("設定に従って履歴だけに保存できませんでした".into());
    }
    println!("WebView: 撮影設定の変更、履歴のみへの保存、範囲の画素比較に成功");
    Ok(())
}

// 撮影を実行するハンドラーは登録しない。キー入力を送らずに、登録・入れ替え・解除だけを試す。
fn check_shortcuts(handle: &tauri::AppHandle) -> Result<()> {
    use crate::{settings, Action};
    use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut};
    let window = handle.get_webview_window("library").ok_or("履歴がありません")?;
    let state = handle.state::<AppState>();
    let prefs = state.settings.photo();
    let resident = state.settings.resident();
    let language = state.settings.language();
    let mut keys: settings::Keys = Default::default();
    keys[0] = "Ctrl+Alt+Shift+F19".into();
    keys[4] = "Ctrl+Alt+Shift+F20".into();
    let key = keys[0].parse::<Shortcut>()?;
    settings::set_preferences(window.clone(), prefs, keys.clone(), resident, None, language)?;
    if !handle.global_shortcut().is_registered(key) || state.settings.action(&key) != Some(Action::Region) {
        return Err("キーの登録に失敗しました".into());
    }
    keys.swap(0, 4);
    settings::set_preferences(window.clone(), prefs, keys, resident, None, language)?;
    if state.settings.action(&key) != Some(Action::Record) {
        return Err("キーの入れ替えに失敗しました".into());
    }
    settings::set_preferences(window, prefs, Default::default(), resident, None, language)?;
    if handle.global_shortcut().is_registered(key) || state.settings.action(&key).is_some() {
        return Err("キーの解除に失敗しました".into());
    }
    println!("WebView: テスト用ショートカットの登録・入れ替え・解除に成功");
    Ok(())
}

// 圧縮だけでは方式を決められないので、実際のカスタム URL と WebView で復号まで測る。
fn benchmark_transfer(handle: &tauri::AppHandle, wait: &mpsc::Receiver<String>) -> Result<()> {
    use image::codecs::png::FilterType::{Adaptive, Paeth, Sub, Up};
    let state = handle.state::<AppState>();
    let tile = image::load_from_memory(include_bytes!("../../tests/fixtures/ocr.png"))?.into_rgba8();
    let image = image::RgbaImage::from_fn(3840, 2160, |x, y| {
        *tile.get_pixel(x % tile.width(), y % tile.height())
    });
    for (id, filter) in [(1001, Adaptive), (1002, Paeth), (1003, Sub), (1004, Up)] {
        let bytes = store::encode_with_filter(&image, filter)?;
        std::fs::write(state.store.original_path(id), bytes)?;
    }
    drop(image);
    handle
        .get_webview_window("editor")
        .ok_or("編集画面がありません")?
        .eval(
            r#"
        (async () => {
          const ipc = window.__TAURI_INTERNALS__;
          const report = payload => ipc.invoke('plugin:event|emit', { event: 'edit-test', payload });
          try {
            const results = [[], [], [], []];
            for (let i = 0; i < 13; i++) {
              for (let j = 0; j < 4; j++) {
                const n = (i + j) % 4;
                const img = new Image();
                img.crossOrigin = 'anonymous';
                const start = performance.now();
                img.src = ipc.convertFileSrc('', 'shot') + 'original/' + (1001 + n) + '?v=' + i;
                await img.decode();
                results[n].push(performance.now() - start);
                if (img.naturalWidth !== 3840) throw Error('画像の幅が不正です');
                img.removeAttribute('src');
              }
            }
            await report(results.map(v => v.sort((a,b) => a-b)[6]));
          } catch (e) { await report(String(e)); }
        })();
    "#,
        )?;
    let reply = wait.recv_timeout(Duration::from_secs(60))?;
    let times: [f64; 4] = serde_json::from_str(&reply).map_err(|_| format!("PNG 読み込み失敗: {reply}"))?;
    println!("WebView: 4K PNG 読み込み中央値 (ms) [Adaptive, Paeth, Sub, Up] {times:?}");
    Ok(())
}

/// パネルを起動する判断とテスト用の入力への切り替えには、必ず同じ値を使う。
#[cfg(windows)]
pub(crate) fn panel_fixture() -> bool {
    static PANEL: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *PANEL.get_or_init(|| std::env::var_os("PASHARU_TEST_PANEL").is_some())
}

/// 録画または自動スクロールの検証専用に、実際の操作パネルを起動する。
fn run_panel(check: fn(&tauri::AppHandle) -> Result<()>) -> Result<()> {
    let dir = tempfile::tempdir()?;
    let store = store::Store::open(dir.path())?;
    // テスト用プロセスで最初の WebView を作成する前にプロファイルを分離する。
    #[cfg(windows)]
    std::env::set_var("WEBVIEW2_USER_DATA_FOLDER", dir.path().join("profile"));
    let (tx, rx) = mpsc::channel();
    let app = bridge(tauri::Builder::default())
        .manage(AppState::new(store))
        .setup(move |app| {
            #[cfg(target_os = "macos")]
            app.set_activation_policy(tauri::ActivationPolicy::Accessory);
            #[cfg(windows)]
            WebviewWindowBuilder::new(app, "library", WebviewUrl::App("index.html".into()))
                .visible(false)
                .build()?;
            let handle = app.handle().clone();
            std::thread::spawn(move || {
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| check(&handle)))
                    .unwrap_or_else(|_| Err("操作パネルの検証中にパニックが発生しました".into()));
                let _ = tx.send(result);
                handle.exit(0);
            });
            Ok(())
        })
        .build(tauri::generate_context!())?;
    app.run_return(|_, event| {
        if let tauri::RunEvent::ExitRequested { code: None, api, .. } = event {
            api.prevent_exit();
        }
    });
    rx.recv_timeout(Duration::from_secs(1))?
}

/// ユーザーのクリップボードを変更せずに、完成した画素を照合する。
#[derive(Default)]
pub(crate) struct Clipboard(pub std::sync::Mutex<Option<image::RgbaImage>>);

pub fn run() -> Result<()> {
    if std::env::var("PASHARU_TEST_LANG").as_deref() == Ok("en") {
        crate::i18n::Language::En.apply();
    }
    if std::env::var("PASHARU_TEST_PANEL").as_deref() == Ok("auto") {
        return run_panel(crate::scroll::fixture);
    }
    #[cfg(windows)]
    if panel_fixture() {
        return run_panel(recorder::check);
    }
    if std::env::var_os("PASHARU_TEST_RESIDENT").is_some() {
        return resident::run();
    }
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
    #[cfg(windows)]
    let profile = dir.path().join("profile");
    let (tx, rx) = mpsc::channel();
    let test_keys = std::env::var_os("PASHARU_TEST_KEYS").is_some();
    let mut builder = tauri::Builder::default();
    if test_keys {
        builder = builder.plugin(tauri_plugin_global_shortcut::Builder::new().build());
    }
    #[cfg(target_os = "macos")]
    let login = crate::login::Status::NotFound;
    #[cfg(not(target_os = "macos"))]
    let login = crate::login::Status::Off;
    let app = bridge(builder)
        .manage(Clipboard::default())
        .manage(crate::login::MockLogin(std::sync::Mutex::new(login)))
        .manage(state)
        .setup(move |app| {
            #[cfg(target_os = "macos")]
            app.set_activation_policy(tauri::ActivationPolicy::Accessory);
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
                    let value = wait
                        .recv_timeout(Duration::from_secs(25))
                        .map_err(|_| "編集画面の起動がタイムアウトしました")?;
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
                    let value = playback
                        .recv_timeout(Duration::from_secs(30))
                        .map_err(|_| "再生がタイムアウトしました")?;
                    let message = serde_json::from_str::<String>(&value)?;
                    if message != "ready" {
                        return Err(format!("録画の再生: {message}").into());
                    }
                    let deadline = std::time::Instant::now() + Duration::from_secs(5);
                    let frame_id = loop {
                        let shots = state.store.list()?;
                        if let Some(frame) = shots.iter().find(|shot| shot.id > recording) {
                            let image = image::open(state.store.original_path(frame.id))?.to_rgba8();
                            let color = image.get_pixel(20, 20).0;
                            if image.dimensions() != (320, 180)
                                || color[2] < 150
                                || color[0] > 100
                                || color[3] != 255
                                || !frame.name.ends_with("00.00.01.500")
                            {
                                return Err(format!("切り出した画像が不正: {} {color:?}", frame.name).into());
                            }
                            break frame.id;
                        }
                        if std::time::Instant::now() >= deadline {
                            return Err("録画から静止画が保存されません".into());
                        }
                        std::thread::sleep(Duration::from_millis(50));
                    };
                    handle
                        .get_webview_window("editor")
                        .ok_or("編集画面がありません")?
                        .eval(CUT)?;
                    let value = wait
                        .recv_timeout(Duration::from_secs(25))
                        .map_err(|_| "中抜きがタイムアウトしました")?;
                    let message = serde_json::from_str::<String>(&value)?;
                    if message != "cut" {
                        return Err(format!("中抜き: {message}").into());
                    }
                    let cut = state
                        .store
                        .list()?
                        .into_iter()
                        .find(|s| s.name.ends_with(tr!("（中抜き）", " (Cut)")))
                        .ok_or("加工した画像が見つかりません")?;
                    let output = image::open(state.store.original_path(cut.id))?.to_rgba8();
                    if output.dimensions() != (320, 190) || output.get_pixel(95, 42).0 != [29, 29, 31, 255] {
                        return Err("加工後の塗りつぶしが一致しません".into());
                    }
                    handle
                        .get_webview_window("editor")
                        .ok_or("編集画面がありません")?
                        .eval(PICTURE.replace("FRAME", &frame_id.to_string()))?;
                    let value = wait.recv_timeout(Duration::from_secs(40))?;
                    let message = serde_json::from_str::<String>(&value)?;
                    if message != "picture" {
                        return Err(format!("画像の挿入: {message}").into());
                    }
                    windows::save_editor(&handle, Some(cut.id))?;
                    let composed = image::open(state.store.output_path(cut.id)?)?.to_rgba8();
                    let center = composed.get_pixel(160, 95).0;
                    if center[2] < 150
                        || center[0] > 100
                        || composed.get_pixel(236, 95) != output.get_pixel(236, 95)
                    {
                        return Err(format!("重ねた画像の画素が一致しません {center:?}").into());
                    }
                    handle
                        .get_webview_window("library")
                        .ok_or("履歴がありません")?
                        .eval(MAKE_CLIP)?;
                    let value = playback.recv_timeout(Duration::from_secs(30))?;
                    let message = serde_json::from_str::<String>(&value)?;
                    if message != "clip" {
                        return Err(format!("動画の編集: {message}").into());
                    }
                    let clip = state
                        .store
                        .list()?
                        .into_iter()
                        .find(|s| s.name.ends_with(tr!("（切り出し）", " (Trimmed)")))
                        .ok_or("切り出した動画がありません")?;
                    if clip.video.as_ref().map(|v| (v.duration_ms, v.audio)) != Some((500, crate::recording::Audio::Both))
                        || image::open(state.store.thumb_path(clip.id))?
                            .to_rgba8()
                            .get_pixel(80, 80)[2]
                            < 150
                    {
                        return Err("編集後の動画の長さ、音声または色が一致しません".into());
                    }
                    if !state.store.get(recording)?.favorite || !state.store.get(clip.id)?.favorite {
                        return Err("選択した 2 件がお気に入りに追加されませんでした".into());
                    }
                    let joined = state
                        .store
                        .list()?
                        .into_iter()
                        .find(|s| s.video.is_some() && s.name.ends_with(tr!("（中抜き）", " (Cut)")))
                        .ok_or("中抜きした動画がありません")?;
                    if joined.video.as_ref().map(|v| (v.duration_ms, v.audio)) != Some((800, crate::recording::Audio::None)) {
                        return Err("中抜き後の録画時間または音声が一致しません".into());
                    }
                    println!("WebView: 挿入画像の再編集、音声付きの切り出し、録画の複数選択と無音での中抜きに成功");
                    check_drop(&handle, cut.id)?;
                    // 「中抜き」で表示が切り替わっており、最初に開いた ID とは異なる。
                    crate::commands::set_trashed(handle.clone(), handle.state(), vec![cut.id], true)?;
                    let error = crate::commands::delete_forever(handle.clone(), handle.state(), cut.id)
                        .expect_err("編集中の画像が完全に削除されました");
                    if !error.contains(tr!("編集画面", "editor"))
                        || !state.store.original_path(cut.id).exists()
                    {
                        return Err(format!("編集中の削除の確認に失敗: {error}").into());
                    }
                    crate::commands::set_trashed(handle.clone(), handle.state(), vec![cut.id], false)?;
                    crate::commands::set_trashed(handle.clone(), handle.state(), vec![id], true)?;
                    crate::commands::delete_forever(handle.clone(), handle.state(), id)?;
                    check_photo(&handle, &wait)?;
                    images::check_draft(&handle, &wait)?;
                    images::check_qr(&handle, &wait)?;
                    images::check_comparison(&handle, &wait)?;
                    if test_keys {
                        check_shortcuts(&handle)?;
                    }
                    if std::env::var_os("PASHARU_TEST_OCR").is_some() {
                        check_mask(&handle, &wait)?;
                    }
                    if std::env::var_os("PASHARU_TEST_TRANSFER").is_some() {
                        benchmark_transfer(&handle, &wait)?;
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
                let code = match &result {
                    Ok(()) => {
                        println!("WebView: 編集と保存、中抜き、録画の再生と切り出し、非表示画面の解放に成功");
                        0
                    }
                    Err(e) => {
                        eprintln!("WebView: {e}");
                        1
                    }
                };
                let _ = tx.send(result);
                handle.exit(code);
            });
            // 非表示の既定サイズは OS によって異なる。履歴は製品の最小サイズで検証する。
            for (label, page, script, size) in [
                ("library", format!("index.html?recording={recording}"), PLAY, (820., 520.)),
                ("editor", "editor.html".into(), EDIT, (1120., 740.)),
                ("settings", "settings.html".into(), "", (690., 510.)),
            ] {
                let builder = WebviewWindowBuilder::new(app, label, WebviewUrl::App(page.into()))
                    .inner_size(size.0, size.1)
                    .visible(false)
                    .initialization_script(script);
                #[cfg(windows)]
                let builder = builder.data_directory(profile.clone());
                // このテストでは前面に出さずにユーザー操作を再現するため、WebKit の
                // 非表示中のタイマー停止を避ける。製品側は標準の省電力動作を維持する。
                #[cfg(target_os = "macos")]
                let builder = builder
                    .incognito(true)
                    .background_throttling(tauri::utils::config::BackgroundThrottlingPolicy::Disabled);
                builder.build()?;
            }
            Ok(())
        })
        .build(tauri::generate_context!())?;
    app.run_return(|_, _| {});
    rx.recv_timeout(Duration::from_secs(1))?
}
