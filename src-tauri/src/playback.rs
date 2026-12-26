//! 録画のプレビュー。シークに必要な部分だけを読み、動画全体をメモリに載せない。

use std::{
    fs::File,
    io::{Read, Seek, SeekFrom},
    path::Path,
};
use tauri::{
    http::{header, Method, Request, Response, StatusCode},
    AppHandle, Emitter, State,
};

use crate::{store::Store, AppState, Result};

const CHUNK: u64 = 2 * 1024 * 1024;

/// 単一範囲、末尾からの指定、終点を省略する指定に対応する。どちらの端も含む。
fn byte_range(value: &str, len: u64) -> Option<(u64, u64)> {
    let (first, last) = value.strip_prefix("bytes=")?.split_once('-')?;
    let end = len.checked_sub(1)?;
    if first.is_empty() {
        let n: u64 = last.parse().ok()?;
        return (n > 0).then_some((len.saturating_sub(n.min(CHUNK)), end));
    }
    let start = first.parse().ok()?;
    let last = if last.is_empty() {
        end
    } else {
        end.min(last.parse().ok()?)
    };
    (start <= last).then_some((start, last.min(start.saturating_add(CHUNK - 1))))
}

pub fn serve(path: &Path, request: &Request<Vec<u8>>) -> Result<Response<Vec<u8>>> {
    let response = Response::builder()
        .header(header::CONTENT_TYPE, "video/mp4")
        .header(header::ACCEPT_RANGES, "bytes")
        .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
        .header(header::ACCESS_CONTROL_ALLOW_HEADERS, "Range")
        .header(
            header::ACCESS_CONTROL_EXPOSE_HEADERS,
            "Accept-Ranges, Content-Length, Content-Range",
        )
        .header(header::CACHE_CONTROL, "no-store");
    if request.method() == Method::OPTIONS {
        return Ok(response.status(StatusCode::NO_CONTENT).body(Vec::new())?);
    }
    let mut file = File::open(path)?;
    let len = file.metadata()?.len();
    if request.method() == Method::HEAD {
        return Ok(response.header(header::CONTENT_LENGTH, len).body(Vec::new())?);
    }
    if request.method() != Method::GET {
        return Ok(response.status(StatusCode::METHOD_NOT_ALLOWED).body(Vec::new())?);
    }
    let (response, n) = if let Some(value) = request.headers().get(header::RANGE) {
        let Some((start, end)) = value.to_str().ok().and_then(|s| byte_range(s, len)) else {
            return Ok(response
                .status(StatusCode::RANGE_NOT_SATISFIABLE)
                .header(header::CONTENT_RANGE, format!("bytes */{len}"))
                .body(Vec::new())?);
        };
        file.seek(SeekFrom::Start(start))?;
        let response = response
            .status(StatusCode::PARTIAL_CONTENT)
            .header(header::CONTENT_RANGE, format!("bytes {start}-{end}/{len}"));
        (response, end - start + 1)
    } else {
        if len > CHUNK {
            return Ok(response.status(StatusCode::PAYLOAD_TOO_LARGE).body(Vec::new())?);
        }
        (response, len)
    };
    let mut bytes = vec![0; n as usize];
    file.read_exact(&mut bytes)?;
    Ok(response.header(header::CONTENT_LENGTH, n).body(bytes)?)
}

#[tauri::command(async)]
pub fn extract_frame(
    app: AppHandle,
    state: State<AppState>,
    request: tauri::ipc::Request,
) -> std::result::Result<i64, String> {
    let tauri::ipc::InvokeBody::Raw(data) = request.body() else {
        return Err(tr!(
            "録画の画像を読み取れませんでした",
            "Couldn’t read a frame from the recording."
        )
        .into());
    };
    let id = save_frame(&state.store, data).map_err(|e| e.to_string())?;
    let _ = app.emit("shots-changed", ());
    Ok(id)
}

