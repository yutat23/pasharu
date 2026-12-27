//! 画面の取得とサイズ調整。キューは最新の 1 枚だけに制限する。

use image::RgbaImage;
use std::time::{Duration, Instant};
use xcap::{CaptureRegion, FrameBufferPool, FrameReceiver, OutputSize, VideoRecorder, VideoRecorderOptions};

use super::Options;
use crate::capture::{Display, Region, Target};
use crate::Result;

#[derive(Debug, Clone, Copy)]
pub struct Spec {
    pub display: Display,
    pub window: Option<Target>,
    pub area: CaptureRegion,
    pub size: (u32, u32),
    pub fps: u32,
    pub cursor: bool,
    pub highlight: bool,
    pub audio: super::Audio,
    pub limit: Option<Duration>,
}

impl Spec {
    /// 画面に見えている一部分ではなく、選択したウィンドウ全体で出力寸法を固定する。
    pub fn window(display: Display, target: Target, options: Options) -> Result<Self> {
        let (width, height) = target.size();
        let area = CaptureRegion {
            x: 0,
            y: 0,
            width: width & !1,
            height: height & !1,
        };
        Self::from_area(display, Some(target), area, options)
    }

    pub fn new(display: Display, region: Region, options: Options) -> Result<Self> {
        // 選択範囲より外側を映さない。H.264 用の偶数化も内側へ丸める。
        let axis = |start: f64, extent: f64, max: u32| -> Result<(u32, u32)> {
            let end = start + extent;
            if !start.is_finite() || !end.is_finite() || start < 0.0 || end > 1.0 + 1e-9 || extent <= 0.0 {
                return Err(tr!(
                    "録画する範囲が画面からはみ出しています",
                    "The recording area extends off screen."
                )
                .into());
            }
            let left = (start * f64::from(max) - 1e-7).ceil() as u32;
            let right = (end * f64::from(max) + 1e-7).floor() as u32;
            let length = right.min(max).saturating_sub(left) & !1;
            Ok((left, length))
        };
        let (x, width) = axis(region.x, region.width, display.width)?;
        let (y, height) = axis(region.y, region.height, display.height)?;
        let area = CaptureRegion { x, y, width, height };
        Self::from_area(display, None, area, options)
    }

    fn from_area(
        display: Display,
        window: Option<Target>,
        area: CaptureRegion,
        options: Options,
    ) -> Result<Self> {
        let Options {
            fps,
            cursor,
            highlight,
            audio,
            max_height,
            limit_seconds,
        } = options;
        if !matches!(fps, 15 | 30) {
            return Err(tr!(
                "フレームレートは 15 または 30 fps を選んでください",
                "Choose 15 or 30 fps."
            )
            .into());
        }
        if !matches!(max_height, 720 | 1080) {
            return Err(tr!(
                "録画サイズの上限は 720p または 1080p を選んでください",
                "Choose a resolution limit of 720p or 1080p."
            )
            .into());
        }
        if limit_seconds.is_some_and(|n| !(1..=3600).contains(&n)) {
            return Err(tr!(
                "自動停止の時間は 1 秒から 60 分の間で指定してください",
                "Choose a time limit from 1 second to 60 minutes."
            )
            .into());
        }
        let (width, height) = (area.width, area.height);
        let scale = (f64::from(max_height * 16 / 9) / f64::from(width.max(height)))
            .min(f64::from(max_height) / f64::from(width.min(height)))
            .min(1.0);
        let fit = |v| (f64::from(v) * scale).round() as u32 & !1;
        let size = (fit(width), fit(height));
        if size.0.min(size.1) < 64 {
            return Err(tr!(
                "録画範囲を広げてください。出力の幅・高さは 64 px 以上必要です",
                "Enlarge the region so the recording is at least 64 px on each side.",
            )
            .into());
        }
        Ok(Self {
            display,
            window,
            area,
            size,
            fps,
            cursor,
            highlight: cursor && highlight,
            audio,
            limit: limit_seconds.map(Duration::from_secs),
        })
    }

