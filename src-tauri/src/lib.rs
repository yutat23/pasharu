mod capture;
mod commands;
mod delay;
mod idle;
mod image_io;
mod ocr;
mod pin;
mod platform;
mod playback;
mod recording;
mod scroll;
mod store;
mod transform;
mod update;
mod windows;
#[cfg(feature = "webview-test")]
#[doc(hidden)]
pub mod webview_test;

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex, MutexGuard, OnceLock};

use capture::Frame;
use image::RgbaImage;
use store::Store;
use tauri::http::{header, Request, Response, StatusCode};
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Emitter, Manager, RunEvent, WindowEvent};
use tauri_plugin_dialog::{DialogExt, MessageDialogKind};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};

pub type Error = Box<dyn std::error::Error + Send + Sync>;
pub type Result<T> = std::result::Result<T, Error>;

#[cfg(target_os = "macos")]
const SHORTCUTS: [&str; 7] = ["Alt+1", "Alt+2", "Alt+3", "Alt+4", "Alt+5", "Alt+6", "Alt+H"];
// Windows の Alt+英数字はアプリのメニュー操作と重なるので避ける
#[cfg(not(target_os = "macos"))]
const SHORTCUTS: [&str; 7] = ["Ctrl+Alt+1", "Ctrl+Alt+2", "Ctrl+Alt+3", "Ctrl+Alt+4", "Ctrl+Alt+5", "Ctrl+Alt+6", "Ctrl+Alt+H"];

#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Action {
    Region,
    Window,
    Screen,
    Repeat,
    Record,
    Scroll,
    Library,
}

const ACTIONS: [(Action, &str, &str); 7] = [
    (Action::Region, "region", "範囲を撮影"),
    (Action::Window, "window", "ウィンドウを撮影"),
    (Action::Screen, "screen", "全画面を撮影"),
    (Action::Repeat, "repeat", "前回の範囲を撮影"),
    (Action::Record, "record", "画面を録画"),
    (Action::Scroll, "scroll", "スクロール撮影"),
    (Action::Library, "library", "履歴を開く"),
];

#[derive(Clone, Copy, serde::Serialize)]
pub struct Overlay {
    id: u64,
    mode: Action,
    mac: bool,
}

/// 範囲選択の 1 回分。ウィンドウ一覧は最初に必要になったときだけ取得する。
struct Session {
    info: Overlay,
    frames: Vec<Arc<Frame>>,
    targets: Arc<OnceLock<std::result::Result<Vec<capture::Target>, String>>>,
    previous_app: Option<i32>,
    from_library: bool,
}

pub struct AppState {
    store: Store,
    session: Mutex<Option<Session>>,
    timer: Mutex<Option<delay::Timer>>,
    last_region: Mutex<Option<capture::LastRegion>>,
    next_session: AtomicU64,
    recorder: recording::Recorder,
    scroll: Mutex<Option<Arc<scroll::Session>>>,
    record_menu: Mutex<Option<MenuItem<tauri::Wry>>>,
    preview: Mutex<Option<commands::Preview>>,
    preview_ui: Mutex<()>,
    idle: idle::Idle,
    failed_shortcuts: Mutex<Vec<String>>,
    /// 編集画面で開いている画像
    editing: Mutex<Option<i64>>,
    /// 保存要求の番号と応答先。遅れて届いた応答で次の処理が進むのを防ぐ。
    flush_waiter: Mutex<Option<(u64, mpsc::Sender<windows::EditorReply>)>>,
    updates: update::Updates,
}

impl AppState {
    fn new(store: Store) -> Self {
        Self {
            store,
            session: Mutex::default(),
            timer: Mutex::default(),
            last_region: Mutex::default(),
            next_session: AtomicU64::new(1),
            recorder: recording::Recorder::default(),
            scroll: Mutex::default(),
            record_menu: Mutex::default(),
            preview: Mutex::default(),
            preview_ui: Mutex::default(),
            idle: idle::Idle::default(),
            failed_shortcuts: Mutex::default(),
            editing: Mutex::default(),
            flush_waiter: Mutex::default(),
            updates: update::Updates::default(),
        }
    }
}

