//! 静止画の比較。塗りつぶしなどが反映された出力同士を左上基準で照合する。
use image::{Rgba, RgbaImage};
use tauri::{AppHandle, State};

use crate::{image_io, store, transform::Input, windows, AppState, Result};

fn pair(store: &store::Store, [a, b]: [i64; 2]) -> Result<[store::Shot; 2]> {
    let shots = [store.get(a)?, store.get(b)?];
    if a == b || shots.iter().any(|s| s.trashed || s.video.is_some()) {
        return Err(tr!(
            "ごみ箱以外の履歴から静止画を 2 枚選んでください",
            "Select two still images from History, outside Trash."
        )
        .into());
    }
    Ok(shots)
}

#[tauri::command(async)]
pub fn comparison_shots(
    app: AppHandle,
    state: State<AppState>,
    ids: [i64; 2],
) -> std::result::Result<[store::Shot; 2], String> {
    windows::save_editor(&app, None)
        .and_then(|_| pair(&state.store, ids))
        .map_err(|e| e.to_string())
}

fn shade(pixel: Rgba<u8>) -> u8 {
    let [r, g, b, a] = pixel.0.map(u32::from);
    let y = (77 * r + 150 * g + 29 * b + 128) >> 8;
    (255 - (255 - y) * a / 255) as u8
}

fn difference(a: &RgbaImage, b: &RgbaImage) -> Result<(RgbaImage, u32, u32)> {
    let width = a.width().max(b.width());
    let height = a.height().max(b.height());
    image_io::check_size(width, height)?;
    let (mut changed, mut total) = (0u32, 0u32);
    let image = RgbaImage::from_fn(width, height, |x, y| {
        let left = a.get_pixel_checked(x, y);
        let right = b.get_pixel_checked(x, y);
        let Some(pixel) = right.or(left) else {
            return Rgba([0; 4]);
        };
        total += 1;
        let y = shade(*pixel);
        // 両方とも透明なら、目に見えない RGB は差分にも出力画像にも含めない。
        if left == right || matches!((left, right), (Some(a), Some(b)) if a[3] == 0 && b[3] == 0) {
            let gray = 96 + (u16::from(y) * 159 / 255) as u8;
            Rgba([gray, gray, gray, 255])
        } else {
            changed += 1;
            Rgba([202 + y / 5, 12 + y / 5, 42 + y / 5, 255])
        }
    });
    Ok((image, changed, total))
}

/// 先頭の 8 バイトは変更画素数と両画像の和集合の画素数（u32、リトルエンディアン）。
#[tauri::command(async)]
pub fn comparison_diff(
    state: State<AppState>,
    left: Input,
    right: Input,
) -> std::result::Result<tauri::ipc::Response, String> {
    let compare = || -> Result<Vec<u8>> {
        let (image, changed, total) = difference(&left.read(&state.store)?, &right.read(&state.store)?)?;
        let mut data = store::encode_frame(&image)?;
        data.splice(..0, changed.to_le_bytes().into_iter().chain(total.to_le_bytes()));
        Ok(data)
    };
    compare()
        .map(tauri::ipc::Response::new)
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Store;

    #[test]
    fn 透明な画素の色は無視し半透明と一色だけの差を検出する() -> Result<()> {
        let mut a = RgbaImage::new(4, 1);
        let mut b = a.clone();
        a.put_pixel(0, 0, Rgba([99, 0, 0, 0]));
        a.put_pixel(1, 0, Rgba([0, 0, 0, 1]));
        a.put_pixel(2, 0, Rgba([1, 2, 3, 255]));
        b.put_pixel(2, 0, Rgba([1, 2, 4, 255]));
        let (image, changed, total) = difference(&a, &b)?;
        assert_eq!((changed, total), (2, 4));
        assert_eq!(image.get_pixel(0, 0), image.get_pixel(3, 0));
        for x in [1, 2] {
            assert!(image.get_pixel(x, 0)[0] > 200 && image.get_pixel(x, 0)[1] < 70);
        }
        assert_eq!(difference(&a, &a)?.1, 0);
        Ok(())
    }

    #[test]
    fn 寸法が異なるときは拡大せず片側だけにある部分を数える() -> Result<()> {
        let a = RgbaImage::new(3, 2);
        let b = RgbaImage::new(2, 4);
        let (image, changed, total) = difference(&a, &b)?;
        assert_eq!((image.dimensions(), changed, total), ((3, 4), 6, 10));
        assert_eq!(image.get_pixel(2, 3)[3], 0);
        assert_eq!(difference(&b, &a)?.1, changed);
        assert!(difference(&RgbaImage::new(9000, 1), &RgbaImage::new(1, 9000)).is_err());
        Ok(())
    }

    #[test]
    fn ごみ箱や重複を除外し加工後の画像だけを比較する() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let store = Store::open(dir.path())?;
        let raw = RgbaImage::from_pixel(12, 8, Rgba([8, 2, 9, 255]));
        let a = store.insert(&raw, "前", 1)?.id;
        let b = store.insert(&raw, "後", 2)?.id;
        assert!(pair(&store, [a, a]).is_err());
        let input = |id, time: Option<i64>| {
            serde_json::from_value::<Input>(serde_json::json!({"id":id, "editedAt":time}))
        };
        let stale = input(b, None)?;
        let mut masked = raw.clone();
        masked.put_pixel(0, 0, Rgba([0, 0, 0, 255]));
        store.save_edits(b, r#"{"version":3,"items":[]}"#, &store::encode_png(&masked)?)?;
        let shots = pair(&store, [a, b])?;
        assert!(stale.read(&store).is_err());
        assert_eq!(input(b, shots[1].edited_at)?.read(&store)?, masked);
        store.set_trashed(&[b], true)?;
        assert!(pair(&store, [a, b]).is_err());
        Ok(())
    }
}
