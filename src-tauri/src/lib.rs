mod capture;
mod commands;
mod platform;
mod store;
mod update;
mod windows;

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{mpsc, Mutex, MutexGuard};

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
const SHORTCUTS: [&str; 3] = ["Alt+1", "Alt+3", "Alt+H"];
// Windows の Alt+英数字はアプリのメニュー操作と重なるので避ける
#[cfg(not(target_os = "macos"))]
const SHORTCUTS: [&str; 3] = ["Ctrl+Alt+1", "Ctrl+Alt+3", "Ctrl+Alt+H"];

#[derive(Debug, Clone, Copy)]
enum Action {
    Region,
    Screen,
    Library,
}

const ACTIONS: [(Action, &str, &str); 3] = [
    (Action::Region, "region", "範囲を撮影"),
    (Action::Screen, "screen", "全画面を撮影"),
    (Action::Library, "library", "履歴を開く"),
];

/// 範囲選択の 1 回分。
struct Session {
    id: u64,
    frames: Vec<Frame>,
    previous_app: Option<i32>,
}

pub struct AppState {
    store: Store,
    session: Mutex<Option<Session>>,
    next_session: AtomicU64,
    preview: Mutex<Option<commands::Preview>>,
    failed_shortcuts: Mutex<Vec<String>>,
    /// 編集画面で開いている画像
    editing: Mutex<Option<i64>>,
    /// 編集画面の保存を待っている処理。なければ、保存のあとに終了する
    flush_waiter: Mutex<Option<mpsc::Sender<bool>>>,
    updates: update::Updates,
}

