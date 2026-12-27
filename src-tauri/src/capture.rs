//! 画面の取得と切り抜き。

use image::RgbaImage;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use xcap::{Monitor, Window};

use crate::Result;

pub struct Frame {
    pub image: RgbaImage,
    pub display: Display,
}

/// OS の画面座標（macOS はポイント、Windows はピクセル）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Display {
    pub id: u32,
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

impl Display {
    pub fn contains(&self, (px, py): (f64, f64)) -> bool {
        let (x, y) = (f64::from(self.x), f64::from(self.y));
        px >= x && py >= y && px < x + f64::from(self.width) && py < y + f64::from(self.height)
    }

    pub fn monitor(self) -> Result<Monitor> {
        Monitor::all()?
            .into_iter()
            .find(|m| bounds(m).is_ok_and(|b| b == self))
            .ok_or_else(|| {
                tr!(
                    "画面の構成が変わりました。範囲を選び直してください",
                    "The display layout changed. Select the region again."
                )
                .into()
            })
    }
}

/// 画面に対する割合（0〜1）で表した範囲。表示倍率に左右されない。
#[derive(Debug, Clone, Copy, Deserialize, Serialize, PartialEq)]
pub struct Region {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

pub fn capture_all() -> Result<Vec<Frame>> {
    let frames = Monitor::all()?.iter().map(grab).collect::<Result<Vec<_>>>()?;
    if frames.is_empty() {
        return Err(tr!("画面が見つかりません", "Display not found.").into());
    }
    Ok(frames)
}

/// 指定した位置を含む画面を撮る。見つからなければ最初の画面を使う。
pub fn capture_at(point: (f64, f64)) -> Result<Frame> {
    grab(&monitor_at(point)?)
}

pub fn display_at(point: (f64, f64)) -> Result<Display> {
    bounds(&monitor_at(point)?)
}

fn monitor_at(point: (f64, f64)) -> Result<Monitor> {
    let monitors = Monitor::all()?;
    let index = monitors
        .iter()
        .position(|m| bounds(m).is_ok_and(|b| b.contains(point)))
        .unwrap_or(0);
    monitors
        .into_iter()
        .nth(index)
        .ok_or_else(|| tr!("画面が見つかりません", "Display not found.").into())
}

fn bounds(m: &Monitor) -> Result<Display> {
    Ok(Display {
        id: m.id()?,
        x: m.x()?,
        y: m.y()?,
        width: m.width()?,
        height: m.height()?,
    })
}

fn grab(m: &Monitor) -> Result<Frame> {
    Ok(Frame {
        image: m.capture_image()?,
        display: bounds(m)?,
    })
}

/// 画像そのものは保持せず、画面の配置と倍率が変わっていないときだけ再撮影する。
#[derive(Clone, Copy)]
pub struct LastRegion {
    pub display: Display,
    pub pixels: (u32, u32),
    pub region: Region,
    pub output: crate::photo::Output,
}

impl LastRegion {
    pub fn repeat(self) -> Result<RgbaImage> {
        let monitor = self.display.monitor()?;
        let area = self.region.bounds(self.pixels)?;
        let screen = (self.display.width, self.display.height);
        let Some((x, y, width, height, scale)) = area.request(screen, self.pixels) else {
            // 表示座標と画像の倍率が整数でない場合は、最初と同じ手順で丸める。
            let image = monitor.capture_image()?;
            if image.dimensions() != self.pixels {
                return Err(tr!(
                    "画面の解像度が変わりました。範囲を選び直してください",
                    "The display resolution changed. Select the region again.",
                )
                .into());
            }
            return Ok(area.take(image));
        };
        let image = monitor.capture_region(x, y, width, height)?;
        if image.dimensions() != (width * scale, height * scale) {
            return Err(tr!(
                "画面の解像度が変わりました。範囲を選び直してください",
                "The display resolution changed. Select the region again."
            )
            .into());
        }
        if image.dimensions() == (area.width, area.height) {
            return Ok(image);
        }
        Ok(PixelArea {
            x: area.x % scale,
            y: area.y % scale,
            ..area
        }
        .take(image))
    }
}

struct PixelArea {
    x: u32,
    y: u32,
    width: u32,
    height: u32,
}

impl PixelArea {
    /// 選択確定後は元の画面を保持しないので、同じバッファの先頭に必要な行を詰める。
    fn take(self, image: RgbaImage) -> RgbaImage {
        let stride = image.width() as usize * 4;
        let width = self.width as usize * 4;
        let len = width * self.height as usize;
        let mut data = image.into_raw();
        let start = self.y as usize * stride + self.x as usize * 4;
        if width == stride {
            if start != 0 {
                data.copy_within(start..start + len, 0);
            }
        } else {
            for row in 0..self.height as usize {
                let src = start + row * stride;
                data.copy_within(src..src + width, row * width);
            }
        }
        data.truncate(len);
        RgbaImage::from_raw(self.width, self.height, data).expect("画像の内側の有効な範囲")
    }

