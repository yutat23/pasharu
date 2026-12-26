//! 元の録画は変更せず、選んだ時間・範囲の映像だけを MP4 や GIF にする。

#[cfg(any(target_os = "macos", windows))]
mod gif_export;

use serde::Deserialize;
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::{ipc::Channel, AppHandle, Emitter, Manager, WebviewWindow};

use crate::{store::Store, AppState, Result};

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
pub struct Rect {
    x: u32,
    y: u32,
    width: u32,
    height: u32,
}

impl Rect {
    fn inside(self, w: u32, h: u32) -> bool {
        self.width > 0
            && self.height > 0
            && self.width <= w.saturating_sub(self.x)
            && self.height <= h.saturating_sub(self.y)
    }

    fn cover(self, frame: &mut image::RgbaImage) {
        let stride = frame.width() as usize * 4;
        let start = self.x as usize * 4;
        let end = start + self.width as usize * 4;
        let bytes: &mut [u8] = frame.as_mut();
        for row in bytes
            .chunks_exact_mut(stride)
            .skip(self.y as usize)
            .take(self.height as usize)
        {
            for pixel in row[start..end].chunks_exact_mut(4) {
                pixel.copy_from_slice(&[29, 29, 31, 255]);
            }
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Edit {
    start_ms: i64,
    end_ms: i64,
    #[serde(default)]
    exclude: bool,
    #[serde(default)]
    mute: bool,
    crop: Option<Rect>,
    masks: Vec<Rect>,
}

/// MP4 と GIF で同じ開始・終了時刻を使う。中抜きの場合も同時に開くリーダーは 1 つ。
struct Plan<'a> {
    ranges: [std::ops::Range<i64>; 2],
    duration: i64,
    crop: Rect,
    masks: &'a [Rect],
}

impl Edit {
    fn validate(&self, duration: i64, w: u32, h: u32) -> Result<Plan<'_>> {
        if self.start_ms < 0
            || self.end_ms > duration
            || self.end_ms <= self.start_ms
            || self.end_ms - self.start_ms < duration.min(100)
        {
            return Err(tr!(
                "動画の区間を 0.1 秒以上選んでください",
                "Select at least 0.1 seconds of video."
            )
            .into());
        }
        let ranges = if self.exclude {
            [0..self.start_ms, self.end_ms..duration]
        } else {
            [self.start_ms..self.end_ms, 0..0]
        };
        let length = ranges.iter().map(|r| r.end - r.start).sum::<i64>();
        if length < duration.min(100) {
            return Err(tr!(
                "書き出す映像を 0.1 秒以上残してください",
                "Keep at least 0.1 seconds of video for export."
            )
            .into());
        }
        let crop = self.crop.unwrap_or(Rect {
            x: 0,
            y: 0,
            width: w,
            height: h,
        });
        if !crop.inside(w, h)
            || [crop.width, crop.height]
                .iter()
                .any(|v| *v < 64 || !v.is_multiple_of(2))
        {
            return Err(tr!(
                "切り抜く幅と高さは 64 px 以上の偶数にしてください",
                "Use even crop dimensions of at least 64 px."
            )
            .into());
        }
        if self.masks.len() > 32 || self.masks.iter().any(|r| !r.inside(w, h)) {
            return Err(tr!(
                "隠す範囲は録画の内側で 32 か所まで選べます",
                "Select up to 32 areas within the recording."
            )
            .into());
        }
        Ok(Plan {
            ranges,
            duration: length,
            crop,
            masks: &self.masks,
        })
    }
}

/// 選択範囲にかかるフレームだけを渡す。フレーム間隔が一定とは限らない。
#[cfg(any(target_os = "macos", windows))]
fn frames(
    path: &std::path::Path,
    size: (u32, u32),
    plan: &Plan<'_>,
    cancel: &AtomicBool,
    mut write: impl FnMut(&image::RgbaImage, std::time::Duration, i64) -> Result<()>,
) -> Result<()> {
    let mut offset = std::time::Duration::ZERO;
    for range in plan.ranges.iter().filter(|r| !r.is_empty()) {
        if cancel.load(Ordering::Relaxed) {
            return Err(tr!("書き出しを中止しました", "Export canceled.").into());
        }
        // 出力時刻にこの差分を加えると、切り出し・中抜きのどちらでも元の録画の時刻になる。
        let skipped_ms = range.start - i64::try_from(offset.as_millis())?;
        segment(path, size, plan, range, cancel, |image, until| {
            write(image, offset + until, skipped_ms)
        })?;
        offset += std::time::Duration::from_millis((range.end - range.start).try_into()?);
    }
    Ok(())
}

#[cfg(any(target_os = "macos", windows))]
#[derive(Default)]
struct Soundtrack {
    cursor: i64,
    input: Option<(i64, super::reader::AudioReader)>,
}

#[cfg(any(target_os = "macos", windows))]
impl Soundtrack {
    fn append(
        &mut self,
        encoder: &mut super::encoder::Encoder,
        path: &std::path::Path,
        until: std::time::Duration,
        skipped_ms: i64,
        cancel: &AtomicBool,
    ) -> Result<()> {
        let offset = skipped_ms
            .checked_mul(48)
            .ok_or(tr!("録画の時間が不正です", "Invalid recording duration."))?;
        if self.input.as_ref().is_none_or(|(prev, _)| *prev != offset) {
            // 中抜きの継ぎ目でのみシークする。各フレームでは復号済みの続きを使う。
            self.input = Some((
                offset,
                super::reader::AudioReader::open(path, self.cursor + offset)?,
            ));
        }
        let (_, reader) = self.input.as_mut().unwrap();
        let end = super::audio::frames(until);
        let mut pcm = [[0; 2]; 2048];
        while self.cursor < end {
            if cancel.load(Ordering::Relaxed) {
                return Err(tr!("書き出しを中止しました", "Export canceled.").into());
            }
            let count = (end - self.cursor).min(pcm.len() as i64) as usize;
            reader.read(self.cursor + offset, &mut pcm[..count])?;
            encoder.write_audio(&pcm[..count])?;
            self.cursor += count as i64;
        }
        Ok(())
    }
}

#[cfg(any(target_os = "macos", windows))]
fn segment(
    path: &std::path::Path,
    size: (u32, u32),
    plan: &Plan<'_>,
    range: &std::ops::Range<i64>,
    cancel: &AtomicBool,
    mut write: impl FnMut(&image::RgbaImage, std::time::Duration) -> Result<()>,
) -> Result<()> {
    use super::reader::Reader;
    use image::RgbaImage;
    use std::time::Duration;

    let start = Duration::from_millis(range.start.try_into()?);
    let end = Duration::from_millis(range.end.try_into()?);
    let crop = plan.crop;
    let (w, h) = size;
    // 静止画面でも 1 秒ごとにサンプルを入れている。開始直前の絵を取りこぼさないように少し手前から読む。
    let seek = start.saturating_sub(Duration::from_millis(1500));
    let mut reader = Reader::open(path, size, seek)?;
    let mut current = RgbaImage::new(w, h);
    let mut next = RgbaImage::new(w, h);
    let mut cut = (size != (crop.width, crop.height)).then(|| RgbaImage::new(crop.width, crop.height));
    let mut first = reader.next(&mut current)?;
    if !seek.is_zero() && first.is_none_or(|t| t > start) {
        reader = Reader::open(path, size, Duration::ZERO)?;
        first = reader.next(&mut current)?;
    }
    let mut pts = first.ok_or(tr!("録画に映像がありません", "This recording contains no video."))?;
    if pts >= end {
        return Err(tr!("選択範囲に映像がありません", "The selection contains no video.").into());
    }
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(tr!("書き出しを中止しました", "Export canceled.").into());
        }
        let until = reader.next(&mut next)?.unwrap_or(end);
        if until < pts {
            return Err(tr!(
                "録画のフレームの時刻が正しくありません",
                "Invalid video frame timestamp."
            )
            .into());
        }
        if until > start && until > pts {
            for mask in plan.masks {
                mask.cover(&mut current);
            }
            let output = if let Some(ref mut out) = cut {
                let x = crop.x as usize * 4;
                let bytes: &mut [u8] = out.as_mut();
                let src = current
                    .as_raw()
                    .chunks_exact(w as usize * 4)
                    .skip(crop.y as usize);
                for (row, dest) in src.zip(bytes.chunks_exact_mut(crop.width as usize * 4)) {
                    dest.copy_from_slice(&row[x..x + dest.len()]);
                }
                &*out
            } else {
                &current
            };
            write(output, until.min(end) - start)?;
        }
        if until >= end {
            break;
        }
        pts = until;
        std::mem::swap(&mut current, &mut next);
    }
    Ok(())
}

