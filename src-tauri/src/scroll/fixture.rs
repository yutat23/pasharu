//! 色見本だけにスクロール操作を送り、実際のパネルと連結結果を検証する。
use super::*;
use image::{Rgba, RgbaImage};
use tauri::Listener;

pub(crate) fn check(app: &AppHandle) -> Result<()> {
    let (window, display, region) = capture::fixture("Pasharu Auto Scroll Fixture")?;
    let sample = |x: u32, y: u32| {
        let (x, y) = (x + 80, y + 70);
        Rgba([
            (17 * x + 13 * y * (x % 17 + 1) + y / 13) as u8,
            (x ^ y) as u8,
            (y >> 2) as u8,
            255,
        ])
    };
    let id = 42;
    // 最初の選択だけを合成する。撮影対象の外側の画面は使わない。
    let mut image = RgbaImage::new(display.width, display.height);
    image::imageops::replace(
        &mut image,
        &RgbaImage::from_fn(400, 220, sample),
        (region.x * f64::from(display.width)).round() as i64,
        (region.y * f64::from(display.height)).round() as i64,
    );
    let state = app.state::<AppState>();
    *lock(&state.session) = Some(crate::Session {
        info: crate::Overlay {
            id,
            mode: crate::Action::Scroll,
            mac: false,
            photo: state.settings.photo(),
        },
        frames: vec![Arc::new(capture::Frame { image, display })],
        targets: Arc::default(),
        previous_app: None,
        from_library: false,
    });
    start_scroll(app.clone(), id, 0, region);
    let session = current(app).ok_or("検証用のセッションがありません")?;
    if !session.anchor.is_some_and(|a| a.matches(window)) {
        return Err(format!(
            "テスト用のウィンドウが手前にありません。対象 {window:?} 範囲 {region:?} 中央 {:?}",
            session.anchor
        )
        .into());
    }
    let panel = app
        .get_webview_window(&label(id))
        .ok_or("撮影パネルがありません")?;
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while lock(&session.ready).is_some() {
        if std::time::Instant::now() > deadline {
            return Err("撮影パネルの準備ができません".into());
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    let (tx, rx) = mpsc::channel();
    panel.once("auto-checked", move |e| {
        let _ = tx.send(e.payload().to_string());
    });
    panel.eval(r#"(() => {
      const check = () => {
        const button = document.querySelector('#auto');
        if (!button || button.disabled || !window.__TAURI_INTERNALS__) return setTimeout(check, 30);
        const report = payload => window.__TAURI_INTERNALS__.invoke('plugin:event|emit', { event:'auto-checked', payload });
        if (document.body.scrollWidth > innerWidth) return report('ボタンがパネルからはみ出しています');
        let step = 'start';
        const watch = () => {
          const running = button.classList.contains('running');
          const finished = !running && !document.querySelector('#finish').disabled;
          const error = document.querySelector('p.error');
          if (error) return report(error.textContent);
          if (running && !document.querySelector('#add').disabled) return report('自動撮影中に手動追加が有効です');
          if (step === 'start' && running) step = 'capture';
          else if (step === 'capture' && finished) {
            step = 'restart';
            button.click();
          } else if (step === 'restart' && running) {
            step = 'stopping';
            button.click();
          } else if (step === 'stopping' && finished) {
            const hint = document.querySelector('p').textContent;
            return report(/^(自動撮影を停止しました|Stopped\.)/.test(hint) ? 'ok' : hint);
          }
          setTimeout(watch, 30);
        };
        button.click();
        watch();
      };
      check();
    })()"#)?;
    let message = rx.recv_timeout(Duration::from_secs(20))?;
    if message != "\"ok\"" {
        return Err(message.into());
    }
    {
        let strip = lock(&session.strip);
        if strip.count() != 6 || *strip.image() != RgbaImage::from_fn(400, 521, sample) {
            return Err(format!(
                "自動撮影結果が不正です。{} 枚、{:?}",
                strip.count(),
                strip.image().dimensions()
            )
            .into());
        }
    }
    close(app, id);
    println!("下端での自動停止と再開後の停止ボタンを確認、6 枚を連結した 400×521 の全画素が一致");
    Ok(())
}
