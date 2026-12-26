//! 常駐アイコン。撮影が成功したときだけ片目を閉じる。
use std::sync::Mutex;
use std::time::{Duration, Instant};

use tauri::{image::Image, tray::TrayIconBuilder, AppHandle, Manager, Wry};

use crate::{lock, Result};

pub const ID: &str = "main";
const WINK: Duration = Duration::from_millis(650);
const OPEN: Image<'static> = tauri::include_image!("icons/tray.png");
const CLOSED: Image<'static> = tauri::include_image!("icons/tray-wink.png");

#[cfg(windows)]
mod windows;

fn icon(wink: bool) -> Image<'static> {
    let mask = if wink { CLOSED } else { OPEN };
    #[cfg(windows)]
    {
        windows_icon(&mask, windows::icon_size(), windows::light_taskbar())
    }
    #[cfg(not(windows))]
    mask
}

#[cfg(any(windows, test))]
fn windows_icon(mask: &Image<'_>, size: u32, light_taskbar: bool) -> Image<'static> {
    // シェルに縮小を任せると、小さいアイコンでは目や口の細い線が欠ける。
    let source = image::ImageBuffer::<image::Rgba<u8>, _>::from_raw(
        mask.width(),
        mask.height(),
        mask.rgba(),
    )
    .expect("常駐アイコンの RGBA データ");
    let mut scaled =
        image::imageops::resize(&source, size, size, image::imageops::FilterType::CatmullRom);
    if !light_taskbar {
        // 半透明の縁はアルファ値だけで濃淡を出す。色を先に薄めると二重に透ける。
        for pixel in scaled.pixels_mut() {
            if pixel[3] != 0 {
                pixel.0[..3].fill(255);
            }
        }
    }
    Image::new_owned(scaled.into_raw(), size, size)
}

#[derive(Default)]
struct WinkUntil(Mutex<Option<Instant>>);

impl WinkUntil {
    fn start(&self) -> Instant {
        let mut until = lock(&self.0);
        let end = Instant::now() + WINK;
        *until = Some(end);
        end
    }

    fn active(&self) -> bool {
        lock(&self.0).is_some_and(|end| end > Instant::now())
    }

    fn finish(&self, end: Instant) -> bool {
        // 連続撮影で後から始まったウィンクを打ち切らない。
        lock(&self.0).take_if(|t| *t == end).is_some()
    }
}

pub fn install(app: &AppHandle, builder: TrayIconBuilder<Wry>) -> Result<()> {
    let tray = builder
        .icon(icon(false))
        .icon_as_template(true)
        .build(app)?;
    app.manage(WinkUntil::default());
    #[cfg(windows)]
    windows::observe(&tray);
    #[cfg(not(windows))]
    let _ = tray;
    Ok(())
}

// タイマーと配色変更の通知が前後しても、実際に描画する時点の表情と色を使う。
fn redraw(app: &AppHandle) {
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        let Some(tray) = handle.tray_by_id(ID) else {
            return;
        };
        let wink = handle.state::<WinkUntil>().active();
        if let Err(e) = tray.set_icon_with_as_template(Some(icon(wink)), true) {
            eprintln!("pasharu: 常駐アイコンを更新できませんでした: {e}");
        }
    });
}

pub fn wink(app: &AppHandle) {
    let Some(until) = app.try_state::<WinkUntil>() else {
        return;
    };
    let end = until.start();
    redraw(app);
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep_until(end.into()).await;
        if app.state::<WinkUntil>().finish(end) {
            redraw(&app);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ウィンクは背景を透過したまま片目だけを変える() {
        assert_eq!(
            (OPEN.width(), OPEN.height()),
            (CLOSED.width(), CLOSED.height())
        );
        let width = OPEN.width() as usize;
        let mut changed = 0;
        for (i, (a, b)) in OPEN
            .rgba()
            .chunks_exact(4)
            .zip(CLOSED.rgba().chunks_exact(4))
            .enumerate()
        {
            let (x, y) = (i % width, i / width);
            for pixel in [a, b] {
                assert_eq!(&pixel[..3], &[0, 0, 0]);
                if x == 0 || x == width - 1 || y == 0 || y == OPEN.height() as usize - 1 {
                    assert_eq!(pixel[3], 0, "端で線が切れています: {x}, {y}");
                }
            }
            if a != b {
                assert!(x > width / 2 && (width / 4..2 * width / 3).contains(&y));
                changed += 1;
            }
        }
        assert!(changed > 0);
    }

    #[test]
    fn タスクバーの明暗や表示倍率が変わっても輪郭と透過を保つ() {
        for mask in [OPEN, CLOSED] {
            for size in [16, 20, 24, 32, 48, 64] {
                let black = windows_icon(&mask, size, true);
                let white = windows_icon(&mask, size, false);
                assert_eq!((black.width(), black.height()), (size, size));
                assert_eq!((white.width(), white.height()), (size, size));
                assert_eq!(black.rgba()[3], 0);
                assert!(black.rgba().chunks_exact(4).any(|p| p[3] > 240));
                for (a, b) in black
                    .rgba()
                    .chunks_exact(4)
                    .zip(white.rgba().chunks_exact(4))
                {
                    assert_eq!(a, [0, 0, 0, a[3]]);
                    let color = if a[3] == 0 { 0 } else { 255 };
                    assert_eq!(b, [color, color, color, a[3]]);
                }
            }
        }
    }

    #[test]
    fn 連続撮影では古いタイマーで両目に戻さない() {
        let until = WinkUntil::default();
        assert!(!until.active());
        let end = until.start();
        assert!(!until.finish(end - Duration::from_millis(20)));
        assert!(until.active());
        assert!(until.finish(end));
        assert!(!until.active());
    }
}
