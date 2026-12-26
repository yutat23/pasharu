//! 画面（TypeScript）から呼び出す処理。

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State, WebviewWindow};
use tauri_plugin_dialog::DialogExt;

use crate::capture::{self, Region};
use crate::store::Shot;
use crate::update::{self, UpdateStatus};
use crate::{image_io, lock, platform, recording, windows, Action, AppState};

type CommandResult<T> = Result<T, String>;

fn text(e: impl std::fmt::Display) -> String {
    e.to_string()
}

#[derive(Debug, Clone, Serialize)]
pub struct Preview {
    pub shot: Shot,
    pub copied: Option<bool>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    language: crate::i18n::Language,
    can_capture: bool,
    photo: crate::photo::Preferences,
    resident: crate::settings::Resident,
    shortcuts: Vec<crate::settings::Binding>,
    can_repeat: bool,
    can_repeat_window: bool,
    recording: Option<recording::Status>,
    scrolling: bool,
    mac: bool,
}

#[tauri::command(async)]
pub fn list_shots(state: State<AppState>, current: Option<i64>) -> CommandResult<Vec<Shot>> {
    match current {
        Some(id) => state.store.recent(id),
        None => state.store.list(),
    }
    .map_err(text)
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
pub fn set_favorite(app: AppHandle, state: State<AppState>, ids: Vec<i64>, on: bool) -> CommandResult<()> {
    changed(&app, state.store.set_favorite(&ids, on))
}

#[tauri::command(async)]
pub fn set_trashed(app: AppHandle, state: State<AppState>, ids: Vec<i64>, on: bool) -> CommandResult<()> {
    if on {
        let target = if ids.len() == 1 { ids.first().copied() } else { None };
        windows::save_editor(&app, target).map_err(text)?;
    }
    state.store.set_trashed(&ids, on).map_err(text)?;
    if on {
        crate::pin::close(&app, &ids);
        let preview = lock(&state.preview).as_ref().map(|p| p.shot.id);
        if let Some(id) = preview.filter(|id| ids.contains(id)) {
            let _ = windows::close_preview(&app, Some(id));
        }
    }
    app.emit("shots-changed", ()).map_err(text)
}

#[tauri::command(async)]
pub fn delete_forever(app: AppHandle, state: State<AppState>, id: i64) -> CommandResult<()> {
    if windows::save_editor(&app, Some(id)).map_err(text)? == Some(id) {
        return Err(tr!(
            "この画像を編集画面で閉じてから、完全に削除してください",
            "Close this image in the editor before deleting it permanently.",
        )
        .into());
    }
    changed(&app, state.store.delete_forever(id))?;
    crate::collect_pictures(&app);
    Ok(())
}

#[tauri::command(async)]
pub fn copy_shot(window: WebviewWindow, state: State<AppState>, id: i64) -> CommandResult<()> {
    if state.store.get(id).map_err(text)?.video.is_some() {
        let path = state.store.video_path(id);
        if !path.is_file() {
            return Err(tr!("録画ファイルが見つかりません", "Recording file not found.").into());
        }
        return arboard::Clipboard::new().and_then(|mut c| c.set().file_list(&[path])).map_err(text);
    }
    if window.label() != "editor" {
        windows::save_editor(window.app_handle(), Some(id)).map_err(text)?;
    }
    let image = image::open(state.store.output_path(id).map_err(text)?).map_err(text)?.into_rgba8();
    crate::copy_image(&image).map_err(text)
}

/// 画像の ID を受け付けず、呼び出し元の一時編集画面にだけ一度渡す。
#[tauri::command]
pub fn take_draft(window: WebviewWindow, state: State<AppState>) -> CommandResult<tauri::ipc::Response> {
    lock(&state.drafts)
        .remove(window.label())
        .map(tauri::ipc::Response::new)
        .ok_or_else(|| {
            tr!(
                "一時編集の画像が見つかりません。もう一度撮影してください",
                "The temporary image is unavailable. Capture it again."
            )
            .to_owned()
        })
}

/// 編集や比較で合成した PNG を履歴に追加せずにコピーする。
#[tauri::command(async)]
pub fn copy_rendered(window: WebviewWindow, request: tauri::ipc::Request) -> CommandResult<()> {
    if window.label() != "library" && !window.label().starts_with("draft-") {
        return Err(tr!(
            "一時編集または比較画面から実行してください",
            "Use the temporary editor or comparison window."
        )
        .into());
    }
    let tauri::ipc::InvokeBody::Raw(bytes) = request.body() else {
        return Err(tr!("コピーする画像がありません", "There is no image to copy.").into());
    };
    let image = image_io::rendered_png(bytes).map_err(text)?;
    #[cfg(feature = "webview-test")]
    if let Some(copied) = window.try_state::<crate::webview_test::Clipboard>() {
        *lock(&copied.0) = Some(image);
        return Ok(());
    }
    crate::copy_image(&image).map_err(text)
}

/// 保存先を選んで書き出す。取り消したときは `false`。
#[tauri::command(async)]
pub fn save_shot(window: WebviewWindow, app: AppHandle, state: State<AppState>, id: i64, jpeg: bool) -> CommandResult<bool> {
    let shot = state.store.get(id).map_err(text)?;
    platform::activate_self(&app);
    let (format, extensions): (_, &[&str]) = if shot.video.is_some() {
        ("MP4", &["mp4"])
    } else if jpeg {
        ("JPEG", &["jpg", "jpeg"])
    } else {
        ("PNG", &["png"])
    };
    let name = format!("{}.{}", file_name(&shot.name), extensions[0]);
    let chosen = app.dialog().file().set_file_name(name).add_filter(format, extensions).blocking_save_file();
    let Some(path) = chosen else { return Ok(false) };
    let dest = path.into_path().map_err(text)?;
    if shot.video.is_some() {
        image_io::export(&state.store.video_path(id), &dest, false).map_err(text)?;
    } else {
        if window.label() != "editor" {
            windows::save_editor(&app, Some(id)).map_err(text)?;
        }
        let source = state.store.output_path(id).map_err(text)?;
        image_io::export(&source, &dest, jpeg).map_err(text)?;
    }
    Ok(true)
}

/// 読み込んだ画像は元ファイルやクリップボードを変更せずに履歴へ追加する。
#[tauri::command(async)]
pub fn import_image(app: AppHandle, state: State<AppState>, clipboard: bool) -> CommandResult<Option<i64>> {
    let Some((image, name)) = pick_image(&app, clipboard)? else { return Ok(None) };
    let now = chrono::Local::now();
    let name = name.unwrap_or_else(|| {
        now.format(tr!(
            "クリップボード %Y-%m-%d %H.%M.%S",
            "Clipboard %Y-%m-%d %H.%M.%S"
        ))
        .to_string()
    });
    let shot = state
        .store
        .insert(&image, &name, now.timestamp_millis())
        .map_err(text)?;
    app.emit("shots-changed", ()).map_err(text)?;
    Ok(Some(shot.id))
}

fn pick_image(app: &AppHandle, clipboard: bool) -> CommandResult<Option<(image::RgbaImage, Option<String>)>> {
    Ok(Some(if clipboard {
        (image_io::clipboard().map_err(text)?, None)
    } else {
        let picked = app
            .dialog()
            .file()
            .add_filter(tr!("画像", "Images"), &["png", "jpg", "jpeg"])
            .blocking_pick_file();
        let Some(path) = picked else { return Ok(None) };
        let path = path.into_path().map_err(text)?;
        let name = path.file_stem().map(|s| s.to_string_lossy().into_owned());
        (image_io::read(&path).map_err(text)?, name)
    }))
}

#[derive(serde::Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum PictureSource {
    Clipboard,
    File,
    Dropped { ticket: u64 },
    History { shot: crate::transform::Input },
}