pub(crate) fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn perform(app: &AppHandle, action: Action) {
    let app = app.clone();
    // ウィンドウの作成を伴うので、メインスレッドの外で実行する（Windows での停止を防ぐ）
    std::thread::spawn(move || {
        let result = match action {
            Action::Region => start_region(&app),
            Action::Screen => capture_screen(&app),
            Action::Library => windows::show_library(&app),
        };
        if let Err(e) = result {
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

fn start_region(app: &AppHandle) -> Result<()> {
    let state = app.state::<AppState>();
    let id = state.next_session.fetch_add(1, Ordering::Relaxed);
    {
        let mut session = lock(&state.session);
        if session.is_some() {
            drop(session);
            // 選択中にもう一度押したら中止する
            end_region(app);
            return Ok(());
        }
        *session = Some(Session { id, frames: vec![], previous_app: platform::frontmost_app() });
    }

    let result = (|| {
        if !ensure_access(app)? {
            return Ok(false);
        }
        windows::hide_preview(app);
        let frames = capture::capture_all()?;
        let places: Vec<_> = frames.iter().map(|f| (f.x, f.y, f.width, f.height)).collect();
        match lock(&state.session).as_mut() {
            Some(s) if s.id == id => s.frames = frames,
            _ => return Ok(true),
        }
        for (i, place) in places.into_iter().enumerate() {
            windows::open_overlay(app, id, i, place)?;
        }
        Ok(true)
    })();

    // 失敗したときや、準備中に中止されたときは選択画面を残さない
    let current = lock(&state.session).as_ref().map(|s| s.id);
    match result {
        Ok(true) if current == Some(id) => Ok(()),
        Ok(true) => {
            if current.is_none() {
                windows::close_overlays(app);
            }
            Ok(())
        }
        Ok(false) => {
            lock(&state.session).take();
            Ok(())
        }
        Err(e) => {
            end_region(app);
            Err(e)
        }
    }
}

/// 範囲選択を終え、撮影前に使っていたアプリへ戻す。
fn end_region(app: &AppHandle) -> Option<Session> {
    let session = lock(&app.state::<AppState>().session).take();
    windows::close_overlays(app);
    if let Some(pid) = session.as_ref().and_then(|s| s.previous_app) {
        platform::activate_app(pid);
    }
    session
}

fn capture_screen(app: &AppHandle) -> Result<()> {
    if lock(&app.state::<AppState>().session).is_some() || !ensure_access(app)? {
        return Ok(());
    }
    windows::hide_preview(app);
    let frame = capture::capture_at(platform::cursor(app))?;
    finish_capture(app, frame.image)
}

/// コピー、履歴への保存、プレビュー表示をまとめて行う。
fn finish_capture(app: &AppHandle, image: RgbaImage) -> Result<()> {
    let copied = copy_image(&image);
    if let Err(e) = &copied {
        eprintln!("pasharu: クリップボードにコピーできませんでした: {e}");
    }
    let now = chrono::Local::now();
    let name = now.format("%Y-%m-%d %H.%M.%S").to_string();
    let state = app.state::<AppState>();
    let shot = state.store.insert(&image, &name, now.timestamp_millis())?;
    *lock(&state.preview) = Some(commands::Preview { shot, copied: copied.is_ok() });
    app.emit("shots-changed", ())?;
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

/// `shot://localhost/{frame|thumb|image|original}/{番号}` で画像を返す。
fn serve(app: &AppHandle, request: &Request<Vec<u8>>) -> Response<Vec<u8>> {
    let mut parts = request.uri().path().trim_start_matches('/').split('/');
    let (kind, number) = (parts.next(), parts.next().and_then(|n| n.parse::<i64>().ok()));
    let state = app.state::<AppState>();
    let found = match (kind, number) {
        (Some("frame"), Some(n)) => lock(&state.session)
            .as_ref()
            .and_then(|s| s.frames.get(usize::try_from(n).ok()?))
            .and_then(|f| store::encode_png(&f.image).ok())
            .map(|b| ("image/png", b)),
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
        menu.append(&MenuItem::with_id(app, *id, *label, true, Some(key))?)?;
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
    if !windows::flush_editor(app) {
        return app.exit(0);
    }
    // 画面側が応答しなくても終了できるようにする
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_secs(5));
        app.exit(0);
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

pub fn run() {
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _, _| perform(app, Action::Library)))
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .register_asynchronous_uri_scheme_protocol("shot", |ctx, request, responder| {
            let app = ctx.app_handle().clone();
            std::thread::spawn(move || responder.respond(serve(&app, &request)));
        })
        .invoke_handler(tauri::generate_handler![
            commands::list_shots,
            commands::rename_shot,
            commands::set_favorite,
            commands::set_trashed,
            commands::delete_forever,
            commands::copy_shot,
            commands::save_shot,
            commands::copy_text,
            commands::load_edits,
            commands::save_edits,
            commands::clear_edits,
            commands::open_editor,
            commands::list_fonts,
            commands::editor_target,
            commands::editor_flushed,
            commands::start_capture,
            commands::status,
            commands::request_access,
            commands::restart,
            commands::overlay_session,
            commands::overlay_ready,
            commands::finish_region,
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
        .on_window_event(|window, event| {
            // 履歴を閉じても常駐を続ける
            if let (WindowEvent::CloseRequested { api, .. }, "library") = (event, window.label()) {
                api.prevent_close();
                let _ = window.hide();
            }
        })
        .setup(|app| {
            #[cfg(target_os = "macos")]
            app.set_activation_policy(tauri::ActivationPolicy::Accessory);

            let store = Store::open(&app.path().app_data_dir()?).map_err(|e| e.to_string())?;
            app.manage(AppState {
                store,
                session: Mutex::default(),
                next_session: AtomicU64::new(1),
                preview: Mutex::default(),
                failed_shortcuts: Mutex::default(),
                editing: Mutex::default(),
                flush_waiter: Mutex::default(),
                updates: update::Updates::default(),
            });
            let handle = app.handle();
            build_tray(handle).map_err(|e| e.to_string())?;
            register_shortcuts(handle);
            perform(handle, Action::Library);
            update::start(handle);
            let handle = handle.clone();
            std::thread::spawn(move || {
                let count = capture::monitor_count().unwrap_or(1);
                if let Err(e) = windows::prepare_overlays(&handle, count) {
                    eprintln!("pasharu: 選択画面を準備できませんでした: {e}");
                }
            });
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
