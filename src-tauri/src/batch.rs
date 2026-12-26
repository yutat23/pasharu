//! 選択した履歴を表示順に書き出す。同名のファイルがあっても上書きしない。

use std::{
    fs::File,
    io::{ErrorKind, Read, Write},
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
};

use tauri::{ipc::Channel, AppHandle, Manager, WebviewWindow};
use tauri_plugin_dialog::DialogExt;
use tempfile::NamedTempFile;

use crate::{commands::file_name, image_io, platform, store::Store, windows, AppState, Result};

#[tauri::command]
pub async fn save_batch(
    window: WebviewWindow,
    app: AppHandle,
    ids: Vec<i64>,
    jpeg: bool,
    ticket: u64,
    progress: Channel<usize>,
) -> std::result::Result<Option<usize>, String> {
    if window.label() != "library" || ids.is_empty() {
        return Err(tr!(
            "履歴から画像や録画を選んでください",
            "Select an image or recording in History."
        )
        .into());
    }
    let state = app.state::<AppState>();
    let cancel = state.recorder.begin_export(ticket).map_err(|e| e.to_string())?;
    let worker = app.clone();
    let result = tauri::async_runtime::spawn_blocking(move || -> Result<Option<usize>> {
        platform::activate_self(&worker);
        let selected = worker
            .dialog()
            .file()
            .set_title(tr!(
                "まとめて保存するフォルダー",
                "Choose a folder for the selected files"
            ))
            .blocking_pick_folder();
        let Some(folder) = selected else { return Ok(None) };
        let folder = folder.into_path()?;
        windows::save_editor(&worker, None)?;
        let store = &worker.state::<AppState>().store;
        let count = save(store, &folder, &ids, jpeg, &cancel, |done| {
            let _ = progress.send(done);
        })?;
        Ok(Some(count))
    })
    .await
    .map_err(|e| e.to_string())
    .and_then(|r| r.map_err(|e| e.to_string()));
    if state.recorder.end_export(ticket) {
        crate::quit(&app);
    }
    result
}

fn save(
    store: &Store,
    folder: &Path,
    ids: &[i64],
    jpeg: bool,
    cancel: &AtomicBool,
    progress: impl Fn(usize),
) -> Result<usize> {
    // 長い録画でもメモリ使用量を一定にし、コピーの途中で中止できるようにする。
    let mut buffer = vec![0; 256 * 1024];
    let digits = ids.len().to_string().len().max(2);
    let mut done = 0;
    progress(done);
    for &id in ids {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        let mut copy = || -> Result<bool> {
            let shot = store.get(id)?;
            let (source, ext) = if shot.video.is_some() {
                (store.video_path(id), "mp4")
            } else {
                (store.output_path(id)?, if jpeg { "jpg" } else { "png" })
            };
            let mut temp = NamedTempFile::new_in(folder)?;
            if ext == "jpg" {
                image_io::encode_jpeg(&source, temp.as_file_mut())?;
            } else {
                let mut file = File::open(&source)?;
                loop {
                    if cancel.load(Ordering::Relaxed) {
                        return Ok(false);
                    }
                    let n = file.read(&mut buffer)?;
                    if n == 0 {
                        break;
                    }
                    temp.write_all(&buffer[..n])?;
                }
            }
            if cancel.load(Ordering::Relaxed) {
                return Ok(false);
            }
            // 連番は同名の履歴や Windows の予約名にも対応。長い名前は文字の境界で切る。
            let name = file_name(&shot.name);
            let stem = format!("{:0digits$}_{}", done + 1, &name[..name.floor_char_boundary(180)]);
            persist(temp, folder, &stem, ext)?;
            Ok(true)
        };
        if !copy().map_err(|e| {
            tr_format!(
                "{done} 件を保存しました。{} 件目で停止しました。{e}",
                "Saved {done}. Stopped at item {}. {e}",
                done + 1
            )
        })? {
            break;
        }
        done += 1;
        progress(done);
    }
    Ok(done)
}

