//! 連続して撮影する間は WebView を再利用し、非表示が続いたら破棄する。
//! 編集画面、ピン留め、録画中の操作パネルは対象外。

use std::{
    collections::HashMap,
    sync::{atomic::Ordering, Mutex},
    time::{Duration, Instant},
};
use tauri::{async_runtime, AppHandle, Manager};

use crate::{lock, AppState};

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum Group {
    Library,
    Preview,
    Overlay,
}

impl Group {
    fn includes(self, label: &str) -> bool {
        match self {
            Self::Library => label == "library",
            Self::Preview => label == "preview",
            Self::Overlay => label.starts_with("overlay-"),
        }
    }
}

#[derive(Default)]
pub struct Idle {
    tasks: Mutex<HashMap<Group, (u64, async_runtime::JoinHandle<()>)>>,
    closing: Mutex<()>,
}

/// 再表示の直前に呼ぶ。破棄が始まっていれば、同じラベルを再度使えるまで待つ。
/// ウィンドウを作成する側のワーカースレッドでのみ呼ぶ。
pub fn reuse(app: &AppHandle, group: Group) {
    let state = app.state::<AppState>();
    if let Some((_, task)) = lock(&state.idle.tasks).remove(&group) {
        task.abort();
    }
    drop(lock(&state.idle.closing));
}

pub fn schedule(app: &AppHandle, group: Group) {
    let seconds = match group {
        _ if app.state::<AppState>().settings.resident().release_early => 3,
        Group::Preview | Group::Overlay => 30,
        Group::Library => 60,
    };
    after(app, group, Duration::from_secs(seconds));
}

pub(super) fn after(app: &AppHandle, group: Group, delay: Duration) {
    let state = app.state::<AppState>();
    let id = state.next_session.fetch_add(1, Ordering::Relaxed);
    let mut tasks = lock(&state.idle.tasks);
    let handle = app.clone();
    let task = async_runtime::spawn(async move {
        tokio::time::sleep(delay).await;
        let _ = async_runtime::spawn_blocking(move || release(&handle, group, id)).await;
    });
    if let Some((_, old)) = tasks.insert(group, (id, task)) {
        old.abort();
    }
}

fn release(app: &AppHandle, group: Group, id: u64) {
    let state = app.state::<AppState>();
    let _closing = lock(&state.idle.closing);
    {
        let mut tasks = lock(&state.idle.tasks);
        if tasks.get(&group).map(|(current, _)| *current) != Some(id) {
            return;
        }
        tasks.remove(&group);
    }
    // 動画の書き出しを中止するボタンと進捗の通知先を残す。
    if group == Group::Library && state.recorder.exporting() {
        schedule(app, group);
        return;
    }
    if (group == Group::Overlay && lock(&state.session).is_some())
        || (group == Group::Preview && lock(&state.preview).is_some())
    {
        return;
    }
    let mut retiring = Vec::new();
    for (label, window) in app.webview_windows() {
        if group.includes(&label) && matches!(window.is_visible(), Ok(false)) && window.destroy().is_ok() {
            retiring.push(label);
        }
    }
    // destroy はメインスレッドへの依頼。破棄の通知が届く前のハンドルを返さない。
    let deadline = Instant::now() + Duration::from_secs(2);
    while retiring
        .iter()
        .any(|label| app.get_webview_window(label).is_some())
        && Instant::now() < deadline
    {
        std::thread::sleep(Duration::from_millis(5));
    }
}