    /// 画面取得 API は macOS ではポイント、Windows では画素で指定する。
    /// Retina の境界が画素の途中なら外側の 1 ポイントまで取得し、最後に余分な画素を落とす。
    fn request(&self, screen: (u32, u32), pixels: (u32, u32)) -> Option<(u32, u32, u32, u32, u32)> {
        let scale = pixels.0.checked_div(screen.0)?;
        if scale == 0 || screen.0 * scale != pixels.0 || screen.1.checked_mul(scale)? != pixels.1 {
            return None;
        }
        let (x, y) = (self.x / scale, self.y / scale);
        let width = (self.x + self.width).div_ceil(scale) - x;
        let height = (self.y + self.height).div_ceil(scale) - y;
        Some((x, y, width, height, scale))
    }
}

impl Region {
    fn bounds(self, (w, h): (u32, u32)) -> Result<PixelArea> {
        if ![self.x, self.y, self.width, self.height]
            .into_iter()
            .all(f64::is_finite)
        {
            return Err(tr!("選択範囲が不正です", "Invalid selection.").into());
        }
        let edge = |v: f64, max: u32| (v.clamp(0.0, 1.0) * f64::from(max)).round() as u32;
        let (x, right) = (edge(self.x, w), edge(self.x + self.width, w));
        let (y, bottom) = (edge(self.y, h), edge(self.y + self.height, h));
        if right <= x || bottom <= y {
            return Err(tr!("選択範囲が小さすぎます", "The selection is too small.").into());
        }
        Ok(PixelArea {
            x,
            y,
            width: right - x,
            height: bottom - y,
        })
    }
}

#[derive(Clone, Copy)]
pub struct LastWindow {
    pub target: Target,
    pub output: crate::photo::Output,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Target {
    id: u32,
    pid: u32,
    x: i32,
    y: i32,
    width: u32,
    height: u32,
}

impl Target {
    pub fn identity(self) -> (u32, u32) {
        (self.id, self.pid)
    }

    pub fn size(self) -> (u32, u32) {
        (self.width, self.height)
    }

    fn from_window(window: Window) -> Option<Self> {
        let pid = window.pid().ok()?;
        if pid == std::process::id() {
            return None;
        }
        // macOS では Window::all が画面上にあるウィンドウだけを返す
        #[cfg(not(target_os = "macos"))]
        if window.is_minimized().ok()? {
            return None;
        }
        let (width, height) = (window.width().ok()?, window.height().ok()?);
        if width < 32 || height < 32 {
            return None;
        }
        Some(Self {
            id: window.id().ok()?,
            pid,
            x: window.x().ok()?,
            y: window.y().ok()?,
            width,
            height,
        })
    }

    /// 複数の画面をまたぐときは各画面に重なる部分だけを強調する。
    pub fn highlight(&self, display: Display) -> Option<Region> {
        let edge = |v: f64, max: u32| (v / f64::from(max)).clamp(0.0, 1.0);
        let x = f64::from(self.x) - f64::from(display.x);
        let y = f64::from(self.y) - f64::from(display.y);
        let left = edge(x, display.width);
        let top = edge(y, display.height);
        let width = edge(x + f64::from(self.width), display.width) - left;
        let height = edge(y + f64::from(self.height), display.height) - top;
        (width > 0.0 && height > 0.0).then_some(Region {
            x: left,
            y: top,
            width,
            height,
        })
    }