/// 最近の画像も必ず注釈を反映した状態で取り込む。取り込み自体では履歴に別の画像を増やさない。
#[tauri::command(async)]
pub fn add_picture(window: WebviewWindow, source: PictureSource) -> CommandResult<Option<crate::store::Picture>> {
    if window.label() != "editor" {
        return Err(tr!(
            "編集画面から画像を選んでください",
            "Choose an image in the editor."
        )
        .into());
    }
    let state = window.state::<AppState>();
    let image = match source {
        PictureSource::History { shot } => shot.read(&state.store).map_err(text)?,
        PictureSource::Dropped { ticket } => state.drops.picture(ticket).map_err(text)?,
        _ => {
            let Some((image, _)) = pick_image(window.app_handle(), matches!(source, PictureSource::Clipboard))?
                else { return Ok(None) };
            image
        }
    };
    state.store.add_picture(image).map(Some).map_err(text)
}

#[tauri::command(async)]
pub fn load_edits(state: State<AppState>, id: i64) -> CommandResult<Option<String>> {
    state.store.edits(id).map_err(text)
}

/// 本文は、画像 ID（8 バイト）、JSON の長さ（4 バイト）、JSON、PNG の順。数値はリトルエンディアン。
/// 大きな画像を JSON に変換せずに受け取るため、独自の並びにしている。
#[tauri::command(async)]
pub fn save_edits(app: AppHandle, state: State<AppState>, request: tauri::ipc::Request) -> CommandResult<()> {
    let tauri::ipc::InvokeBody::Raw(body) = request.body() else {
        return Err(tr!("編集内容の形式が正しくありません", "Invalid edit data.").into());
    };
    let (id, edits, png) =
        parse_edits(body).ok_or(tr!("編集内容の形式が正しくありません", "Invalid edit data."))?;
    changed(&app, state.store.save_edits(id, edits, png))
}

