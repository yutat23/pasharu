//! ウィンドウの作成と表示。

use tauri::{
    AppHandle, Emitter, LogicalSize, Manager, PhysicalPosition, WebviewUrl, WebviewWindow,
    WebviewWindowBuilder,
};

use crate::{capture::{Display, Region}, idle::{self, Group}, lock, platform, AppState, Result};

const LIBRARY: &str = "library";
const EDITOR: &str = "editor";
const PREVIEW: &str = "preview";
const OVERLAY_PREFIX: &str = "overlay-";
const PREVIEW_SIZE: (f64, f64) = (304.0, 282.0);
const PREVIEW_MARGIN: f64 = 18.0;

pub fn show_library(app: &AppHandle) -> Result<()> {
    library(app, None)
}

pub fn show_recording(app: &AppHandle, id: i64) -> Result<()> {
    library(app, Some(id))
}

fn library(app: &AppHandle, recording: Option<i64>) -> Result<()> {
    idle::reuse(app, Group::Library);
    let window = match app.get_webview_window(LIBRARY) {
        Some(w) => {
            app.emit_to(LIBRARY, "library-visible", true)?;
            if let Some(id) = recording {
                app.emit_to(LIBRARY, "recording-finished", id)?;
            }
            w
        }
        None => {
            // 長い録画中に履歴を解放した場合、イベント受信の準備ができる前なので URL で伝える。
            let page = recording.map(|id| format!("index.html?recording={id}"));
            main_window(app, LIBRARY, page.as_deref().unwrap_or("index.html"), (1120.0, 740.0), (820.0, 520.0))?
        }
    };
    bring_to_front(&window)
}

