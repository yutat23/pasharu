use ::windows::core::HSTRING;
use ::windows::Foundation::Rect;
use ::windows::Globalization::Language;
use ::windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
use ::windows::Media::Ocr::OcrEngine;
use ::windows::Storage::Streams::DataWriter;
use ::windows::Win32::System::WinRT::{RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED};
use image::GrayImage;

use super::{OcrLanguage, OcrLine};
use crate::{capture::Region, Result};

struct Apartment;

impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { RoUninitialize() };
    }
}

fn engine(language: OcrLanguage) -> Result<OcrEngine> {
    let tag = match language {
        OcrLanguage::Auto | OcrLanguage::Japanese => "ja",
        OcrLanguage::English => "en-US",
    };
    let preferred = Language::CreateLanguage(&HSTRING::from(tag))?;
    if OcrEngine::IsLanguageSupported(&preferred)? {
        return Ok(OcrEngine::TryCreateFromLanguage(&preferred)?);
    }
    if matches!(language, OcrLanguage::Auto) {
        if let Ok(engine) = OcrEngine::TryCreateFromUserProfileLanguages() {
            return Ok(engine);
        }
    }
    Err(tr!(
        "この言語の OCR を利用できません。Windows の言語設定で文字認識機能を追加してください",
        "OCR is unavailable for this language. Install text recognition in Windows language settings.",
    )
    .into())
}

struct Line {
    text: String,
    bounds: Rect,
}

impl Line {
    fn latin(&self) -> bool {
        self.text.is_ascii() && self.text.bytes().any(|c| c.is_ascii_alphabetic())
    }

    fn same_area(&self, other: &Self) -> bool {
        let (a, b) = (self.bounds, other.bounds);
        let overlap =
            |x: f32, w: f32, u: f32, v: f32| ((x + w).min(u + v) - x.max(u)).max(0.) >= w.max(v) * 0.8;
        overlap(a.X, a.Width, b.X, b.Width) && overlap(a.Y, a.Height, b.Y, b.Height)
    }
}

fn recognize(engine: &OcrEngine, bitmap: &SoftwareBitmap) -> Result<Vec<Line>> {
    let result = engine.RecognizeAsync(bitmap)?.join()?;
    let mut lines = Vec::new();
    for line in result.Lines()? {
        let mut words = line.Words()?.into_iter();
        let Some(first) = words.next() else { continue };
        let mut bounds = first.BoundingRect()?;
        for word in words {
            let r = word.BoundingRect()?;
            let right = (bounds.X + bounds.Width).max(r.X + r.Width);
            let bottom = (bounds.Y + bounds.Height).max(r.Y + r.Height);
            bounds.X = bounds.X.min(r.X);
            bounds.Y = bounds.Y.min(r.Y);
            bounds.Width = right - bounds.X;
            bounds.Height = bottom - bounds.Y;
        }
        lines.push(Line {
            text: line.Text()?.to_string_lossy(),
            bounds,
        });
    }
    Ok(lines)
}

pub fn read(gray: &GrayImage, language: OcrLanguage) -> Result<Vec<OcrLine>> {
    // UI スレッドを塞がず、このスレッドで作った WinRT オブジェクトを先に破棄する。
    unsafe { RoInitialize(RO_INIT_MULTITHREADED)? };
    let _apartment = Apartment;
    let primary = engine(language)?;
    let writer = DataWriter::new()?;
    writer.WriteBytes(gray.as_raw())?;
    let bitmap = SoftwareBitmap::CreateCopyFromBuffer(
        &writer.DetachBuffer()?,
        BitmapPixelFormat::Gray8,
        gray.width() as i32,
        gray.height() as i32,
    )?;
    let mut lines = recognize(&primary, &bitmap)?;
    // Windows の OCR は一度に 1 言語。自動では英字だけの行を同じ位置の英語認識結果で補う。
    if matches!(language, OcrLanguage::Auto)
        && lines.iter().any(Line::latin)
        && primary
            .RecognizerLanguage()?
            .LanguageTag()?
            .to_string_lossy()
            .starts_with("ja")
    {
        if let Ok(english) = engine(OcrLanguage::English).and_then(|e| recognize(&e, &bitmap)) {
            for line in lines.iter_mut().filter(|l| l.latin()) {
                if let Some(found) = english.iter().find(|alt| alt.latin() && line.same_area(alt)) {
                    line.text.clone_from(&found.text);
                }
            }
        }
    }
    let (width, height) = (f64::from(gray.width()), f64::from(gray.height()));
    Ok(lines
        .into_iter()
        .map(|line| OcrLine {
            text: line.text,
            region: Region {
                x: f64::from(line.bounds.X) / width,
                y: f64::from(line.bounds.Y) / height,
                width: f64::from(line.bounds.Width) / width,
                height: f64::from(line.bounds.Height) / height,
            },
        })
        .collect())
}