    pub fn output_pool(self) -> FrameBufferPool {
        let (w, h) = self.size;
        let size = (self.area.width, self.area.height);
        let capacity = if self.window.is_some() || size == (w, h) {
            2
        } else if size == (w * 2, h * 2) || size == (w * 3, h * 3) {
            1
        } else {
            // 汎用の縮小処理は毎回新しいバッファを返すため、処理済みの画像をプールしない。
            0
        };
        FrameBufferPool::new(capacity)
    }
}

struct Stream {
    recorder: VideoRecorder,
    frames: FrameReceiver,
}

impl Drop for Stream {
    fn drop(&mut self) {
        let _ = self.recorder.stop();
    }
}

pub enum Source {
    Display(Box<Screen>),
    Window(Box<super::window::WindowStream>),
}

impl Source {
    pub fn open(spec: Spec, pool: FrameBufferPool) -> Result<Self> {
        match spec.window {
            Some(target) => Ok(Self::Window(Box::new(super::window::WindowStream::open(
                target, spec, pool,
            )?))),
            None => Ok(Self::Display(Box::new(Screen::open(spec, pool)?))),
        }
    }

    pub fn next_frame(&mut self) -> Result<Option<RgbaImage>> {
        match self {
            Self::Display(source) => source.next_frame(),
            Self::Window(source) => source.next_frame(),
        }
    }
}

pub struct Screen {
    spec: Spec,
    pool: FrameBufferPool,
    input_pool: FrameBufferPool,
    stream: Option<Stream>,
    waiting: Option<Instant>,
    #[cfg(windows)]
    next: Instant,
}

impl Screen {
    pub fn open(spec: Spec, pool: FrameBufferPool) -> Result<Self> {
        let monitor = spec.display.monitor()?;
        // 縮小時は元フレームと出力で容量が異なるので、再利用するバッファも分ける。
        let input_pool = if spec.size == (spec.area.width, spec.area.height) {
            pool.clone()
        } else {
            FrameBufferPool::new(1)
        };
        let options = VideoRecorderOptions::default()
            .fps(spec.fps)
            .region(spec.area)
            .output_size(OutputSize::Logical)
            .captures_cursor(spec.cursor)
            .excludes_own_windows(true)
            .buffer_pool(input_pool.clone())
            .channel_capacity(1);
        let start = monitor
            .video_recorder_with_options(options)
            .and_then(|(recorder, frames)| {
                recorder.start()?;
                Ok(Stream { recorder, frames })
            });
        #[cfg(target_os = "macos")]
        let stream = Some(start?);
        // 一部の仮想ディスプレイなどで DXGI を利用できない場合だけ GDI で取得する。
        #[cfg(windows)]
        let stream = start.ok();
        Ok(Self {
            spec,
            pool,
            input_pool,
            stream,
            waiting: Some(Instant::now()),
            #[cfg(windows)]
            next: Instant::now(),
        })
    }

    pub fn next_frame(&mut self) -> Result<Option<RgbaImage>> {
        use std::sync::mpsc::RecvTimeoutError;
        let frame = if let Some(stream) = &self.stream {
            match stream.frames.recv_timeout(Duration::from_millis(40)) {
                Ok(frame) => {
                    self.waiting = None;
                    frame
                }
                Err(RecvTimeoutError::Timeout) => {
                    if self
                        .waiting
                        .is_some_and(|start| start.elapsed() > Duration::from_secs(4))
                    {
                        #[cfg(windows)]
                        {
                            self.stream = None;
                        }
                        #[cfg(target_os = "macos")]
                        return Err(tr!(
                            "画面から映像を受け取れませんでした。画面収録の許可を確認してください",
                            "No frames received. Check Screen Recording permission.",
                        )
                        .into());
                    }
                    return Ok(None);
                }
                Err(RecvTimeoutError::Disconnected) => {
                    return Err(tr!("画面との接続が切れました", "The display was disconnected.",).into())
                }
            }
        } else {
            #[cfg(windows)]
            return self.gdi_frame().map(Some);
            #[cfg(not(windows))]
            return Err(tr!(
                "録画用の画面が見つかりません",
                "The recording display is unavailable."
            )
            .into());
        };
        let image = RgbaImage::from_raw(frame.width, frame.height, frame.raw)
            .ok_or(tr!("録画フレームの形式が不正です", "Invalid video frame format."))?;
        self.fit(image).map(Some)
    }