pub(crate) fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn perform(app: &AppHandle, action: Action) {
    launch(app, action, false, 0);
}

fn launch(app: &AppHandle, action: Action, from_library: bool, seconds: u32) {
    let app = app.clone();
    // ウィンドウの作成を伴うので、メインスレッドの外で実行する（Windows での停止を防ぐ）
    std::thread::spawn(move || {
        let result = (|| {
            // タイマー中にほかの撮影キーや履歴が押されたときは、予約を解除して履歴に戻る。
            if delay::cancel(&app, None) {
                return Ok(());
            }
            if action == Action::Library {
                return windows::show_library(&app);
            }
            let state = app.state::<AppState>();
            if let Some(active) = scroll::current(&app) {
                if action == Action::Scroll && !from_library {
                    active.add(&app);
                } else {
                    active.remind(&app);
                }
                return Ok(());
            }
            if action == Action::Record && state.recorder.control(None, recording::Control::Stop) {
                return Ok(());
            }
            if state.recorder.current().is_some() {
                return Ok(());
            }
            if !ensure_access(&app)? {
                return Ok(());
            }
            if seconds > 0 && matches!(action, Action::Region | Action::Window | Action::Screen | Action::Repeat) {
                if !delay::wait(&app, seconds)? {
                    return windows::show_library(&app);
                }
            } else if from_library {
                windows::hide_library(&app)?;
            }
            match action {
                Action::Region | Action::Window | Action::Record | Action::Scroll => start_region(&app, action, from_library),
                Action::Screen | Action::Repeat => capture_screen(&app, action),
                Action::Library => unreachable!(),
            }
        })();
        if let Err(e) = result {
            if from_library {
                let _ = windows::show_library(&app);
            }
            report(&app, &e);
        }
    });
}

pub(crate) fn report(app: &AppHandle, error: &Error) {
    eprintln!("pasharu: {error}");
    platform::activate_self(app);
    app.dialog()
        .message(error.to_string())
        .title("pasharu")
        .kind(MessageDialogKind::Error)
        .show(|_| {});
}

/// 画面収録が許可されていなければ、案内のある履歴画面を開く。
fn ensure_access(app: &AppHandle) -> Result<bool> {
    if platform::can_capture() {
        return Ok(true);
    }
    windows::show_library(app)?;
    app.emit("status-changed", ())?;
    Ok(false)
}

fn start_region(app: &AppHandle, mode: Action, from_library: bool) -> Result<()> {
    let state = app.state::<AppState>();
    let id = state.next_session.fetch_add(1, Ordering::Relaxed);
    let info = Overlay { id, mode, mac: cfg!(target_os = "macos") };
    {
        let mut session = lock(&state.session);
        if let Some(current) = session.as_ref().map(|s| s.info.id) {
            drop(session);
            // 選択中にもう一度押したら中止する
            cancel_region(app, current);
            return Ok(());
        }
        *session = Some(Session {
            info, frames: vec![], targets: Arc::default(), previous_app: platform::frontmost_app(), from_library,
        });
    }

    let result = (|| {
        windows::hide_preview(app);
        let frames = capture::capture_all()?;
        let places: Vec<_> = frames.iter().map(|f| f.display).collect();
        match lock(&state.session).as_mut() {
            Some(s) if s.info.id == id => s.frames = frames.into_iter().map(Arc::new).collect(),
            _ => return Ok(()),
        }
        for (i, d) in places.into_iter().enumerate() {
            if !lock(&state.session).as_ref().is_some_and(|s| s.info.id == id) {
                break;
            }
            windows::open_overlay(app, info, i, (d.x, d.y, d.width, d.height))?;
        }
        Ok(())
    })();
    if result.is_err() {
        end_region(app, id);
    }
    result
}

