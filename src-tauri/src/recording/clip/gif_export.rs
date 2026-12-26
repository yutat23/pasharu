//! 短い操作説明用のループ GIF。長辺 800 px・10 fps に抑え、動いた部分だけを書き出す。

use std::{
    io::{BufWriter, Write},
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};

use gif::{DisposalMethod, Encoder, Frame, Repeat};
use image::RgbaImage;
use tauri_plugin_dialog::DialogExt;

use super::{frames, Edit, Output, Rect};
use crate::{store::Store, Result};

fn dimensions(w: u32, h: u32) -> (u32, u32) {
    let scale = (800.0 / f64::from(w.max(h))).min(1.0);
    let fit = |n| (f64::from(n) * scale).round().max(1.0) as u32;
    (fit(w), fit(h))
}

/// 前のフレームは残る。圧縮で生じる小さな色のぶれは無視し、変化のない時間は前の絵に足す。
fn changes(before: &RgbaImage, after: &RgbaImage) -> Option<Rect> {
    let (w, h) = after.dimensions();
    let (mut left, mut right, mut top, mut bottom) = (w, 0, h, 0);
    for (y, (a, b)) in before.rows().zip(after.rows()).enumerate() {
        for (x, (a, b)) in a.zip(b).enumerate() {
            if (0..3).any(|c| a[c].abs_diff(b[c]) > 6) {
                left = left.min(x as u32);
                right = right.max(x as u32 + 1);
                top = top.min(y as u32);
                bottom = y as u32 + 1;
            }
        }
    }
    (left < right).then(|| Rect {
        x: left,
        y: top,
        width: right - left,
        height: bottom - top,
    })
}

struct Animation<'a> {
    buffer: Encoder<BufWriter<&'a mut std::fs::File>>,
    size: (u32, u32),
    previous: Option<RgbaImage>,
    pending: Option<Frame<'static>>,
    elapsed: u16,
    total: u16,
}

impl<'a> Animation<'a> {
    fn open(file: &'a mut std::fs::File, size: (u32, u32), duration_ms: i64) -> Result<Self> {
        if !(1..=30_000).contains(&duration_ms) {
            return Err(tr!(
                "GIF は 30 秒以内の区間を選んでください",
                "Select up to 30 seconds for a GIF."
            )
            .into());
        }
        let mut buffer = Encoder::new(BufWriter::new(file), size.0.try_into()?, size.1.try_into()?, &[])?;
        buffer.set_repeat(Repeat::Infinite)?;
        Ok(Self {
            buffer,
            size,
            previous: None,
            pending: None,
            elapsed: 0,
            total: ((duration_ms + 5) / 10).max(2) as u16,
        })
    }

    fn write(&mut self, image: &RgbaImage, until: Duration) -> Result<()> {
        // GIF の単位は 1/100 秒。サンプル時刻をまたがない映像は縮小も減色もしない。
        if until.as_nanos() <= u128::from(self.elapsed) * 10_000_000 || self.elapsed >= self.total {
            return Ok(());
        }
        let mut end = ((until.as_nanos().div_ceil(100_000_000) * 10) as u16).min(self.total);
        if self.total - end == 1 {
            end = self.total;
        }
        let delay = end - self.elapsed;
        self.elapsed = end;
        let (width, height) = self.size;
        let small;
        let image = if image.dimensions() == self.size {
            image
        } else {
            small = image::imageops::thumbnail(image, width, height);
            &small
        };
        let region = match &self.previous {
            Some(last) => changes(last, image),
            None => Some(Rect {
                x: 0,
                y: 0,
                width,
                height,
            }),
        };
        if let Some(rect) = region {
            self.flush_frame()?;
            let Rect { x, y, width, height } = rect;
            let mut pixels = image::imageops::crop_imm(image, x, y, width, height).to_image();
            // 変化として採用しなかった部分の基準は、GIF に最後に渡した画素のまま保つ。
            let previous = self
                .previous
                .get_or_insert_with(|| RgbaImage::new(self.size.0, self.size.1));
            let stride = self.size.0 as usize * 4;
            let offset = x as usize * 4;
            let rows = previous.as_mut().chunks_exact_mut(stride).skip(y as usize);
            for (row, src) in rows.zip(pixels.as_raw().chunks_exact(width as usize * 4)) {
                row[offset..offset + src.len()].copy_from_slice(src);
            }
            let mut frame = Frame::from_rgba_speed(width as u16, height as u16, pixels.as_mut(), 15);
            frame.left = x as u16;
            frame.top = y as u16;
            frame.dispose = DisposalMethod::Keep;
            self.pending = Some(frame);
        }
        self.pending
            .as_mut()
            .ok_or(tr!(
                "GIF に使える画像がありません",
                "No frames are available for a GIF."
            ))?
            .delay += delay;
        Ok(())
    }

    fn flush_frame(&mut self) -> Result<()> {
        if let Some(frame) = self.pending.take() {
            self.buffer.write_frame(&frame)?;
        }
        Ok(())
    }