#[cfg(any(target_os = "macos", windows))]
fn export(store: &Store, id: i64, edit: Edit, cancel: &AtomicBool, progress: impl Fn(u8)) -> Result<i64> {
    use super::encoder::Encoder;
    let shot = store.get(id)?;
    let video = shot
        .video
        .filter(|_| !shot.trashed)
        .ok_or(tr!("録画を開けませんでした", "Couldn’t open the recording."))?;
    let plan = edit.validate(video.duration_ms, shot.width, shot.height)?;
    let size = (plan.crop.width, plan.crop.height);
    let duration = plan.duration;
    let tmp = store.recording_dir()?;
    let path = tmp.path().join("clip.mp4");
    let audio = if edit.mute {
        super::Audio::None
    } else {
        video.audio
    };
    let mut soundtrack = (audio != super::Audio::None).then(Soundtrack::default);
    let mut encoder = Encoder::open_tracks(&path, size.0, size.1, video.fps, soundtrack.is_some())?;
    let source = store.video_path(id);
    let mut preview = None;
    let mut last = 0;
    progress(0);
    frames(
        &source,
        (shot.width, shot.height),
        &plan,
        cancel,
        |frame, until, skipped_ms| {
            encoder.write(frame.as_raw(), until)?;
            if let Some(track) = &mut soundtrack {
                track.append(&mut encoder, &source, until, skipped_ms, cancel)?;
            }
            preview.get_or_insert_with(|| crate::store::thumbnail(frame));
            let percent = ((until.as_millis() * 98) / duration as u128) as u8;
            if percent > last {
                progress(percent);
                last = percent;
            }
            Ok(())
        },
    )?;
    encoder.finish()?;
    if cancel.load(Ordering::Relaxed) {
        return Err(tr!("書き出しを中止しました", "Export canceled.").into());
    }
    let name = tr_format!(
        "{}（{}）",
        "{} ({})",
        shot.name,
        if edit.mute && duration == video.duration_ms {
            tr!("音声なし", "Silent")
        } else if edit.exclude {
            tr!("中抜き", "Cut")
        } else {
            tr!("切り出し", "Trimmed")
        }
    );
    let created = chrono::Local::now().timestamp_millis();
    let id = store.insert_movie(
        &path,
        &preview.ok_or(tr!("映像がありません", "No video available."))?,
        size,
        (&name, created),
        duration,
        (video.fps, audio),
    )?;
    progress(100);
    Ok(id)
}

