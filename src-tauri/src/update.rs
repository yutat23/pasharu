//! 自動アップデート。GitHub のリリースにある latest.json を確認し、署名を検証してから入れ替える。
//!
//! 常駐中は画面が閉じていて画面側のタイマーが止まることがあるので、確認はここで行う。

use std::sync::Mutex;
use std::time::Duration;

use serde::Serialize;
use tauri::menu::MenuItem;
use tauri::{AppHandle, Emitter, Manager, Wry};
use tauri_plugin_updater::{Update, UpdaterExt};

use crate::{lock, windows, AppState, Result};

const FIRST_CHECK: Duration = Duration::from_secs(5);
const INTERVAL: Duration = Duration::from_secs(6 * 60 * 60);
const AUTO_KEY: &str = "auto_update";

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(tag = "phase", rename_all = "camelCase")]
pub enum Phase {
    #[default]
    Idle,
    Checking,
    Latest,
    Available { version: String },
    /// `progress` は 0〜1。大きさが分からなければ `None`
    Downloading { version: String, progress: Option<f64> },
    Installing { version: String },
    CheckFailed { message: String },
    InstallFailed { version: String, message: String },
}

impl Phase {
    fn is_busy(&self) -> bool {
        matches!(self, Self::Checking | Self::Downloading { .. } | Self::Installing { .. })
    }

    /// 更新を始められるときの、新しいバージョン。
    fn ready(&self) -> Option<&str> {
        match self {
            Self::Available { version } | Self::InstallFailed { version, .. } => Some(version),
            _ => None,
        }
    }
}

#[derive(Default)]
pub struct Updates {
    phase: Mutex<Phase>,
    pending: Mutex<Option<Update>>,
    menu: Mutex<Option<MenuItem<Wry>>>,
}

#[derive(Serialize)]
pub struct UpdateStatus {
    #[serde(flatten)]
    phase: Phase,
    current: String,
    auto: bool,
}

pub fn status(app: &AppHandle) -> UpdateStatus {
    let state = app.state::<AppState>();
    let phase = lock(&state.updates.phase).clone();
    UpdateStatus { phase, current: app.package_info().version.to_string(), auto: is_auto(app) }
}

fn is_auto(app: &AppHandle) -> bool {
    app.state::<AppState>().store.setting(AUTO_KEY).ok().flatten().as_deref() != Some("off")
}

pub fn set_auto(app: &AppHandle, on: bool) -> Result<()> {
    app.state::<AppState>().store.set_setting(AUTO_KEY, if on { "on" } else { "off" })
}

/// メニューの項目を、更新の状態に合わせて書き換えられるようにする。
pub fn attach_menu(app: &AppHandle, item: MenuItem<Wry>) {
    *lock(&app.state::<AppState>().updates.menu) = Some(item);
}

fn set_phase(app: &AppHandle, phase: Phase) {
    *lock(&app.state::<AppState>().updates.phase) = phase;
    refresh_menu(app);
    let _ = app.emit("update-changed", ());
}

pub fn refresh_menu(app: &AppHandle) {
    let updates = &app.state::<AppState>().updates;
    let label = match lock(&updates.phase).ready() {
        Some(version) => tr_format!("バージョン {version} に更新…", "Update to {version}…"),
        None => MENU_LABEL.get().to_owned(),
    };
    let menu = lock(&updates.menu).clone();
    if let Some(item) = menu {
        let _ = item.set_text(label);
    }
}

pub const MENU_LABEL: crate::i18n::Label = crate::i18n::Label("アップデートを確認", "Check for updates");

/// 起動直後と、その後は一定の間隔で確認する。
pub fn start(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(FIRST_CHECK);
        loop {
            if is_auto(&app) {
                tauri::async_runtime::block_on(check(&app, false));
            }
            std::thread::sleep(INTERVAL);
        }
    });
}

