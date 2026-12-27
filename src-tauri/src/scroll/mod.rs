//! 先頭は範囲選択時の静止画。手動でも自動でも同じ範囲を撮り、同じ継ぎ目を検証する。
mod auto;
#[cfg(all(windows, feature = "webview-test"))]
mod fixture;
#[cfg(all(windows, feature = "webview-test"))]
pub(crate) use fixture::check as fixture;
mod input;
mod strip;

use serde::{Deserialize, Serialize};
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc, Mutex,
    },
    time::Duration,
};
use tauri::{AppHandle, Emitter, Manager, WebviewWindow};

use crate::{
    capture::{self, LastRegion, Region},
    lock, platform, windows, AppState, Result,
};
use strip::Strip;

pub struct Session {
    id: u64,
    target: LastRegion,
    anchor: Option<input::Anchor>,
    automatic: AtomicBool,
    from_library: bool,
    strip: Mutex<Strip>,
    ready: Mutex<Option<mpsc::Sender<()>>>,
}

#[derive(Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum Control {
    Ready,
    Add,
    Auto,
    StopAuto,
    Undo,
    Finish,
    Cancel,
}

#[derive(Serialize, Clone)]
struct Progress {
    count: usize,
    width: u32,
    height: u32,
    mac: bool,
    key: Option<String>,
    message: String,
    automatic: bool,
    error: bool,
}

fn label(id: u64) -> String {
    format!("scroll-{id}")
}

fn close(app: &AppHandle, id: u64) {
    if lock(&app.state::<AppState>().scroll)
        .take_if(|s| s.id == id)
        .is_some()
    {
        let _ = app.emit("status-changed", ());
        if let Some(panel) = app.get_webview_window(&label(id)) {
            let _ = panel.destroy();
        }
    }
}

#[tauri::command(async)]
pub fn start_scroll(app: AppHandle, session: u64, index: usize, region: Region) {
    let Some(current) = crate::end_region(&app, session) else {
        return;
    };
    let from_library = current.from_library;
    let result = (|| -> Result<()> {
        let frame = current.frames.into_iter().nth(index).ok_or(tr!(
            "撮影した画面が見つかりません",
            "The captured display is unavailable.",
        ))?;
        let target = LastRegion {
            display: frame.display,
            pixels: frame.image.dimensions(),
            region,
            output: crate::photo::Output::Edit,
        };
        let strip = Strip::new(capture::take_region(frame, region)?)?;
        let anchor = input::Anchor::locate(target);
        let state = app.state::<AppState>();
        let (ready, receiver) = mpsc::channel();
        {
            let mut active = lock(&state.scroll);
            if active.is_some() || state.recorder.current().is_some() {
                return Err(tr!(
                    "別の撮影を終了してからお試しください",
                    "Finish the other capture first."
                )
                .into());
            }
            *active = Some(Arc::new(Session {
                id: session,
                target,
                anchor,
                automatic: AtomicBool::new(false),
                from_library,
                strip: Mutex::new(strip),
                ready: Mutex::new(Some(ready)),
            }));
        }
        if let Err(e) =
            windows::open_controls(&app, session, target.display, windows::Controls::Scroll(region))
        {
            close(&app, session);
            return Err(e);
        }
        let _ = app.emit("status-changed", ());
        // 読み込みに失敗して操作できないまま、次の撮影や終了を妨げない。
        let app = app.clone();
        std::thread::spawn(move || {
            if receiver.recv_timeout(Duration::from_secs(10)) == Err(mpsc::RecvTimeoutError::Timeout) {
                close(&app, session);
                let _ = windows::show_library(&app);
                crate::report(
                    &app,
                    &tr!(
                        "スクロール撮影の操作パネルを開けませんでした",
                        "Couldn’t open the scrolling capture controls."
                    )
                    .into(),
                );
            }
        });
        Ok(())
    })();
    if let Err(e) = result {
        if from_library {
            let _ = windows::show_library(&app);
        }
        crate::report(&app, &e);
    }
}

pub fn current(app: &AppHandle) -> Option<Arc<Session>> {
    lock(&app.state::<AppState>().scroll).clone()
}

impl Session {
    pub fn remind(&self, app: &AppHandle) {
        let _ = app.emit_to(label(self.id), "scroll-remind", ());
    }

    pub fn add(&self, app: &AppHandle) {
        if lock(&self.ready).is_some() {
            return;
        }
        if let Some(panel) = app.get_webview_window(&label(self.id)) {
            self.control(&panel, Control::Add);
        }
    }