/// 範囲選択を終え、撮影前に使っていたアプリへ戻す。
fn end_region(app: &AppHandle, id: u64) -> Option<Session> {
    let session = lock(&app.state::<AppState>().session).take_if(|s| s.info.id == id)?;
    windows::close_overlays(app, id);
    if let Some(pid) = session.previous_app {
        platform::activate_app(pid);
    }
    Some(session)
}

fn cancel_region(app: &AppHandle, id: u64) {
    if end_region(app, id).is_some_and(|s| s.from_library) {
        let _ = windows::show_library(app);
    }
}

fn capture_screen(app: &AppHandle, action: Action) -> Result<()> {
    let state = app.state::<AppState>();
    if lock(&state.session).is_some() {
        return Ok(());
    }
    windows::hide_preview(app);
    if action == Action::Repeat {
        let last = lock(&state.last_region).ok_or("先に撮影する範囲を選んでください")?;
        return finish_capture(app, last.repeat()?, last.edit);
    }
    let frame = capture::capture_at(platform::cursor(app))?;
    finish_capture(app, frame.image, false)
}

/// コピー、履歴への保存、プレビュー表示をまとめて行う。
fn finish_capture(app: &AppHandle, image: RgbaImage, edit: bool) -> Result<()> {
    // 直接編集するときは、隠す前の画像をクリップボードに入れない
    let copied = (!edit).then(|| copy_image(&image));
    if let Some(Err(e)) = &copied {
        eprintln!("pasharu: クリップボードにコピーできませんでした: {e}");
    }
    let now = chrono::Local::now();
    let name = now.format("%Y-%m-%d %H.%M.%S").to_string();
    let state = app.state::<AppState>();
    let shot = state.store.insert(&image, &name, now.timestamp_millis())?;
    app.emit("shots-changed", ())?;
    if edit {
        *lock(&state.editing) = Some(shot.id);
        return windows::show_editor(app);
    }
    *lock(&state.preview) = Some(commands::Preview { shot, copied: matches!(copied, Some(Ok(()))) });
    windows::open_preview(app)
}

pub(crate) fn copy_image(image: &RgbaImage) -> Result<()> {
    arboard::Clipboard::new()?.set_image(arboard::ImageData {
        width: image.width() as usize,
        height: image.height() as usize,
        bytes: image.as_raw().into(),
    })?;
    Ok(())
}

/// `shot://localhost/{frame|thumb|image|original|video}/{番号}` で画像や録画を返す。
fn serve(app: &AppHandle, request: &Request<Vec<u8>>) -> Response<Vec<u8>> {
    let mut parts = request.uri().path().trim_start_matches('/').split('/');
    let (kind, number) = (parts.next(), parts.next().and_then(|n| n.parse::<i64>().ok()));
    let state = app.state::<AppState>();
    let found = match (kind, number) {
        (Some("video"), Some(n)) if n > 0 => {
            return playback::serve(&state.store.video_path(n), request)
                .unwrap_or_else(|_| Response::builder().status(StatusCode::NOT_FOUND).body(vec![]).unwrap());
        }
        (Some("frame"), Some(n)) => {
            let id = request.uri().query().and_then(|q| q.strip_prefix("session=")).and_then(|s| s.parse().ok());
            // PNG への変換中も、ほかの画面の読み込みや撮影の中止を待たせない
            let frame = lock(&state.session)
                .as_ref()
                .filter(|s| Some(s.info.id) == id)
                .and_then(|s| s.frames.get(usize::try_from(n).ok()?))
                .cloned();
            frame.and_then(|f| store::encode_frame(&f.image).ok()).map(|b| ("image/png", b))
        }
        (Some("thumb"), Some(n)) => {
            std::fs::read(state.store.thumb_path(n)).ok().map(|b| ("image/png", b))
        }
        (Some("image"), Some(n)) => {
            let path = state.store.output_path(n);
            path.ok().and_then(|p| std::fs::read(p).ok()).map(|b| ("image/png", b))
        }
        (Some("original"), Some(n)) => {
            std::fs::read(state.store.original_path(n)).ok().map(|b| ("image/png", b))
        }
        _ => None,
    };
    let (status, mime, body) = match found {
        Some((mime, body)) => (StatusCode::OK, mime, body),
        None => (StatusCode::NOT_FOUND, "text/plain", vec![]),
    };
    let mut response = Response::new(body);
    *response.status_mut() = status;
    let headers = response.headers_mut();
    headers.insert(header::CONTENT_TYPE, header::HeaderValue::from_static(mime));
    headers.insert(header::CACHE_CONTROL, header::HeaderValue::from_static("no-store"));
    // 拡大鏡が画素の色を読み取れるようにする
    headers.insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, header::HeaderValue::from_static("*"));
    response
}