pub fn hide_library(app: &AppHandle) -> Result<()> {
    if let Some(window) = app.get_webview_window(LIBRARY) {
        window.hide()?;
        app.emit_to(LIBRARY, "library-visible", false)?;
        idle::schedule(app, Group::Library);
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    Ok(())
}

/// 設定は履歴から独立して開く。開いている場合は未確定の変更を維持する。
pub fn show_settings(app: &AppHandle, shortcuts: bool) -> Result<()> {
    static OPENING: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _guard = lock(&OPENING);
    let window = if let Some(w) = app.get_webview_window("settings") {
        if shortcuts {
            app.emit_to("settings", "settings-shortcuts", ())?;
        }
        w
    } else {
        let page = if shortcuts { "settings.html?tab=keys" } else { "settings.html" };
        main_window(app, "settings", page, (802., 658.), (690., 510.))?
    };
    bring_to_front(&window)
}

/// 編集画面を開く。対象の画像は `AppState::editing` に入れておく。
pub fn show_editor(app: &AppHandle) -> Result<()> {
    let window = match app.get_webview_window(EDITOR) {
        Some(w) => {
            app.emit_to(EDITOR, "editor-open", ())?;
            w
        }
        None => main_window(app, EDITOR, "editor.html", editor_size(app), (900.0, 600.0))?,
    };
    bring_to_front(&window)
}

/// 一時編集は通常のエディターから独立させる。複数回撮影しても編集中の画像を上書きしない。
pub fn show_draft(app: &AppHandle, image: image::RgbaImage) -> Result<()> {
    crate::image_io::check_size(image.width(), image.height())?;
    let state = app.state::<AppState>();
    let id = state.next_session.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let label = format!("draft-{id}");
    let bytes = crate::store::encode_frame(&image)?;
    drop(image);
    lock(&state.drafts).insert(label.clone(), bytes);
    let result = main_window(app, &label, "editor.html", editor_size(app), (900.0, 600.0))
        .and_then(|window| bring_to_front(&window));
    if result.is_err() {
        lock(&state.drafts).remove(&label);
    }
    result
}

/// 画像を大きく見せるため、画面に合わせて広く開く。
fn editor_size(app: &AppHandle) -> (f64, f64) {
    let Ok(Some(monitor)) = app.primary_monitor() else { return (1240.0, 820.0) };
    let area = monitor.work_area().size.to_logical::<f64>(monitor.scale_factor());
    ((area.width * 0.92).clamp(900.0, 1920.0), (area.height * 0.92).clamp(600.0, 1240.0))
}

pub struct EditorReply {
    pub saved: bool,
    pub current: Option<i64>,
}

/// 編集画面があれば自動保存を待つ。最近の画像から切り替えられるため、実際に開いている ID を返す。
pub fn save_editor(app: &AppHandle, target: Option<i64>) -> Result<Option<i64>> {
    use std::sync::{atomic::Ordering, mpsc};
    if app.get_webview_window(EDITOR).is_none() {
        return Ok(None);
    }
    let state = app.state::<crate::AppState>();
    let id = state.next_session.fetch_add(1, Ordering::Relaxed);
    let (sender, receiver) = mpsc::channel();
    {
        let mut waiter = crate::lock(&state.flush_waiter);
        if waiter.is_some() {
            return Err(tr!(
                "編集中の画像を保存しています。少し待ってからもう一度お試しください",
                "Edits are being saved. Please try again in a moment.",
            )
            .into());
        }
        *waiter = Some((id, sender));
    }
    let reply = app.emit_to(EDITOR, "editor-flush", (id, target)).ok()
        .and_then(|_| receiver.recv_timeout(std::time::Duration::from_secs(15)).ok());
    crate::lock(&state.flush_waiter).take_if(|(n, _)| *n == id);
    reply.filter(|r| r.saved).map(|r| r.current).ok_or_else(|| {
        tr!(
            "編集中の内容を保存できなかったため、中止しました",
            "Canceled because your edits couldn’t be saved."
        )
        .into()
    })
}

pub enum Controls {
    Recorder(Region, crate::recording::Audio),
    Scroll(Region),
    Countdown,
}

/// 下中央に置くと撮影対象を覆ってしまうときは、その上下左右で最も近い空きに置く。
/// メニューバーやタスクバーと重なる場合、全画面の場合などは従来の位置を使う。
fn panel_position(
    display: Display,
    region: Option<Region>,
    size: (u32, u32),
    scale: f64,
) -> (i32, i32) {
    let (w, h) = (f64::from(display.width), f64::from(display.height));
    let (pw, ph) = (f64::from(size.0), f64::from(size.1));
    let (cx, cy) = (((w - pw) / 2.).max(0.).floor(), (h - ph - 90. * scale).max(0.).floor());
    let default = (cx, cy);
    let (x, y) = region.and_then(|r| {
        let gap = (12. * scale).ceil();
        let left = (r.x * w).floor() - gap - pw;
        let right = ((r.x + r.width) * w).ceil() + gap;
        let above = (r.y * h).floor() - gap - ph;
        let below = ((r.y + r.height) * h).ceil() + gap;
        if cx <= left || cx >= right || cy <= above || cy >= below {
            return None;
        }
        [(cx, above), (cx, below), (left, cy), (right, cy)]
            .into_iter()
            .filter(|&(x, y)| x >= gap && y >= 34. * scale && x + pw + gap <= w && y + ph + 60. * scale <= h)
            .min_by_key(|&(x, y)| ((x - cx).powi(2) + (y - cy).powi(2)) as u64)
    }).unwrap_or(default);
    (display.x + x as i32, display.y + y as i32)
}

/// 撮影中だけ表示する操作パネル。ほかのアプリの操作を妨げない。
pub fn open_controls(app: &AppHandle, id: u64, display: Display, controls: Controls) -> Result<()> {
    let (page, title, size, region) = match controls {
        Controls::Recorder(r, audio) => {
            let width = if audio == crate::recording::Audio::None { 260. } else { 354. };
            ("recorder", tr!("録画", "Recording"), (width, 48.), Some(r))
        }
        Controls::Scroll(r) => (
            "scroll",
            tr!("スクロール撮影", "Scrolling capture"),
            (408., 140.),
            Some(r),
        ),
        Controls::Countdown => (
            "countdown",
            tr!("撮影タイマー", "Capture timer"),
            (222., 48.),
            None,
        ),
    };
    let url = WebviewUrl::App(format!("{page}.html?session={id}").into());
    let builder = WebviewWindowBuilder::new(app, format!("{page}-{id}"), url)
        .title(format!("pasharu {title}"))
        .inner_size(size.0, size.1)
        .decorations(false)
        .resizable(false)
        .skip_taskbar(true)
        .always_on_top(true)
        .accept_first_mouse(true)
        .focused(false)
        .visible(false);
    #[cfg(windows)]
    let builder = builder.content_protected(true);
    let window = builder.build()?;
    #[cfg(target_os = "macos")]
    let scale = 1.0;
    #[cfg(not(target_os = "macos"))]
    let scale = window.monitor_from_point(f64::from(display.x) + 1., f64::from(display.y) + 1.)?
        .map_or(1., |m| m.scale_factor());
    let (width, height) = ((size.0 * scale).round() as u32, (size.1 * scale).round() as u32);
    let (x, y) = panel_position(display, region, (width, height), scale);
    platform::place_overlay(&window, (x, y, width, height))?;
    platform::show_passive(&window);
    Ok(())
}

/// 半透明のサイドバーを持つ、通常のウィンドウ。
fn main_window(
    app: &AppHandle,
    label: &str,
    page: &str,
    size: (f64, f64),
    min: (f64, f64),
) -> Result<WebviewWindow> {
    let b = WebviewWindowBuilder::new(app, label, WebviewUrl::App(page.into()))
        .title(match label {
            "settings" => tr!("pasharu · 設定", "pasharu · Settings"),
            s if s.starts_with("draft-") => tr!(
                "pasharu · 編集してコピー（履歴なし）",
                "pasharu · Edit & copy (no history)"
            ),
            _ => "pasharu",
        })
        .incognito(label.starts_with("draft-"))
        .inner_size(size.0, size.1)
        .min_inner_size(min.0, min.1)
        .center();
    #[cfg(target_os = "macos")]
    let b = b
        .title_bar_style(tauri::TitleBarStyle::Overlay)
        .hidden_title(true)
        .traffic_light_position(tauri::LogicalPosition::new(20.0, 26.0))
        .transparent(true)
        .effects(
            tauri::window::EffectsBuilder::new().effect(tauri::window::Effect::Sidebar).build(),
        );
    Ok(b.build()?)
}

fn bring_to_front(window: &WebviewWindow) -> Result<()> {
    window.unminimize()?;
    window.show()?;
    platform::activate_self(window.app_handle());
    window.set_focus()?;
    Ok(())
}

/// 最初に範囲を選択するときにだけ作り、以降は画面ごとに使い回す。
fn overlay(app: &AppHandle, index: usize) -> Result<WebviewWindow> {
    idle::reuse(app, Group::Overlay);
    let label = format!("{OVERLAY_PREFIX}{index}");
    if let Some(window) = app.get_webview_window(&label) {
        return Ok(window);
    }
    let url = WebviewUrl::App(format!("overlay.html?index={index}").into());
    Ok(WebviewWindowBuilder::new(app, label, url)
        .title("pasharu")
        .decorations(false)
        .resizable(false)
        .shadow(false)
        .skip_taskbar(true)
        .always_on_top(true)
        .accept_first_mouse(true)
        .visible(false)
        .build()?)
}

/// 1 つのモニターいっぱいに広げ、静止画の読み込みを始めさせる。
/// 画像の準備が終わるまでは表示しない（`show_overlay` を参照）。
pub fn open_overlay(
    app: &AppHandle,
    session: crate::Overlay,
    index: usize,
    place: (i32, i32, u32, u32),
) -> Result<()> {
    let window = overlay(app, index)?;
    platform::place_overlay(&window, place)?;
    // 作成したばかりで受け取れなくても、読み込み後に `overlay_session` で気付く
    app.emit_to(window.label(), "overlay-begin", session)?;
    Ok(())
}

pub fn show_overlay(window: &WebviewWindow, focus: bool) -> Result<()> {
    window.show()?;
    if focus {
        platform::activate_self(window.app_handle());
        window.set_focus()?;
    }
    Ok(())
}

pub fn close_overlays(app: &AppHandle, session: u64) {
    for (label, window) in app.webview_windows() {
        if label.starts_with(OVERLAY_PREFIX) {
            let _ = window.hide();
            let _ = app.emit_to(label.as_str(), "overlay-end", session);
        }
    }
    idle::schedule(app, Group::Overlay);
}

pub fn open_preview(app: &AppHandle) -> Result<()> {
    idle::reuse(app, Group::Preview);
    if app.get_webview_window(PREVIEW).is_some() {
        app.emit_to(PREVIEW, "preview-changed", ())?;
        return Ok(());
    }
    let b = WebviewWindowBuilder::new(app, PREVIEW, WebviewUrl::App("preview.html".into()))
        .title("pasharu")
        .inner_size(PREVIEW_SIZE.0, PREVIEW_SIZE.1)
        .decorations(false)
        .resizable(false)
        .skip_taskbar(true)
        .always_on_top(true)
        .focused(false)
        .focusable(false)
        .accept_first_mouse(true)
        .visible(false);
    #[cfg(target_os = "macos")]
    let b = b.transparent(true).effects(
        tauri::window::EffectsBuilder::new()
            .effect(tauri::window::Effect::Popover)
            .state(tauri::window::EffectState::Active)
            .radius(22.0)
            .build(),
    );
    b.build()?;
    Ok(())
}

/// カーソルのある画面の右下に、操作を奪わずに出す。
pub fn show_preview(window: &WebviewWindow, id: i64) -> Result<()> {
    let state = window.state::<AppState>();
    let _guard = lock(&state.preview_ui);
    if window.label() != PREVIEW || !lock(&state.preview).as_ref().is_some_and(|p| p.shot.id == id) {
        return Ok(());
    }
    let monitor = window
        .cursor_position()
        .ok()
        .and_then(|p| window.monitor_from_point(p.x, p.y).ok().flatten())
        .or(window.primary_monitor()?);
    if let Some(m) = monitor {
        let scale = m.scale_factor();
        let area = m.work_area();
        let place = |start: i32, length: u32, size: f64| {
            start + length as i32 - ((size + PREVIEW_MARGIN) * scale) as i32
        };
        window.set_position(PhysicalPosition::new(
            place(area.position.x, area.size.width, PREVIEW_SIZE.0),
            place(area.position.y, area.size.height, PREVIEW_SIZE.1),
        ))?;
        window.set_size(LogicalSize::new(PREVIEW_SIZE.0, PREVIEW_SIZE.1))?;
    }
    platform::show_passive(window);
    Ok(())
}

/// 次の撮影に写り込まないように隠す。
pub fn hide_preview(app: &AppHandle) {
    let _ = close_preview(app, None);
}

/// 過去のプレビューのタイマーが、新しいプレビューを閉じないようにする。
pub fn close_preview(app: &AppHandle, id: Option<i64>) -> Result<()> {
    let state = app.state::<AppState>();
    let _guard = lock(&state.preview_ui);
    let closed = lock(&state.preview).take_if(|p| id.is_none_or(|i| i == p.shot.id));
    if id.is_some() && closed.is_none() {
        return Ok(());
    }
    if let Some(w) = app.get_webview_window(PREVIEW) {
        if w.is_visible().unwrap_or(false) {
            w.hide()?;
            // 画面から実際に消えるまで少し待つ
            if id.is_none() {
                std::thread::sleep(std::time::Duration::from_millis(80));
            }
        }
        idle::schedule(app, Group::Preview);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const DISPLAY: Display = Display { id: 2, x: -1920, y: 100, width: 1920, height: 1080 };
    const FULL: Region = Region { x: 0., y: 0., width: 1., height: 1. };

    #[test]
    fn パネルが重なるときだけ上下または横に逃がす() {
        let size = (260, 48);
        let at = |region| panel_position(DISPLAY, Some(region), size, 1.);
        let normal = panel_position(DISPLAY, None, size, 1.);
        assert_eq!(normal, (-1090, 1042));
        assert_eq!(at(FULL), normal);
        assert_eq!(at(Region { height: 0.6, ..FULL }), normal);
        let above = at(Region { y: 0.5, height: 0.5, ..FULL });
        assert_eq!(above, (-1090, 580));
        let right = at(Region { width: 0.6, ..FULL });
        assert!(right.0 >= -1920 + 1152 + 12);
        assert_eq!(right.1, normal.1);
    }

    #[test]
    fn 拡大表示でも操作パネルが画面外に出ず選択範囲を避ける() {
        let region = Region { x: 0.35, width: 0.65, ..FULL };
        let (x, y) = panel_position(DISPLAY, Some(region), (612, 210), 1.5);
        assert!(x >= DISPLAY.x && x + 612 + 18 <= DISPLAY.x + 672);
        assert_eq!(y, 835);
    }
}
