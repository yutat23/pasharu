//! OS 標準の H.264 / AAC エンコーダ。生成から破棄まで同じスレッド上で扱う。

use crate::Result;
use std::{ffi::c_void, path::Path, ptr::NonNull, time::Duration};

#[cfg(any(target_os = "macos", windows))]
extern "C" {
    fn pasharu_video_open(
        path: *const u16,
        length: u32,
        width: u32,
        height: u32,
        fps: u32,
        bitrate: u32,
        audio: i32,
        out: *mut *mut c_void,
    ) -> i32;
    fn pasharu_video_write(handle: *mut c_void, rgba: *const u8, pts: i64, duration: i64) -> i32;
    fn pasharu_audio_write(handle: *mut c_void, pcm: *const i16, position: i64, frames: u32) -> i32;
    fn pasharu_video_finish(handle: *mut c_void, end: i64) -> i32;
    fn pasharu_video_close(handle: *mut c_void);
    #[cfg(windows)]
    fn pasharu_video_cursor_area(handle: *mut c_void, x: i32, y: i32, width: u32, height: u32);
    #[cfg(windows)]
    fn pasharu_video_cursor_changed(handle: *mut c_void, update: i32) -> i32;
    #[cfg(windows)]
    fn pasharu_video_cursor_point(handle: *mut c_void, x: *mut i32, y: *mut i32) -> i32;
}

pub struct Encoder {
    handle: NonNull<c_void>,
    bytes: usize,
    pts: i64,
    audio_position: Option<i64>,
    #[cfg(windows)]
    interval: Duration,
}

fn check(code: i32, operation: &str) -> Result<()> {
    match code {
        0 => Ok(()),
        #[cfg(windows)]
        n if n == 0x8007007e_u32 as i32 => Err(tr!(
            "録画には Windows の Media Feature Pack が必要です",
            "Recording requires the Windows Media Feature Pack.",
        )
        .into()),
        _ => Err(tr_format!(
            "動画を{operation}できませんでした（{code:#010X}）",
            "Couldn’t {operation} the video ({code:#010X})."
        )
        .into()),
    }
}

impl Encoder {
    #[cfg(test)]
    pub fn open(path: &Path, width: u32, height: u32, fps: u32) -> Result<Self> {
        Self::open_tracks(path, width, height, fps, false)
    }

    pub fn open_tracks(path: &Path, width: u32, height: u32, fps: u32, audio: bool) -> Result<Self> {
        if ![width, height]
            .iter()
            .all(|n| (64..=4096).contains(n) && n.is_multiple_of(2))
            || !matches!(fps, 15 | 30)
        {
            return Err(tr!(
                "録画サイズまたはフレームレートが不正です",
                "Invalid recording dimensions or frame rate."
            )
            .into());
        }
        let mut path: Vec<u16> = path
            .to_str()
            .ok_or(tr!(
                "保存先の文字を変換できません",
                "Couldn’t encode the destination path."
            ))?
            .encode_utf16()
            .collect();
        let length = u32::try_from(path.len())?;
        path.push(0);
        let bitrate = (width * height * fps / 8).clamp(500_000, 12_000_000);
        let mut raw = std::ptr::null_mut();
        // path は終端の 0 を含み、呼び出し中は生存する。成功時だけ所有権を受け取る。
        let code = unsafe {
            pasharu_video_open(
                path.as_ptr(),
                length,
                width,
                height,
                fps,
                bitrate,
                i32::from(audio),
                &mut raw,
            )
        };
        check(code, tr!("作成", "create"))?;
        Ok(Self {
            handle: NonNull::new(raw)
                .ok_or(tr!("録画を開始できませんでした", "Couldn’t start recording."))?,
            bytes: width as usize * height as usize * 4,
            pts: 0,
            audio_position: audio.then_some(0),
            #[cfg(windows)]
            interval: Duration::from_secs_f64(1. / f64::from(fps)),
        })
    }

    #[cfg(windows)]
    pub fn enable_cursor(&mut self, spec: super::stream::Spec) {
        let area = spec.area;
        let x = spec.display.x + area.x as i32;
        let y = spec.display.y + area.y as i32;
        unsafe { pasharu_video_cursor_area(self.handle.as_ptr(), x, y, area.width, area.height) };
    }

