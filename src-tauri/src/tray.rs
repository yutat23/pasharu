//! 常駐アイコン。タスクバーやメニューバーの明暗に合わせて色を変える。

use tauri::{image::Image, tray::TrayIconBuilder, AppHandle, Wry};

use crate::Result;

pub const ID: &str = "main";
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

pub fn install(app: &AppHandle, builder: TrayIconBuilder<Wry>) -> Result<()> {
    let tray = builder
        .icon(icon(false))
        .icon_as_template(true)
        .build(app)?;
    #[cfg(windows)]
    windows::observe(&tray);
    #[cfg(not(windows))]
    let _ = tray;
    Ok(())
}

#[cfg(windows)]
fn redraw(app: &AppHandle) {
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        let Some(tray) = handle.tray_by_id(ID) else {
            return;
        };
        if let Err(e) = tray.set_icon_with_as_template(Some(icon(false)), true) {
            eprintln!("pasharu: 常駐アイコンを更新できませんでした: {e}");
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
}
