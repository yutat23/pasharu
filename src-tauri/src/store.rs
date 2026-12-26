//! 画像・録画はファイル、履歴の情報は SQLite に置く。

mod files;
mod pictures;
pub use pictures::Picture;

use self::files::Change;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use image::codecs::png::{CompressionType, FilterType, PngEncoder};
use image::{ImageEncoder, RgbaImage};
use rusqlite::{params, Connection, OptionalExtension, Row};
use serde::Serialize;

use crate::{recording::Audio, Result};

const THUMB_MAX: u32 = 520;
const COLUMNS: &str =
    "id, name, created_at, width, height, favorite, deleted_at IS NOT NULL, edited_at,
     duration_ms, fps, video_bytes, audio";

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Video {
    pub duration_ms: i64,
    pub fps: u32,
    pub bytes: i64,
    pub audio: Audio,
}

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
    /// 最後に編集した時刻。編集していなければ `None`
    pub edited_at: Option<i64>,
    pub video: Option<Video>,
}

pub struct Store {
    conn: Mutex<Connection>,
    dir: PathBuf,
}

impl Store {
    pub fn open(dir: &Path) -> Result<Self> {
        for sub in ["images", "thumbs", "edited", "videos", "pictures"] {
            std::fs::create_dir_all(dir.join(sub))?;
        }
        let conn = Connection::open(dir.join("history.db"))?;
        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA foreign_keys = ON;
             CREATE TABLE IF NOT EXISTS shots (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                name TEXT NOT NULL,
                created_at INTEGER NOT NULL,
                width INTEGER NOT NULL,
                height INTEGER NOT NULL,
                favorite INTEGER NOT NULL DEFAULT 0,
                deleted_at INTEGER
             );
             CREATE INDEX IF NOT EXISTS shots_date ON shots(created_at DESC, id DESC);
             CREATE TABLE IF NOT EXISTS settings (key TEXT PRIMARY KEY, value TEXT NOT NULL);",
        )?;
        migrate(&conn)?;
        let store = Self { conn: Mutex::new(conn), dir: dir.to_owned() };
        if let Err(e) = store.collect_pictures(|| false) {
            eprintln!("pasharu: 未使用の画像の整理に失敗しました: {e}");
        }
        Ok(store)
    }

    fn conn(&self) -> MutexGuard<'_, Connection> {
        self.conn.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn setting(&self, key: &str) -> Result<Option<String>> {
        let conn = self.conn();
        let value = conn.query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| r.get(0)).optional()?;
        Ok(value)
    }

    pub fn set_setting(&self, key: &str, value: &str) -> Result<()> {
        self.conn().execute("INSERT OR REPLACE INTO settings (key, value) VALUES (?1, ?2)", [key, value])?;
        Ok(())
    }

    /// 撮影したままの画像。モザイクで隠した部分も残っている。
    pub fn original_path(&self, id: i64) -> PathBuf {
        self.dir.join("images").join(format!("{id}.png"))
    }

    fn edited_path(&self, id: i64) -> PathBuf {
        self.dir.join("edited").join(format!("{id}.png"))
    }

    /// コピーや書き出しに使う画像。編集していれば、編集を焼き込んだもの。
    pub fn output_path(&self, id: i64) -> Result<PathBuf> {
        let shot = self.get(id)?;
        if shot.video.is_some() {
            return Err(tr!(
                "録画は静止画として扱えません",
                "This recording can’t be used as a still image."
            )
            .into());
        }
        Ok(match shot.edited_at {
            Some(_) => self.edited_path(id),
            None => self.original_path(id),
        })
    }

    pub fn thumb_path(&self, id: i64) -> PathBuf {
        self.dir.join("thumbs").join(format!("{id}.png"))
    }

    pub fn video_path(&self, id: i64) -> PathBuf {
        self.dir.join("videos").join(format!("{id}.mp4"))
    }

    /// 書き込み途中のファイルを、完成した動画と同じボリュームに置く。
    pub fn recording_dir(&self) -> Result<tempfile::TempDir> {
        Ok(tempfile::Builder::new().prefix("recording-").tempdir_in(self.dir.join("videos"))?)
    }

    pub fn insert_video(
        &self,
        source: &Path,
        preview: &RgbaImage,
        size: (u32, u32),
        created: chrono::DateTime<chrono::Local>,
        duration_ms: i64,
        format: (u32, Audio),
    ) -> Result<i64> {
        let name = created
            .format(tr!("録画 %Y-%m-%d %H.%M.%S", "Recording %Y-%m-%d %H.%M.%S"))
            .to_string();
        self.insert_movie(
            source,
            preview,
            size,
            (&name, created.timestamp_millis()),
            duration_ms,
            format,
        )
    }

    pub fn insert_movie(
        &self,
        source: &Path,
        preview: &RgbaImage,
        (width, height): (u32, u32),
        (name, created): (&str, i64),
        duration_ms: i64,
        (fps, audio): (u32, Audio),
    ) -> Result<i64> {
        let thumb = encode_png(&thumbnail(preview))?;
        let bytes = i64::try_from(source.metadata()?.len())?;
        if bytes == 0 || duration_ms <= 0 {
            return Err(tr!("録画に保存できる映像がありません", "No video available to save.").into());
        }
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        tx.execute(
            "INSERT INTO shots (name, created_at, width, height, duration_ms, fps, video_bytes, audio)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![name, created, width, height, duration_ms, fps, bytes, audio as u8],
        )?;
        let id = tx.last_insert_rowid();
        files::commit(tx, &self.dir, [
            (self.video_path(id), Change::Link(source)),
            (self.thumb_path(id), Change::New(&thumb)),
        ])?;
        Ok(id)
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
        files::commit(tx, &self.dir, [
            (self.original_path(id), Change::New(&png)),
            (self.thumb_path(id), Change::New(&thumb)),
        ])?;
        Ok(Shot {
            id,
            name: name.to_owned(),
            created_at,
            width,
            height,
            favorite: false,
            trashed: false,
            edited_at: None,
            video: None,
        })
    }

    pub fn list(&self) -> Result<Vec<Shot>> {
        let conn = self.conn();
        let mut stmt =
            conn.prepare(&format!("SELECT {COLUMNS} FROM shots ORDER BY created_at DESC, id DESC"))?;
        let shots = stmt.query_map([], to_shot)?.collect::<rusqlite::Result<_>>()?;
        Ok(shots)
    }

    /// 編集画面に表示する分だけ読み、古い画像を編集中なら名前の更新用に加える。
    pub fn recent(&self, current: i64) -> Result<Vec<Shot>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(&format!(
            "SELECT {COLUMNS} FROM shots
             WHERE duration_ms IS NULL AND (
                id IN (SELECT id FROM shots WHERE deleted_at IS NULL AND duration_ms IS NULL
                       ORDER BY created_at DESC, id DESC LIMIT 12)
                OR id = ?1)
             ORDER BY created_at DESC, id DESC"
        ))?;
        let shots = stmt.query_map([current], to_shot)?.collect::<rusqlite::Result<_>>()?;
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
            return Err(tr!("名前を入力してください", "Enter a name.").into());
        }
        self.conn().execute("UPDATE shots SET name = ?2 WHERE id = ?1", params![id, name])?;
        Ok(())
    }

    pub fn set_favorite(&self, ids: &[i64], on: bool) -> Result<()> {
        self.update_selection(ids, "UPDATE shots SET favorite = ?2 WHERE id = ?1", on)
    }

    pub fn set_trashed(&self, ids: &[i64], on: bool) -> Result<()> {
        let at = on.then(|| chrono::Utc::now().timestamp_millis());
        self.update_selection(ids, "UPDATE shots SET deleted_at = ?2 WHERE id = ?1", at)
    }

    /// 件数にかかわらず 1 回のトランザクション。対象がなくなっていたらすべて取り消す。
    fn update_selection(&self, ids: &[i64], sql: &str, value: impl rusqlite::ToSql) -> Result<()> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        {
            let mut update = tx.prepare(sql)?;
            for id in ids {
                if update.execute(params![id, value])? == 0 {
                    return Err(tr!(
                        "履歴が変更されました。選び直してください",
                        "History changed. Select the items again."
                    )
                    .into());
                }
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// ごみ箱に入っている画像だけを完全に削除する。
    pub fn delete_forever(&self, id: i64) -> Result<()> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        let video: Option<bool> = tx.query_row(
            "DELETE FROM shots WHERE id = ?1 AND deleted_at IS NOT NULL RETURNING duration_ms IS NOT NULL",
            [id], |r| r.get(0),
        ).optional()?;
        let Some(video) = video else {
            return Err(tr!(
                "ごみ箱にない項目は完全に削除できません",
                "Move items to Trash before deleting them permanently."
            )
            .into());
        };
        // Windows で再生中など、ファイルを削除できないときは履歴も残す。
        if video {
            files::commit(tx, &self.dir, [
                (self.video_path(id), Change::Remove),
                (self.thumb_path(id), Change::Remove),
            ])
        } else {
            files::commit(tx, &self.dir, [
                (self.original_path(id), Change::Remove),
                (self.edited_path(id), Change::Remove),
                (self.thumb_path(id), Change::Remove),
            ])
        }
    }

    /// 編集内容（画面側が決める JSON）。編集していなければ `None`。
    pub fn edits(&self, id: i64) -> Result<Option<String>> {
        Ok(self.conn().query_row("SELECT edits FROM shots WHERE id = ?1", [id], |r| r.get(0))?)
    }

    /// 編集内容と、それを焼き込んだ画像を保存する。元の画像は変えない。
    pub fn save_edits(&self, id: i64, edits: &str, png: &[u8]) -> Result<()> {
        let image = image::load_from_memory_with_format(png, image::ImageFormat::Png)?.into_rgba8();
        self.set_edits(id, &image, Some((edits, png)))
    }

    /// 編集をすべて取り消し、撮影したままの状態に戻す。
    pub fn clear_edits(&self, id: i64) -> Result<()> {
        let image = image::open(self.original_path(id))?.into_rgba8();
        self.set_edits(id, &image, None)
    }

    fn set_edits(&self, id: i64, image: &RgbaImage, data: Option<(&str, &[u8])>) -> Result<()> {
        let thumb = encode_png(&thumbnail(image))?;
        let (edits, output) = match data {
            Some((edits, png)) => (Some(edits), Change::Replace(png)),
            None => (None, Change::Remove),
        };
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        // 同じミリ秒に保存されてもプレビュー、加工画面の識別子が必ず変わるようにする。
        let changed = tx.execute(
            "UPDATE shots SET edits = ?2, width = ?3, height = ?4,
             edited_at = CASE WHEN ?2 IS NULL THEN NULL ELSE MAX(?5, IFNULL(edited_at, 0) + 1) END
             WHERE id = ?1 AND duration_ms IS NULL",
            params![id, edits, image.width(), image.height(), chrono::Utc::now().timestamp_millis()],
        )?;
        if changed != 1 {
            return Err(tr!("編集する画像が見つかりません", "Couldn’t find the image to edit.").into());
        }
        pictures::link(&tx, id, edits)?;
        files::commit(tx, &self.dir, [
            (self.edited_path(id), output),
            (self.thumb_path(id), Change::Replace(&thumb)),
        ])
    }
}

