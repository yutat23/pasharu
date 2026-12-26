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
    fn pasharu_pcm_open(path: *const u16, length: u32, seek: i64, out: *mut *mut c_void) -> i32;
    fn pasharu_pcm_next(
        handle: *mut c_void,
        pcm: *mut i16,
        capacity: u32,
        position: *mut i64,
        frames: *mut u32,
    ) -> i32;
    fn pasharu_pcm_close(handle: *mut c_void);
}

fn terminated(path: &Path) -> Result<(Vec<u16>, u32)> {
    let mut path: Vec<u16> = path
        .to_str()
        .ok_or(tr!(
            "録画ファイルの場所を確認できません",
            "Couldn’t locate the recording."
        ))?
        .encode_utf16()
        .collect();
    let length = u32::try_from(path.len())?;
    path.push(0);
    Ok((path, length))
}

pub struct Reader {
    handle: NonNull<c_void>,
    size: (u32, u32),
}

impl Reader {
    pub fn open(path: &Path, size: (u32, u32), seek: Duration) -> Result<Self> {
        let (w, h) = size;
        if !(64..=1920).contains(&w) || !(64..=1920).contains(&h) || w.min(h) > 1080 {
            return Err(tr!("録画の大きさが不正です", "Invalid recording size.").into());
        }
        let (path, length) = terminated(path)?;
        let seek = i64::try_from(seek.as_nanos() / 100)?;
        let mut raw = std::ptr::null_mut();
        // 終端の 0 を含むパスは呼び出し中生存する。成功したときだけハンドルを受け取る。
        let code = unsafe { pasharu_reader_open(path.as_ptr(), length, w, h, seek, &mut raw) };
        if code != 0 {
            return Err(tr_format!(
                "録画を開けませんでした（{code:#010X}）",
                "Couldn’t open the recording ({code:#010X})."
            )
            .into());
        }
        Ok(Self {
            handle: NonNull::new(raw).ok_or(tr!(
                "録画の読み込みを開始できませんでした",
                "Couldn’t start reading the recording."
            ))?,
            size,
        })
    }

    pub fn next(&mut self, image: &mut RgbaImage) -> Result<Option<Duration>> {
        if image.dimensions() != self.size {
            return Err(tr!(
                "録画と読み込み先の大きさが一致しません",
                "The frame size doesn’t match the recording."
            )
            .into());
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
                    .ok_or(tr!("時刻が不正です", "Invalid timestamp."))?,
            ))),
            1 => Ok(None),
            _ => Err(tr_format!(
                "録画を読み込めませんでした（{code:#010X}）",
                "Couldn’t read the recording ({code:#010X})."
            )
            .into()),
        }
    }
}

impl Drop for Reader {
    fn drop(&mut self) {
        unsafe { pasharu_reader_close(self.handle.as_ptr()) };
    }
}

/// AAC のパケット境界と編集位置が異なる場合も、指定したサンプルから順に取り出す。
pub struct AudioReader {
    handle: NonNull<c_void>,
    pcm: Vec<[i16; 2]>,
    first: i64,
    count: usize,
    end: bool,
}

impl AudioReader {
    pub fn open(path: &Path, start: i64) -> Result<Self> {
        let (path, length) = terminated(path)?;
        let mut raw = std::ptr::null_mut();
        // 直前のパケットから復号できるよう、開始点の 1/4 秒前を指定する。
        let seek = start.saturating_sub(12_000).max(0);
        let code = unsafe { pasharu_pcm_open(path.as_ptr(), length, seek, &mut raw) };
        if code != 0 {
            return Err(tr_format!(
                "録画の音声を開けませんでした（{code:#010X}）",
                "Couldn’t open the audio track ({code:#010X})."
            )
            .into());
        }
        Ok(Self {
            handle: NonNull::new(raw).ok_or(tr!(
                "音声の読み込みを開始できませんでした",
                "Couldn’t start reading the audio."
            ))?,
            pcm: vec![[0; 2]; 16_384],
            first: 0,
            count: 0,
            end: false,
        })
    }

    fn next(&mut self) -> Result<()> {
        let (mut position, mut frames) = (0, 0);
        // ネイティブ側も左右の組数で容量を検査し、この呼び出し中にコピーを完了する。
        let code = unsafe {
            pasharu_pcm_next(
                self.handle.as_ptr(),
                self.pcm.as_mut_ptr().cast(),
                self.pcm.len() as u32,
                &mut position,
                &mut frames,
            )
        };
        match code {
            0 if frames > 0 && frames as usize <= self.pcm.len() => {
                if (self.count > 0 && position <= self.first) || position > i64::MAX - i64::from(frames) {
                    return Err(tr!("録画の音声の時刻が不正です", "Invalid audio timestamp.").into());
                }
                self.first = position;
                self.count = frames as usize;
            }
            1 => self.end = true,
            _ => {
                return Err(tr_format!(
                    "録画の音声を読み込めませんでした（{code:#010X}）",
                    "Couldn’t read the audio track ({code:#010X}).",
                )
                .into())
            }
        }
        Ok(())
    }

    pub fn read(&mut self, mut start: i64, mut output: &mut [[i16; 2]]) -> Result<()> {
        while !output.is_empty() {
            let end = self.first + self.count as i64;
            if self.end || start < self.first {
                // OS の丸めや AAC の末尾の端数だけを無音で補う。欠落したトラックは黙って捨てない。
                let gap = if self.end {
                    start + output.len() as i64 - end
                } else {
                    self.first - start
                };
                if self.count == 0 || gap > 4_800 {
                    return Err(tr!(
                        "指定した区間に音声がありません",
                        "There is no audio in this section."
                    )
                    .into());
                }
                let len = if self.end {
                    output.len()
                } else {
                    output.len().min(gap as usize)
                };
                output[..len].fill([0; 2]);
                output = &mut output[len..];
                start += len as i64;
            } else if end <= start {
                self.next()?;
            } else {
                let offset = (start - self.first) as usize;
                let len = output.len().min(self.count - offset);
                output[..len].copy_from_slice(&self.pcm[offset..offset + len]);
                output = &mut output[len..];
                start += len as i64;
            }
        }
        Ok(())
    }
}

impl Drop for AudioReader {
    fn drop(&mut self) {
        unsafe { pasharu_pcm_close(self.handle.as_ptr()) };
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
