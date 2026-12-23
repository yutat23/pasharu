//! 履歴内の MP4 を時刻順に読み出す。バッファは呼び出し側で使い回す。

use crate::Result;
use image::RgbaImage;
use std::{ffi::c_void, path::Path, ptr::NonNull, time::Duration};

extern "C" {
    fn pasharu_reader_open(
        path: *const u16,
        length: u32,
        width: u32,
        height: u32,
        seek: i64,
        out: *mut *mut c_void,
    ) -> i32;
    fn pasharu_reader_next(handle: *mut c_void, rgba: *mut u8, bytes: u32, pts: *mut i64) -> i32;
    fn pasharu_reader_close(handle: *mut c_void);
}

pub struct Reader {
    handle: NonNull<c_void>,
    size: (u32, u32),
}

impl Reader {
    pub fn open(path: &Path, size: (u32, u32), seek: Duration) -> Result<Self> {
        let (w, h) = size;
        if !(64..=1920).contains(&w) || !(64..=1920).contains(&h) || w.min(h) > 1080 {
            return Err("録画の大きさが不正です".into());
        }
        let mut path: Vec<u16> = path
            .to_str()
            .ok_or("録画ファイルの場所を確認できません")?
            .encode_utf16()
            .collect();
        let length = u32::try_from(path.len())?;
        path.push(0);
        let seek = i64::try_from(seek.as_nanos() / 100)?;
        let mut raw = std::ptr::null_mut();
        // 終端の 0 を含むパスは呼び出し中生存する。成功したときだけハンドルを受け取る。
        let code = unsafe { pasharu_reader_open(path.as_ptr(), length, w, h, seek, &mut raw) };
        if code != 0 {
            return Err(format!("録画を開けませんでした（{code:#010X}）").into());
        }
        Ok(Self {
            handle: NonNull::new(raw).ok_or("録画の読み込みを開始できませんでした")?,
            size,
        })
    }

    pub fn next(&mut self, image: &mut RgbaImage) -> Result<Option<Duration>> {
        if image.dimensions() != self.size {
            return Err("録画と読み込み先の大きさが一致しません".into());
        }
        let mut pts = 0;
        let bytes: &mut [u8] = image.as_mut();
        // 出力領域の長さと録画の実寸の両方をネイティブ側で照合する。
        let code = unsafe {
            pasharu_reader_next(
                self.handle.as_ptr(),
                bytes.as_mut_ptr(),
                bytes.len().try_into()?,
                &mut pts,
            )
        };
        match code {
            0 => Ok(Some(Duration::from_nanos(
                u64::try_from(pts.max(0))?
                    .checked_mul(100)
                    .ok_or("時刻が不正です")?,
            ))),
            1 => Ok(None),
            _ => Err(format!("録画を読み込めませんでした（{code:#010X}）").into()),
        }
    }
}

impl Drop for Reader {
    fn drop(&mut self) {
        unsafe { pasharu_reader_close(self.handle.as_ptr()) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recording::encoder::Encoder;
    use image::Rgba;

    #[test]
    #[ignore = "OS の H.264 デコーダでシーク・色・上下・時刻を確認する"]
    fn 静止区間を含む録画から実際の表示時刻と画素を読み取る() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("動画テスト.mp4");
        let (w, h) = (402, 222);
        let mut encoder = Encoder::open(&path, w, h, 30)?;
        let mut frame = RgbaImage::from_fn(w, h, |_, y| {
            if y < h / 2 {
                Rgba([230, 40, 20, 255])
            } else {
                Rgba([25, 60, 210, 255])
            }
        });
        let durations = [340, 790, 1370, 2100, 2800, 3100];
        for ms in durations {
            encoder.write(&frame, Duration::from_millis(ms))?;
        }
        encoder.finish()?;
        assert!(Reader::open(&path, (w, h + 2), Duration::ZERO).is_err());
        let mut reader = Reader::open(&path, (w, h), Duration::ZERO)?;
        assert!(reader.next(&mut RgbaImage::new(64, 64)).is_err());
        for target in [0, 340, 790, 1370, 2100, 2800] {
            let time = reader.next(&mut frame)?.ok_or("映像が短すぎます")?;
            assert!(
                time.abs_diff(Duration::from_millis(target)) < Duration::from_millis(2),
                "時刻 {time:?} 期待 {target}"
            );
            let top = frame.get_pixel(28, 28).0;
            let bottom = frame.get_pixel(398, 200).0;
            assert!(top[0] > 170 && top[2] < 80 && top[3] == 255, "上端 {top:?}");
            assert!(
                bottom[0] < 80 && bottom[2] > 150 && bottom[3] == 255,
                "下端 {bottom:?}"
            );
        }
        assert!(reader.next(&mut frame)?.is_none());
        let mut reader = Reader::open(&path, (w, h), Duration::from_millis(1250))?;
        let time = reader.next(&mut frame)?.ok_or("シーク後の画像がありません")?;
        assert!(time <= Duration::from_millis(1371), "シーク後の時刻 {time:?}");
        Ok(())
    }
}
