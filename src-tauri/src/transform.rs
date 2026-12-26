//! 画像の加工。編集結果から新しい画像を作り、元画像と注釈には手を加えない。

use image::{imageops, RgbaImage};
use serde::Deserialize;
use tauri::{AppHandle, Emitter, State};

use crate::{image_io, store::Store, AppState, Result};

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Input {
    id: i64,
    edited_at: Option<i64>,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Operation {
    Cut {
        rows: bool,
        start: u32,
        end: u32,
    },
    Right,
    Left,
    FlipX,
    FlipY,
    Join {
        other: Input,
        vertical: bool,
        reverse: bool,
        gap: u32,
    },
}

impl Input {
    fn check(self, store: &Store) -> Result<crate::store::Shot> {
        let shot = store.get(self.id)?;
        if shot.trashed || shot.video.is_some() || shot.edited_at != self.edited_at {
            return Err(tr!(
                "画像が変更されました。加工画面を開き直してください",
                "The image changed. Reopen the transform window."
            )
            .into());
        }
        Ok(shot)
    }

    pub(crate) fn read(self, store: &Store) -> Result<RgbaImage> {
        // プレビューと違う画像（とくに塗りつぶし前の画像）を加工しない。
        let image = image_io::read(&store.output_path(self.id)?)?;
        let shot = self.check(store)?;
        if (shot.width, shot.height) != image.dimensions() {
            return Err(tr!("画像の寸法が変わりました", "The image dimensions changed.").into());
        }
        Ok(image)
    }
}

/// [start, end) の行または列を省く。長いスクロール画像をもう 1 枚分確保せずに詰める。
fn cut(image: RgbaImage, rows: bool, start: u32, end: u32) -> Result<RgbaImage> {
    let (w, h) = image.dimensions();
    let length = if rows { h } else { w };
    if start >= end || end > length || end - start == length {
        return Err(tr!(
            "残す部分と取り除く部分をそれぞれ 1 px 以上指定してください",
            "Keep and remove at least 1 px each."
        )
        .into());
    }
    let removed = end - start;
    let mut data = image.into_raw();
    let stride = w as usize * 4;
    let (width, height) = if rows {
        data.copy_within(end as usize * stride.., start as usize * stride);
        (w, h - removed)
    } else {
        let left = start as usize * 4;
        let right = end as usize * 4;
        let mut dest = 0;
        for offset in (0..data.len()).step_by(stride) {
            data.copy_within(offset..offset + left, dest);
            dest += left;
            data.copy_within(offset + right..offset + stride, dest);
            dest += stride - right;
        }
        (w - removed, h)
    };
    data.truncate(width as usize * height as usize * 4);
    RgbaImage::from_raw(width, height, data)
        .ok_or_else(|| tr!("中抜きに失敗しました", "Couldn’t cut out the selected strip.").into())
}

fn join(store: &Store, order: [Input; 2], vertical: bool, gap: u32) -> Result<RgbaImage> {
    if gap > 256 || order[0].id == order[1].id {
        return Err(tr!(
            "別の画像と 0〜256 px の間隔を指定してください",
            "Select another image and choose a gap from 0 to 256 px."
        )
        .into());
    }
    let a = order[0].check(store)?;
    let b = order[1].check(store)?;
    let (w, h) = if vertical {
        (
            a.width.max(b.width),
            a.height.saturating_add(b.height).saturating_add(gap),
        )
    } else {
        (
            a.width.saturating_add(b.width).saturating_add(gap),
            a.height.max(b.height),
        )
    };
    image_io::check_size(w, h)?;
    let mut out = RgbaImage::new(w, h);
    let mut offset = 0;
    // 2 枚の原寸画像を同時に展開しない。間隔と余白は透明のまま残す。
    for input in order {
        let image = input.read(store)?;
        let (x, y) = if vertical {
            ((w - image.width()) / 2, offset)
        } else {
            (offset, (h - image.height()) / 2)
        };
        imageops::replace(&mut out, &image, x.into(), y.into());
        offset += gap + if vertical { image.height() } else { image.width() };
    }
    Ok(out)
}

fn create(store: &Store, input: Input, op: Operation) -> Result<i64> {
    let shot = input.check(store)?;
    let (image, suffix) = match op {
        Operation::Join {
            other,
            vertical,
            reverse,
            gap,
        } => {
            let order = if reverse { [other, input] } else { [input, other] };
            (join(store, order, vertical, gap)?, tr!("連結", "Combined"))
        }
        Operation::Cut { rows, start, end } => {
            (cut(input.read(store)?, rows, start, end)?, tr!("中抜き", "Cut"))
        }
        Operation::Right => (
            imageops::rotate90(&input.read(store)?),
            tr!("右回転", "Rotated right"),
        ),
        Operation::Left => (
            imageops::rotate270(&input.read(store)?),
            tr!("左回転", "Rotated left"),
        ),
        Operation::FlipX | Operation::FlipY => {
            let mut image = input.read(store)?;
            if matches!(op, Operation::FlipX) {
                imageops::flip_horizontal_in_place(&mut image);
            } else {
                imageops::flip_vertical_in_place(&mut image);
            }
            (image, tr!("反転", "Flipped"))
        }
    };
    let name = tr_format!("{}（{suffix}）", "{} ({suffix})", shot.name);
    Ok(store
        .insert(&image, &name, chrono::Local::now().timestamp_millis())?
        .id)
}

#[tauri::command(async)]
pub fn transform_image(
    app: AppHandle,
    state: State<AppState>,
    input: Input,
    op: Operation,
) -> std::result::Result<i64, String> {
    let id = create(&state.store, input, op).map_err(|e| e.to_string())?;
    let _ = app.emit("shots-changed", ());
    Ok(id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    fn pattern(w: u32, h: u32) -> RgbaImage {
        RgbaImage::from_fn(w, h, |x, y| Rgba([x as u8, y as u8, 138, 255]))
    }

    #[test]
    fn 端を含む任意の行と列を詰めて残った画素を保つ() {
        let source = pattern(8, 5);
        for rows in [false, true] {
            let length = if rows { 5 } else { 8 };
            for start in 0..=length {
                for end in 0..=length + 1 {
                    let result = cut(source.clone(), rows, start, end);
                    if start >= end || end > length || end - start == length {
                        assert!(result.is_err());
                        continue;
                    }
                    let image = result.unwrap();
                    let removed = end - start;
                    assert_eq!(
                        image.dimensions(),
                        if rows { (8, 5 - removed) } else { (8 - removed, 5) }
                    );
                    for (x, y, p) in image.enumerate_pixels() {
                        let x = if !rows && x >= start { x + removed } else { x };
                        let y = if rows && y >= start { y + removed } else { y };
                        assert_eq!(p, source.get_pixel(x, y));
                    }
                }
            }
        }
    }

    #[test]
    fn 回転や反転には塗りつぶした画像だけを使い原本と注釈を保つ() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let store = Store::open(dir.path())?;
        let before = pattern(8, 5);
        let id = store.insert(&before, "元の画像", 1)?.id;
        let mut masked = pattern(4, 3);
        masked.put_pixel(0, 0, Rgba([42, 42, 42, 255]));
        store.save_edits(id, "{}", &crate::store::encode_png(&masked)?)?;
        let input = Input {
            id,
            edited_at: store.get(id)?.edited_at,
        };
        for (op, x, y) in [
            (Operation::Right, 2, 0),
            (Operation::Left, 0, 3),
            (Operation::FlipX, 3, 0),
            (Operation::FlipY, 0, 2),
        ] {
            let result = create(&store, input, op)?;
            let output = image_io::read(&store.original_path(result))?;
            assert_eq!(output.get_pixel(x, y), masked.get_pixel(0, 0));
            assert_eq!(store.edits(result)?, None);
        }
        assert_eq!(image_io::read(&store.original_path(id))?, before);
        assert_eq!(input.read(&store)?, masked);
        assert_eq!(store.edits(id)?.as_deref(), Some("{}"));
        store.clear_edits(id)?;
        assert!(create(&store, input, Operation::Left).is_err());
        assert_eq!(store.list()?.len(), 5);
        Ok(())
    }

    #[test]
    fn サイズの違う画像は中央に揃えて連結し余白を透明にする() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let store = Store::open(dir.path())?;
        let a = Input {
            id: store.insert(&pattern(7, 4), "一", 1)?.id,
            edited_at: None,
        };
        let b = Input {
            id: store.insert(&pattern(2, 9), "二", 2)?.id,
            edited_at: None,
        };
        let out = join(&store, [a, b], true, 2)?;
        assert_eq!(out.dimensions(), (7, 15));
        assert_eq!(out.get_pixel(0, 0)[3], 255);
        assert_eq!(out.get_pixel(1, 6)[3], 0);
        assert_eq!(out.get_pixel(2, 5)[3], 0);
        assert_eq!(out.get_pixel(3, 14).0, [1, 8, 138, 255]);
        let id = create(
            &store,
            a,
            Operation::Join {
                other: b,
                vertical: false,
                reverse: true,
                gap: 0,
            },
        )?;
        let out = image_io::read(&store.original_path(id))?;
        assert_eq!(out.dimensions(), (9, 9));
        assert_eq!(out.get_pixel(2, 2)[3], 255);
        assert_eq!(out.get_pixel(2, 1)[3], 0);
        assert!(join(&store, [a, b], true, 257).is_err());
        assert!(join(&store, [a, a], true, 0).is_err());
        store.set_trashed(&[b.id], true)?;
        assert!(join(&store, [a, b], true, 0).is_err());
        Ok(())
    }
}