fn persist(mut temp: NamedTempFile, folder: &Path, stem: &str, ext: &str) -> Result<()> {
    for n in 1.. {
        let file = if n == 1 {
            format!("{stem}.{ext}")
        } else {
            format!("{stem} ({n}).{ext}")
        };
        match temp.persist_noclobber(folder.join(file)) {
            Ok(_) => return Ok(()),
            Err(e) if e.error.kind() == ErrorKind::AlreadyExists => temp = e.file,
            Err(e) => return Err(e.error.into()),
        }
    }
    unreachable!()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::encode_png;
    use image::{Rgba, RgbaImage};

    #[test]
    fn 画像と録画を順番に保存して既存のファイルと元画像は変更しない() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let store = Store::open(&dir.path().join("input"))?;
        let target = dir.path().join("output");
        std::fs::create_dir(&target)?;
        let old = target.join("01_見本_図.png");
        std::fs::write(&old, b"old")?;
        let red = RgbaImage::from_pixel(80, 64, Rgba([255, 0, 0, 255]));
        let blue = RgbaImage::from_pixel(80, 64, Rgba([0, 0, 255, 255]));
        let id = store.insert(&red, "見本/図", 7)?.id;
        store.save_edits(id, "{}", &encode_png(&blue)?)?;
        let path = dir.path().join("source.mp4");
        let bytes = vec![5; 1024 * 1024 + 3];
        std::fs::write(&path, &bytes)?;
        let video = store.insert_movie(&path, &red, (80, 64), ("CON", 8), 2000, (15, crate::recording::Audio::None))?;
        let cancel = AtomicBool::new(false);
        assert_eq!(save(&store, &target, &[id, video], false, &cancel, |_| {})?, 2);
        assert_eq!(std::fs::read(old)?, b"old");
        assert_eq!(image::open(target.join("01_見本_図 (2).png"))?.into_rgba8(), blue);
        assert_eq!(image::open(store.original_path(id))?.into_rgba8(), red);
        assert_eq!(std::fs::read(target.join("02_CON.mp4"))?, bytes);
        let count = save(&store, &target, &[id, video], true, &cancel, |n| {
            if n == 1 {
                cancel.store(true, Ordering::Relaxed);
            }
        })?;
        assert_eq!(count, 1);
        assert!(
            image::open(target.join("01_見本_図.jpg"))?
                .into_rgb8()
                .get_pixel(4, 3)[2]
                > 240
        );
        assert_eq!(std::fs::read_dir(target)?.count(), 4);
        Ok(())
    }

    #[test]
    fn 途中の失敗時は未完成のファイルを残さず編集前の画像で代用しない() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let store = Store::open(&dir.path().join("input"))?;
        let target = dir.path().join("output");
        std::fs::create_dir(&target)?;
        let image = RgbaImage::new(32, 32);
        let one = store.insert(&image, "A", 1)?.id;
        let two = store.insert(&image, "B", 2)?.id;
        store.save_edits(two, "{}", &encode_png(&image)?)?;
        std::fs::remove_file(store.output_path(two)?)?;
        let err = save(
            &store,
            &target,
            &[one, two],
            false,
            &AtomicBool::new(false),
            |_| {},
        )
        .unwrap_err();
        assert!(err.to_string().contains("2 件目"));
        assert_eq!(std::fs::read_dir(&target)?.count(), 1);
        assert!(target.join("01_A.png").exists());
        assert!(store.set_favorite(&[one, two, 33], true).is_err());
        assert!(!store.get(one)?.favorite);
        store.set_favorite(&[one, two], true)?;
        store.set_trashed(&[one, two], true)?;
        assert!(store.list()?.iter().all(|s| s.favorite && s.trashed));
        store.set_trashed(&[one, two], false)?;
        assert!(store.list()?.iter().all(|s| s.favorite && !s.trashed));
        Ok(())
    }
}
