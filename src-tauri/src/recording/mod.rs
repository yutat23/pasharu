//! 画面の録画。動画や生のフレームを WebView に渡さず、OS のエンコーダへ送る。

pub mod clip;
pub mod export;
#[cfg(any(target_os = "macos", windows))]
mod audio;
#[cfg(any(target_os = "macos", windows))]
pub(super) mod encoder;
#[cfg(any(target_os = "macos", windows))]
mod highlight;
#[cfg(any(target_os = "macos", windows))]
pub(super) mod reader;
#[cfg(any(target_os = "macos", windows))]
mod resize;
#[cfg(any(target_os = "macos", windows))]
mod stream;
#[cfg(any(target_os = "macos", windows))]
mod window;
#[cfg(any(target_os = "macos", windows))]
mod worker;

use serde::{Deserialize, Serialize};
use std::sync::{mpsc, Mutex};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};

use crate::{
    capture::{Display, Region, Target},
    lock, windows, AppState, Result,
};

/// 数値は履歴にも保存する。旧版の録画と指定のないリクエストは音声なし。
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[repr(u8)]
pub enum Audio {
    #[default]
    None = 0,
    Microphone = 1,
    System = 2,
    Both = 3,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Phase {
    Countdown,
    Starting,
    Recording,
    Paused,
    Resuming,
    Saving,
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub id: u64,
    pub phase: Phase,
    /// カウントダウン中は残り秒数、以降は録画時間。
    pub seconds: u64,
    pub limit_seconds: Option<u64>,
    pub audio: Audio,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Options {
    fps: u32,
    cursor: bool,
    #[serde(default)]
    highlight: bool,
    #[serde(default)]
    audio: Audio,
    max_height: u32,
    limit_seconds: Option<u64>,
}

#[cfg(test)]
impl Default for Options {
    fn default() -> Self {
        Self {
            fps: 30,
            cursor: true,
            highlight: false,
            audio: Audio::None,
            max_height: 1080,
            limit_seconds: None,
        }
    }
}

#[derive(Debug, Copy, Clone, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Control {
    Ready,
    Pause,
    Resume,
    Stop,
}

/// 画面の取得や圧縮を待っている途中でも、操作を受け付けた時点で音声と映像を区切る。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Command(Control, Instant);

impl Control {
    fn now(self) -> Command {
        Command(self, Instant::now())
    }
}

struct Active {
    state: Status,
    sender: mpsc::Sender<Command>,
    quit: bool,
}

#[derive(Default)]
struct Inner {
    active: Option<Active>,
    export: Option<export::Job>,
    /// 終了や入れ替え中には録画開始を受け付けない。
    leaving: bool,
}

#[derive(Default)]
pub struct Recorder {
    inner: Mutex<Inner>,
}

impl Recorder {
    fn reserve(&self, id: u64, options: Options) -> Result<mpsc::Receiver<Command>> {
        let mut inner = lock(&self.inner);
        if inner.active.is_some() || inner.export.is_some() || inner.leaving {
            return Err(tr!(
                "書き出しや終了処理が進行中です",
                "Export or shutdown is already in progress."
            )
            .into());
        }
        let (sender, receiver) = mpsc::channel();
        let state = Status {
            id,
            phase: Phase::Countdown,
            seconds: 3,
            limit_seconds: options.limit_seconds,
            audio: options.audio,
        };
        inner.active = Some(Active {
            state,
            sender,
            quit: false,
        });
        Ok(receiver)
    }

    pub fn current(&self) -> Option<Status> {
        lock(&self.inner).active.as_ref().map(|a| a.state)
    }

    pub fn exporting(&self) -> bool {
        lock(&self.inner).export.is_some()
    }

    pub fn toggle_pause(&self) {
        let Some(status) = self.current() else { return };
        let control = match status.phase {
            Phase::Recording => Control::Pause,
            Phase::Paused => Control::Resume,
            _ => return,
        };
        self.control(Some(status.id), control);
    }

    pub fn control(&self, session: Option<u64>, control: Control) -> bool {
        let inner = lock(&self.inner);
        let Some(active) = inner
            .active
            .as_ref()
            .filter(|a| session.is_none_or(|id| a.state.id == id))
        else {
            return false;
        };
        let valid = match control {
            Control::Ready => active.state.phase == Phase::Countdown,
            Control::Pause => active.state.phase == Phase::Recording,
            Control::Resume => active.state.phase == Phase::Paused,
            Control::Stop => active.state.phase != Phase::Saving,
        };
        if valid {
            let _ = active.sender.send(control.now());
        }
        true
    }

    /// 録画中の終了は、MP4 の確定が済むまで保留する。
    pub fn request_quit(&self) -> bool {
        let mut inner = lock(&self.inner);
        if let Some(job) = &mut inner.export {
            job.quit = true;
            return false;
        }
        if let Some(active) = &mut inner.active {
            active.quit = true;
            let _ = active.sender.send(Control::Stop.now());
            return false;
        }
        !std::mem::replace(&mut inner.leaving, true)
    }