    /// 選択時の座標は使わない。閉じたときに背後の別のウィンドウを撮らない。
    pub fn capture(&self) -> Result<RgbaImage> {
        let window = Window::all()?
            .into_iter()
            .find(|w| w.id().ok() == Some(self.id) && w.pid().ok() == Some(self.pid))
            .ok_or(tr!(
                "対象のウィンドウが見つかりません。表示してから選び直してください",
                "Window not found. Show the window and select it again."
            ))?;
        #[cfg(not(target_os = "macos"))]
        if window.is_minimized()? {
            return Err(tr!(
                "最小化したウィンドウを元に戻してください",
                "Restore the minimized window."
            )
            .into());
        }
        Ok(window.capture_image()?)
    }
}

/// macOS の is_focused はアプリ単位のため、その中で最前面の対象を選ぶ。
pub fn active_window() -> Result<Target> {
    Window::all()?
        .into_iter()
        .filter(|w| w.is_focused().unwrap_or(false))
        .find_map(Target::from_window)
        .ok_or_else(|| {
            tr!(
                "撮影するアプリのウィンドウを手前に出してから実行してください",
                "Bring the window you want to capture to the front and try again.",
            )
            .into()
        })
}

/// 手前から順に並ぶ。タイトルやウィンドウの内容は取得しない。
pub fn targets() -> Result<Vec<Target>> {
    Ok(Window::all()?
        .into_iter()
        .filter_map(Target::from_window)
        .collect())
}

pub fn crop(image: &RgbaImage, r: Region) -> Result<RgbaImage> {
    let area = r.bounds(image.dimensions())?;
    Ok(image::imageops::crop_imm(image, area.x, area.y, area.width, area.height).to_image())
}

pub fn take_region(frame: Arc<Frame>, r: Region) -> Result<RgbaImage> {
    match Arc::try_unwrap(frame) {
        Ok(frame) => Ok(r.bounds(frame.image.dimensions())?.take(frame.image)),
        // 別の処理がまだ読み取り中なら元画像は変更できない。
        Err(shared) => crop(&shared.image, r),
    }
}

/// 検証用プロセスの専用ウィンドウの内側 400×220 に限ってテストする。
#[cfg(any(test, all(windows, feature = "webview-test")))]
pub(crate) fn fixture(title: &str) -> Result<(Target, Display, Region)> {
    let pid: u32 = std::env::var("PASHARU_TEST_PATTERN_PID")?.parse()?;
    let pattern = Window::all()?
        .into_iter()
        .find(|w| w.pid().ok() == Some(pid) && w.title().as_deref().ok() == Some(title))
        .ok_or_else(|| format!("テスト用のウィンドウが見つかりません。{title} (PID {pid})"))?;
    let display = bounds(&pattern.current_monitor()?)?;
    let (w, h) = (pattern.width()?, pattern.height()?);
    assert!(w >= 440 && h >= 260 && !pattern.is_minimized()?);
    let region = Region {
        x: (pattern.x()? - display.x + (w as i32 - 400) / 2) as f64 / display.width as f64,
        y: (pattern.y()? - display.y + (h as i32 - 220) / 2) as f64 / display.height as f64,
        width: 400.0 / f64::from(display.width),
        height: 220.0 / f64::from(display.height),
    };
    let target = Target::from_window(pattern).ok_or("テスト対象が非表示です")?;
    Ok((target, display, region))
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    fn sample() -> RgbaImage {
        RgbaImage::from_fn(200, 100, |x, y| Rgba([x as u8, y as u8, 7, 255]))
    }

    #[test]
    fn 範囲の確定時はバッファを再利用して全画素を保つ() {
        let display = Display {
            id: 0,
            x: 0,
            y: 0,
            width: 200,
            height: 100,
        };
        for (x, y, width, height) in [
            (0., 0., 1., 1.),
            (0., 0.12, 1., 0.75),
            (0.01, 0., 0.97, 1.),
            (0., 0., 0.21, 0.53),
            (0.23, 0.35, 0.38, 0.65),
            (0.995, 0.99, 0.005, 0.01),
        ] {
            let r = Region { x, y, width, height };
            let frame = Arc::new(Frame {
                image: sample(),
                display,
            });
            let original = frame.image.as_ptr();
            let expected = crop(&frame.image, r).unwrap();
            assert_eq!(take_region(frame.clone(), r).unwrap(), expected);
            assert_eq!(frame.image, sample());
            let output = take_region(frame, r).unwrap();
            assert_eq!(output.as_ptr(), original);
            assert_eq!(output, expected);
        }
    }

    #[test]
    fn 再撮影で等倍と二倍表示の端数や画面端に対応する() {
        let image = sample();
        for x in [0, 1, 18, 149] {
            for y in [0, 13, 44, 81] {
                let r = Region {
                    x: x as f64 / 200.,
                    y: y as f64 / 100.,
                    width: 51. / 200.,
                    height: 19. / 100.,
                };
                let area = r.bounds(image.dimensions()).unwrap();
                assert_eq!(area.request((200, 100), (200, 100)), Some((x, y, 51, 19, 1)));
                let (left, top, w, h, scale) = area.request((100, 50), (200, 100)).unwrap();
                let part = image::imageops::crop_imm(&image, left * scale, top * scale, w * scale, h * scale)
                    .to_image();
                let actual = image::imageops::crop_imm(&part, x % scale, y % scale, 51, 19).to_image();
                assert_eq!(actual, crop(&image, r).unwrap());
                assert!(area.request((160, 80), (200, 100)).is_none());
            }
        }
    }

    #[test]
    fn 割合で指定した範囲を切り抜く() {
        let out = crop(
            &sample(),
            Region {
                x: 0.25,
                y: 0.5,
                width: 0.5,
                height: 0.25,
            },
        )
        .unwrap();
        assert_eq!(out.dimensions(), (100, 25));
        assert_eq!(out.get_pixel(0, 0), &Rgba([50, 50, 7, 255]));
    }

    #[test]
    fn 画面の外にはみ出した範囲は画面内に収める() {
        let out = crop(
            &sample(),
            Region {
                x: -0.5,
                y: 0.9,
                width: 2.0,
                height: 1.0,
            },
        )
        .unwrap();
        assert_eq!(out.dimensions(), (200, 10));
    }

    #[test]
    fn 空の範囲や不正な値はエラーにする() {
        for width in [0.0, -0.5, f64::NAN] {
            assert!(crop(
                &sample(),
                Region {
                    x: 0.5,
                    y: 0.5,
                    width,
                    height: 0.5
                }
            )
            .is_err());
        }
    }

    #[test]
    fn 左や上に置いた画面でも位置を判定できる() {
        let f = Display {
            id: 1,
            x: -1920,
            y: -200,
            width: 1920,
            height: 1080,
        };
        assert!(f.contains((-1.0, 0.0)));
        assert!(!f.contains((0.0, 0.0)));
    }

    #[test]
    fn ウィンドウを各画面に重なる範囲だけ強調する() {
        let display = Display {
            id: 1,
            x: -1000,
            y: 0,
            width: 1000,
            height: 500,
        };
        let w = Target {
            id: 1,
            pid: 1,
            x: -250,
            y: -100,
            width: 500,
            height: 350,
        };
        assert_eq!(
            w.highlight(display),
            Some(Region {
                x: 0.75,
                y: 0.0,
                width: 0.25,
                height: 0.5
            })
        );
        assert_eq!(
            w.highlight(Display { x: 0, ..display }),
            Some(Region {
                x: 0.0,
                y: 0.0,
                width: 0.25,
                height: 0.5
            })
        );
        assert_eq!(w.highlight(Display { y: 500, ..display }), None);
    }
}
