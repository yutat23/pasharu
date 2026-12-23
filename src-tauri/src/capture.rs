//! 画面の取得と切り抜き。

use image::RgbaImage;
use serde::Deserialize;
use xcap::Monitor;

use crate::Result;

/// 1 画面分の静止画。位置と大きさは OS の画面座標（macOS はポイント、Windows はピクセル）。
pub struct Frame {
    pub image: RgbaImage,
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

impl Frame {
    pub fn contains(&self, (px, py): (f64, f64)) -> bool {
        let (x, y) = (f64::from(self.x), f64::from(self.y));
        px >= x && py >= y && px < x + f64::from(self.width) && py < y + f64::from(self.height)
    }
}

/// 画面に対する割合（0〜1）で表した範囲。表示倍率に左右されない。
#[derive(Debug, Clone, Copy, Deserialize)]
pub struct Region {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

pub fn capture_all() -> Result<Vec<Frame>> {
    let frames = Monitor::all()?.iter().map(grab).collect::<Result<Vec<_>>>()?;
    if frames.is_empty() {
        return Err("画面が見つかりません".into());
    }
    Ok(frames)
}

pub fn monitor_count() -> Result<usize> {
    Ok(Monitor::all()?.len())
}

/// 指定した位置を含む画面を撮る。見つからなければ最初の画面を使う。
pub fn capture_at(point: (f64, f64)) -> Result<Frame> {
    let monitors = Monitor::all()?;
    let hit = monitors.iter().find(|m| bounds(m).is_ok_and(|(x, y, w, h)| {
        let (x, y) = (f64::from(x), f64::from(y));
        point.0 >= x && point.1 >= y && point.0 < x + f64::from(w) && point.1 < y + f64::from(h)
    }));
    grab(hit.or(monitors.first()).ok_or("画面が見つかりません")?)
}

fn bounds(m: &Monitor) -> Result<(i32, i32, u32, u32)> {
    Ok((m.x()?, m.y()?, m.width()?, m.height()?))
}

fn grab(m: &Monitor) -> Result<Frame> {
    let (x, y, width, height) = bounds(m)?;
    Ok(Frame { image: m.capture_image()?, x, y, width, height })
}

pub fn crop(image: &RgbaImage, r: Region) -> Result<RgbaImage> {
    let edge = |v: f64, max: u32| (v.clamp(0.0, 1.0) * f64::from(max)).round() as u32;
    let (w, h) = image.dimensions();
    let (left, right) = (edge(r.x, w), edge(r.x + r.width, w));
    let (top, bottom) = (edge(r.y, h), edge(r.y + r.height, h));
    if right <= left || bottom <= top {
        return Err("選択範囲が小さすぎます".into());
    }
    Ok(image::imageops::crop_imm(image, left, top, right - left, bottom - top).to_image())
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    fn sample() -> RgbaImage {
        RgbaImage::from_fn(200, 100, |x, y| Rgba([x as u8, y as u8, 7, 255]))
    }

    #[test]
    fn 割合で指定した範囲を切り抜く() {
        let out = crop(&sample(), Region { x: 0.25, y: 0.5, width: 0.5, height: 0.25 }).unwrap();
        assert_eq!(out.dimensions(), (100, 25));
        assert_eq!(out.get_pixel(0, 0), &Rgba([50, 50, 7, 255]));
    }

    #[test]
    fn 画面の外にはみ出した範囲は画面内に収める() {
        let out = crop(&sample(), Region { x: -0.5, y: 0.9, width: 2.0, height: 1.0 }).unwrap();
        assert_eq!(out.dimensions(), (200, 10));
    }

    #[test]
    fn 空の範囲や不正な値はエラーにする() {
        for width in [0.0, -0.5, f64::NAN] {
            assert!(crop(&sample(), Region { x: 0.5, y: 0.5, width, height: 0.5 }).is_err());
        }
    }

    #[test]
    fn 左や上に置いた画面でも位置を判定できる() {
        let f = Frame { image: RgbaImage::new(1, 1), x: -1920, y: -200, width: 1920, height: 1080 };
        assert!(f.contains((-1.0, 0.0)));
        assert!(!f.contains((0.0, 0.0)));
    }
}
