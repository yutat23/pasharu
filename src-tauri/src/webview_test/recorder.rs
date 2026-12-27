//! scripts/recording/check.ps1 -Panel 専用。色見本の内部だけを撮影する。
//! 音声には固定値だけを使う。操作パネルから一時停止し、メニューと同じ経路で再開する。

use std::{
    sync::mpsc,
    time::{Duration, Instant},
};

use tauri::{AppHandle, Listener, Manager, RunEvent, WebviewUrl, WebviewWindowBuilder};

use crate::{
    bridge, capture,
    recording::{self, Control, Phase},
    store::Store,
    Action, AppState, Result,
};

const SESSION: u64 = 41;

fn check(handle: &AppHandle) -> Result<()> {
    assert!(super::panel_fixture());
    let (_, display, region) = capture::fixture("Pasharu Recording Fixture")?;
    let x = (region.x * f64::from(display.width)).round() as u32;
    let y = (region.y * f64::from(display.height)).round() as u32;
    let monitor = display.monitor()?;
    let visible = || -> Result<()> {
        let image = monitor.capture_region(x, y, 400, 220)?;
        if image.dimensions() != (400, 220)
            || image.get_pixel(10, 10)[0] < 180
            || image.get_pixel(10, 210)[2] < 165
        {
            return Err("色見本が表示されていません".into());
        }
        Ok(())
    };
    // 高負荷時は初回の描画通知の後でも、デスクトップへの合成が完了していないことがある。
    let ready = Instant::now();
    while let Err(e) = visible() {
        if ready.elapsed() >= Duration::from_secs(2) {
            return Err(e);
        }
        std::thread::sleep(Duration::from_millis(60));
    }
    let state = handle.state::<AppState>();
    let (sent, finished) = mpsc::channel();
    let library = handle.get_webview_window("library").ok_or("履歴がありません")?;
    library.once("recording-finished", move |event| {
        let _ = sent.send(event.payload().to_owned());
    });
    let options = serde_json::from_str(
        r#"{"fps":30,"cursor":false,"maxHeight":1080,"limitSeconds":2,"audio":"both"}"#,
    )?;
    let start = Instant::now();
    recording::start(handle, SESSION, display, region, None, options, false)?;
    let mut paused = None;
    let mut clicked = false;
    let mut panel_over_image = false;
    let mut confirmed = false;
    let mut resumed = false;
    let mut recording_again = false;
    while let Some(status) = state.recorder.current() {
        if start.elapsed() > Duration::from_secs(16) {
            return Err("操作パネルからの録画がタイムアウトしました".into());
        }
        match status.phase {
            Phase::Countdown if status.seconds == 2 && !panel_over_image => {
                // 全画面など範囲の外に空きがないときでも、パネル自体が録画に映らないかを調べる。
                let window = handle
                    .get_webview_window(&recording::label(SESSION))
                    .ok_or("操作パネルがありません")?;
                let pos = tauri::PhysicalPosition::new(display.x + x as i32 + 20, display.y + y as i32 + 4);
                window.set_position(pos)?;
                panel_over_image = window.is_visible()? && window.outer_position()? == pos;
            }
            Phase::Countdown if status.seconds == 1 && !confirmed => {
                visible()?;
                confirmed = true;
            }
            Phase::Recording if !clicked && status.seconds >= 1 => {
                let window = handle
                    .get_webview_window(&recording::label(SESSION))
                    .ok_or("操作パネルがありません")?;
                // 2 本のメーターが実際に動いたら、操作パネルのボタンを押す。
                window.eval(r#"(() => {
                    const click = () => {
                        const rows = [...document.querySelectorAll('#levels [role=meter]')];
                        if (rows.length === 2 && rows.every(r => r.offsetWidth && Number(r.getAttribute('aria-valuenow')) > 0))
                            document.querySelector('#pause').click();
                        else setTimeout(click, 30);
                    };
                    click();
                })()"#)?;
                clicked = true;
            }
            Phase::Paused if !resumed => {
                let since = paused.get_or_insert_with(Instant::now);
                if since.elapsed() >= Duration::from_millis(450) {
                    visible()?;
                    crate::perform(handle, Action::Pause);
                    resumed = true;
                }
            }
            Phase::Recording if resumed => recording_again = true,
            _ => {}
        }
        std::thread::sleep(Duration::from_millis(40));
    }
    let message = finished.recv_timeout(Duration::from_secs(6))?;
    let id: i64 = serde_json::from_str(&message)?;
    let shot = state.store.get(id)?;
    if !recording_again
        || !clicked
        || !panel_over_image
        || !confirmed
        || start.elapsed() < Duration::from_millis(5450)
        || shot.video.as_ref().map(|v| (v.duration_ms, v.audio)) != Some((2000, recording::Audio::Both))
        || (shot.width, shot.height) != (400, 220)
    {
        return Err(format!("一時停止・再開または自動停止が不正です {shot:?}").into());
    }
    let mut audio = recording::reader::AudioReader::open(&state.store.video_path(id), 0)?;
    let mut samples = vec![[0; 2]; 9600];
    for i in 0..10 {
        audio.read(i * 9600, &mut samples)?;
        if (0..2).any(|ch| !samples.iter().any(|frame| frame[ch].unsigned_abs() > 500)) {
            return Err(format!("一時停止前後で入力の目印が欠けています（{} ms）", i * 200).into());
        }
    }
    drop(audio);
    let mut reader =
        recording::reader::Reader::open(&state.store.video_path(id), (400, 220), Duration::ZERO)?;
    let mut image = image::RgbaImage::new(400, 220);
    let mut count = 0;
    let (mut min, mut max) = (400, 0);
    while reader.next(&mut image)?.is_some() {
        let red = image.get_pixel(10, 10);
        let blue = image.get_pixel(10, 210);
        let x = (0..400)
            .find(|&i| image.get_pixel(i, 90)[1] > 140)
            .ok_or("緑の帯がありません")?;
        min = min.min(x);
        max = max.max(x);
        if red[0] < 150 || red[2] > 90 || blue[0] > 90 || blue[2] < 140 {
            return Err("録画の色が一致しません".into());
        }
        for x in (36..365).step_by(8) {
            let sample = image.get_pixel(x, 20);
            if sample[0] < 160 || sample[1] > 85 || sample[2] > 85 {
                return Err(
                    format!("操作パネルが録画に映っています {count} 枚目 ({x}, 20) {sample:?}").into(),
                );
            }
        }
        count += 1;
    }
    if count < 5 || max < min + 100 {
        return Err("色見本が動いていません".into());
    }
    println!(
        "操作パネルの除外・2 音源のメーターと AAC・一時停止・再開・自動停止、履歴表示に成功 400×220 / 2秒 / {count} 枚 / 移動 {}px",
        max - min
    );
    Ok(())
}

