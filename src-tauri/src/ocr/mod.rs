//! 文字と QR コードは要求されたときだけ端末上で読み取る。結果を履歴やログに保存しない。

use std::sync::Mutex;

use image::{GrayImage, RgbaImage};
use serde::{Deserialize, Serialize};
use tauri::{Manager, WebviewWindow};

use crate::{
    capture::{self, Region},
    lock, AppState, Result,
};

pub mod qr;

#[cfg(windows)]
mod windows;

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase")]
#[repr(i32)]
pub enum OcrLanguage {
    Auto,
    Japanese,
    English,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum OcrSource {
    Shot {
        id: i64,
    },
    Region {
        session: u64,
        index: usize,
        region: Region,
    },
}

#[derive(Deserialize, Serialize)]
pub struct OcrLine {
    text: String,
    /// 認識した画像の左上を基準にした割合。縮小・拡大後の座標をそのまま使える。
    region: Region,
}

#[tauri::command]
pub async fn recognize_text(
    window: WebviewWindow,
    source: OcrSource,
    language: OcrLanguage,
) -> std::result::Result<Vec<OcrLine>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        source_image(&window, source)
            .and_then(|image| read_lines(image, language))
            .map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

fn source_image(window: &WebviewWindow, source: OcrSource) -> Result<RgbaImage> {
    let state = window.state::<AppState>();
    let image = match source {
        OcrSource::Shot { id } => {
            if window.label() != "editor" {
                crate::windows::save_editor(window.app_handle(), Some(id))?;
            }
            // モザイクなどの加工後の画像だけを読む。
            image::open(state.store.output_path(id)?)?.into_rgba8()
        }
        OcrSource::Region {
            session,
            index,
            region,
        } => {
            let frame = lock(&state.session)
                .as_ref()
                .filter(|s| s.info.id == session)
                .and_then(|s| s.frames.get(index))
                .cloned()
                .ok_or(tr!("範囲選択は終了しました", "The region selection has ended."))?;
            capture::crop(&frame.image, region)?
        }
    };
    Ok(image)
}

/// 一時編集の現在の見た目だけを読み取る。原画も編集結果もファイルにしない。
#[tauri::command(async)]
pub fn recognize_rendered(
    window: WebviewWindow,
    request: tauri::ipc::Request,
) -> std::result::Result<Vec<OcrLine>, String> {
    if !window.label().starts_with("draft-") {
        return Err(tr!(
            "一時編集画面から実行してください",
            "Use the temporary editor for this action."
        )
        .into());
    }
    let tauri::ipc::InvokeBody::Raw(bytes) = request.body() else {
        return Err(tr!("読み取る画像がありません", "There is no image to recognize.").into());
    };
    let language = match request.headers().get("x-ocr-language").and_then(|v| v.to_str().ok()) {
        Some("auto") => OcrLanguage::Auto,
        Some("japanese") => OcrLanguage::Japanese,
        Some("english") => OcrLanguage::English,
        _ => return Err(tr!("読み取り言語が不正です", "Invalid recognition language.").into()),
    };
    crate::image_io::rendered_png(bytes)
        .and_then(|image| read_lines(image, language))
        .map_err(|e| e.to_string())
}

fn read_lines(image: RgbaImage, language: OcrLanguage) -> Result<Vec<OcrLine>> {
    static BUSY: Mutex<()> = Mutex::new(());
    let _guard = BUSY.try_lock().map_err(|_| {
        tr!(
            "ほかの画像の文字を読み取っています",
            "Text recognition is running on another image."
        )
    })?;
    let mut lines = read(&prepare(image), language)?;
    for line in &mut lines {
        line.text = clean(&line.text);
    }
    lines.retain(|line| !line.text.is_empty());
    Ok(lines)
}

/// 透明な画素の裏にある文字を読まない。RGBA の領域をそのままグレースケールに使う。
fn grayscale(image: RgbaImage) -> GrayImage {
    let (w, h) = image.dimensions();
    let mut bytes = image.into_raw();
    for i in 0..bytes.len() / 4 {
        let px = &bytes[4 * i..4 * i + 4];
        let value = (77 * u32::from(px[0]) + 150 * u32::from(px[1]) + 29 * u32::from(px[2]) + 128) >> 8;
        bytes[i] = (255 - ((255 - value) * u32::from(px[3]) + 127) / 255) as u8;
    }
    bytes.truncate(bytes.len() / 4);
    GrayImage::from_raw(w, h, bytes).expect("RGBA と同じ画素数")
}

fn prepare(image: RgbaImage) -> GrayImage {
    let gray = grayscale(image);
    let (w, h) = gray.dimensions();
    let longest = w.max(h);
    if longest > 4096 {
        let fit = |n| (u64::from(n) * 4096 / u64::from(longest)).max(1) as u32;
        image::imageops::thumbnail(&gray, fit(w), fit(h))
    } else if longest <= 1280 {
        // 小さな UI の文字も認識しやすくする。
        image::imageops::resize(&gray, 2 * w, 2 * h, image::imageops::FilterType::Triangle)
    } else {
        gray
    }
}

fn clean(text: &str) -> String {
    let japanese = |c: char| matches!(c, '。' | '、' | 'ぁ'..='ヿ' | '一'..='鿿' | '０'..='９');
    // 日本語 OCR が文字の間に入れる空白を除く。英文中の単語区切りは保つ。
    text.lines()
        .map(|line| {
            let mut chars = line.trim().chars().peekable();
            let mut out = String::new();
            let mut prev = false;
            while let Some(c) = chars.next() {
                if c == ' ' && prev && chars.peek().is_some_and(|n| japanese(*n)) {
                    continue;
                }
                out.push(c);
                prev = japanese(c);
            }
            out
        })
        .collect::<Vec<_>>()
        .join("\n")
        .trim()
        .to_owned()
}

#[cfg(windows)]
use self::windows::read;

#[cfg(target_os = "macos")]
fn read(gray: &GrayImage, language: OcrLanguage) -> Result<Vec<OcrLine>> {
    use std::ffi::{c_char, CStr};
    extern "C" {
        fn pasharu_ocr(gray: *const u8, width: u32, height: u32, language: i32, out: *mut *mut c_char)
            -> i32;
        fn pasharu_ocr_free(text: *mut c_char);
    }
    let mut result = std::ptr::null_mut();
    // 画像は呼び出し中にのみ読み取られ、結果は strdup した 0 終端の UTF-8 文字列。
    let status = unsafe {
        pasharu_ocr(
            gray.as_ptr(),
            gray.width(),
            gray.height(),
            language as i32,
            &mut result,
        )
    };
    if status == -5 {
        return Err(tr!(
            "Rosetta での文字認識に失敗しました。Finder で pasharu の「情報を見る」から「Rosetta を使用して開く」をオフにし、アプリを再起動してください。",
            "Text recognition failed under Rosetta. In Finder, open Get Info for pasharu, turn off Open using Rosetta, then restart the app.",
        ).into());
    }
    if status != 0 || result.is_null() {
        return Err(tr_format!(
            "文字を読み取れませんでした（Vision {status}）",
            "Text recognition failed (Vision {status})."
        )
        .into());
    }
    let lines = serde_json::from_slice(unsafe { CStr::from_ptr(result) }.to_bytes());
    unsafe { pasharu_ocr_free(result) };
    Ok(lines?)
}

#[cfg(not(any(windows, target_os = "macos")))]
fn read(_: &GrayImage, _: OcrLanguage) -> Result<Vec<OcrLine>> {
    Err(tr!(
        "文字認識には macOS または Windows が必要です",
        "Text recognition requires macOS or Windows."
    )
    .into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 日本語の空白だけ除き英語の単語と改行は残す() {
        assert_eq!(
            clean(" 日 本 語 の 画 面 \r\n  Screen Test 123 \n"),
            "日本語の画面\nScreen Test 123"
        );
    }

    #[test]
    fn 透明部分を白地にしてから大きさを整える() {
        let mut image = RgbaImage::from_pixel(100, 40, image::Rgba([0, 0, 0, 0]));
        image.put_pixel(0, 0, image::Rgba([0, 0, 0, 255]));
        let prepared = prepare(image);
        assert_eq!(prepared.dimensions(), (200, 80));
        assert_eq!(prepared.get_pixel(0, 0).0, [0]);
        assert_eq!(prepared.get_pixel(100, 50).0, [255]);
        assert_eq!(prepare(RgbaImage::new(8192, 100)).dimensions(), (4096, 50));
    }

    #[test]
    #[ignore = "OS の日本語・英語 OCR を使う結合テスト"]
    fn 日本語と英語を読み取る() -> Result<()> {
        let input = image::load_from_memory(include_bytes!("../../../tests/fixtures/ocr.png"))?.into_rgba8();
        let gray = prepare(input);
        for language in [OcrLanguage::Auto, OcrLanguage::Japanese, OcrLanguage::English] {
            let lines = read(&gray, language)?;
            let text = lines
                .iter()
                .map(|line| clean(&line.text))
                .collect::<Vec<_>>()
                .join("\n");
            println!("{text}");
            let compact = text.split_whitespace().collect::<String>();
            if !matches!(language, OcrLanguage::Japanese) {
                assert!(compact.contains("SampleText"));
            }
            if !matches!(language, OcrLanguage::English) {
                assert!(compact.contains("日本語"));
            }
            assert!(compact.contains("12345"));
            for (needle, center) in [("日本語", 50. / 172.), ("12345", 115. / 172.)] {
                let found = lines.iter().find(|line| clean(&line.text).contains(needle));
                if let Some(line) = found {
                    let rect = line.region;
                    assert!(rect.y <= center && rect.y + rect.height >= center, "{rect:?}");
                    assert!(rect.width > 0.05 && rect.height > 0.05 && rect.height < 0.45);
                } else if matches!(language, OcrLanguage::Auto) {
                    panic!("自動認識の範囲が見つかりません: {needle}");
                }
            }
        }
        Ok(())
    }
}