#[cfg(not(any(target_os = "macos", windows)))]
fn export(_: &Store, _: i64, _: Edit, _: &AtomicBool, _: impl Fn(u8)) -> Result<i64> {
    Err(tr!(
        "動画の編集には macOS または Windows が必要です",
        "Editing recordings requires macOS or Windows."
    )
    .into())
}

enum Output {
    History(i64),
    File,
    Cancelled,
}

#[tauri::command]
pub async fn make_clip(
    window: WebviewWindow,
    app: AppHandle,
    id: i64,
    edit: Edit,
    ticket: u64,
    gif: bool,
    progress: Channel<u8>,
) -> std::result::Result<bool, String> {
    if window.label() != "library" {
        return Err(tr!("履歴から録画を選んでください", "Select a recording in History.").into());
    }
    let state = app.state::<AppState>();
    let cancel = state.recorder.begin_export(ticket).map_err(|e| e.to_string())?;
    let worker = app.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        let state = worker.state::<AppState>();
        let report = |n| {
            let _ = progress.send(n);
        };
        if gif {
            #[cfg(any(target_os = "macos", windows))]
            return gif_export::choose(&worker, &state.store, id, edit, &cancel, report);
            #[cfg(not(any(target_os = "macos", windows)))]
            return Err(tr!(
                "動画の編集には macOS または Windows が必要です",
                "Editing recordings requires macOS or Windows."
            )
            .into());
        }
        export(&state.store, id, edit, &cancel, report).map(Output::History)
    })
    .await
    .map_err(|e| e.to_string())
    .and_then(|r| r.map_err(|e| e.to_string()));
    let quit = state.recorder.end_export(ticket);
    if let Ok(Output::History(id)) = result {
        let _ = app.emit("shots-changed", ());
        let _ = app.emit_to("library", "recording-finished", id);
    }
    if quit {
        crate::quit(&app);
    }
    result.map(|v| !matches!(v, Output::Cancelled))
}

