//! キャプチャ画像と履歴の保存。画像はファイル、情報は SQLite に置く。

use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use image::codecs::png::{CompressionType, FilterType, PngEncoder};
use image::{ImageEncoder, RgbaImage};
use rusqlite::{params, Connection, Row};
use serde::Serialize;

use crate::Result;

const THUMB_MAX: u32 = 520;
const COLUMNS: &str = "id, name, created_at, width, height, favorite, deleted_at IS NOT NULL";

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Shot {
    pub id: i64,
    pub name: String,
    /// UNIX 時刻（ミリ秒）
    pub created_at: i64,
    pub width: u32,
    pub height: u32,
    pub favorite: bool,
    pub trashed: bool,
}

pub struct Store {
    conn: Mutex<Connection>,
    dir: PathBuf,
}

impl Store {
    pub fn open(dir: &Path) -> Result<Self> {
        std::fs::create_dir_all(dir.join("images"))?;
        std::fs::create_dir_all(dir.join("thumbs"))?;
        let conn = Connection::open(dir.join("history.db"))?;
        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             CREATE TABLE IF NOT EXISTS shots (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                name TEXT NOT NULL,
                created_at INTEGER NOT NULL,
                width INTEGER NOT NULL,
                height INTEGER NOT NULL,
                favorite INTEGER NOT NULL DEFAULT 0,
                deleted_at INTEGER
             );",
        )?;
        Ok(Self { conn: Mutex::new(conn), dir: dir.to_owned() })
    }

    fn conn(&self) -> MutexGuard<'_, Connection> {
        self.conn.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn image_path(&self, id: i64) -> PathBuf {
        self.dir.join("images").join(format!("{id}.png"))
    }

    pub fn thumb_path(&self, id: i64) -> PathBuf {
        self.dir.join("thumbs").join(format!("{id}.png"))
    }

    pub fn insert(&self, image: &RgbaImage, name: &str, created_at: i64) -> Result<Shot> {
        // 重い変換は DB のロックを取る前に済ませる
        let (width, height) = image.dimensions();
        let png = encode_png(image)?;
        let thumb = encode_png(&thumbnail(image))?;

        let mut conn = self.conn();
        // 書き込みに失敗したら、画像のない履歴を残さないように取り消す
        let tx = conn.transaction()?;
        tx.execute(
            "INSERT INTO shots (name, created_at, width, height) VALUES (?1, ?2, ?3, ?4)",
            params![name, created_at, width, height],
        )?;
        let id = tx.last_insert_rowid();
        std::fs::write(self.image_path(id), png)?;
        std::fs::write(self.thumb_path(id), thumb)?;
        tx.commit()?;
        Ok(Shot { id, name: name.to_owned(), created_at, width, height, favorite: false, trashed: false })
    }

    pub fn list(&self) -> Result<Vec<Shot>> {
        let conn = self.conn();
        let mut stmt =
            conn.prepare(&format!("SELECT {COLUMNS} FROM shots ORDER BY created_at DESC, id DESC"))?;
        let shots = stmt.query_map([], to_shot)?.collect::<rusqlite::Result<_>>()?;
        Ok(shots)
    }

    pub fn get(&self, id: i64) -> Result<Shot> {
        Ok(self.conn().query_row(
            &format!("SELECT {COLUMNS} FROM shots WHERE id = ?1"),
            [id],
            to_shot,
        )?)
    }

    pub fn rename(&self, id: i64, name: &str) -> Result<()> {
        let name = name.trim();
        if name.is_empty() {
            return Err("名前を入力してください".into());
        }
        self.conn().execute("UPDATE shots SET name = ?2 WHERE id = ?1", params![id, name])?;
        Ok(())
    }

    pub fn set_favorite(&self, id: i64, on: bool) -> Result<()> {
        self.conn().execute("UPDATE shots SET favorite = ?2 WHERE id = ?1", params![id, on])?;
        Ok(())
    }

    pub fn set_trashed(&self, id: i64, on: bool) -> Result<()> {
        let at = on.then(|| chrono::Utc::now().timestamp_millis());
        self.conn().execute("UPDATE shots SET deleted_at = ?2 WHERE id = ?1", params![id, at])?;
        Ok(())
    }

    /// ごみ箱に入っている画像だけを完全に削除する。
    pub fn delete_forever(&self, id: i64) -> Result<()> {
        let removed = self
            .conn()
            .execute("DELETE FROM shots WHERE id = ?1 AND deleted_at IS NOT NULL", [id])?;
        if removed == 0 {
            return Err("ごみ箱にない画像は完全に削除できません".into());
        }
        std::fs::remove_file(self.image_path(id))?;
        std::fs::remove_file(self.thumb_path(id))?;
        Ok(())
    }
}