    #[cfg(windows)]
    fn gdi_frame(&mut self) -> Result<RgbaImage> {
        // GDI に切り替えたときは CPU 使用率を抑えるため 15 fps を上限にする。
        std::thread::sleep(self.next.saturating_duration_since(Instant::now()));
        self.next = Instant::now() + Duration::from_millis(67);
        let a = self.spec.area;
        let image = self
            .spec
            .display
            .monitor()?
            .capture_region(a.x, a.y, a.width, a.height)?;
        self.fit(image)
    }

    fn fit(&self, image: RgbaImage) -> Result<RgbaImage> {
        // 画面の切り替わりなどで選択範囲と違う映像が届いたら録画を打ち切る。
        if image.dimensions() != (self.spec.area.width, self.spec.area.height) {
            return Err(tr!(
                "録画する画面のサイズが変わりました",
                "The display size changed during recording."
            )
            .into());
        }
        if image.dimensions() == self.spec.size {
            return Ok(image);
        }
        let scaled = super::resize::shrink(&image, self.spec.size, &self.pool);
        if self.stream.is_some() {
            self.input_pool.recycle(image.into_raw());
        }
        Ok(scaled)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DISPLAY: Display = Display {
        id: 1,
        x: -3840,
        y: -50,
        width: 3840,
        height: 2160,
    };
    const FULL: Region = Region {
        x: 0.,
        y: 0.,
        width: 1.,
        height: 1.,
    };

    #[test]
    fn 選んだ画面の内側だけを偶数画素で使う() {
        let region = Region {
            x: 0.1001,
            y: 0.1234,
            width: 0.3,
            height: 0.4,
        };
        let spec = Spec::new(
            DISPLAY,
            region,
            Options {
                fps: 15,
                ..Options::default()
            },
        )
        .unwrap();
        assert_eq!(
            spec.area,
            CaptureRegion {
                x: 385,
                y: 267,
                width: 1150,
                height: 862
            }
        );
        assert_eq!(spec.size, (1150, 862));
        assert_eq!(
            Spec::new(DISPLAY, FULL, Options::default()).unwrap().size,
            (1920, 1080)
        );
        let portrait = Display {
            width: 1440,
            height: 2560,
            ..DISPLAY
        };
        assert_eq!(
            Spec::new(portrait, FULL, Options::default()).unwrap().size,
            (1080, 1920)
        );
        let small = Options {
            max_height: 720,
            limit_seconds: Some(30),
            ..Options::default()
        };
        assert_eq!(Spec::new(DISPLAY, FULL, small).unwrap().size, (1280, 720));
        let rotated = Spec::new(portrait, FULL, small).unwrap();
        assert_eq!(rotated.size, (720, 1280));
        assert_eq!(rotated.limit, Some(Duration::from_secs(30)));
    }

    #[test]
    fn 空や画面外の範囲は拒否する() {
        for region in [
            Region { width: 0., ..FULL },
            Region { height: 0.01, ..FULL },
            Region { x: -0.1, ..FULL },
            Region { y: 0.1, ..FULL },
            Region {
                width: f64::NAN,
                ..FULL
            },
        ] {
            assert!(Spec::new(DISPLAY, region, Options::default()).is_err());
        }
        for invalid in [
            Options {
                fps: 120,
                ..Options::default()
            },
            Options {
                max_height: 0,
                ..Options::default()
            },
            Options {
                limit_seconds: Some(0),
                ..Options::default()
            },
            Options {
                limit_seconds: Some(3601),
                ..Options::default()
            },
        ] {
            assert!(Spec::new(DISPLAY, FULL, invalid).is_err());
        }
    }
}
