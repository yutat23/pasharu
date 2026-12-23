//! 画面全体を録画することが多い比率では、縮小元の座標を画素ごとに計算しない。
//! 端数のない 2×2 と 3×3 の平均値は通常の thumbnail と同じ丸め方で求める。

use image::RgbaImage;
use xcap::FrameBufferPool;

pub(super) fn shrink(src: &RgbaImage, (w, h): (u32, u32), pool: &FrameBufferPool) -> RgbaImage {
    let half = src.dimensions() == (w * 2, h * 2);
    if !half && src.dimensions() != (w * 3, h * 3) {
        return image::imageops::thumbnail(src, w, h);
    }
    let width = w as usize;
    let len = width * h as usize * 4;
    let mut data = pool.take(len);
    data.resize(len, 0);
    let output = data.as_chunks_mut::<4>().0.chunks_exact_mut(width);
    if half {
        let mut rows = src.as_raw().as_chunks::<8>().0.chunks_exact(width);
        for dst in output {
            let a = rows.next().unwrap();
            let b = rows.next().unwrap();
            for ((p, top), bottom) in dst.iter_mut().zip(a).zip(b) {
                *p = std::array::from_fn(|i| {
                    let sum = |r: &[u8; 8]| u16::from(r[i]) + u16::from(r[i + 4]);
                    ((sum(top) + sum(bottom) + 2) / 4) as u8
                });
            }
        }
    } else {
        let mut rows = src.as_raw().as_chunks::<12>().0.chunks_exact(width);
        for dst in output {
            let a = rows.next().unwrap();
            let b = rows.next().unwrap();
            let c = rows.next().unwrap();
            for (((p, top), middle), bottom) in dst.iter_mut().zip(a).zip(b).zip(c) {
                *p = std::array::from_fn(|i| {
                    let sum = |r: &[u8; 12]| u16::from(r[i]) + u16::from(r[i + 4]) + u16::from(r[i + 8]);
                    ((sum(top) + sum(middle) + sum(bottom) + 4) / 9) as u8
                });
            }
        }
    }
    RgbaImage::from_raw(w, h, data).unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pattern(w: u32, h: u32) -> RgbaImage {
        RgbaImage::from_fn(w, h, |x, y| {
            image::Rgba([x as u8, y as u8, (x + y) as u8, (x * y) as u8])
        })
    }

    #[test]
    fn 縮小専用の経路と通常の経路で全画素が一致する() {
        let pool = FrameBufferPool::new(1);
        for (w, h) in [(1, 1), (85, 66), (180, 321)] {
            for factor in [2, 3, 4] {
                let src = pattern(w * factor, h * factor);
                let first = shrink(&src, (w, h), &pool);
                assert_eq!(first, image::imageops::thumbnail(&src, w, h));
                pool.recycle(first.into_raw());
                let white = RgbaImage::from_pixel(w * factor, h * factor, image::Rgba([255; 4]));
                assert_eq!(
                    shrink(&white, (w, h), &pool),
                    RgbaImage::from_pixel(w, h, image::Rgba([255; 4]))
                );
            }
        }
    }

    #[test]
    #[ignore = "画面取得・動画圧縮を含めず、4K の合成画像 1 枚の縮小時間を測定"]
    fn benchmark_resize() {
        use std::{hint::black_box, time::Instant};
        let src = pattern(3840, 2160);
        let pool = FrameBufferPool::new(1);
        for (w, h) in [(1920, 1080), (1280, 720)] {
            let old = || image::imageops::thumbnail(black_box(&src), w, h);
            let new = || shrink(black_box(&src), (w, h), &pool);
            assert!(old() == new());
            let mut times = [Vec::new(), Vec::new()];
            for _ in 0..17 {
                let start = Instant::now();
                black_box(old());
                times[0].push(start.elapsed());
                let start = Instant::now();
                let output = black_box(new());
                times[1].push(start.elapsed());
                pool.recycle(output.into_raw());
            }
            for values in &mut times {
                values.sort();
            }
            println!("{w}×{h} 中央値: 通常 {:?} / 専用 {:?}", times[0][8], times[1][8]);
        }
    }
}
