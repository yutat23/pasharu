//! 画面（TypeScript）から呼び出す処理。

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State, WebviewWindow};
use tauri_plugin_dialog::DialogExt;

use crate::capture::{self, Region};
use crate::store::Shot;
use crate::{lock, platform, windows, Action, AppState, SHORTCUTS};

type CommandResult<T> = Result<T, String>;

fn text(e: impl std::fmt::Display) -> String {
    e.to_string()
}

#[derive(Debug, Clone, Serialize)]
pub struct Preview {
    pub shot: Shot,
    pub copied: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    can_capture: bool,
    failed_shortcuts: Vec<String>,
    region_shortcut: &'static str,
    mac: bool,
}

#[tauri::command(async)]
pub fn list_shots(state: State<AppState>) -> CommandResult<Vec<Shot>> {
    state.store.list().map_err(text)
}

fn changed(app: &AppHandle, result: crate::Result<()>) -> CommandResult<()> {
    result.map_err(text)?;
    app.emit("shots-changed", ()).map_err(text)
}

#[tauri::command(async)]
pub fn rename_shot(app: AppHandle, state: State<AppState>, id: i64, name: String) -> CommandResult<()> {
    changed(&app, state.store.rename(id, &name))
}

#[tauri::command(async)]
pub fn set_favorite(app: AppHandle, state: State<AppState>, id: i64, on: bool) -> CommandResult<()> {
    changed(&app, state.store.set_favorite(id, on))
}

#[tauri::command(async)]
pub fn set_trashed(app: AppHandle, state: State<AppState>, id: i64, on: bool) -> CommandResult<()> {
    changed(&app, state.store.set_trashed(id, on))
}

#[tauri::command(async)]
pub fn delete_forever(app: AppHandle, state: State<AppState>, id: i64) -> CommandResult<()> {
    changed(&app, state.store.delete_forever(id))
}

#[tauri::command(async)]
pub fn copy_shot(state: State<AppState>, id: i64) -> CommandResult<()> {
    let image = image::open(state.store.image_path(id)).map_err(text)?.to_rgba8();
    crate::copy_image(&image).map_err(text)
}

/// 保存先を選んで書き出す。取り消したときは `false`。
#[tauri::command(async)]
pub fn save_shot(app: AppHandle, state: State<AppState>, id: i64) -> CommandResult<bool> {
    let shot = state.store.get(id).map_err(text)?;
    platform::activate_self(&app);
    let chosen = app
        .dialog()
        .file()
        .set_file_name(format!("{}.png", file_name(&shot.name)))
        .add_filter("PNG", &["png"])
        .blocking_save_file();
    let Some(path) = chosen else { return Ok(false) };
    std::fs::copy(state.store.image_path(id), path.into_path().map_err(text)?).map_err(text)?;
    Ok(true)
}

/// ファイル名に使えない文字を置き換える。
fn file_name(name: &str) -> String {
    name.chars()
        .map(|c| if c.is_control() || r#"/\:*?"<>|"#.contains(c) { '_' } else { c })
        .collect()
}

#[tauri::command(async)]
pub fn copy_text(value: String) -> CommandResult<()> {
    arboard::Clipboard::new().and_then(|mut c| c.set_text(value)).map_err(text)
}

#[tauri::command]
pub fn start_capture(app: AppHandle) {
    crate::perform(&app, Action::Region);
}

#[tauri::command]
pub fn open_library(app: AppHandle) {
    crate::perform(&app, Action::Library);
}

#[tauri::command]
pub fn status(state: State<AppState>) -> Status {
    Status {
        can_capture: platform::can_capture(),
        failed_shortcuts: lock(&state.failed_shortcuts).clone(),
        region_shortcut: SHORTCUTS[0],
        mac: cfg!(target_os = "macos"),
    }
}

#[tauri::command]
pub fn request_access() {
    platform::request_capture_access();
}

#[tauri::command]
pub fn restart(app: AppHandle) {
    app.restart();
}

#[tauri::command]
pub fn overlay_session(state: State<AppState>) -> Option<u64> {
    lock(&state.session).as_ref().filter(|s| !s.frames.is_empty()).map(|s| s.id)
}

#[tauri::command(async)]
pub fn overlay_ready(window: WebviewWindow, state: State<AppState>, session: u64, index: usize) -> CommandResult<()> {
    let cursor = platform::cursor(window.app_handle());
    let focus = match lock(&state.session).as_ref() {
        Some(s) if s.id == session => s.frames.get(index).is_some_and(|f| f.contains(cursor)),
        // すでに中止されている
        _ => return Ok(()),
    };
    windows::show_overlay(&window, focus).map_err(text)
}

#[tauri::command(async)]
pub fn finish_region(app: AppHandle, index: usize, region: Region) -> CommandResult<()> {
    let Some(session) = crate::end_region(&app) else { return Ok(()) };
    let result = session
        .frames
        .get(index)
        .ok_or_else(|| "撮影した画面が見つかりません".into())
        .and_then(|f| capture::crop(&f.image, region))
        .and_then(|image| crate::finish_capture(&app, image));
    // 選択画面はもう閉じているので、エラーはダイアログで伝える
    if let Err(e) = result {
        crate::report(&app, &e);
    }
    Ok(())
}

#[tauri::command(async)]
pub fn cancel_region(app: AppHandle) {
    crate::end_region(&app);
}

#[tauri::command]
pub fn current_preview(state: State<AppState>) -> Option<Preview> {
    lock(&state.preview).clone()
}

#[tauri::command(async)]
pub fn preview_ready(window: WebviewWindow) -> CommandResult<()> {
    windows::show_preview(&window).map_err(text)
}

#[tauri::command(async)]
pub fn close_preview(window: WebviewWindow) -> CommandResult<()> {
    window.hide().map_err(text)
}

#[cfg(test)]
mod tests {
    #[test]
    fn ファイル名に使えない文字を置き換える() {
        assert_eq!(super::file_name("a/b:c 予約?"), "a_b_c 予約_");
    }
}