fn to_shot(row: &Row) -> rusqlite::Result<Shot> {
    Ok(Shot {
        id: row.get(0)?,
        name: row.get(1)?,
        created_at: row.get(2)?,
        width: row.get(3)?,
        height: row.get(4)?,
        favorite: row.get(5)?,
        trashed: row.get(6)?,
    })
}

fn thumbnail(image: &RgbaImage) -> RgbaImage {
    let (w, h) = image.dimensions();
    let scale = f64::from(THUMB_MAX) / f64::from(w.max(h));
    if scale >= 1.0 {
        return image.clone();
    }
    let fit = |v: u32| ((f64::from(v) * scale).round() as u32).max(1);
    image::imageops::thumbnail(image, fit(w), fit(h))
}

/// 速さを優先して軽く圧縮する。選択画面に渡すときにも使う
/// （WebView2 は無圧縮の大きな画像の受け渡しが遅い）。
pub fn encode_png(image: &RgbaImage) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    PngEncoder::new_with_quality(&mut out, CompressionType::Fast, FilterType::Adaptive).write_image(
        image.as_raw(),
        image.width(),
        image.height(),
        image::ExtendedColorType::Rgba8,
    )?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store() -> (tempfile::TempDir, Store) {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).unwrap();
        (dir, store)
    }

    #[test]
    fn 保存した画像を新しい順に取り出せる() {
        let (_dir, s) = store();
        let img = RgbaImage::from_pixel(1040, 100, image::Rgba([1, 2, 3, 255]));
        let a = s.insert(&img, "a", 1).unwrap();
        let b = s.insert(&img, "b", 2).unwrap();
        assert_eq!(s.list().unwrap(), vec![b, a.clone()]);
        assert_eq!(image::open(s.image_path(a.id)).unwrap().to_rgba8(), img);
        assert_eq!(image::image_dimensions(s.thumb_path(a.id)).unwrap(), (520, 50));
    }

    #[test]
    fn 極端に細長い画像でもサムネイルを作れる() {
        let (_dir, s) = store();
        let shot = s.insert(&RgbaImage::new(5000, 1), "line", 1).unwrap();
        assert_eq!(image::image_dimensions(s.thumb_path(shot.id)).unwrap(), (520, 1));
    }

    #[test]
    fn ごみ箱を経由しないと完全に削除できない() {
        let (_dir, s) = store();
        let id = s.insert(&RgbaImage::new(4, 4), "x", 1).unwrap().id;
        assert!(s.delete_forever(id).is_err());
        assert!(s.image_path(id).exists());

        s.set_trashed(id, true).unwrap();
        assert!(s.get(id).unwrap().trashed);
        s.delete_forever(id).unwrap();
        assert!(!s.image_path(id).exists() && !s.thumb_path(id).exists());
        assert!(s.list().unwrap().is_empty());
    }

    #[test]
    fn 名前とお気に入りは開き直しても残る() {
        let (dir, s) = store();
        let id = s.insert(&RgbaImage::new(4, 4), "x", 1).unwrap().id;
        s.rename(id, "  手順書 ").unwrap();
        s.set_favorite(id, true).unwrap();
        assert!(s.rename(id, "  ").is_err());
        drop(s);
        let shot = Store::open(dir.path()).unwrap().get(id).unwrap();
        assert_eq!((shot.name.as_str(), shot.favorite), ("手順書", true));
    }
}