/// 録画 ID と経過ミリ秒（各 8 バイト、リトルエンディアン）のあとに等倍の RGBA が続く。
fn save_frame(store: &Store, data: &[u8]) -> Result<i64> {
    let (id, data) = data
        .split_first_chunk::<8>()
        .ok_or(tr!("録画の番号がありません", "Missing recording ID."))?;
    let (ms, pixels) = data
        .split_first_chunk::<8>()
        .ok_or(tr!("時刻がありません", "Missing timestamp."))?;
    let shot = store.get(i64::from_le_bytes(*id))?;
    let video = shot
        .video
        .ok_or(tr!("録画が見つかりません", "Recording not found."))?;
    let ms = u64::from_le_bytes(*ms);
    if shot.trashed
        || ms > video.duration_ms as u64
        || pixels.len() as u64 != 4 * u64::from(shot.width) * u64::from(shot.height)
    {
        return Err(tr!("録画の画像を確認できません", "Couldn’t verify the frame.").into());
    }
    let image = image::RgbaImage::from_raw(shot.width, shot.height, pixels.to_vec())
        .ok_or(tr!("画像を読み取れません", "Couldn’t read the image.",))?;
    let name = format!(
        "{} {:02}.{:02}.{:02}.{:03}",
        shot.name,
        ms / 3_600_000,
        ms / 60_000 % 60,
        ms / 1000 % 60,
        ms % 1000
    );
    Ok(store
        .insert(&image, &name, chrono::Local::now().timestamp_millis())?
        .id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 録画を必要な範囲だけ読み長い要求や不正なシークを処理する() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("clip.mp4");
        std::fs::write(&path, b"1234567890")?;
        let get = |range: &str| {
            let req = Request::builder()
                .header(header::RANGE, range)
                .body(vec![])
                .unwrap();
            serve(&path, &req).unwrap()
        };
        let head = serve(&path, &Request::builder().method(Method::HEAD).body(vec![])?)?;
        assert_eq!(head.headers()[header::CONTENT_LENGTH], "10");
        assert!(head.body().is_empty());
        assert_eq!(get("bytes=3-4").status(), StatusCode::PARTIAL_CONTENT);
        assert_eq!(get("bytes=3-4").body(), b"45");
        assert_eq!(get("bytes=7-").body(), b"890");
        assert_eq!(get("bytes=-3").body(), b"890");
        assert_eq!(get("bytes=7-90").headers()[header::CONTENT_RANGE], "bytes 7-9/10");
        for range in ["bytes=10-", "bytes=5-4", "bytes=3-4,6-8", "bytes=-0", "wrong"] {
            assert_eq!(get(range).status(), StatusCode::RANGE_NOT_SATISFIABLE);
        }
        File::options().write(true).open(&path)?.set_len(CHUNK * 4)?;
        assert_eq!(get("bytes=2-").body().len(), CHUNK as usize);
        assert_eq!(get("bytes=-9999999").body().len(), CHUNK as usize);
        assert_eq!(
            serve(&path, &Request::new(vec![]))?.status(),
            StatusCode::PAYLOAD_TOO_LARGE
        );
        Ok(())
    }

    #[test]
    fn 取り出した画像は録画とは別に保存し異なる寸法や時刻は受け付けない() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let store = Store::open(dir.path())?;
        let path = dir.path().join("clip.mp4");
        std::fs::write(&path, b"mp4")?;
        let frame = image::RgbaImage::from_pixel(80, 64, image::Rgba([240, 12, 66, 255]));
        let id = store.insert_video(&path, &frame, frame.dimensions(), chrono::Local::now(), 1200, (30, crate::recording::Audio::None))?;
        let pack = |ms: u64| {
            [
                id.to_le_bytes().as_slice(),
                ms.to_le_bytes().as_slice(),
                frame.as_raw(),
            ]
            .concat()
        };
        let saved = save_frame(&store, &pack(850))?;
        assert_eq!(image::open(store.output_path(saved)?)?.to_rgba8(), frame);
        assert!(store.get(saved)?.name.ends_with("00.00.00.850"));
        assert_ne!(id, saved);
        assert_eq!(std::fs::read(store.video_path(id))?, b"mp4");
        assert!(save_frame(&store, &pack(1201)).is_err());
        assert!(save_frame(&store, &pack(100)[..32]).is_err());
        store.set_trashed(&[id], true)?;
        assert!(save_frame(&store, &pack(200)).is_err());
        assert_eq!(store.list()?.len(), 2);
        Ok(())
    }
}