fn parse_edits(body: &[u8]) -> Option<(i64, &str, &[u8])> {
    let (id, rest) = body.split_first_chunk::<8>()?;
    let (length, rest) = rest.split_first_chunk::<4>()?;
    let (json, png) = rest.split_at_checked(u32::from_le_bytes(*length) as usize)?;
    Some((i64::from_le_bytes(*id), std::str::from_utf8(json).ok()?, png))
}

#[tauri::command(async)]
pub fn clear_edits(app: AppHandle, state: State<AppState>, id: i64) -> CommandResult<()> {
    changed(&app, state.store.clear_edits(id))
}

#[tauri::command(async)]
pub fn open_editor(app: AppHandle, state: State<AppState>, id: i64) -> CommandResult<()> {
    let shot = state.store.get(id).map_err(text)?;
    if shot.trashed {
        return Err(tr!(
            "ごみ箱の画像は元に戻してから編集してください",
            "Restore the image from Trash before editing it."
        )
        .into());
    }
    if shot.video.is_some() {
        return Err(tr!(
            "録画は静止画として編集できません",
            "You can’t edit a recording as a still image."
        )
        .into());
    }
    *lock(&state.editing) = Some(id);
    windows::show_editor(&app).map_err(text)
}

#[tauri::command(async)]
pub fn play_video(state: State<AppState>, id: i64) -> CommandResult<()> {
    if state.store.get(id).map_err(text)?.video.is_none() {
        return Err(tr!("録画を選んでください", "Select a recording.").into());
    }
    platform::play_video(&state.store.video_path(id)).map_err(text)
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Font {
    /// CSS で指定する名前
    family: String,
    /// 画面に出す名前だけを表示言語に合わせ、保存済みのフォント指定を保つ
    label: String,
}

/// このパソコンで使えるフォント。
#[tauri::command(async)]
pub fn list_fonts() -> Vec<Font> {
    use std::sync::OnceLock;
    static JA: OnceLock<Vec<Font>> = OnceLock::new();
    static EN: OnceLock<Vec<Font>> = OnceLock::new();
    let english = crate::i18n::english();
    let fonts = if english { &EN } else { &JA };
    fonts
        .get_or_init(|| {
            let mut db = fontdb::Database::new();
            db.load_system_fonts();
            font_list(db.faces().map(|f| f.families.as_slice()), english)
        })
        .clone()
}

fn font_list<'a>(faces: impl Iterator<Item = &'a [(String, fontdb::Language)]>, english: bool) -> Vec<Font> {
    use fontdb::Language::{English_UnitedStates, Japanese_Japan};
    let preferred = if english {
        English_UnitedStates
    } else {
        Japanese_Japan
    };
    let mut fonts: Vec<Font> = faces
        .filter_map(|names| {
            let (family, _) = names.first()?;
            // 「.」で始まるのは OS 内部用のフォント
            if family.starts_with('.') {
                return None;
            }
            let label = names.iter().find(|n| n.1 == preferred).map_or(family, |n| &n.0);
            Some(Font { family: family.clone(), label: label.clone() })
        })
        .collect();
    fonts.sort_by_cached_key(|f| {
        (
            f.label.is_ascii() != english,
            f.label.to_lowercase(),
            f.family.clone(),
        )
    });
    fonts.dedup_by(|a, b| a.family == b.family);
    fonts
}

/// 編集画面で開く画像。
#[tauri::command]
pub fn editor_target(state: State<AppState>) -> Option<i64> {
    *lock(&state.editing)
}

/// 終了や更新の前に、編集画面の保存が終わったことを伝える。
#[tauri::command]
pub fn editor_flushed(window: WebviewWindow, state: State<AppState>, request: u64, saved: bool, current: Option<i64>) {
    if window.label() != "editor" {
        return;
    }
    if let Some((_, waiter)) = lock(&state.flush_waiter).take_if(|(id, _)| *id == request) {
        let _ = waiter.send(windows::EditorReply { saved, current });
    }
}