    pub fn before_restart(&self) -> Result<()> {
        let mut inner = lock(&self.inner);
        if inner.active.is_some() || inner.export.is_some() || inner.leaving {
            return Err(tr!(
                "録画や書き出しが完了してから再起動してください",
                "Wait for recording or export to finish before restarting."
            )
            .into());
        }
        inner.leaving = true;
        Ok(())
    }

    pub fn cancel_exit(&self) {
        lock(&self.inner).leaving = false;
    }

    fn clear(&self, id: u64) -> bool {
        lock(&self.inner)
            .active
            .take_if(|a| a.state.id == id)
            .is_some_and(|a| a.quit)
    }
}

pub fn label(id: u64) -> String {
    format!("recorder-{id}")
}

fn menu(app: &AppHandle, text: &str) {
    if let Some(item) = app.state::<AppState>().settings.menu(crate::Action::Record) {
        let _ = item.set_text(text);
    }
}

pub fn refresh_menu(app: &AppHandle) {
    if let Some(status) = app.state::<AppState>().recorder.current() {
        menu(
            app,
            if matches!(status.phase, Phase::Countdown) {
                tr!("録画を中止", "Cancel recording")
            } else {
                tr!("録画を停止して保存", "Stop and save recording")
            },
        );
        pause_menu(app, status.phase);
    }
}

fn pause_menu(app: &AppHandle, phase: Phase) {
    if let Some(item) = app.state::<AppState>().settings.menu(crate::Action::Pause) {
        let _ = item.set_text(match phase {
            Phase::Recording => tr!("録画を一時停止", "Pause recording"),
            Phase::Paused => tr!("録画を再開", "Resume recording"),
            _ => tr!("録画の一時停止・再開", "Pause or resume recording"),
        });
        let _ = item.set_enabled(matches!(phase, Phase::Recording | Phase::Paused));
    }
}

/// 操作パネルが開けなければ、画面取得は開始しない。
fn countdown(commands: &mpsc::Receiver<Command>, mut notify: impl FnMut(Phase, u64)) -> Result<bool> {
    match commands.recv_timeout(Duration::from_secs(10)) {
        Ok(Command(Control::Ready, _)) => {}
        Ok(_) => return Ok(false),
        Err(_) => {
            return Err(tr!(
                "録画の操作パネルを開けませんでした",
                "Couldn’t open the recording controls."
            )
            .into())
        }
    }
    for seconds in (1..=3).rev() {
        notify(Phase::Countdown, seconds);
        match commands.recv_timeout(Duration::from_secs(1)) {
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            _ => return Ok(false),
        }
    }
    Ok(true)
}

#[cfg(any(target_os = "macos", windows))]
pub fn start(
    app: &AppHandle,
    id: u64,
    display: Display,
    region: Region,
    window: Option<Target>,
    options: Options,
    from_library: bool,
) -> Result<()> {
    let spec = match window {
        Some(target) => stream::Spec::window(display, target, options)?,
        None => stream::Spec::new(display, region, options)?,
    };
    let commands = app.state::<AppState>().recorder.reserve(id, options)?;
    let handle = app.clone();
    let spawn = std::thread::Builder::new()
        .name("recording".into())
        .spawn(move || {
            let app = &handle;
            let state = app.state::<AppState>();
            let notify = |phase: Phase, seconds: u64| {
                let status = Status {
                    id,
                    phase,
                    seconds,
                    limit_seconds: options.limit_seconds,
                    audio: options.audio,
                };
                let changed = lock(&state.recorder.inner).active.as_mut().is_some_and(|active| {
                    let previous = active.state.phase;
                    active.state = status;
                    previous != phase
                });
                if changed {
                    pause_menu(app, phase);
                }
                let _ = app.emit_to(label(id), "recording-changed", status);
            };
            menu(app, tr!("録画を中止", "Cancel recording"));
            let _ = app.emit("status-changed", ());
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| -> Result<_> {
                windows::open_controls(app, id, display, windows::Controls::Recorder(region, options.audio))?;
                if !countdown(&commands, notify)? {
                    return Ok(None);
                }
                menu(app, tr!("録画を停止して保存", "Stop and save recording"));
                worker::record(spec, &state.store, &commands, notify, |levels| {
                    let _ = app.emit_to(label(id), "recording-levels", levels);
                })
            }))
            .unwrap_or_else(|_| Err(tr!("録画処理が中断されました", "Recording was interrupted.").into()));

            if let Some(window) = app.get_webview_window(&label(id)) {
                let _ = window.destroy();
            }
            menu(app, tr!("画面を録画", "Record screen"));
            pause_menu(app, Phase::Saving);
            let quit = state.recorder.clear(id);
            let _ = app.emit("status-changed", ());
            match result {
                Ok(saved) => {
                    if saved.is_some() {
                        let _ = app.emit("shots-changed", ());
                    }
                    if quit && saved.as_ref().is_none_or(|v| v.interruption.is_none()) {
                        return crate::quit(app);
                    }
                    if let Some(video) = saved {
                        if video.interruption.is_none() {
                            crate::tray::wink(app);
                        }
                        if let Err(e) = windows::show_recording(app, video.id) {
                            crate::report(app, &e);
                        }
                        if let Some(error) = video.interruption {
                            crate::report(
                                app,
                                &tr_format!(
                                    "録画が中断されました。途中までの映像を保存しました。\n{error}",
                                    "Recording was interrupted. The available video was saved.\n{error}",
                                )
                                    .into(),
                            );
                        }
                    } else if from_library {
                        let _ = windows::show_library(app);
                    }
                }
                Err(error) => {
                    let _ = windows::show_library(app);
                    crate::report(app, &error);
                }
            }
        });
    if let Err(e) = spawn {
        app.state::<AppState>().recorder.clear(id);
        return Err(e.into());
    }
    Ok(())
}