fn build_tray(app: &AppHandle) -> Result<()> {
    let menu = Menu::new(app)?;
    for ((_, id, label), key) in ACTIONS.iter().zip(SHORTCUTS) {
        if *id == "library" {
            menu.append(&PredefinedMenuItem::separator(app)?)?;
        }
        let item = MenuItem::with_id(app, *id, *label, true, Some(key))?;
        menu.append(&item)?;
        if *id == "record" {
            *lock(&app.state::<AppState>().record_menu) = Some(item);
        }
    }
    menu.append(&PredefinedMenuItem::separator(app)?)?;
    let update = MenuItem::with_id(app, "update", update::MENU_LABEL, true, None::<&str>)?;
    menu.append(&update)?;
    update::attach_menu(app, update);
    menu.append(&MenuItem::with_id(app, "quit", "pasharu を終了", true, None::<&str>)?)?;

    let tray = TrayIconBuilder::with_id("main").tooltip("pasharu").menu(&menu);
    #[cfg(target_os = "macos")]
    let tray = tray.icon(tauri::include_image!("icons/tray.png")).icon_as_template(true);
    #[cfg(not(target_os = "macos"))]
    let tray = tray.icon(tauri::include_image!("icons/32x32.png"));
    tray.on_menu_event(|app, event| {
        let id = event.id().as_ref();
        if id == "quit" {
            quit(app);
        } else if id == "update" {
            perform(app, Action::Library);
            let _ = app.emit("update-requested", ());
            let app = app.clone();
            tauri::async_runtime::spawn(async move { update::check(&app, true).await });
        } else if let Some((action, ..)) = ACTIONS.iter().find(|a| a.1 == id) {
            perform(app, *action);
        }
    })
    .build(app)?;
    Ok(())
}

/// 編集中の内容を保存してから終了する。
fn quit(app: &AppHandle) {
    delay::cancel(app, None);
    if scroll::before_restart(app).is_err() {
        return;
    }
    if !app.state::<AppState>().recorder.request_quit() {
        return;
    }
    let app = app.clone();
    std::thread::spawn(move || match windows::save_editor(&app, None) {
        Ok(_) => app.exit(0),
        Err(e) => {
            app.state::<AppState>().recorder.cancel_exit();
            report(&app, &e);
        }
    });
}

fn register_shortcuts(app: &AppHandle) {
    for ((action, _, label), key) in ACTIONS.into_iter().zip(SHORTCUTS) {
        let registered = app.global_shortcut().on_shortcut(key, move |app, _, event| {
            if event.state == ShortcutState::Pressed {
                perform(app, action);
            }
        });
        if let Err(e) = registered {
            eprintln!("pasharu: {key} を登録できませんでした: {e}");
            lock(&app.state::<AppState>().failed_shortcuts).push(format!("{label}（{key}）"));
        }
    }
}

