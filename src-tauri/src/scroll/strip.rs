//! 上から下へ撮った画面の重複を検出する。静止した画面や周期的な模様は
//! 継ぎ目を誤る危険があるので、位置を一つに絞れた場合にだけ追加する。

use image::RgbaImage;

use crate::Result;

pub struct Strip {
    image: RgbaImage,
    page: u32,
    heights: Vec<u32>,
}

impl Strip {
    pub fn new(image: RgbaImage) -> Result<Self> {
        let (width, page) = image.dimensions();
        if width < 64 || page < 96 {
            return Err(tr!(
                "スクロール撮影には幅 64 px、高さ 96 px 以上が必要です",
                "Select at least 64 × 96 px for scrolling capture."
            )
            .into());
        }
        check_size(width, page)?;
        // 操作を待つ間、小さな切り抜きのために画面全体分の容量を残さない。
        let mut data = image.into_raw();
        if data.capacity() / 2 > data.len() {
            data.shrink_to_fit();
        }
        let image = RgbaImage::from_raw(width, page, data).expect("元の画像サイズ");
        Ok(Self {
            image,
            page,
            heights: vec![page],
        })
    }

    pub fn image(&self) -> &RgbaImage {
        &self.image
    }

    pub fn count(&self) -> usize {
        self.heights.len()
    }

    /// 連結済み画像の末尾 1 画面と比べる。下端の判定では継ぎ目を推測しない。
    pub fn at_end(&self, page: &RgbaImage) -> bool {
        if page.dimensions() != (self.image.width(), self.page) {
            return false;
        }
        let start = self.image.as_raw().len() - page.as_raw().len();
        similar(&self.image.as_raw()[start..], page)
    }

    pub fn append(&mut self, next: RgbaImage) -> Result<u32> {
        let (width, height) = self.image.dimensions();
        if next.dimensions() != (width, self.page) {
            return Err(tr!(
                "画面のサイズが変わりました。範囲を選び直してください",
                "The display size changed. Select the region again."
            )
            .into());
        }
        let stride = width as usize * 4;
        let start = stride * (height - self.page) as usize;
        let shift = distance(&self.image.as_raw()[start..], next.as_raw(), stride)?;
        let total = height + shift;
        check_size(width, total)?;
        // 末尾の新しい行だけを持つ。戻すときにもページごとの画像は必要ない。
        let mut bytes = std::mem::take(&mut self.image).into_raw();
        let extra = &next.as_raw()[(self.page - shift) as usize * stride..];
        if let Err(e) = bytes.try_reserve_exact(extra.len()) {
            self.image = RgbaImage::from_raw(width, height, bytes).expect("元の画像サイズ");
            return Err(e.into());
        }
        bytes.extend_from_slice(extra);
        self.image = RgbaImage::from_raw(width, total, bytes).expect("行単位で追加");
        self.heights.push(total);
        Ok(shift)
    }

    pub fn undo(&mut self) {
        if self.count() == 1 {
            return;
        }
        self.heights.pop();
        let height = *self.heights.last().expect("先頭は残す");
        let width = self.image.width();
        let mut bytes = std::mem::take(&mut self.image).into_raw();
        bytes.truncate(height as usize * width as usize * 4);
        self.image = RgbaImage::from_raw(width, height, bytes).expect("行単位で取り消し");
    }
}

/// スクロールバーや点滅するカーソルの影響を避けて描画の停止を確認する。
pub(super) fn similar(previous: &[u8], next: &RgbaImage) -> bool {
    if previous.len() != next.as_raw().len() {
        return false;
    }
    let width = next.width() as usize;
    let stride = width * 4;
    let sample = (width / 240).max(1);
    let left = width / 32;
    let mut budget = next.height() as usize * (width - 2 * left) / sample / 250;
    for (a, b) in previous
        .chunks_exact(stride)
        .zip(next.as_raw().chunks_exact(stride))
    {
        for x in (left..width - left).step_by(sample) {
            if (0..3).any(|c| a[4 * x + c].abs_diff(b[4 * x + c]) > 18) {
                if budget == 0 {
                    return false;
                }
                budget -= 1;
            }
        }
    }
    true
}

fn check_size(width: u32, height: u32) -> Result<()> {
    if width.max(height) > 16384 || u64::from(width) * u64::from(height) > 32_000_000 {
        return Err(tr!(
            "長辺 16,384 px、3,200 万画素までです。ここまでを保存してください",
            "You reached the limit of 16,384 px per side or 32 megapixels. Save the capture so far.",
        )
        .into());
    }
    Ok(())
}

#[derive(Default, Clone, Copy)]
struct Edge {
    lighter: u64,
    darker: u64,
}