    fn control(&self, panel: &WebviewWindow, control: Control) {
        let app = panel.app_handle();
        // 自動撮影が連結画像を使用中でも、停止ボタンと撮影キーはすぐに受け付ける。
        if control == Control::StopAuto || (control == Control::Add && self.automatic.load(Ordering::Acquire))
        {
            self.automatic.store(false, Ordering::Release);
            return;
        }
        // キーの長押しやダブルクリックで同じページが二重に追加されないようにする。
        let Ok(mut strip) = self.strip.try_lock() else {
            return;
        };
        if current(app).is_none_or(|s| s.id != self.id) {
            return;
        }
        let mut message = String::new();
        match control {
            Control::Ready => {
                if let Some(ready) = lock(&self.ready).take() {
                    let _ = ready.send(());
                }
            }
            Control::Cancel => {
                close(app, self.id);
                if self.from_library {
                    let _ = windows::show_library(app);
                }
                return;
            }
            Control::Undo => strip.undo(),
            Control::StopAuto => unreachable!(),
            Control::Auto => {
                self.automatic.store(true, Ordering::Release);
                self.progress(panel, &strip, String::new(), false);
                let count = strip.count();
                let result = auto::capture(self, panel, &mut strip);
                self.automatic.store(false, Ordering::Release);
                let (message, error) = match result {
                    Ok(auto::End::Stopped) => (
                        tr!(
                            "自動撮影を停止しました。手動で追加するか「完了」で保存できます",
                            "Stopped. Add sections manually or click Done to save."
                        )
                        .to_owned(),
                        false,
                    ),
                    Ok(auto::End::Unchanged) if strip.count() > count => (
                        tr!(
                            "画面が動かなくなったため停止しました。「完了」で保存できます",
                            "The page stopped moving. Click Done to save."
                        )
                        .to_owned(),
                        false,
                    ),
                    Ok(auto::End::Unchanged) => (
                        tr!(
                            "画面が動きません。下端でなければ手動でスクロールし「追加」を押してください",
                            "No movement detected. If there’s more, scroll manually and click Add."
                        )
                        .to_owned(),
                        false,
                    ),
                    Ok(auto::End::Limit) => (
                        tr!(
                            "自動で 80 回追加しました。続けるにはもう一度「自動撮影」を押してください",
                            "Added 80 sections. Click Auto to continue."
                        )
                        .to_owned(),
                        false,
                    ),
                    Err(e) => (e.to_string(), true),
                };
                self.progress(panel, &strip, message, error);
                return;
            }
            Control::Add => {
                // パネルは移動できるため、撮影範囲と重なる場合も写り込まないようにする。
                let result = (|| -> Result<u32> {
                    panel.hide()?;
                    std::thread::sleep(Duration::from_millis(120));
                    strip.append(self.target.repeat()?)
                })();
                platform::show_passive(panel);
                if let Err(e) = result {
                    message = e.to_string();
                }
            }
            Control::Finish => {
                let state = app.state::<AppState>();
                let now = chrono::Local::now();
                let name = now
                    .format(tr!("スクロール %Y-%m-%d %H.%M.%S", "Scroll %Y-%m-%d %H.%M.%S"))
                    .to_string();
                match state.store.insert(strip.image(), &name, now.timestamp_millis()) {
                    Ok(shot) => {
                        close(app, self.id);
                        crate::tray::wink(app);
                        *lock(&state.editing) = Some(shot.id);
                        let _ = app.emit("shots-changed", ());
                        if let Err(e) = windows::show_editor(app) {
                            crate::report(app, &e);
                        }
                        return;
                    }
                    Err(e) => message = tr_format!("保存できませんでした。{e}", "Couldn’t save. {e}"),
                }
            }
        }
        let error = !message.is_empty();
        self.progress(panel, &strip, message, error);
    }

    fn progress(&self, panel: &WebviewWindow, strip: &Strip, message: String, error: bool) {
        let (width, height) = strip.image().dimensions();
        let _ = panel.emit_to(
            panel.label(),
            "scroll-progress",
            Progress {
                count: strip.count(),
                width,
                height,
                mac: cfg!(target_os = "macos"),
                key: panel.state::<AppState>().settings.key(crate::Action::Scroll),
                message,
                automatic: self.automatic.load(Ordering::Acquire),
                error,
            },
        );
    }
}

#[tauri::command(async)]
pub fn scroll_control(window: WebviewWindow, session: u64, control: Control) {
    if window.label() == label(session) {
        if let Some(active) = current(window.app_handle()).filter(|s| s.id == session) {
            if control == Control::Auto {
                tauri::async_runtime::spawn_blocking(move || active.control(&window, control));
            } else {
                active.control(&window, control);
            }
        }
    }
}

pub fn destroyed(app: &AppHandle, name: &str) {
    if let Some(session) = lock(&app.state::<AppState>().scroll).take_if(|s| label(s.id) == name) {
        session.automatic.store(false, Ordering::Release);
        let _ = app.emit("status-changed", ());
    }
}

pub fn before_restart(app: &AppHandle) -> Result<()> {
    if let Some(active) = current(app) {
        active.remind(app);
        return Err(tr!(
            "先にスクロール撮影を完了または中止してください",
            "Finish or cancel scrolling capture first."
        )
        .into());
    }
    Ok(())
}