/// 古い版で作られた履歴に、足りない列を加える。
fn migrate(conn: &Connection) -> Result<()> {
    let version: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    if version < 1 {
        conn.execute_batch(
            "BEGIN;
             ALTER TABLE shots ADD COLUMN edits TEXT;
             ALTER TABLE shots ADD COLUMN edited_at INTEGER;
             PRAGMA user_version = 1;
             COMMIT;",
        )?;
    }
    if version < 2 {
        conn.execute_batch(
            "BEGIN;
             ALTER TABLE shots ADD COLUMN duration_ms INTEGER;
             ALTER TABLE shots ADD COLUMN fps INTEGER;
             ALTER TABLE shots ADD COLUMN video_bytes INTEGER;
             PRAGMA user_version = 2;
             COMMIT;",
        )?;
    }
    if version < 3 {
        conn.execute_batch(
            "BEGIN;
             CREATE TABLE pictures (id INTEGER PRIMARY KEY AUTOINCREMENT);
             CREATE TABLE shot_pictures (
                 shot_id INTEGER NOT NULL REFERENCES shots(id) ON DELETE CASCADE,
                 picture_id INTEGER NOT NULL REFERENCES pictures(id),
                 PRIMARY KEY (shot_id, picture_id)
             ) WITHOUT ROWID;
             CREATE INDEX picture_users ON shot_pictures(picture_id);
             PRAGMA user_version = 3;
             COMMIT;",
        )?;
    }
    if version < 4 {
        conn.execute_batch(
            "BEGIN;
             ALTER TABLE shots ADD COLUMN audio INTEGER NOT NULL DEFAULT 0;
             PRAGMA user_version = 4;
             COMMIT;",
        )?;
    }
    Ok(())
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
        edited_at: row.get(7)?,
        video: match row.get(8)? {
            None => None,
            Some(duration_ms) => Some(Video {
                duration_ms,
                fps: row.get(9)?,
                bytes: row.get(10)?,
                audio: match row.get::<_, i64>(11)? {
                    0 => Audio::None,
                    1 => Audio::Microphone,
                    2 => Audio::System,
                    3 => Audio::Both,
                    n => return Err(rusqlite::Error::IntegralValueOutOfRange(11, n)),
                },
            }),
        },
    })
}