/// 1 行を前の行との明暗の変化に圧縮する。左右のスクロールバーと余白は照合しない。
fn edges(pixels: &[u8], stride: usize) -> Vec<Edge> {
    let mut values = [0_i32; 64];
    let mut result = Vec::with_capacity(pixels.len() / stride);
    for row in pixels.chunks_exact(stride) {
        let mut edge = Edge::default();
        for (n, previous) in values.iter_mut().enumerate() {
            let x = ((stride / 4) * (n + 2) / 68) * 4;
            let value = i32::from(row[x]) + 2 * i32::from(row[x + 1]) + i32::from(row[x + 2]);
            let delta = value - *previous;
            if delta > 48 {
                edge.lighter |= 1 << n;
            } else if delta < -48 {
                edge.darker |= 1 << n;
            }
            *previous = value;
        }
        result.push(edge);
    }
    result
}

fn distance(previous: &[u8], next: &[u8], stride: usize) -> Result<u32> {
    let a = edges(previous, stride);
    let b = edges(next, stride);
    let height = a.len();
    let overlap = (height / 6).clamp(32, 128);
    let mut best = (0, 0.0_f64);
    let mut second = 0.0_f64;
    for shift in 0..=height - overlap {
        let mut matching = 0;
        let mut features = 0;
        let mut informative = 0;
        // 各ページの先頭行は比較元を持たないので除く。
        for (above, below) in a[shift + 1..].iter().zip(&b[1..]) {
            let same =
                (above.lighter & below.lighter).count_ones() + (above.darker & below.darker).count_ones();
            matching += same;
            features +=
                (above.lighter | below.lighter).count_ones() + (above.darker | below.darker).count_ones();
            informative += u32::from(same > 0);
        }
        if informative < 5 || matching < 20 {
            continue;
        }
        let score = f64::from(matching) / f64::from(features);
        if shift == 0 && score >= 0.94 {
            return Err(tr!(
                "画面が変わっていません。下へスクロールしてから追加してください",
                "The screen hasn’t changed. Scroll down before adding another section.",
            )
            .into());
        }
        if score > best.1 {
            second = best.1;
            best = (shift, score);
        } else {
            second = second.max(score);
        }
    }
    let (shift, score) = best;
    if shift == 0 || score < 0.72 || score - second < 0.08 {
        return Err(tr!(
            "継ぎ目が見つかりません。前の画面を半分ほど残してもう一度お試しください",
            "No overlap found. Leave about half the previous screen visible and try again.",
        )
        .into());
    }
    // 輪郭が似た別の行を取り込まないよう、重なる部分の色も確認する。
    let old = &previous[shift * stride..];
    let mut differences = 0;
    let mut count = 0;
    for (r1, r2) in old.chunks_exact(stride).zip(next.chunks_exact(stride)) {
        for x in (stride / 4 / 32..stride / 4 * 31 / 32).step_by((stride / 512).max(1)) {
            if (0..3).any(|c| r1[4 * x + c].abs_diff(r2[4 * x + c]) > 28) {
                differences += 1;
            }
            count += 1;
        }
    }
    if differences * 20 > count {
        return Err(tr!(
            "画面の内容が変わりました。前の画面と同じ位置で追加してください",
            "The content changed. Return to the previous scroll position and try again.",
        )
        .into());
    }
    Ok(shift as u32)
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{imageops::crop_imm, Rgba};

    fn pixel(x: u32, y: u32) -> Rgba<u8> {
        let value = (17 * x + 13 * y * (x % 17 + 1) + y / 13) as u8;
        Rgba([value, (x ^ y) as u8, (y >> 2) as u8, 255])
    }

    fn page() -> RgbaImage {
        RgbaImage::from_fn(300, 740, pixel)
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "Windows のテスト専用ウィンドウを使う。scripts/recording/check.ps1 -Scroll で実行"]
    fn screen_fixture() -> Result<()> {
        use std::time::{Duration, Instant};
        let (window, display, region) = crate::capture::fixture("Pasharu Scroll Fixture")?;
        let selected = crate::capture::LastRegion {
            display,
            pixels: (display.width, display.height),
            region,
            output: crate::photo::Output::Edit,
        };
        // ウィンドウ単位の取得も同じテスト用の画像で確認する。
        let whole = window.capture()?;
        assert_eq!(whole.dimensions(), (560, 360));
        let origin = |img: &RgbaImage, x: u32| {
            let corner = img.get_pixel(0, 0);
            (0..=40)
                .map(|n| 48 * n + if x == 0 { 0 } else { 70 })
                .find(|&y| pixel(x, y) == *corner)
                .expect("先頭行がテスト用の画像と違います")
        };
        let base = origin(&whole, 0);
        assert!(whole == RgbaImage::from_fn(560, 360, |x, y| pixel(x, y + base)));
        let first = selected.repeat()?;
        let top = origin(&first, 80);
        let mut strip = Strip::new(first)?;
        let deadline = Instant::now() + Duration::from_secs(5);
        while strip.count() < 4 {
            if Instant::now() >= deadline {
                return Err("画面がスクロールされませんでした".into());
            }
            std::thread::sleep(Duration::from_millis(75));
            let next = selected.repeat()?;
            let delta = origin(&next, 80) - top - (strip.image().height() - 220);
            if delta == 0 {
                continue;
            }
            assert_eq!(strip.append(next)?, delta);
        }
        let result = strip.image();
        assert!(*result == RgbaImage::from_fn(400, result.height(), |x, y| pixel(x + 80, y + top)));
        println!(
            "ウィンドウ全体と、{} 枚を連結した {}×{} の全画素が一致",
            strip.count(),
            result.width(),
            result.height()
        );
        Ok(())
    }

    #[test]
    fn 長い画面を重複も欠落もなく復元し途中まで戻せる() -> Result<()> {
        let original = page();
        let crop = |top| crop_imm(&original, 0, top, 300, 260).to_image();
        let mut strip = Strip::new(crop(0))?;
        assert_eq!(strip.append(crop(150))?, 150);
        assert_eq!(strip.append(crop(354))?, 204);
        assert_eq!(strip.append(crop(480))?, 126);
        assert_eq!(strip.image(), &original);
        strip.undo();
        assert_eq!(strip.count(), 3);
        assert_eq!(strip.image(), &crop_imm(&original, 0, 0, 300, 614).to_image());
        strip.undo();
        strip.undo();
        strip.undo();
        assert_eq!(strip.image(), &crop(0));
        Ok(())
    }

    #[test]
    fn 日本語と英字を含む画面の途中でつなげる() -> Result<()> {
        let original =
            image::load_from_memory(include_bytes!("../../../tests/fixtures/ocr.png"))?.into_rgba8();
        let (w, h) = original.dimensions();
        let mut strip = Strip::new(crop_imm(&original, 0, 0, w, h - 42).to_image())?;
        let next = crop_imm(&original, 0, 42, w, h - 42).to_image();
        assert_eq!(strip.append(next)?, 42);
        assert_eq!(strip.image(), &original);
        Ok(())
    }

    #[test]
    fn スクロールバーやわずかな色の違いには影響されない() -> Result<()> {
        let original = page();
        let crop = |top| crop_imm(&original, 0, top, 300, 260).to_image();
        let mut strip = Strip::new(crop(0))?;
        let mut next = crop(115);
        for (x, _, pixel) in next.enumerate_pixels_mut() {
            if x > 293 {
                *pixel = Rgba([120, 120, 120, 255]);
            } else {
                pixel[0] = pixel[0].saturating_add(2);
            }
        }
        assert_eq!(strip.append(next)?, 115);
        Ok(())
    }

    #[test]
    fn 重複のない画像や同じ画面は追加せずに元の内容を残す() -> Result<()> {
        let original = page();
        let crop = |top| crop_imm(&original, 0, top, 300, 260).to_image();
        let mut strip = Strip::new(crop(0))?;
        for invalid in [crop(0), crop(259), crop(420), RgbaImage::new(200, 200)] {
            assert!(strip.append(invalid).is_err());
            assert_eq!(strip.count(), 1);
            assert_eq!(strip.image(), &crop(0));
        }
        Ok(())
    }

    #[test]
    fn 白紙や同じ模様が繰り返される場合はつなぎ目を推測しない() -> Result<()> {
        let pattern = |start| {
            RgbaImage::from_fn(128, 256, |_, y| {
                let tone = if (y + start) % 20 < 10 { 0 } else { 255 };
                Rgba([tone, tone, tone, 255])
            })
        };
        let mut strip = Strip::new(pattern(0))?;
        assert!(strip.append(pattern(7)).is_err());
        let mut empty = Strip::new(RgbaImage::new(300, 300))?;
        assert!(empty.append(RgbaImage::new(300, 300)).is_err());
        Ok(())
    }

    #[test]
    fn 小さすぎる撮影と上限を超える出力を防ぐ() {
        assert!(Strip::new(RgbaImage::new(50, 100)).is_err());
        assert!(check_size(2048, 16384).is_err());
        assert!(check_size(1000, 16385).is_err());
        assert!(check_size(1000, 16384).is_ok());
    }
}
