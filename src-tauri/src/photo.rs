//! 静止画の撮影後の動作。録画・文字抽出・スクロール撮影は独自の保存手順を持つ。

use image::RgbaImage;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, WebviewWindow};

use crate::{commands::Preview, copy_image, lock, store::Store, windows, AppState, Result};

const KEY: &str = "photo_preferences";

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Output {
    #[default]
    CopyAndSave,
    Edit,
    HistoryOnly,
    CopyOnly,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Preferences {
    pub output: Output,
    pub quick: bool,
    pub preview: bool,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            output: Output::CopyAndSave,
            quick: false,
            preview: true,
        }
    }
}

impl Preferences {
    pub fn read(store: &Store) -> Result<Self> {
        match store.setting(KEY)? {
            Some(json) => Ok(serde_json::from_str(&json)?),
            None => Ok(Self::default()),
        }
    }

    fn save(&self, store: &Store) -> Result<()> {
        store.set_setting(KEY, &serde_json::to_string(self)?)
    }

    /// 「コピーのみ」ではクリップボードが使用中でもディスクに書き出さない。
    fn deliver(
        self,
        store: &Store,
        image: &RgbaImage,
        copy: impl FnOnce(&RgbaImage) -> Result<()>,
    ) -> Result<Delivery> {
        if self.output == Output::CopyOnly {
            copy(image).map_err(|e| format!("コピーできませんでした。履歴には保存していません。{e}"))?;
            return Ok(Delivery::Copied);
        }
        let copied = (self.output == Output::CopyAndSave).then(|| copy(image).is_ok());
        let now = chrono::Local::now();
        let name = now.format("%Y-%m-%d %H.%M.%S").to_string();
        let shot = store.insert(image, &name, now.timestamp_millis())?;
        if self.output == Output::Edit {
            return Ok(Delivery::Edit(shot.id));
        }
        if self.preview || copied == Some(false) {
            return Ok(Delivery::Show(Preview { shot, copied }));
        }
        Ok(Delivery::Saved)
    }
}

enum Delivery {
    Copied,
    Saved,
    Edit(i64),
    Show(Preview),
}

pub fn finish(app: &AppHandle, image: RgbaImage, prefs: Preferences) -> Result<()> {
    let state = app.state::<AppState>();
    let result = prefs.deliver(&state.store, &image, copy_image)?;
    drop(image);
    if matches!(result, Delivery::Copied) {
        return Ok(());
    }
    app.emit("shots-changed", ())?;
    match result {
        Delivery::Edit(id) => {
            *lock(&state.editing) = Some(id);
            windows::show_editor(app)
        }
        Delivery::Show(preview) => {
            *lock(&state.preview) = Some(preview);
            windows::open_preview(app)
        }
        Delivery::Copied | Delivery::Saved => Ok(()),
    }
}

#[tauri::command(async)]
pub fn set_photo_preferences(window: WebviewWindow, prefs: Preferences) -> std::result::Result<(), String> {
    let state = window.state::<AppState>();
    {
        let mut current = lock(&state.photo);
        prefs.save(&state.store).map_err(|e| e.to_string())?;
        if current.output != prefs.output {
            if let Some(last) = lock(&state.last_region).as_mut() {
                last.output = prefs.output;
            }
        }
        *current = prefs;
    }
    window
        .app_handle()
        .emit("status-changed", ())
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn コピーのみでは成功時も失敗時も画像を保存しない() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let store = Store::open(dir.path())?;
        let image = RgbaImage::new(4, 3);
        let prefs = Preferences {
            output: Output::CopyOnly,
            ..Default::default()
        };
        let result = prefs.deliver(&store, &image, |input| {
            assert!(std::ptr::eq(input, &image));
            Ok(())
        })?;
        assert!(matches!(result, Delivery::Copied));
        assert!(prefs.deliver(&store, &image, |_| Err("busy".into())).is_err());
        assert!(store.list()?.is_empty());
        for name in ["images", "thumbs", "edited"] {
            assert_eq!(std::fs::read_dir(dir.path().join(name))?.count(), 0);
        }
        Ok(())
    }

    #[test]
    fn 編集と履歴のみではクリップボードに触れず設定も記憶する() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let store = Store::open(dir.path())?;
        let image = RgbaImage::new(12, 8);
        let mut prefs = Preferences::read(&store)?;
        assert_eq!(prefs, Preferences::default());
        let result = prefs.deliver(&store, &image, |_| Ok(()))?;
        assert!(matches!(
            result,
            Delivery::Show(Preview {
                copied: Some(true),
                ..
            })
        ));
        prefs.output = Output::Edit;
        let result = prefs.deliver(&store, &image, |_| panic!())?;
        assert!(matches!(result, Delivery::Edit(2)));
        prefs.output = Output::HistoryOnly;
        let result = prefs.deliver(&store, &image, |_| panic!())?;
        assert!(matches!(result, Delivery::Show(Preview { copied: None, .. })));
        prefs.quick = true;
        prefs.preview = false;
        let result = prefs.deliver(&store, &image, |_| panic!())?;
        assert!(matches!(result, Delivery::Saved));
        assert_eq!(store.list()?.len(), 4);
        prefs.save(&store)?;
        drop(store);
        assert_eq!(Preferences::read(&Store::open(dir.path())?)?, prefs);
        Ok(())
    }

    #[test]
    fn プレビュー非表示でもコピー失敗時は履歴からやり直せる() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let store = Store::open(dir.path())?;
        let prefs = Preferences {
            preview: false,
            ..Default::default()
        };
        let image = RgbaImage::new(4, 4);
        assert!(matches!(
            prefs.deliver(&store, &image, |_| Ok(()))?,
            Delivery::Saved
        ));
        let result = prefs.deliver(&store, &image, |_| Err("busy".into()))?;
        assert!(matches!(
            result,
            Delivery::Show(Preview {
                copied: Some(false),
                ..
            })
        ));
        assert_eq!(store.list()?.len(), 2);
        Ok(())
    }
}