/// 新しいバージョンを探す。自動の確認では、失敗しても画面に出さない。
pub async fn check(app: &AppHandle, manual: bool) {
    let before = {
        let state = app.state::<AppState>();
        let mut phase = lock(&state.updates.phase);
        if phase.is_busy() {
            return;
        }
        std::mem::replace(&mut *phase, Phase::Checking)
    };
    set_phase(app, Phase::Checking);
    let found = async { app.updater()?.check().await }.await;
    let next = match found {
        Ok(update) => {
            let phase = match &update {
                Some(u) => Phase::Available { version: u.version.clone() },
                None => Phase::Latest,
            };
            *lock(&app.state::<AppState>().updates.pending) = update;
            phase
        }
        Err(e) => {
            eprintln!("pasharu: アップデートを確認できませんでした: {e}");
            if manual {
                Phase::CheckFailed { message: e.to_string() }
            } else {
                before
            }
        }
    };
    set_phase(app, next);
}

/// ダウンロードして入れ替え、再起動する。成功したら戻らない。
pub async fn install(app: &AppHandle) {
    let update = {
        let state = app.state::<AppState>();
        let mut phase = lock(&state.updates.phase);
        let Some(version) = phase.ready().map(str::to_owned) else { return };
        let Some(update) = lock(&state.updates.pending).clone() else { return };
        *phase = Phase::Downloading { version, progress: None };
        update
    };
    let version = update.version.clone();
    if let Err(e) = replace(app, &update).await {
        eprintln!("pasharu: アップデートに失敗しました: {e}");
        set_phase(app, Phase::InstallFailed { version, message: explain(&e) });
    }
}

fn explain(error: &crate::Error) -> String {
    use tauri_plugin_updater::Error;
    match error.downcast_ref::<Error>() {
        Some(Error::Minisign(_)) => tr!(
            "ダウンロードしたファイルの署名を確認できませんでした",
            "Couldn’t verify the downloaded file’s signature.",
        )
        .into(),
        Some(Error::Reqwest(_) | Error::Network(_)) => tr!(
            "ダウンロードできませんでした。通信を確認してください",
            "Download failed. Check your connection.",
        )
        .into(),
        _ => error.to_string(),
    }
}

async fn replace(app: &AppHandle, update: &Update) -> Result<()> {
    let version = &update.version;
    set_phase(app, Phase::Downloading { version: version.clone(), progress: None });
    let mut received = 0;
    let mut shown = 0;
    let bytes = update
        .download(
            |chunk, total| {
                received += chunk as u64;
                let Some(total) = total.filter(|t| *t > 0) else { return };
                // 細切れに届くたびに画面へ送らず、1% 進むごとに知らせる
                let percent = received.min(total) * 100 / total;
                if percent > shown {
                    shown = percent;
                    let progress = Some(percent as f64 / 100.0);
                    set_phase(app, Phase::Downloading { version: version.clone(), progress });
                }
            },
            || {},
        )
        .await?;
    set_phase(app, Phase::Installing { version: version.clone() });
    let state = app.state::<AppState>();
    crate::scroll::before_restart(app)?;
    state.recorder.before_restart()?;
    // Windows では、インストーラーを起動した時点でアプリが終わり、入れ替えたあとに起動し直される
    if let Err(e) = windows::save_editor(app, None).and_then(|_| update.install(bytes).map_err(Into::into)) {
        state.recorder.cancel_exit();
        return Err(e);
    }
    app.restart();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 更新を始められるのは見つかったあとと失敗したあとだけ() {
        let version = || "1.2.3".to_owned();
        assert_eq!(Phase::Available { version: version() }.ready(), Some("1.2.3"));
        let failed = Phase::InstallFailed { version: version(), message: String::new() };
        assert_eq!(failed.ready(), Some("1.2.3"));
        for phase in [Phase::Idle, Phase::Latest, Phase::Installing { version: version() }] {
            assert_eq!(phase.ready(), None);
        }
    }

    #[test]
    fn 画面に渡す形() {
        let status = UpdateStatus {
            phase: Phase::Downloading { version: "1.2.3".into(), progress: Some(0.5) },
            current: "1.0.0".into(),
            auto: true,
        };
        assert_eq!(
            serde_json::to_value(status).unwrap(),
            serde_json::json!({ "phase": "downloading", "version": "1.2.3", "progress": 0.5, "current": "1.0.0", "auto": true })
        );
    }
}
