//! OS から受け取ったファイルだけを、ドロップ先の画面で一度だけ開く。
//! 画面側にはファイルパスを指定して読み込む権限を渡さない。

use std::{
    path::{Path, PathBuf},
    sync::{atomic::Ordering, Mutex},
    time::{Duration, Instant},
};
use tauri::{ipc::Channel, AppHandle, DragDropEvent, Emitter, Manager, WebviewWindow, WindowEvent};

use crate::{image_io, lock, store::Store, AppState, Result};

struct Files {
    ticket: u64,
    dropped: Instant,
    paths: Vec<PathBuf>,
}

#[derive(Default)]
pub struct Pending {
    library: Mutex<Option<Files>>,
    editor: Mutex<Option<Files>>,
}

fn take(slot: &Mutex<Option<Files>>, ticket: u64) -> Result<Vec<PathBuf>> {
    lock(slot)
        .take_if(|files| files.ticket == ticket)
        .filter(|files| files.dropped.elapsed() <= Duration::from_secs(30))
        .map(|files| files.paths)
        .ok_or_else(|| tr!("画像をもう一度ドロップしてください", "Drop the image again.").into())
}

fn read(path: &Path) -> Result<image::RgbaImage> {
    let ext = path.extension().and_then(|s| s.to_str()).unwrap_or("");
    if !["png", "jpg", "jpeg"].iter().any(|s| ext.eq_ignore_ascii_case(s)) || !path.is_file() {
        return Err(tr!(
            "PNG または JPEG の画像ファイルを選んでください",
            "Choose a PNG or JPEG file."
        )
        .into());
    }
    image_io::read(path)
}

impl Pending {
    pub fn picture(&self, ticket: u64) -> Result<image::RgbaImage> {
        let paths = take(&self.editor, ticket)?;
        let [file] = paths.as_slice() else {
            return Err(tr!(
                "編集画面には 1 枚ずつドロップしてください",
                "Drop one image at a time in the editor."
            )
            .into());
        };
        read(file)
    }
}

pub fn on_event(app: &AppHandle, label: &str, event: &WindowEvent) {
    if !matches!(event, WindowEvent::DragDrop(_) | WindowEvent::Destroyed) {
        return;
    }
    let Some(state) = app.try_state::<AppState>() else {
        return;
    };
    let (slot, limit) = match label {
        "library" => (&state.drops.library, 32),
        "editor" => (&state.drops.editor, 1),
        _ => return,
    };
    let WindowEvent::DragDrop(event) = event else {
        lock(slot).take();
        return;
    };
    match event {
        DragDropEvent::Enter { paths, .. } => {
            let _ = app.emit_to(label, "images-hover", (paths.len(), limit));
        }
        DragDropEvent::Leave => {
            let _ = app.emit_to(label, "images-hover", (0, limit));
        }
        DragDropEvent::Drop { paths, position } => {
            let ticket = state.next_session.fetch_add(1, Ordering::Relaxed);
            *lock(slot) = (1..=limit).contains(&paths.len()).then(|| Files {
                ticket,
                dropped: Instant::now(),
                paths: paths.clone(),
            });
            let _ = app.emit_to(
                label,
                "images-dropped",
                (ticket, paths.len(), limit, position.x, position.y),
            );
        }
        _ => {}
    }
}

#[derive(Default, serde::Serialize)]
pub struct Imported {
    ids: Vec<i64>,
    error: Option<String>,
}

fn import(store: &Store, paths: Vec<PathBuf>, progress: impl Fn(usize) -> bool) -> Imported {
    let mut result = Imported::default();
    for (i, path) in paths.into_iter().enumerate() {
        // 履歴が閉じられ、通知先がなくなった場合は後続の読み込みをやめる。
        if !progress(i + 1) {
            break;
        }
        let name = path.file_stem().unwrap_or_default().to_string_lossy();
        match read(&path)
            .and_then(|image| store.insert(&image, &name, chrono::Local::now().timestamp_millis()))
        {
            Ok(shot) => result.ids.push(shot.id),
            Err(e) if result.error.is_none() => result.error = Some(format!("{name} — {e}")),
            Err(_) => {}
        }
    }
    result
}

#[tauri::command(async)]
pub fn import_dropped(
    window: WebviewWindow,
    ticket: u64,
    progress: Channel<usize>,
) -> std::result::Result<Imported, String> {
    if window.label() != "library" {
        return Err(tr!("履歴にドロップしてください", "Drop images onto History.").into());
    }
    let state = window.state::<AppState>();
    let paths = take(&state.drops.library, ticket).map_err(|e| e.to_string())?;
    let result = import(&state.store, paths, |n| progress.send(n).is_ok());
    if !result.ids.is_empty() {
        let _ = window.emit("shots-changed", ());
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 別画面と期限切れのドロップを拒み同じファイルは一度だけ受け取る() {
        let drops = Pending::default();
        for (ticket, seconds) in [(1, 31), (2, 0)] {
            *lock(&drops.library) = Some(Files {
                ticket,
                dropped: Instant::now() - Duration::from_secs(seconds),
                paths: vec!["秘密.png".into()],
            });
            assert!(take(&drops.editor, ticket).is_err());
            assert!(take(&drops.library, ticket - 1).is_err());
            assert_eq!(take(&drops.library, ticket).is_ok(), ticket == 2);
            assert!(take(&drops.library, ticket).is_err());
        }
    }

    #[test]
    fn 画像以外のファイルや壊れた画像は読み飛ばして元ファイルを保つ() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let store = Store::open(dir.path())?;
        let png = dir.path().join("資料.PNG");
        let jpg = dir.path().join("sample.jpeg");
        let bad = dir.path().join("破損.png");
        image::RgbImage::new(128, 92).save(&png)?;
        image::RgbImage::new(32, 45).save(&jpg)?;
        std::fs::write(&bad, "bad")?;
        let original = std::fs::read(&png)?;
        let result = import(&store, vec![png.clone(), bad, dir.path().to_owned(), jpg], |_| {
            true
        });
        assert_eq!(result.ids.len(), 2);
        assert!(result.error.unwrap().contains("破損"));
        assert_eq!(store.get(result.ids[0])?.name, "資料");
        assert_eq!(store.get(result.ids[1])?.height, 45);
        assert_eq!(std::fs::read(png)?, original);
        Ok(())
    }
}
