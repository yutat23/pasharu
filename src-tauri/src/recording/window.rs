//! 録画元を OS のウィンドウに固定する。取得失敗時に画面の切り抜きへ切り替えない。
use std::time::{Duration, Instant};

use image::RgbaImage;
use xcap::FrameBufferPool;

use super::stream::Spec;
use crate::{capture::Target, Error, Result};

#[cfg(target_os = "macos")]
#[path = "window/macos.rs"]
mod native;
#[cfg(windows)]
#[path = "window/windows.rs"]
mod native;

pub struct WindowStream {
    stream: native::Stream,
    target: Target,
    waiting: Option<Instant>,
    next_check: Instant,
}

fn unavailable() -> Error {
    tr!(
        "録画対象のウィンドウが閉じられたか、最小化されました",
        "The recording window was closed or minimized."
    )
    .into()
}

impl WindowStream {
    pub fn open(target: Target, spec: Spec, pool: FrameBufferPool) -> Result<Self> {
        native::bounds(target).ok_or_else(unavailable)?;
        let stream = native::Stream::open(target, spec, pool).map_err(|e| {
            tr_format!(
                "ウィンドウ録画を開始できませんでした。{e}",
                "Couldn’t start window recording. {e}"
            )
        })?;
        let now = Instant::now();
        Ok(Self {
            stream,
            target,
            waiting: Some(now),
            next_check: now,
        })
    }

    pub fn next_frame(&mut self) -> Result<Option<RgbaImage>> {
        // 静止中に映像が届かない場合も、最小化されたまま音声だけ録音し続けない。
        if Instant::now() >= self.next_check {
            native::bounds(self.target).ok_or_else(unavailable)?;
            self.next_check = Instant::now() + Duration::from_millis(200);
        }
        let frame = self.stream.next_frame()?;
        if frame.is_some() {
            self.waiting = None;
        } else if self
            .waiting
            .is_some_and(|t| t.elapsed() >= Duration::from_secs(5))
        {
            return Err(tr!(
                "ウィンドウの映像を受け取れませんでした。表示と画面収録の許可を確認してください",
                "No window frames received. Check window visibility and screen recording permission."
            )
            .into());
        }
        Ok(frame)
    }
}

/// リサイズ後も縦横比を保って、開始時に決めた動画の中央に収める。
fn fit((w, h): (u32, u32), (width, height): (u32, u32)) -> (u32, u32, u32, u32) {
    let scale = (f64::from(width) / f64::from(w)).min(f64::from(height) / f64::from(h));
    let x = ((f64::from(w) * scale).round() as u32).clamp(1, width);
    let y = ((f64::from(h) * scale).round() as u32).clamp(1, height);
    ((width - x) / 2, (height - y) / 2, x, y)
}

pub(super) fn cursor(target: Target, size: (u32, u32)) -> Option<(i32, i32)> {
    native::cursor(target, size)
}

fn position((x, y): (i32, i32), (w, h): (u32, u32), size: (u32, u32)) -> Option<(i32, i32)> {
    if x < 0 || y < 0 || x as u32 >= w || y as u32 >= h {
        return None;
    }
    let (left, top, width, height) = fit((w, h), size);
    let map = |p: i32, from: u32, to: u32| (i64::from(p) * i64::from(to) / i64::from(from)) as i32;
    Some((left as i32 + map(x, w, width), top as i32 + map(y, h, height)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 縦横比が変わっても全体を収めて輪の位置を合わせる() {
        let size = (960, 540);
        assert_eq!(fit((1920, 1080), size), (0, 0, 960, 540));
        assert_eq!(fit((640, 640), size), (210, 0, 540, 540));
        assert_eq!(fit((1920, 720), size), (0, 90, 960, 360));
        assert_eq!(position((320, 320), (640, 640), size), Some((480, 270)));
        assert_eq!(position((0, 0), (1920, 720), size), Some((0, 90)));
        assert_eq!(position((-1, 0), (1920, 720), size), None);
        assert_eq!(position((5, 720), (1920, 720), size), None);
    }
}