/// ファイル名に使えない文字を置き換える。
pub(crate) fn file_name(name: &str) -> String {
    name.chars()
        .map(|c| if c.is_control() || r#"/\:*?"<>|"#.contains(c) { '_' } else { c })
        .collect()
}

#[tauri::command(async)]
pub fn copy_text(value: String) -> CommandResult<()> {
    arboard::Clipboard::new().and_then(|mut c| c.set_text(value)).map_err(text)
}

#[tauri::command]
pub fn start_capture(app: AppHandle, mode: Action, delay: Option<u32>) {
    crate::launch(&app, mode, true, delay.unwrap_or_default());
}

#[tauri::command]
pub fn open_library(app: AppHandle) {
    crate::perform(&app, Action::Library);
}

#[tauri::command]
pub fn status(state: State<AppState>) -> Status {
    Status {
        language: state.settings.language(),
        can_capture: platform::can_capture(),
        photo: state.settings.photo(),
        resident: state.settings.resident(),
        shortcuts: state.settings.bindings(),
        can_repeat: lock(&state.last_region).is_some(),
        can_repeat_window: lock(&state.last_window).is_some(),
        recording: state.recorder.current(),
        scrolling: lock(&state.scroll).is_some(),
        mac: cfg!(target_os = "macos"),
    }
}

#[tauri::command]
pub fn request_access(app: AppHandle) {
    platform::request_capture_access(&app.config().identifier);
}

#[tauri::command(async)]
pub fn open_preferences(app: AppHandle, shortcuts: bool) -> CommandResult<()> {
    windows::show_settings(&app, shortcuts).map_err(text)
}

#[tauri::command]
pub fn update_status(app: AppHandle) -> UpdateStatus {
    update::status(&app)
}

#[tauri::command]
pub async fn check_update(app: AppHandle) {
    update::check(&app, true).await;
}

#[tauri::command]
pub async fn install_update(app: AppHandle) {
    update::install(&app).await;
}

#[tauri::command]
pub fn set_auto_update(app: AppHandle, on: bool) -> CommandResult<()> {
    update::set_auto(&app, on).map_err(text)
}

#[tauri::command(async)]
pub fn restart(app: AppHandle, state: State<AppState>) -> CommandResult<()> {
    crate::scroll::before_restart(&app).map_err(text)?;
    state.recorder.before_restart().map_err(text)?;
    if let Err(e) = windows::save_editor(&app, None) {
        state.recorder.cancel_exit();
        return Err(text(e));
    }
    app.restart();
}

#[tauri::command(async)]
pub fn start_recording(app: AppHandle, session: u64, index: usize, region: Region, options: recording::Options) {
    let Some(current) = crate::end_region(&app, session) else { return };
    let from_library = current.from_library;
    let display = current.frames.get(index).map(|frame| frame.display);
    drop(current);
    let result = display
        .ok_or_else(|| {
            crate::Error::from(tr!(
                "録画する画面が見つかりません",
                "The display to record is unavailable.",
            ))
        })
        .and_then(|d| recording::start(&app, session, d, region, options, from_library));
    if let Err(e) = result {
        if from_library {
            let _ = windows::show_library(&app);
        }
        crate::report(&app, &e);
    }
}

#[tauri::command]
pub fn recording_control(window: WebviewWindow, state: State<AppState>, session: u64, control: recording::Control) {
    if window.label() == recording::label(session) {
        state.recorder.control(Some(session), control);
    }
}

#[tauri::command]
pub fn overlay_session(state: State<AppState>) -> Option<crate::Overlay> {
    lock(&state.session).as_ref().filter(|s| !s.frames.is_empty()).map(|s| s.info)
}

#[tauri::command(async)]
pub fn window_targets(state: State<AppState>, session: u64, index: usize) -> CommandResult<Vec<(usize, Region)>> {
    let (display, targets) = {
        let guard = lock(&state.session);
        let current = guard
            .as_ref()
            .filter(|s| s.info.id == session)
            .ok_or(tr!("撮影は終了しました", "The capture session has ended.",))?;
        (
            current
                .frames
                .get(index)
                .ok_or(tr!("画面が見つかりません", "Display not found."))?
                .display,
            current.targets.clone(),
        )
    };
    let windows = targets.get_or_init(|| capture::targets().map_err(text)).as_ref().map_err(text)?;
    Ok(windows.iter().enumerate().filter_map(|(i, w)| w.highlight(display).map(|r| (i, r))).collect())
}

#[tauri::command(async)]
pub fn overlay_ready(window: WebviewWindow, state: State<AppState>, session: u64, index: usize) -> CommandResult<()> {
    let cursor = platform::cursor(window.app_handle());
    let focus = match lock(&state.session).as_ref() {
        Some(s) if s.info.id == session && index < s.frames.len() => s.frames[index].display.contains(cursor),
        // すでに中止されている
        _ => return Ok(()),
    };
    windows::show_overlay(&window, focus).map_err(text)?;
    if lock(&state.session).is_none() {
        let _ = window.hide();
    }
    Ok(())
}

#[tauri::command(async)]
pub fn finish_region(app: AppHandle, session: u64, index: usize, region: Region, target: Option<usize>, output: Option<crate::photo::Output>) -> CommandResult<()> {
    let Some(current) = crate::end_region(&app, session) else { return Ok(()) };
    let mut prefs = current.info.photo;
    if let Some(output) = output {
        prefs.output = output;
    }
    let result = (|| -> crate::Result<_> {
        let frame = current.frames.into_iter().nth(index).ok_or(tr!(
            "撮影した画面が見つかりません",
            "The captured display is unavailable.",
        ))?;
        if let Some(n) = target {
            drop(frame);
            let target = current
                .targets
                .get()
                .and_then(|r| r.as_ref().ok())
                .and_then(|v| v.get(n))
                .ok_or(tr!(
                    "選んだウィンドウが見つかりません",
                    "The selected window is unavailable."
                ))?;
            return crate::capture_window(&app, *target, prefs);
        }
        let last = capture::LastRegion {
            display: frame.display, pixels: frame.image.dimensions(), region, output: prefs.output,
        };
        crate::photo::finish(&app, capture::take_region(frame, region)?, prefs)?;
        *lock(&app.state::<AppState>().last_region) = Some(last);
        let _ = app.emit("status-changed", ());
        Ok(())
    })();
    // 選択画面はもう閉じているので、エラーはダイアログで伝える
    if let Err(e) = result {
        crate::report(&app, &e);
    }
    Ok(())
}

#[tauri::command(async)]
pub fn cancel_region(app: AppHandle, session: u64) {
    crate::cancel_region(&app, session);
}

#[tauri::command]
pub fn current_preview(state: State<AppState>) -> Option<Preview> {
    lock(&state.preview).clone()
}

#[tauri::command(async)]
pub fn preview_ready(window: WebviewWindow, id: i64) -> CommandResult<()> {
    windows::show_preview(&window, id).map_err(text)
}

#[tauri::command(async)]
pub fn close_preview(app: AppHandle, id: i64) -> CommandResult<()> {
    windows::close_preview(&app, Some(id)).map_err(text)
}

#[cfg(test)]
mod tests {
    #[test]
    fn フォントの表示名は言語に合わせて重複と内部用を除く() {
        use fontdb::Language::{English_UnitedStates as En, Japanese_Japan as Ja};
        let name = |s: &str, l| (s.to_owned(), l);
        let faces = [
            vec![name("Arial", En)],
            vec![name(".SF NS", En)],
            vec![name("Hiragino Sans", En), name("ヒラギノ角ゴシック", Ja)],
            vec![name("Arial", En)],
        ];
        let fonts = super::font_list(faces.iter().map(Vec::as_slice), false);
        let got: Vec<_> = fonts.iter().map(|f| (f.family.as_str(), f.label.as_str())).collect();
        assert_eq!(got, [("Hiragino Sans", "ヒラギノ角ゴシック"), ("Arial", "Arial")]);
        let fonts = super::font_list(faces.iter().map(Vec::as_slice), true);
        let got: Vec<_> = fonts
            .iter()
            .map(|f| (f.family.as_str(), f.label.as_str()))
            .collect();
        assert_eq!(got, [("Arial", "Arial"), ("Hiragino Sans", "Hiragino Sans")]);
    }

    #[test]
    fn 編集内容の本文を読み取る() {
        let json = r#"{"a":"文字"}"#;
        let mut body = 7i64.to_le_bytes().to_vec();
        body.extend((json.len() as u32).to_le_bytes());
        body.extend(json.as_bytes());
        body.extend(b"PNG");
        assert_eq!(super::parse_edits(&body), Some((7, json, &b"PNG"[..])));
        for end in [0, 7, 11, 15] {
            assert_eq!(super::parse_edits(&body[..end]), None);
        }
    }

    #[test]
    fn ファイル名に使えない文字を置き換える() {
        assert_eq!(super::file_name("a/b:c 予約?"), "a_b_c 予約_");
    }
}