fn bridge(builder: tauri::Builder<tauri::Wry>) -> tauri::Builder<tauri::Wry> {
    builder
        .register_asynchronous_uri_scheme_protocol("shot", |ctx, request, responder| {
            // 履歴を速くスクロールしても画像ごとに OS スレッドを作らない。
            // 許可待ちはワーカースレッドを占有せず、同期 I/O と PNG 変換は既存のプールで行う。
            static READERS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(4);
            let app = ctx.app_handle().clone();
            tauri::async_runtime::spawn(async move {
                let permit = READERS.acquire().await.expect("常駐中は閉じない");
                tauri::async_runtime::spawn_blocking(move || {
                    let _permit = permit;
                    responder.respond(serve(&app, &request));
                });
            });
        })
        .invoke_handler(tauri::generate_handler![
            commands::list_shots,
            commands::rename_shot,
            commands::set_favorite,
            commands::set_trashed,
            commands::delete_forever,
            commands::copy_shot,
            commands::save_shot,
            commands::import_image,
            transform::transform_image,
            commands::copy_text,
            ocr::recognize_text,
            commands::load_edits,
            commands::save_edits,
            commands::clear_edits,
            commands::open_editor,
            commands::play_video,
            playback::extract_frame,
            pin::pin_shot,
            pin::pinned_shot,
            pin::size_pin,
            commands::list_fonts,
            commands::editor_target,
            commands::editor_flushed,
            commands::start_capture,
            delay::timer_ready,
            commands::status,
            commands::request_access,
            commands::restart,
            commands::overlay_session,
            commands::window_targets,
            commands::overlay_ready,
            commands::finish_region,
            scroll::start_scroll,
            scroll::scroll_control,
            commands::start_recording,
            commands::recording_control,
            commands::cancel_region,
            commands::current_preview,
            commands::preview_ready,
            commands::close_preview,
            commands::open_library,
            commands::update_status,
            commands::check_update,
            commands::install_update,
            commands::set_auto_update,
        ])
}

pub fn run() {
    let app = bridge(tauri::Builder::default())
        .plugin(tauri_plugin_single_instance::init(|app, _, _| perform(app, Action::Library)))
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .on_window_event(|window, event| {
            // 履歴を閉じても常駐を続ける
            if let (WindowEvent::CloseRequested { api, .. }, "library") = (event, window.label()) {
                api.prevent_close();
                let _ = window.hide();
                let _ = window.emit_to("library", "library-visible", false);
                idle::schedule(window.app_handle(), idle::Group::Library);
            }
            if window.label().starts_with("scroll-") {
                if let WindowEvent::CloseRequested { api, .. } = event {
                    api.prevent_close();
                    let _ = window.emit_to(window.label(), "scroll-dismiss", ());
                }
                if matches!(event, WindowEvent::Destroyed) {
                    scroll::destroyed(window.app_handle(), window.label());
                }
            }
            if let Some(id) = window.label().strip_prefix("countdown-").and_then(|n| n.parse().ok()) {
                if matches!(event, WindowEvent::CloseRequested { .. } | WindowEvent::Destroyed) {
                    delay::cancel(window.app_handle(), Some(id));
                }
            }
            if let Some(id) = window.label().strip_prefix("recorder-").and_then(|n| n.parse().ok()) {
                if let WindowEvent::CloseRequested { api, .. } = event {
                    api.prevent_close();
                }
                if matches!(event, WindowEvent::CloseRequested { .. } | WindowEvent::Destroyed) {
                    window.state::<AppState>().recorder.control(Some(id), recording::Control::Stop);
                }
            }
        })
        .setup(|app| {
            #[cfg(target_os = "macos")]
            app.set_activation_policy(tauri::ActivationPolicy::Accessory);

            let store = Store::open(&app.path().app_data_dir()?).map_err(|e| e.to_string())?;
            app.manage(AppState::new(store));
            let handle = app.handle();
            build_tray(handle).map_err(|e| e.to_string())?;
            register_shortcuts(handle);
            perform(handle, Action::Library);
            update::start(handle);
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("pasharu を起動できませんでした");

    app.run(|app, event| match event {
        // ウィンドウがなくなっても終了しない。メニューからの終了だけを通す
        RunEvent::ExitRequested { code: None, api, .. } => api.prevent_exit(),
        #[cfg(target_os = "macos")]
        RunEvent::Reopen { .. } => perform(app, Action::Library),
        _ => {
            let _ = app;
        }
    });
}