    pub fn sample_cursor(&mut self) {
        #[cfg(windows)]
        unsafe {
            pasharu_video_cursor_changed(self.handle.as_ptr(), 1)
        };
    }

    #[cfg(windows)]
    pub fn cursor_point(&self) -> Option<(i32, i32)> {
        let (mut x, mut y) = (0, 0);
        let visible = unsafe { pasharu_video_cursor_point(self.handle.as_ptr(), &mut x, &mut y) };
        (visible != 0).then_some((x, y))
    }

    #[cfg(windows)]
    pub fn cursor_moved(&self, since: Duration) -> bool {
        since >= self.interval && unsafe { pasharu_video_cursor_changed(self.handle.as_ptr(), 0) != 0 }
    }

    #[cfg(target_os = "macos")]
    pub fn cursor_moved(&self, _: Duration) -> bool {
        // macOS は ScreenCaptureKit がポインターを含めたフレームを送る。
        false
    }

    /// 画面に変化がなかった時間も直前のフレームの表示時間に含める。
    pub fn write(&mut self, rgba: &[u8], until: Duration) -> Result<()> {
        let end = i64::try_from(until.as_nanos() / 100)?;
        if rgba.len() != self.bytes || end <= self.pts {
            return Err(tr!(
                "録画フレームの大きさまたは時刻が不正です",
                "Invalid frame dimensions or timestamp."
            )
            .into());
        }
        // 長さを上で検査した。ネイティブ側はこの呼び出し中に画素をコピーする。
        let code =
            unsafe { pasharu_video_write(self.handle.as_ptr(), rgba.as_ptr(), self.pts, end - self.pts) };
        check(code, tr!("書き込み", "write"))?;
        self.pts = end;
        Ok(())
    }

    /// 1 回分の長さを丸めて足すと長い録画でずれるため、先頭からの正確な位置を渡す。
    pub fn write_audio(&mut self, pcm: &[[i16; 2]]) -> Result<()> {
        let pos = self
            .audio_position
            .as_mut()
            .ok_or(tr!("音声トラックがありません", "No audio track."))?;
        if pcm.is_empty() || pcm.len() > 48_000 {
            return Err(tr!("音声の長さが不正です", "Invalid audio duration.").into());
        }
        // 左右を含めた領域は呼び出し中生存し、戻るまでにネイティブ側でコピーされる。
        let code =
            unsafe { pasharu_audio_write(self.handle.as_ptr(), pcm.as_ptr().cast(), *pos, pcm.len() as u32) };
        if code != 0 {
            return Err(tr_format!(
                "音声を書き込めませんでした（{code:#010X}）",
                "Couldn’t write audio ({code:#010X})."
            )
            .into());
        }
        *pos += pcm.len() as i64;
        Ok(())
    }

    pub fn finish(self) -> Result<()> {
        if self.pts == 0 {
            return Err(tr!("録画できるフレームがありませんでした", "No frames were recorded.").into());
        }
        if let Some(frames) = self.audio_position {
            let expected = self.pts * 48_000 / 10_000_000;
            if frames == 0 || frames.abs_diff(expected) > 1 {
                return Err(tr!(
                    "音声と映像の長さが一致しません",
                    "Audio and video durations don’t match."
                )
                .into());
            }
        }
        check(
            unsafe { pasharu_video_finish(self.handle.as_ptr(), self.pts) },
            tr!("保存", "save"),
        )
    }
}

