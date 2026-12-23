//! 外部の静止画の取り込みとファイルへの書き出し。

use std::path::Path;

use image::{codecs::jpeg::JpegEncoder, DynamicImage, ImageDecoder, ImageFormat, ImageReader, RgbaImage};

use crate::Result;

fn check_size(width: u32, height: u32) -> Result<()> {
    if width == 0
        || height == 0
        || width.max(height) > 16384
        || u64::from(width) * u64::from(height) > 40_000_000
    {
        return Err("画像のサイズが範囲外です。長辺 16,384 px、4,000 万画素まで取り込めます".into());
    }
    Ok(())
}

pub fn read(path: &Path) -> Result<RgbaImage> {
    let reader = ImageReader::open(path)?.with_guessed_format()?;
    if !matches!(reader.format(), Some(ImageFormat::Png | ImageFormat::Jpeg)) {
        return Err("PNG または JPEG 画像を選んでください".into());
    }
    let mut decoder = reader.into_decoder()?;
    let (width, height) = decoder.dimensions();
    check_size(width, height)?;
    let orientation = decoder.orientation()?;
    let mut image = DynamicImage::from_decoder(decoder)?;
    image.apply_orientation(orientation);
    Ok(image.into_rgba8())
}

pub fn clipboard() -> Result<RgbaImage> {
    let image = arboard::Clipboard::new()?
        .get_image()
        .map_err(|_| "クリップボードに画像がありません")?;
    let (width, height) = (image.width.try_into()?, image.height.try_into()?);
    check_size(width, height)?;
    RgbaImage::from_raw(width, height, image.bytes.into_owned())
        .ok_or_else(|| "画像を読み込めませんでした".into())
}

pub fn export(source: &Path, dest: &Path, jpeg: bool) -> Result<()> {
    if dest.exists() && dest.canonicalize()? == source.canonicalize()? {
        return Err("別の保存先を選んでください".into());
    }
    if !jpeg {
        std::fs::copy(source, dest)?;
        return Ok(());
    }
    // JPEG に透明度はないので、透明な画素は白地に合成してから保存する
    let mut rgba = image::open(source)?.into_rgba8();
    for p in rgba.pixels_mut().filter(|p| p[3] < 255) {
        let alpha = u16::from(p[3]);
        for c in &mut p.0[..3] {
            *c = (255 - ((255 - u16::from(*c)) * alpha + 127) / 255) as u8;
        }
    }
    let mut bytes = Vec::new();
    JpegEncoder::new_with_quality(&mut bytes, 92)
        .encode_image(&DynamicImage::ImageRgba8(rgba).into_rgb8())?;
    std::fs::write(dest, bytes)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    #[test]
    fn 透過部分は白に合成してjpegを書き出し元画像は保つ() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("画像.png");
        let dest = dir.path().join("配布用.jpg");
        let original = RgbaImage::from_pixel(32, 20, Rgba([255, 0, 0, 128]));
        original.save(&src).unwrap();
        export(&src, &dest, true).unwrap();
        assert_eq!(read(&src).unwrap(), original);
        let exported = read(&dest).unwrap();
        assert_eq!(exported.dimensions(), (32, 20));
        let pixel = exported.get_pixel(12, 10);
        assert!(pixel[0] > 249 && pixel[1].abs_diff(127) <= 3 && pixel[2].abs_diff(127) <= 3);
        assert_eq!(pixel[3], 255);
        assert!(export(&src, &src, false).is_err());
        assert_eq!(read(&src).unwrap(), original);
    }

    #[test]
    fn 想定を超える大きさは展開前に断る() {
        assert!(check_size(7680, 4320).is_ok());
        assert!(check_size(0, 100).is_err());
        assert!(check_size(1, 65536).is_err());
        assert!(check_size(8000, 6000).is_err());
        assert!(check_size(u32::MAX, u32::MAX).is_err());
    }
}
