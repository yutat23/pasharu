//! 操作説明用の輪を録画にだけ重ねる。静止した画面に何度描いても軌跡を残さない。

use image::RgbaImage;

use super::{encoder::Encoder, stream::Spec};

struct Dot {
    x: i32,
    y: i32,
    light: bool,
    alpha: u16,
}

pub(super) struct Ring {
    spec: Spec,
    center: Option<(i32, i32)>,
    dots: Vec<Dot>,
    original: Vec<(usize, [u8; 3])>,
}

#[cfg(any(test, target_os = "macos"))]
fn position(spec: Spec, (x, y): (f64, f64)) -> Option<(i32, i32)> {
    let axis = |p: f64, origin: i32, offset: u32, size: u32, output: u32| {
        let at = p - f64::from(origin) - f64::from(offset);
        (0.0..f64::from(size))
            .contains(&at)
            .then(|| (at * f64::from(output) / f64::from(size)) as i32)
    };
    let area = spec.area;
    Some((
        axis(x, spec.display.x, area.x, area.width, spec.size.0)?,
        axis(y, spec.display.y, area.y, area.height, spec.size.1)?,
    ))
}

impl Ring {
    pub fn new(spec: Spec) -> Self {
        // 黄色い輪の両側に細い影を置き、白背景でも区別できるようにする。
        // アンチエイリアスの計算は録画を始めるときだけ行う。
        let radius = (spec.size.0.min(spec.size.1) / 9).clamp(10, 20) as i32;
        let mut dots = Vec::new();
        for y in -radius..=radius {
            for x in -radius..=radius {
                let distance = ((x * x + y * y) as f32).sqrt();
                let d = (distance - (radius - 2) as f32).abs();
                let light = d < 1.5;
                let alpha = if light { 235.0 } else { (2.6 - d).max(0.0) * 128.0 } as u16;
                if alpha > 0 {
                    dots.push(Dot { x, y, light, alpha });
                }
            }
        }
        Self {
            spec,
            center: None,
            original: Vec::with_capacity(dots.len()),
            dots,
        }
    }

    pub fn sample(&mut self, _encoder: &Encoder) {
        if let Some(target) = self.spec.window {
            self.center = super::window::cursor(target, self.spec.size);
            return;
        }
        #[cfg(windows)]
        let center = _encoder.cursor_point();
        #[cfg(target_os = "macos")]
        let center = crate::platform::cursor_position().and_then(|p| position(self.spec, p));
        self.center = center;
    }

    pub fn apply<T>(&mut self, frame: &mut RgbaImage, write: impl FnOnce(&[u8]) -> T) -> T {
        let Some((cx, cy)) = self.center else {
            return write(frame.as_raw());
        };
        let (w, h) = frame.dimensions();
        let bytes: &mut [u8] = frame.as_mut();
        for dot in &self.dots {
            let (x, y) = ((cx + dot.x) as u32, (cy + dot.y) as u32);
            if x >= w || y >= h {
                continue;
            }
            let i = (y as usize * w as usize + x as usize) * 4;
            self.original.push((i, [bytes[i], bytes[i + 1], bytes[i + 2]]));
            let color = if dot.light { [255, 212, 0] } else { [14, 12, 5] };
            for (channel, target) in bytes[i..i + 3].iter_mut().zip(color) {
                *channel = ((u16::from(*channel) * (255 - dot.alpha) + target * dot.alpha + 127) / 255) as u8;
            }
        }
        let result = write(bytes);
        for (i, pixel) in self.original.drain(..) {
            bytes[i..i + 3].copy_from_slice(&pixel);
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        capture::{Display, Region},
        recording::Options,
    };

    fn sample() -> Spec {
        Spec::new(
            Display {
                id: 1,
                x: -3840,
                y: 20,
                width: 3840,
                height: 2160,
            },
            Region {
                x: 0.25,
                y: 0.25,
                width: 0.75,
                height: 0.75,
            },
            Options {
                highlight: true,
                ..Default::default()
            },
        )
        .unwrap()
    }

    #[test]
    fn 左側画面の一部を縮小しても輪の位置が合い範囲外には表示しない() {
        let spec = sample();
        assert_eq!(spec.size, (1920, 1080));
        assert_eq!(position(spec, (-2880., 560.)), Some((0, 0)));
        assert_eq!(position(spec, (-1440., 1370.)), Some((960, 540)));
        assert_eq!(position(spec, (-0.5, 2179.5)), Some((1919, 1079)));
        assert_eq!(position(spec, (-2880.1, 560.)), None);
        assert_eq!(position(spec, (-2880., 559.)), None);
        assert_eq!(position(spec, (0., 560.)), None);
    }

    #[test]
    fn 四隅や静止画で輪を重ねても中心と元のフレームを変えない() {
        let mut ring = Ring::new(sample());
        let blank = RgbaImage::from_pixel(80, 64, image::Rgba([90, 40, 80, 255]));
        let mut image = blank.clone();
        for (x, y) in [(0, 0), (0, 63), (79, 0), (79, 63), (40, 30)] {
            ring.center = Some((x, y));
            let i = (y * 80 + x) as usize * 4;
            ring.apply(&mut image, |data| {
                assert_eq!(&data[i..i + 4], &[90, 40, 80, 255]);
                assert!(data
                    .chunks_exact(4)
                    .any(|p| p[0] > 230 && p[1] > 180 && p[2] < 20));
            });
            assert_eq!(image, blank);
        }
        ring.center = None;
        ring.apply(&mut image, |data| assert_eq!(data, blank.as_raw()));
    }

    #[test]
    #[ignore = "OS の H.264 エンコーダとデコーダを使う"]
    fn 録画を復号しても黄色い輪が移動し消える() -> crate::Result<()> {
        use crate::recording::reader::Reader;
        use std::time::Duration;
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("ring.mp4");
        let mut writer = Encoder::open(&path, 320, 180, 15)?;
        let mut ring = Ring::new(sample());
        let mut frame = RgbaImage::from_pixel(320, 180, image::Rgba([32, 48, 64, 255]));
        for i in 0..30 {
            ring.center = match i {
                0..=9 => Some((64, 90)),
                10..=19 => Some((240, 90)),
                _ => None,
            };
            ring.apply(&mut frame, |data| {
                writer.write(data, Duration::from_secs_f64((i + 1) as f64 / 15.))
            })?;
        }
        writer.finish()?;
        let mut reader = Reader::open(&path, frame.dimensions(), Duration::ZERO)?;
        let mut count = 0;
        while reader.next(&mut frame)?.is_some() {
            let mut yellow = [0; 2];
            for (x, y, pixel) in frame.enumerate_pixels() {
                if pixel[0] > 160 && pixel[1] > 140 && pixel[2] < 100 {
                    let half = usize::from(x >= 160);
                    let radius = (x as f32 - [64., 240.][half]).hypot(y as f32 - 90.);
                    assert!((14.0..=22.).contains(&radius));
                    yellow[half] += 1;
                }
            }
            assert_eq!(yellow[0] > 100, count < 10);
            assert_eq!(yellow[1] > 100, (10..20).contains(&count));
            count += 1;
        }
        assert_eq!(count, 30);
        Ok(())
    }
}