pub(super) fn run() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let store = Store::open(dir.path())?;
    // テスト用プロセスで最初の WebView を作成する前にプロファイルを分離する。
    std::env::set_var("WEBVIEW2_USER_DATA_FOLDER", dir.path().join("profile"));
    let (tx, rx) = mpsc::channel();
    let app = bridge(tauri::Builder::default())
        .manage(AppState::new(store))
        .setup(move |app| {
            WebviewWindowBuilder::new(app, "library", WebviewUrl::App("index.html".into()))
                .visible(false)
                .build()?;
            let handle = app.handle().clone();
            std::thread::spawn(move || {
                let result = if std::env::var("PASHARU_TEST_PANEL").as_deref() == Ok("auto") {
                    crate::scroll::fixture(&handle)
                } else {
                    check(&handle)
                };
                if result.is_err() {
                    handle
                        .state::<AppState>()
                        .recorder
                        .control(Some(SESSION), Control::Stop);
                }
                let _ = tx.send(result);
                handle.exit(0);
            });
            Ok(())
        })
        .build(tauri::generate_context!())?;
    app.run_return(|_, event| {
        if let RunEvent::ExitRequested { code: None, api, .. } = event {
            api.prevent_exit();
        }
    });
    rx.recv_timeout(Duration::from_secs(1))?
}
