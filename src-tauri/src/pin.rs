//! 参照用に編集済み画像を最前面に置く。1 枚につきウィンドウは 1 つ。

use tauri::{
    AppHandle, Manager, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindow, WebviewWindowBuilder,
};

use crate::{platform, store::Shot, windows, AppState, Result};

fn label(id: i64) -> String {
    format!("pin-{id}")
}

pub fn close(app: &AppHandle, ids: &[i64]) {
    for (name, window) in app.webview_windows() {
        let Some(id) = name.strip_prefix("pin-").and_then(|s| s.parse().ok()) else { continue };
        if ids.contains(&id) {
            let _ = window.destroy();
        }
    }
}

fn image(app: &AppHandle, id: i64) -> Result<Shot> {
    let shot = app.state::<AppState>().store.get(id)?;
    if shot.trashed || shot.video.is_some() {
        return Err(tr!("ピン留めできる画像がありません", "There is no image to pin.").into());
    }
    Ok(shot)
}

fn pinned(window: &WebviewWindow) -> Result<Shot> {
    let id = window
        .label()
        .strip_prefix("pin-")
        .ok_or(tr!("ピン留め画面ではありません", "Use the pinned image window."))?
        .parse()?;
    image(window.app_handle(), id)
}

#[tauri::command(async)]
pub fn pin_shot(window: WebviewWindow, id: i64) -> std::result::Result<(), String> {
    open(&window, id).map_err(|e| e.to_string())
}

fn open(caller: &WebviewWindow, id: i64) -> Result<()> {
    let app = caller.app_handle();
    if caller.label() != "editor" {
        windows::save_editor(app, Some(id))?;
    }
    let shot = image(app, id)?;
    let label = label(id);
    if let Some(pin) = app.get_webview_window(&label) {
        pin.unminimize()?;
        pin.show()?;
        return Ok(pin.set_focus()?);
    }
    WebviewWindowBuilder::new(app, label, WebviewUrl::App("pin.html".into()))
        .title(shot.name)
        .inner_size(268., 110.)
        .visible(false)
        .focused(false)
        .transparent(true)
        .decorations(false)
        .resizable(false)
        .skip_taskbar(true)
        .always_on_top(true)
        .accept_first_mouse(true)
        .build()?;
    Ok(())
}

#[tauri::command(async)]
pub fn pinned_shot(window: WebviewWindow) -> std::result::Result<Shot, String> {
    pinned(&window).map_err(|e| e.to_string())
}

/// 枠に合わせた初期倍率と、画面から操作ボタンが外れない大きさを求める。
fn dimensions(
    image: (u32, u32),
    screen: PhysicalSize<u32>,
    dpi: f64,
    requested: Option<f64>,
) -> Result<(PhysicalSize<u32>, f64)> {
    let (w, h) = (f64::from(image.0), f64::from(image.1));
    if w == 0. || h == 0. || screen.width == 0 || screen.height == 0 {
        return Err(tr!(
            "画像または画面の大きさが不正です",
            "Invalid image or display size."
        )
        .into());
    }
    let limit = (f64::from(screen.width) / w).min(f64::from(screen.height) / h) * 0.94;
    let initial = (limit * 0.68).min(740. * dpi / w.max(h)).min(1.);
    let factor = requested.map_or(initial, |n| n.clamp(0.01, 8.).min(limit));
    let width = (w * factor).round().max(268. * dpi) as u32;
    let height = (h * factor).round().max(110. * dpi) as u32;
    Ok((
        PhysicalSize::new(width.min(screen.width), height.min(screen.height)),
        factor,
    ))
}

#[tauri::command(async)]
pub fn size_pin(window: WebviewWindow, scale: Option<f64>) -> std::result::Result<f64, String> {
    resize(&window, scale).map_err(|e| e.to_string())
}

fn resize(window: &WebviewWindow, scale: Option<f64>) -> Result<f64> {
    let shot = pinned(window)?;
    let visible = window.is_visible()?;
    let monitor = if visible {
        window.current_monitor()?
    } else {
        let cursor = window.cursor_position()?;
        window.monitor_from_point(cursor.x, cursor.y)?
    }
    .or(window.primary_monitor()?)
    .ok_or(tr!("画面が見つかりません", "Display not found."))?;
    let area = monitor.work_area();
    let (size, factor) = dimensions(
        (shot.width, shot.height),
        area.size,
        monitor.scale_factor(),
        scale,
    )?;
    let center = if visible {
        let p = window.outer_position()?;
        let s = window.inner_size()?;
        (p.x + (s.width / 2) as i32, p.y + (s.height / 2) as i32)
    } else {
        let offset = (window
            .app_handle()
            .webview_windows()
            .keys()
            .filter(|key| key.starts_with("pin-"))
            .count()
            % 8) as i32;
        let margin = ((16. + f64::from(offset) * 24.) * monitor.scale_factor()) as i32;
        (
            area.position.x + margin + (size.width / 2) as i32,
            area.position.y + margin + (size.height / 2) as i32,
        )
    };
    let place = |c: i32, start: i32, total: u32, length: u32| {
        (c - (length / 2) as i32).clamp(start, start + (total - length) as i32)
    };
    let x = place(center.0, area.position.x, area.size.width, size.width);
    let y = place(center.1, area.position.y, area.size.height, size.height);
    window.set_position(PhysicalPosition::new(x, y))?;
    window.set_size(size)?;
    window.set_title(&shot.name)?;
    if !visible {
        platform::show_passive(window);
    }
    Ok(factor)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn 画面からあふれず小さい画像でもボタンを押せる() {
        let screen = PhysicalSize::new(1920, 1080);
        let (size, scale) = dimensions((4000, 2000), screen, 1., None).unwrap();
        assert_eq!(size, PhysicalSize::new(740, 370));
        assert_eq!(scale, 0.185);
        let (size, _) = dimensions((4000, 2000), screen, 1., Some(8.)).unwrap();
        assert!(size.width < screen.width && size.height < screen.height);
        let (size, scale) = dimensions((10, 20), screen, 2., None).unwrap();
        assert_eq!(size, PhysicalSize::new(536, 220));
        assert_eq!(scale, 1.);
    }
}