#[cfg(not(any(target_os = "macos", windows)))]
pub fn start(_: &AppHandle, _: u64, _: Display, _: Region, _: Option<Target>, _: Options, _: bool) -> Result<()> {
    Err(tr!(
        "録画には macOS または Windows が必要です",
        "Recording requires macOS or Windows."
    )
    .into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 未指定なら音声なしで登録し不明な音源は拒否する() {
        let mut json = serde_json::json!({"fps": 30, "cursor": true, "maxHeight": 1080});
        let options: Options = serde_json::from_value(json.clone()).unwrap();
        assert_eq!(options.audio, Audio::None);
        for audio in [Audio::None, Audio::Microphone, Audio::System, Audio::Both] {
            let recorder = Recorder::default();
            json["audio"] = serde_json::to_value(audio).unwrap();
            let options = serde_json::from_value(json.clone()).unwrap();
            let _rx = recorder.reserve(7, options).unwrap();
            assert_eq!(recorder.current().unwrap().audio, audio);
        }
        json["audio"] = serde_json::json!("invalid");
        assert!(serde_json::from_value::<Options>(json).is_err());
    }

    #[test]
    fn 操作パネルを待つ間とカウントダウン中に取り消せる() {
        let recorder = Recorder::default();
        let rx = recorder.reserve(1, Options::default()).unwrap();
        recorder.control(None, Control::Stop);
        assert!(!countdown(&rx, |_, _| unreachable!()).unwrap());
        recorder.control(Some(1), Control::Ready);
        assert!(!countdown(&rx, |phase, t| {
            assert_eq!((phase, t), (Phase::Countdown, 3));
            recorder.control(Some(1), Control::Stop);
        })
        .unwrap());
    }

    #[test]
    fn 一時停止キーは録画中と一時停止中だけ操作を送る() {
        let recorder = Recorder::default();
        recorder.toggle_pause();
        let rx = recorder.reserve(5, Options::default()).unwrap();
        for phase in [
            Phase::Countdown,
            Phase::Starting,
            Phase::Recording,
            Phase::Paused,
            Phase::Resuming,
            Phase::Saving,
        ] {
            lock(&recorder.inner).active.as_mut().unwrap().state.phase = phase;
            recorder.toggle_pause();
            let expected = match phase {
                Phase::Recording => Some(Control::Pause),
                Phase::Paused => Some(Control::Resume),
                _ => None,
            };
            assert_eq!(rx.try_recv().ok().map(|v| v.0), expected);
        }
    }

    #[test]
    fn 二重起動と古い操作を拒否し保存が済むまで終了を保留する() {
        let recorder = Recorder::default();
        let rx = recorder.reserve(7, Options { limit_seconds: Some(10), ..Options::default() }).unwrap();
        assert_eq!(recorder.current().unwrap().limit_seconds, Some(10));
        assert!(recorder.reserve(8, Options::default()).is_err());
        assert!(recorder.before_restart().is_err());
        assert!(!recorder.control(Some(6), Control::Stop));
        assert_eq!(recorder.current().unwrap().id, 7);
        assert!(rx.try_recv().is_err());
        assert!(!recorder.request_quit());
        assert_eq!(rx.recv().unwrap().0, Control::Stop);
        assert!(recorder.clear(7));
        assert!(recorder.request_quit());
        assert!(recorder.reserve(9, Options::default()).is_err());
        recorder.cancel_exit();
        assert!(recorder.reserve(10, Options::default()).is_ok());
        assert!(recorder.current().unwrap().limit_seconds.is_none());
    }
}