impl Drop for Encoder {
    fn drop(&mut self) {
        unsafe { pasharu_video_close(self.handle.as_ptr()) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    fn test_cursor(encoder: &mut Encoder, x: i32, y: i32) {
        #[link(name = "user32")]
        extern "system" {
            fn GetCursorPos(point: *mut [i32; 2]) -> i32;
        }
        // 実際のカーソルは動かさずに、合成した映像のどこに描くかだけ変える。
        let mut pos = [0; 2];
        unsafe {
            assert_ne!(GetCursorPos(&mut pos), 0);
            pasharu_video_cursor_area(encoder.handle.as_ptr(), pos[0] - x, pos[1] - y, 320, 180);
        }
        assert!(encoder.cursor_moved(Duration::from_secs(1)));
        encoder.sample_cursor();
        let mut after = [0; 2];
        if unsafe { GetCursorPos(&mut after) } != 0 && pos == after {
            assert_eq!(encoder.cursor_point(), Some((x, y)));
        }
    }

    #[test]
    fn 変換できないサイズとフレームレートは作成前に拒否する() {
        let path = Path::new("test.mp4");
        assert!(Encoder::open(path, 321, 240, 30).is_err());
        assert!(Encoder::open(path, 0, 240, 30).is_err());
        assert!(Encoder::open(path, 320, 240, 60).is_err());
    }

    #[test]
    #[ignore = "OS の H.264 / AAC エンコーダを使う結合テスト"]
    fn 音声を選んだ場合だけ映像と同じ長さの音声トラックを作る() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let pixels = vec![0; 320 * 180 * 4];
        let silence = [[0; 2]; 960];
        for audio in [false, true] {
            let path = dir.path().join(format!("{audio}.mp4"));
            let mut encoder = Encoder::open_tracks(&path, 320, 180, 30, audio)?;
            assert!(encoder.write_audio(&[]).is_err());
            if !audio {
                assert!(encoder.write_audio(&silence).is_err());
            }
            for i in 1..=100 {
                if [2, 48, 50, 100].contains(&i) {
                    encoder.write(&pixels, Duration::from_millis(i * 20))?;
                }
                if audio {
                    encoder.write_audio(&silence)?;
                }
            }
            encoder.finish()?;
            let bytes = std::fs::read(&path)?;
            assert!(bytes.windows(4).any(|s| s == b"avc1"));
            assert_eq!(bytes.windows(4).any(|s| s == b"mp4a"), audio);
            use crate::recording::reader::AudioReader;
            if audio {
                for start in [0, 42_474, 94_330] {
                    let mut reader = AudioReader::open(&path, start)?;
                    let mut pcm = vec![[42; 2]; (96_000 - start) as usize];
                    reader.read(start, &mut pcm)?;
                    assert!(pcm.iter().flatten().all(|s| s.unsigned_abs() <= 2));
                }
                if let Some(dest) = std::env::var_os("PASHARU_TEST_AV") {
                    let mut file = std::fs::File::create_new(dest)?;
                    std::io::copy(&mut std::fs::File::open(path)?, &mut file)?;
                }
            } else {
                assert!(AudioReader::open(&path, 0).is_err());
            }
        }
        Ok(())
    }

    #[test]
    #[ignore = "OS の H.264 エンコーダを使う結合テスト"]
    fn 合成画像を動画に変換する() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let test_output = std::env::var_os("PASHARU_TEST_VIDEO");
        let path = test_output
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| dir.path().join("動画.mp4"));
        assert!(!path.try_exists()?);
        let mut encoder = Encoder::open(&path, 320, 180, 30)?;
        let mut pixels = vec![0; 320 * 180 * 4];
        assert!(encoder.write(&pixels[1..], Duration::from_millis(10)).is_err());
        for i in 1..=60 {
            #[cfg(windows)]
            if std::env::var_os("PASHARU_TEST_CURSOR").is_some() {
                match i {
                    21 => test_cursor(&mut encoder, 161, 91),
                    41 => test_cursor(&mut encoder, 310, 172),
                    _ => {}
                }
            }
            for (n, px) in pixels.chunks_exact_mut(4).enumerate() {
                let color = if n % 320 < i * 5 {
                    [20, 200, 80, 255]
                } else if n / 320 < 90 {
                    [230, 20, 30, 255]
                } else {
                    [30, 20, 230, 255]
                };
                px.copy_from_slice(&color);
            }
            let elapsed = if i == 60 { 3.0 } else { i as f64 / 30.0 };
            encoder.write(&pixels, Duration::from_secs_f64(elapsed))?;
        }
        assert!(encoder.write(&pixels, Duration::from_secs(2)).is_err());
        encoder.finish()?;
        let data = std::fs::read(path)?;
        assert_eq!(&data[4..8], b"ftyp");
        assert!(data.windows(4).any(|s| s == b"moov"));
        assert!(data.windows(4).any(|s| s == b"avc1"));
        Ok(())
    }
}
