//! 注釈として重ねた画像。画素を編集 JSON に埋め込まず、変更されない PNG を参照する。
//! 元の履歴を後から編集・削除しても貼り付けた時点の見た目を維持する。

use std::path::PathBuf;

use image::RgbaImage;
use rusqlite::{params, Transaction};
use serde::Serialize;

use super::{encode_png, files, Change, Store};
use crate::Result;

#[derive(Serialize)]
pub struct Picture {
    pub id: i64,
    pub width: u32,
    pub height: u32,
    pub reduced: bool,
}

fn size(w: u32, h: u32) -> (u32, u32) {
    let scale = (4_000_000. / (f64::from(w) * f64::from(h)))
        .sqrt()
        .min(4096. / f64::from(w.max(h)))
        .min(1.);
    let fit = |n| (f64::from(n) * scale).floor().max(1.) as u32;
    (fit(w), fit(h))
}

impl Store {
    pub fn picture_path(&self, id: i64) -> PathBuf {
        self.dir.join("pictures").join(format!("{id}.png"))
    }

    pub fn add_picture(&self, image: RgbaImage) -> Result<Picture> {
        let (width, height) = size(image.width(), image.height());
        let reduced = image.dimensions() != (width, height);
        let content = if reduced {
            image::imageops::thumbnail(&image, width, height)
        } else {
            image
        };
        let bytes = encode_png(&content)?;
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        tx.execute("INSERT INTO pictures DEFAULT VALUES", [])?;
        let id = tx.last_insert_rowid();
        files::commit(tx, &self.dir, [(self.picture_path(id), Change::New(&bytes))])?;
        Ok(Picture {
            id,
            width,
            height,
            reduced,
        })
    }

    /// 編集中は取り消しや別画像への貼り付けに必要。編集画面が閉じた後にだけ未使用分を回収する。
    pub fn collect_pictures(&self, editing: impl FnOnce() -> bool) -> Result<()> {
        let mut conn = self.conn();
        if editing() {
            return Ok(());
        }
        let ids = conn
            .prepare(
                "SELECT id FROM pictures p WHERE NOT EXISTS
             (SELECT 1 FROM shot_pictures u WHERE u.picture_id = p.id)",
            )?
            .query_map([], |row| row.get::<_, i64>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        for id in ids {
            let tx = conn.transaction()?;
            tx.execute("DELETE FROM pictures WHERE id = ?1", [id])?;
            files::commit(tx, &self.dir, [(self.picture_path(id), Change::Remove)])?;
        }
        Ok(())
    }
}

pub(super) fn link(tx: &Transaction<'_>, id: i64, edits: Option<&str>) -> Result<()> {
    tx.execute("DELETE FROM shot_pictures WHERE shot_id = ?1", [id])?;
    // 通常の編集では、大きなペンの点列などを再度 JSON として処理しない。
    if let Some(doc) = edits.filter(|s| s.contains("\"asset\"")) {
        tx.execute(
            "INSERT INTO shot_pictures (shot_id, picture_id)
             SELECT DISTINCT ?1, json_extract(value, '$.asset') FROM json_each(?2, '$.items')
             WHERE json_extract(value, '$.type') = 'picture'",
            params![id, doc],
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 大きい画像だけ縮小し長辺と総画素数を制限する() {
        assert_eq!(size(820, 550), (820, 550));
        assert_eq!(size(6000, 6000), (2000, 2000));
        assert_eq!(size(1, 10000), (1, 4096));
    }

    #[test]
    fn 録画と挿入画像がなかった履歴を二度開いても設定と編集内容が残る() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let conn = rusqlite::Connection::open(dir.path().join("history.db"))?;
        conn.execute_batch(
            "CREATE TABLE shots (
                id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT NOT NULL, created_at INTEGER NOT NULL,
                width INTEGER NOT NULL, height INTEGER NOT NULL, favorite INTEGER NOT NULL DEFAULT 0,
                deleted_at INTEGER, edits TEXT, edited_at INTEGER
             );
             CREATE TABLE settings (key TEXT PRIMARY KEY, value TEXT NOT NULL);
             INSERT INTO settings VALUES ('auto', 'no');
             PRAGMA user_version = 1;",
        )?;
        let doc = r#"{"version":2,"crop":{"x":0,"y":0,"width":30,"height":20},"items":[]}"#;
        conn.execute(
            "INSERT INTO shots VALUES (7, '前の版', 123, 30, 20, 1, NULL, ?1, 456)",
            [doc],
        )?;
        drop(conn);
        for _ in 0..2 {
            let s = Store::open(dir.path())?;
            assert_eq!(s.setting("auto")?.as_deref(), Some("no"));
            assert_eq!(s.edits(7)?.as_deref(), Some(doc));
            let shot = s.get(7)?;
            assert!(shot.favorite && shot.video.is_none());
            assert_eq!(shot.edited_at, Some(456));
            assert_eq!(
                s.conn()
                    .query_row("PRAGMA user_version", [], |r| r.get::<_, i32>(0))?,
                4
            );
        }
        Ok(())
    }

    #[test]
    fn 取り消し中や別の画像で参照されている限り素材を残し最後に回収する() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let s = Store::open(dir.path())?;
        let image = RgbaImage::from_pixel(40, 20, image::Rgba([100, 150, 200, 255]));
        let a = s.insert(&image, "一枚目", 1)?.id;
        let b = s.insert(&image, "二枚目", 2)?.id;
        let data = encode_png(&image)?;
        let part = s.add_picture(image.clone())?;
        let path = s.picture_path(part.id);
        let doc = serde_json::json!({"items":[{"type":"picture", "asset":part.id},{"type":"picture","asset":part.id}]}).to_string();
        s.collect_pictures(|| true)?;
        assert!(path.exists());
        s.save_edits(a, &doc, &data)?;
        s.save_edits(b, &doc, &data)?;
        s.clear_edits(a)?;
        s.collect_pictures(|| false)?;
        assert_eq!(image::open(&path)?.into_rgba8(), image);
        drop(s);
        let s = Store::open(dir.path())?;
        assert!(path.exists());
        s.set_trashed(&[b], true)?;
        s.delete_forever(b)?;
        s.collect_pictures(|| false)?;
        assert!(!path.exists());
        assert!(s.save_edits(a, &doc, &data).is_err());
        assert!(s.edits(a)?.is_none());
        Ok(())
    }
}
