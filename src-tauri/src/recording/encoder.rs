//! OS 標準の H.264 エンコーダ。生成から破棄まで同じスレッド上で扱う。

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
        out: *mut *mut c_void,
    ) -> i32;
    fn pasharu_video_write(handle: *mut c_void, rgba: *const u8, pts: i64, duration: i64) -> i32;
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
    #[cfg(windows)]
    interval: Duration,
}

fn check(code: i32, operation: &str) -> Result<()> {
    match code {
        0 => Ok(()),
        #[cfg(windows)]
        n if n == 0x8007007e_u32 as i32 => Err("録画には Windows の Media Feature Pack が必要です".into()),
        _ => Err(format!("動画を{operation}できませんでした（{code:#010X}）").into()),
    }
}

impl Encoder {
    pub fn open(path: &Path, width: u32, height: u32, fps: u32) -> Result<Self> {
        if ![width, height]
            .iter()
            .all(|n| (64..=4096).contains(n) && n.is_multiple_of(2))
            || !matches!(fps, 15 | 30)
        {
            return Err("録画サイズまたはフレームレートが不正です".into());
        }
        let mut path: Vec<u16> = path
            .to_str()
            .ok_or("保存先の文字を変換できません")?
            .encode_utf16()
            .collect();
        let length = u32::try_from(path.len())?;
        path.push(0);
        let bitrate = (width * height * fps / 8).clamp(500_000, 12_000_000);
        let mut raw = std::ptr::null_mut();
        // path は終端の 0 を含み、呼び出し中は生存する。成功時だけ所有権を受け取る。
        let code =
            unsafe { pasharu_video_open(path.as_ptr(), length, width, height, fps, bitrate, &mut raw) };
        check(code, "作成")?;
        Ok(Self {
            handle: NonNull::new(raw).ok_or("録画を開始できませんでした")?,
            bytes: width as usize * height as usize * 4,
            pts: 0,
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
            return Err("録画フレームの大きさまたは時刻が不正です".into());
        }
        // 長さを上で検査した。ネイティブ側はこの呼び出し中に画素をコピーする。
        let code =
            unsafe { pasharu_video_write(self.handle.as_ptr(), rgba.as_ptr(), self.pts, end - self.pts) };
        check(code, "書き込み")?;
        self.pts = end;
        Ok(())
    }

    pub fn finish(self) -> Result<()> {
        if self.pts == 0 {
            return Err("録画できるフレームがありませんでした".into());
        }
        check(
            unsafe { pasharu_video_finish(self.handle.as_ptr(), self.pts) },
            "保存",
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