    fn finish(mut self) -> Result<()> {
        if self.pending.is_none() || self.elapsed < self.total {
            return Err(tr!(
                "GIF に使える映像が不足しています",
                "Not enough video to make a GIF."
            )
            .into());
        }
        self.flush_frame()?;
        self.buffer.into_inner()?.flush()?;
        Ok(())
    }
}

pub(super) fn save(
    store: &Store,
    id: i64,
    edit: Edit,
    destination: &Path,
    cancel: &AtomicBool,
    report: impl Fn(u8),
) -> Result<()> {
    let shot = store.get(id)?;
    let video = shot
        .video
        .filter(|_| !shot.trashed)
        .ok_or(tr!("録画を開けませんでした", "Couldn’t open the recording."))?;
    let plan = edit.validate(video.duration_ms, shot.width, shot.height)?;
    let crop = plan.crop;
    let duration = plan.duration;
    let mut tmp = tempfile::NamedTempFile::new_in(
        destination
            .parent()
            .ok_or(tr!("保存先を選んでください", "Choose a destination.",))?,
    )?;
    let mut animation = Animation::open(tmp.as_file_mut(), dimensions(crop.width, crop.height), duration)?;
    let mut last = 0;
    report(0);
    frames(
        &store.video_path(id),
        (shot.width, shot.height),
        &plan,
        cancel,
        |image, until, _| {
            animation.write(image, until)?;
            let percent = ((until.as_millis() * 98) / duration as u128) as u8;
            if percent > last {
                report(percent);
                last = percent;
            }
            Ok(())
        },
    )?;
    animation.finish()?;
    if cancel.load(Ordering::Relaxed) {
        return Err(tr!("書き出しを中止しました", "Export canceled.").into());
    }
    tmp.persist(destination).map_err(|e| e.error)?;
    report(100);
    Ok(())
}

pub(super) fn choose(
    app: &tauri::AppHandle,
    store: &Store,
    id: i64,
    edit: Edit,
    cancel: &AtomicBool,
    report: impl Fn(u8),
) -> Result<Output> {
    let shot = store.get(id)?;
    let video = shot
        .video
        .ok_or(tr!("録画を開けませんでした", "Couldn’t open the recording."))?;
    if edit
        .validate(video.duration_ms, shot.width, shot.height)?
        .duration
        > 30_000
    {
        return Err(tr!(
            "GIF の仕上がり時間は 30 秒以内にしてください",
            "Keep the GIF duration at 30 seconds or less."
        )
        .into());
    }
    crate::platform::activate_self(app);
    let name = format!("{}.gif", crate::commands::file_name(&shot.name));
    let Some(choice) = app
        .dialog()
        .file()
        .set_file_name(name)
        .add_filter("GIF", &["gif"])
        .blocking_save_file()
    else {
        return Ok(Output::Cancelled);
    };
    let dest = choice.into_path()?;
    if !dest
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("gif"))
    {
        return Err(tr!(
            "拡張子を .gif にして保存してください",
            "Save with a .gif extension."
        )
        .into());
    }
    save(store, id, edit, &dest, cancel, report)?;
    Ok(Output::File)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 長辺を上限に収め小さな録画はそのまま扱う() {
        assert_eq!(dimensions(1920, 1080), (800, 450));
        assert_eq!(dimensions(1080, 1920), (450, 800));
        assert_eq!(dimensions(402, 222), (402, 222));
    }

    #[test]
    fn 静止部分は表示時間を延長し動いた箇所だけを再描画する() -> Result<()> {
        let mut file = tempfile::tempfile()?;
        let size = (300, 180);
        assert!(Animation::open(&mut file, size, 30_001).is_err());
        let mut animation = Animation::open(&mut file, size, 1110)?;
        let mut image = RgbaImage::from_pixel(300, 180, image::Rgba([220, 26, 18, 255]));
        animation.write(&image, Duration::from_millis(35))?;
        animation.write(&image, Duration::from_millis(501))?;
        image.put_pixel(44, 80, image::Rgba([16, 70, 202, 255]));
        image.put_pixel(66, 92, image::Rgba([16, 70, 202, 255]));
        animation.write(&image, Duration::from_millis(1105))?;
        animation.write(&image, Duration::from_millis(1110))?;
        animation.finish()?;
        std::io::Seek::rewind(&mut file)?;
        let mut decoder = gif::DecodeOptions::new();
        decoder.set_color_output(gif::ColorOutput::RGBA);
        let mut decoder = decoder.read_info(file)?;
        assert_eq!(decoder.repeat(), Repeat::Infinite);
        let first = decoder.read_next_frame()?.unwrap();
        assert_eq!((first.width, first.height, first.delay), (300, 180, 60));
        assert_eq!(&first.buffer[..4], &[220, 26, 18, 255]);
        let second = decoder.read_next_frame()?.unwrap();
        assert_eq!(
            (second.left, second.top, second.width, second.height, second.delay),
            (44, 80, 23, 13, 51)
        );
        assert_eq!(second.dispose, DisposalMethod::Keep);
        assert_eq!(&second.buffer[..4], &[16, 70, 202, 255]);
        assert!(decoder.read_next_frame()?.is_none());
        Ok(())
    }
}