#[cfg(test)]
#[cfg(any(target_os = "macos", windows))]
pub(super) fn check_pattern(store: &Store, id: i64) -> Result<()> {
    let dir = tempfile::tempdir()?;
    let cancel = AtomicBool::new(false);
    let path = dir.path().join("pattern.gif");
    let edit = Edit {
        start_ms: 0,
        end_ms: 2000,
        exclude: false,
        mute: false,
        crop: None,
        masks: vec![],
    };
    gif_export::save(store, id, edit, &path, &cancel, |_| {})?;
    let mut data = gif::DecodeOptions::new().read_info(std::fs::File::open(&path)?)?;
    assert_eq!((data.width(), data.height()), (400, 220));
    let mut delay = 0;
    let mut count = 0;
    while let Some(frame) = data.read_next_frame()? {
        delay += frame.delay;
        count += 1;
    }
    assert_eq!(delay, 200);
    assert!((2..=20).contains(&count));
    if let Some(dest) = std::env::var_os("PASHARU_TEST_PATTERN_GIF") {
        let mut file = std::fs::File::create_new(dest)?;
        std::io::copy(&mut std::fs::File::open(path)?, &mut file)?;
    }
    println!("録画を GIF に変換しました {count} フレーム / {delay} × 10 ms");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn selection() -> Edit {
        Edit {
            start_ms: 1840,
            end_ms: 2940,
            exclude: false,
            mute: false,
            crop: Some(Rect {
                x: 40,
                y: 30,
                width: 206,
                height: 118,
            }),
            masks: vec![Rect {
                x: 50,
                y: 38,
                width: 72,
                height: 46,
            }],
        }
    }

    #[test]
    fn 中抜きでは残る区間の合計で最短時間を判定する() {
        let cut = |start_ms, end_ms| {
            let edit = Edit {
                start_ms,
                end_ms,
                exclude: true,
                ..selection()
            };
            edit.validate(3000, 402, 222).ok().map(|plan| plan.duration)
        };
        assert_eq!(cut(0, 3000), None);
        assert_eq!(cut(30, 2931), None);
        assert_eq!(cut(30, 2930), Some(100));
        assert_eq!(cut(500, 3000), Some(500));
        assert_eq!(cut(0, 500), Some(2500));
        assert_eq!(cut(250, 900), Some(2350));
    }

    #[test]
    fn 映像の外や不正な時間とサイズを拒否する() {
        let valid = |edit: Edit| edit.validate(3000, 402, 222).is_ok();
        assert!(valid(selection()));
        assert!(!valid(Edit {
            start_ms: -1,
            ..selection()
        }));
        assert!(!valid(Edit {
            end_ms: 3001,
            ..selection()
        }));
        assert!(!valid(Edit {
            start_ms: 2850,
            ..selection()
        }));
        let crop = selection().crop.unwrap();
        assert!(!valid(Edit {
            crop: Some(Rect { x: u32::MAX, ..crop }),
            ..selection()
        }));
        assert!(!valid(Edit {
            crop: Some(Rect { width: 149, ..crop }),
            ..selection()
        }));
        assert!(!valid(Edit {
            crop: Some(Rect { height: 42, ..crop }),
            ..selection()
        }));
        assert!(!valid(Edit {
            masks: vec![Rect { y: 105, ..crop }],
            ..selection()
        }));
        assert!(!valid(Edit {
            masks: vec![crop; 33],
            ..selection()
        }));
    }

    #[cfg(any(target_os = "macos", windows))]
    #[test]
    #[ignore = "OS 標準の H.264 / AAC の圧縮と復号を使用する"]
    fn 音声は映像と同じ区間を残し無音のコピーではトラック自体を除く() -> Result<()> {
        use super::super::{encoder::Encoder, reader::AudioReader, Audio};
        use std::time::Duration;

        let dir = tempfile::tempdir()?;
        let store = Store::open(dir.path())?;
        let path = dir.path().join("original.mp4");
        let frame = image::RgbaImage::new(320, 180);
        let mut writer = Encoder::open_tracks(&path, 320, 180, 30, true)?;
        // 各秒の左右別の位置に 1 サンプルだけ目印を入れる。再生や機器の使用はしない。
        for i in 0..30 {
            writer.write(frame.as_raw(), Duration::from_millis((i + 1) * 100))?;
            let mut data = [[0; 2]; 4800];
            match i {
                2 => data[2400][0] = 30_000,
                13 => data[2400][1] = 30_000,
                26 => data[2400][0] = 30_000,
                _ => {}
            }
            writer.write_audio(&data)?;
        }
        writer.finish()?;
        let id = store.insert_video(
            &path,
            &frame,
            frame.dimensions(),
            chrono::Local::now(),
            3000,
            (30, Audio::Both),
        )?;
        let cancel = AtomicBool::new(false);
        let make = |start_ms, end_ms, exclude, mute| {
            let edit = Edit {
                start_ms,
                end_ms,
                exclude,
                mute,
                crop: None,
                masks: vec![],
            };
            export(&store, id, edit, &cancel, |_| {})
        };
        let check = |video_id, ms: i64, markers: &[(usize, usize)]| -> Result<()> {
            let video = store.get(video_id)?.video.unwrap();
            assert_eq!((video.duration_ms, video.audio), (ms, Audio::Both));
            let mut reader = AudioReader::open(&store.video_path(video_id), 0)?;
            let mut pcm = vec![[0; 2]; ms as usize * 48];
            reader.read(0, &mut pcm)?;
            for &(time, channel) in markers {
                let start = (time - 80) * 48;
                let end = (time + 80) * 48;
                let (index, value) = pcm[start..end]
                    .iter()
                    .map(|p| p[channel].unsigned_abs())
                    .enumerate()
                    .max_by_key(|(_, v)| *v)
                    .unwrap();
                let found = start + index;
                println!(
                    "{ms} ms / {channel} ch: {time} ms → {} ms, peak {value}",
                    found as f64 / 48.
                );
                assert!(value > 500 && found.abs_diff(time * 48) <= 48 * 5);
                for p in &mut pcm[start..end] {
                    p[channel] = 0;
                }
            }
            assert!(pcm.iter().flatten().all(|s| s.unsigned_abs() < 500));
            Ok(())
        };
        check(id, 3000, &[(250, 0), (1350, 1), (2650, 0)])?;
        check(make(1007, 1832, false, false)?, 825, &[(343, 1)])?;
        check(make(603, 2108, true, false)?, 1495, &[(250, 0), (1145, 0)])?;
        let silent = make(0, 3000, false, true)?;
        assert_eq!(store.get(silent)?.video.unwrap().audio, Audio::None);
        assert!(AudioReader::open(&store.video_path(silent), 0).is_err());
        assert_eq!(std::fs::read(store.video_path(id))?, std::fs::read(path)?);
        Ok(())
    }

    #[cfg(any(target_os = "macos", windows))]
    #[test]
    #[ignore = "OS 標準の H.264 エンコーダとデコーダを使用する"]
    fn 可変間隔の途中を切り出し全フレームとサムネイルで塗りと色と寸法を確かめる() -> Result<()> {
        use super::super::{encoder::Encoder, reader::Reader};
        use image::{Rgba, RgbaImage};
        use std::{cell::Cell, time::Duration};
        let dir = tempfile::tempdir()?;
        let store = Store::open(dir.path())?;
        let size = (402, 222);
        let path = dir.path().join("original.mp4");
        let (w, h) = size;
        let mut encoder = Encoder::open(&path, w, h, 30)?;
        let red = RgbaImage::from_pixel(w, h, Rgba([224, 40, 15, 255]));
        let green = RgbaImage::from_pixel(w, h, Rgba([24, 210, 16, 255]));
        let blue = RgbaImage::from_pixel(w, h, Rgba([20, 62, 225, 255]));
        for (image, ms) in [
            (&red, 500),
            (&red, 1320),
            (&green, 2100),
            (&blue, 2540),
            (&blue, 3000),
        ] {
            encoder.write(image.as_raw(), Duration::from_millis(ms))?;
        }
        encoder.finish()?;
        let raw = std::fs::read(&path)?;
        let id = store.insert_video(
            &path,
            &red,
            size,
            chrono::Local::now(),
            3000,
            (30, super::super::Audio::None),
        )?;
        let cancel = AtomicBool::new(false);
        let last = Cell::new(0);
        let now = std::time::Instant::now();
        let clip = export(&store, id, selection(), &cancel, |n| {
            assert!(last.get() <= n);
            last.set(n);
        })?;
        println!("1100ms の切り出しに {:?}", now.elapsed());
        assert_eq!(last.get(), 100);
        let shot = store.get(clip)?;
        let size = (shot.width, shot.height);
        assert_eq!(size, (206, 118));
        assert_eq!(shot.video.unwrap().duration_ms, 1100);
        assert_eq!(std::fs::read(store.video_path(id))?, raw);
        let preview = image::open(store.thumb_path(clip))?.to_rgba8();
        assert_eq!(preview.get_pixel(14, 12).0, [29, 29, 31, 255]);
        assert!(preview.get_pixel(180, 105)[1] > 160);
        let mut reader = Reader::open(&store.video_path(clip), size, Duration::ZERO)?;
        let mut frame = RgbaImage::new(206, 118);
        for (ms, channel) in [(0, 1), (260, 2), (700, 2)] {
            let pts = reader.next(&mut frame)?.ok_or("切り出したフレームがありません")?;
            assert!(
                pts.abs_diff(Duration::from_millis(ms)) < Duration::from_millis(2),
                "{pts:?} {ms}"
            );
            let sample = frame.get_pixel(180, 105);
            assert!(sample[channel] > 160 && sample[0] < 100, "{sample:?}");
            for y in 14..47 {
                for x in 16..70 {
                    assert!(frame.get_pixel(x, y).0[..3].iter().all(|&v| v < 52));
                }
            }
        }
        assert!(reader.next(&mut frame)?.is_none());
        let before = store.list()?;
        let gif = dir.path().join("clip.gif");
        gif_export::save(&store, id, selection(), &gif, &cancel, |_| {})?;
        let data = std::fs::read(&gif)?;
        let mut options = gif::DecodeOptions::new();
        options.set_color_output(gif::ColorOutput::RGBA);
        let mut decoder = options.read_info(data.as_slice())?;
        assert_eq!((decoder.width(), decoder.height()), (206, 118));
        let mut length = 0;
        while let Some(f) = decoder.read_next_frame()? {
            let x = 40_i32 - i32::from(f.left);
            let y = 20_i32 - i32::from(f.top);
            if (0..i32::from(f.width)).contains(&x) && (0..i32::from(f.height)).contains(&y) {
                let start = (y * i32::from(f.width) + x) as usize * 4;
                assert_eq!(&f.buffer[start..start + 4], &[29, 29, 31, 255]);
            }
            length += f.delay;
        }
        assert_eq!(length, 110);
        let stopped = gif_export::save(&store, id, selection(), &gif, &cancel, |n| {
            if n > 0 {
                cancel.store(true, Ordering::Relaxed);
            }
        });
        assert!(stopped.is_err());
        assert_eq!(std::fs::read(&gif)?, data);
        cancel.store(false, Ordering::Relaxed);
        let result = export(&store, id, selection(), &cancel, |n| {
            if n > 0 {
                cancel.store(true, Ordering::Relaxed);
            }
        });
        assert!(result.unwrap_err().to_string().contains("中止"));
        assert_eq!(store.list()?, before);
        assert_eq!(
            std::fs::read_dir(store.video_path(id).parent().unwrap())?.count(),
            2
        );
        // 赤の途中から青の途中までを除く。緑は 1 枚も残らない。
        cancel.store(false, Ordering::Relaxed);
        let exclude = || Edit {
            start_ms: 900,
            end_ms: 2450,
            exclude: true,
            ..selection()
        };
        let joined = export(&store, id, exclude(), &cancel, |_| {})?;
        assert_eq!(store.get(joined)?.video.unwrap().duration_ms, 1450);
        let mut joined_reader = Reader::open(&store.video_path(joined), size, Duration::ZERO)?;
        for (ms, channel) in [(0, 0), (500, 0), (900, 2), (990, 2)] {
            let pts = joined_reader
                .next(&mut frame)?
                .ok_or("中抜き後のフレームがありません")?;
            assert!(
                pts.abs_diff(Duration::from_millis(ms)) < Duration::from_millis(2),
                "{pts:?} {ms}"
            );
            let sample = frame.get_pixel(180, 105);
            assert!(sample[channel] > 160 && sample[1] < 100, "{sample:?}");
            assert!(frame.get_pixel(40, 22).0[..3].iter().all(|&v| v < 52));
        }
        assert!(joined_reader.next(&mut frame)?.is_none());
        let path = dir.path().join("joined.gif");
        gif_export::save(&store, id, exclude(), &path, &cancel, |_| {})?;
        let mut options = gif::DecodeOptions::new();
        options.set_color_output(gif::ColorOutput::RGBA);
        let mut decoder = options.read_info(std::fs::File::open(&path)?)?;
        let mut length = 0;
        let mut seen = [false; 2];
        while let Some(f) = decoder.read_next_frame()? {
            let x = 180 - i32::from(f.left);
            let y = 105 - i32::from(f.top);
            if (0..i32::from(f.width)).contains(&x) && (0..i32::from(f.height)).contains(&y) {
                let index = (y * i32::from(f.width) + x) as usize * 4;
                let part = usize::from(length >= 90);
                assert!(f.buffer[index + 2 * part] > 160 && f.buffer[index + 1] < 100);
                seen[part] = true;
            }
            length += f.delay;
        }
        assert_eq!(length, 145);
        assert_eq!(seen, [true, true]);
        assert_eq!(std::fs::read(store.video_path(id))?, raw);
        Ok(())
    }
}