pub(crate) fn thumbnail(image: &RgbaImage) -> RgbaImage {
    let (w, h) = image.dimensions();
    let scale = f64::from(THUMB_MAX) / f64::from(w.max(h));
    if scale >= 1.0 {
        return image.clone();
    }
    let fit = |v: u32| ((f64::from(v) * scale).round() as u32).max(1);
    image::imageops::thumbnail(image, fit(w), fit(h))
}

/// 履歴には行ごとに適した圧縮方法を選び、ディスク使用量を抑える。
pub fn encode_png(image: &RgbaImage) -> Result<Vec<u8>> {
    encode_with_filter(image, FilterType::Adaptive)
}

/// 一時的な範囲選択では、圧縮と WebView での読み込みがともに軽い固定の差分を使う。
const FRAME_FILTER: FilterType = if cfg!(windows) { FilterType::Sub } else { FilterType::Up };

pub fn encode_frame(image: &RgbaImage) -> Result<Vec<u8>> {
    encode_with_filter(image, FRAME_FILTER)
}

pub(super) fn encode_with_filter(image: &RgbaImage, filter: FilterType) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    PngEncoder::new_with_quality(&mut out, CompressionType::Fast, filter).write_image(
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
    #[ignore = "4K の文字画像を使い、PNG 変換の時間と圧縮後のサイズを測定"]
    fn benchmark_png() -> Result<()> {
        use std::time::Instant;
        let tile = image::load_from_memory(include_bytes!("../../tests/fixtures/ocr.png"))?.into_rgba8();
        let screen = RgbaImage::from_fn(3840, 2160, |x, y| *tile.get_pixel(x % tile.width(), y % tile.height()));
        let mut times = [Vec::new(), Vec::new()];
        let mut sizes = [0; 2];
        for pass in 0..17 {
            for n in [pass % 2, 1 - pass % 2] {
                let start = Instant::now();
                let bytes = if n == 0 { encode_png(&screen)? } else { encode_frame(&screen)? };
                times[n].push(start.elapsed());
                if pass == 0 {
                    sizes[n] = bytes.len();
                    assert!(image::load_from_memory(&bytes)?.into_rgba8() == screen);
                }
            }
        }
        for results in &mut times {
            results.sort();
        }
        println!("4K PNG 中央値: Adaptive {:?} ({} B) / {FRAME_FILTER:?} {:?} ({} B)", times[0][8], sizes[0], times[1][8], sizes[1]);
        Ok(())
    }

    #[test]
    fn 前の版の録画は音声なしで開き新しい録画の音源だけを記録する() -> Result<()> {
        let (dir, s) = store();
        s.conn().execute_batch(
            "ALTER TABLE shots DROP COLUMN audio;
             INSERT INTO shots(name, created_at, width, height, duration_ms, fps, video_bytes)
             VALUES ('旧版', 100, 320, 180, 2000, 15, 222);
             PRAGMA user_version = 3;",
        )?;
        drop(s);
        let s = Store::open(dir.path())?;
        assert_eq!(s.get(1)?.video.unwrap().audio, Audio::None);
        let path = dir.path().join("test.mp4");
        std::fs::write(&path, b"test")?;
        let preview = RgbaImage::new(80, 64);
        for audio in [Audio::None, Audio::Microphone, Audio::System, Audio::Both] {
            let id = s.insert_movie(&path, &preview, (80, 64), ("録画", 1), 2000, (30, audio))?;
            assert_eq!(s.get(id)?.video.unwrap().audio, audio);
        }
        drop(s);
        assert_eq!(Store::open(dir.path())?.list()?.len(), 5);
        Ok(())
    }

    #[test]
    fn 録画は履歴とごみ箱に残り静止画の編集対象には入らない() {
        let (dir, s) = store();
        let preview = RgbaImage::new(320, 180);
        let image_id = s.insert(&preview, "a", 1).unwrap().id;
        let temp = s.recording_dir().unwrap();
        let path = temp.path().join("recording.mp4");
        std::fs::write(&path, b"mp4").unwrap();
        let id = s.insert_video(&path, &preview, (1280, 720), chrono::Local::now(), 1234, (30, Audio::Both)).unwrap();
        drop(temp);
        drop(s);
        let s = Store::open(dir.path()).unwrap();
        let shot = s.list().unwrap().remove(0);
        assert_eq!(shot.id, id);
        assert_eq!(shot.video, Some(Video { duration_ms: 1234, fps: 30, bytes: 3, audio: Audio::Both }));
        assert_eq!(std::fs::read(s.video_path(id)).unwrap(), b"mp4");
        assert_eq!(s.recent(id).unwrap(), [s.get(image_id).unwrap()]);
        assert!(s.output_path(id).is_err());
        assert!(s.save_edits(id, "{}", &encode_png(&preview).unwrap()).is_err());
        assert!(s.delete_forever(id).is_err());
        s.set_trashed(&[id], true).unwrap();
        s.delete_forever(id).unwrap();
        assert!(!s.video_path(id).exists() && !s.thumb_path(id).exists());
    }

    #[test]
    fn 保存した画像を新しい順に取り出せる() {
        let (_dir, s) = store();
        let img = RgbaImage::from_pixel(1040, 100, image::Rgba([1, 2, 3, 255]));
        let a = s.insert(&img, "a", 1).unwrap();
        let b = s.insert(&img, "b", 2).unwrap();
        assert_eq!(s.list().unwrap(), vec![b, a.clone()]);
        assert_eq!(image::open(s.original_path(a.id)).unwrap().to_rgba8(), img);
        assert_eq!(image::image_dimensions(s.thumb_path(a.id)).unwrap(), (520, 50));
    }

    #[test]
    fn 編集画面には最近の十二枚と編集中の画像だけを返す() {
        let (_dir, s) = store();
        let img = RgbaImage::new(4, 4);
        let first = s.insert(&img, "編集中", 1).unwrap();
        for n in 2..=15 {
            s.insert(&img, "新しい画像", n).unwrap();
        }
        s.set_trashed(&[14], true).unwrap();
        let recent = s.recent(first.id).unwrap();
        assert_eq!(recent.len(), 13);
        assert_eq!(recent[0].id, 15);
        assert_eq!(recent[12], first);
        assert!(recent.iter().all(|s| !s.trashed));
        assert_eq!(s.recent(15).unwrap().len(), 12);
    }

    #[test]
    fn 設定は開き直しても残る() {
        let (dir, s) = store();
        assert_eq!(s.setting("a").unwrap(), None);
        s.set_setting("a", "1").unwrap();
        s.set_setting("a", "2").unwrap();
        drop(s);
        assert_eq!(Store::open(dir.path()).unwrap().setting("a").unwrap().as_deref(), Some("2"));
    }

    #[test]
    fn 編集しても元の画像は残り元に戻せる() {
        let (_dir, s) = store();
        let original = RgbaImage::from_pixel(40, 30, image::Rgba([9, 9, 9, 255]));
        let id = s.insert(&original, "x", 1).unwrap().id;
        assert_eq!(s.edits(id).unwrap(), None);

        let edited = RgbaImage::from_pixel(20, 10, image::Rgba([200, 0, 0, 255]));
        s.save_edits(id, "{}", &encode_png(&edited).unwrap()).unwrap();
        let shot = s.get(id).unwrap();
        assert_eq!((shot.width, shot.height, shot.edited_at.is_some()), (20, 10, true));
        assert_eq!(s.edits(id).unwrap().as_deref(), Some("{}"));
        assert_eq!(image::open(s.output_path(id).unwrap()).unwrap().to_rgba8(), edited);
        assert_eq!(image::open(s.original_path(id)).unwrap().to_rgba8(), original);
        assert_eq!(image::image_dimensions(s.thumb_path(id)).unwrap(), (20, 10));

        s.clear_edits(id).unwrap();
        let shot = s.get(id).unwrap();
        assert_eq!((shot.width, shot.height, shot.edited_at), (40, 30, None));
        assert_eq!(s.output_path(id).unwrap(), s.original_path(id));
        assert!(!s.edited_path(id).exists());
    }

    #[test]
    fn 壊れた画像では編集を保存しない() {
        let (_dir, s) = store();
        let id = s.insert(&RgbaImage::new(4, 4), "x", 1).unwrap().id;
        assert!(s.save_edits(id, "{}", b"not a png").is_err());
        assert_eq!(s.get(id).unwrap().edited_at, None);
    }

    #[test]
    fn 画像の登録に失敗したら元画像も残さず既存ファイルは上書きしない() -> Result<()> {
        let (_dir, s) = store();
        let path = s.thumb_path(1);
        std::fs::write(&path, b"original")?;
        assert!(s.insert(&RgbaImage::new(5, 4), "x", 1).is_err());
        assert!(!s.original_path(1).exists());
        assert_eq!(std::fs::read(&path)?, b"original");
        assert!(s.list()?.is_empty());
        Ok(())
    }

    #[test]
    fn サムネイルの入れ替えと削除に失敗しても前の編集と元画像は残る() -> Result<()> {
        let (_dir, s) = store();
        let id = s.insert(&RgbaImage::new(20, 10), "x", 1)?.id;
        let old = encode_png(&RgbaImage::new(10, 5))?;
        s.save_edits(id, "old", &old)?;
        let before = s.get(id)?;
        std::fs::remove_file(s.thumb_path(id))?;
        std::fs::create_dir(s.thumb_path(id))?;
        assert!(s.save_edits(id, "new", &encode_png(&RgbaImage::new(8, 3))?).is_err());
        assert!(s.clear_edits(id).is_err());
        assert_eq!(s.get(id)?, before);
        assert_eq!(s.edits(id)?.as_deref(), Some("old"));
        assert_eq!(std::fs::read(s.output_path(id)?)?, old);
        s.set_trashed(&[id], true)?;
        assert!(s.delete_forever(id).is_err());
        assert!(s.get(id)?.trashed);
        assert!(s.original_path(id).exists());
        assert_eq!(std::fs::read(s.output_path(id)?)?, old);
        Ok(())
    }

    #[test]
    fn データベースの確定失敗時に出力とサムネイルを両方元に戻す() -> Result<()> {
        let (_dir, s) = store();
        let id = s.insert(&RgbaImage::new(4, 3), "x", 1)?.id;
        let red = encode_png(&RgbaImage::from_pixel(2, 2, image::Rgba([255, 0, 0, 255])))?;
        s.save_edits(id, "old", &red)?;
        let old_thumb = std::fs::read(s.thumb_path(id))?;
        let before = s.get(id)?;
        // 書き込み後、COMMIT の時点で初めて失敗するようにする。
        s.conn().execute_batch(
            "PRAGMA foreign_keys = ON;
             CREATE TABLE bad (n INTEGER REFERENCES shots(id) DEFERRABLE INITIALLY DEFERRED);
             CREATE TRIGGER fail AFTER UPDATE ON shots BEGIN INSERT INTO bad VALUES (-1); END;",
        )?;
        assert!(s.save_edits(id, "new", &encode_png(&RgbaImage::new(1, 1))?).is_err());
        assert!(s.clear_edits(id).is_err());
        assert_eq!(s.get(id)?, before);
        assert_eq!(s.edits(id)?.as_deref(), Some("old"));
        assert_eq!(std::fs::read(s.output_path(id)?)?, red);
        assert_eq!(std::fs::read(s.thumb_path(id))?, old_thumb);
        Ok(())
    }

    #[test]
    fn 編集機能がない版の履歴を引き継ぐ() {
        let dir = tempfile::tempdir().unwrap();
        Connection::open(dir.path().join("history.db"))
            .unwrap()
            .execute_batch(
                "CREATE TABLE shots (
                    id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT NOT NULL,
                    created_at INTEGER NOT NULL, width INTEGER NOT NULL, height INTEGER NOT NULL,
                    favorite INTEGER NOT NULL DEFAULT 0, deleted_at INTEGER);
                 INSERT INTO shots (name, created_at, width, height, favorite) VALUES ('旧', 5, 4, 3, 1);",
            )
            .unwrap();
        for _ in 0..2 {
            let shots = Store::open(dir.path()).unwrap().list().unwrap();
            assert_eq!((shots.len(), shots[0].name.as_str(), shots[0].favorite), (1, "旧", true));
            assert_eq!(shots[0].edited_at, None);
        }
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
        assert!(s.original_path(id).exists());

        s.set_trashed(&[id], true).unwrap();
        assert!(s.get(id).unwrap().trashed);
        s.delete_forever(id).unwrap();
        assert!(!s.original_path(id).exists() && !s.thumb_path(id).exists());
        assert!(s.list().unwrap().is_empty());
    }

    #[test]
    fn 名前とお気に入りは開き直しても残る() {
        let (dir, s) = store();
        let id = s.insert(&RgbaImage::new(4, 4), "x", 1).unwrap().id;
        s.rename(id, "  手順書 ").unwrap();
        s.set_favorite(&[id], true).unwrap();
        assert!(s.rename(id, "  ").is_err());
        drop(s);
        let shot = Store::open(dir.path()).unwrap().get(id).unwrap();
        assert_eq!((shot.name.as_str(), shot.favorite), ("手順書", true));
    }
}
