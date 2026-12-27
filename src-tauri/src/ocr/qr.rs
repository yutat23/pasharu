//! 画面の選択範囲、または履歴の編集済み画像からテキストだけを取り出す。
use image::GrayImage;
use quircs::{Data, DataType, Eci, Quirc};
use tauri::WebviewWindow;

use super::{grayscale, source_image, OcrSource};

#[tauri::command]
pub async fn read_qr(window: WebviewWindow, source: OcrSource) -> Result<Vec<String>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        static BUSY: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let _guard = BUSY.try_lock().map_err(|_| {
            tr!(
                "ほかの画像の QR コードを読み取っています",
                "Already scanning another image for QR codes."
            )
        })?;
        let image = source_image(&window, source).map_err(|e| e.to_string())?;
        Ok(scan(grayscale(image)))
    })
    .await
    .map_err(|e| e.to_string())?
}

fn text(data: Data) -> Option<String> {
    let bytes = &data.payload;
    let sjis = || {
        encoding_rs::SHIFT_JIS
            .decode_without_bom_handling_and_without_replacement(bytes)
            .map(|s| s.into_owned())
    };
    let utf8 = || std::str::from_utf8(bytes).ok().map(str::to_owned);
    let value = match data.eci {
        Some(Eci::ShiftJis) => sjis(),
        Some(Eci::Utf8) => utf8(),
        Some(Eci::Iso8859_1) => Some(bytes.iter().copied().map(char::from).collect()),
        None if data.data_type == Some(DataType::Kanji) => sjis(),
        None => utf8().or_else(sjis),
        _ => None,
    }?;
    // 改行・タブを含む連絡先などはそのまま保ち、バイナリを途中までコピーしない。
    (!value.trim().is_empty()
        && !value
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t')))
    .then_some(value)
}

fn scan(mut image: GrayImage) -> Vec<String> {
    // 大きな履歴画像で検出用のバッファが膨らまないようにする。
    let (w, h) = image.dimensions();
    if w.min(h) < 21 {
        return Vec::new();
    }
    if w.max(h) > 4096 {
        let fit = |n: u32| (u64::from(n) * 4096 / u64::from(w.max(h))).max(1) as u32;
        image = image::imageops::thumbnail(&image, fit(w), fit(h));
    }
    let mut decoder = Quirc::default();
    let mut results = Vec::new();
    for inverted in [false, true] {
        if inverted {
            image::imageops::invert(&mut image);
        }
        for code in decoder
            .identify(image.width() as usize, image.height() as usize, &image)
            .flatten()
        {
            let Some(value) = code.decode().ok().and_then(text) else {
                continue;
            };
            if !results.contains(&value) {
                results.push(value);
            }
        }
    }
    results
}

#[cfg(any(test, feature = "webview-test"))]
pub(crate) fn code(bytes: &[u8]) -> GrayImage {
    use qrcode::{Color, QrCode};
    let qr = QrCode::new(bytes).unwrap();
    let side = (qr.width() as u32 + 8) * 5;
    GrayImage::from_fn(side, side, |x, y| {
        let i = (x / 5).wrapping_sub(4) as usize;
        let j = (y / 5).wrapping_sub(4) as usize;
        let dark = i < qr.width() && j < qr.width() && qr[(i, j)] == Color::Dark;
        image::Luma([if dark { 0 } else { 255 }])
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{imageops, Luma};

    #[test]
    fn 複数のコードを読み取り重複や余白を処理する() {
        let mut sheet = GrayImage::from_pixel(740, 260, Luma([255]));
        for (x, value) in [
            (0, "https://example.org/"),
            (240, " 日本語\nテスト "),
            (480, "https://example.org/"),
        ] {
            imageops::replace(&mut sheet, &code(value.as_bytes()), x, 0);
        }
        let result = scan(sheet);
        assert_eq!(result.len(), 2);
        assert!(result.iter().any(|s| s == "https://example.org/"));
        assert!(result.iter().any(|s| s == " 日本語\nテスト "));
    }

    #[test]
    fn 白黒反転とシフトjisでも読み取れる() {
        let mut qr = code(&[0x93, 0xfa, 0x96, 0x7b, 0x8c, 0xea]);
        imageops::invert(&mut qr);
        let mut sheet = GrayImage::from_pixel(430, 215, Luma([255]));
        imageops::replace(&mut sheet, &code(b"test"), 0, 0);
        imageops::replace(&mut sheet, &qr, 225, 0);
        let result = scan(sheet);
        assert_eq!(result.len(), 2);
        assert!(result.iter().any(|s| s == "test"));
        assert!(result.iter().any(|s| s == "日本語"));
    }

    #[test]
    fn 画像なしやバイナリを文字として返さない() {
        for image in [
            GrayImage::new(2, 100),
            GrayImage::new(240, 240),
            code(b"abc\0xyz"),
        ] {
            assert!(scan(image).is_empty());
        }
    }
}
