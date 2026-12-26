//! SQLite の更新と組み合わせて、画像とサムネイルをまとめて入れ替える。
//! 容量不足、ほかのアプリによるロック、DB の確定失敗時には直前の組に戻す。

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use rusqlite::Transaction;

use crate::Result;

pub(super) enum Change<'a> {
    New(&'a [u8]),
    Replace(&'a [u8]),
    Link(&'a Path),
    Remove,
}

/// 履歴のロックを保持したまま、同じボリューム上で差し替える。
pub(super) fn commit<const N: usize>(
    tx: Transaction<'_>,
    dir: &Path,
    changes: [(PathBuf, Change<'_>); N],
) -> Result<()> {
    let temp = tempfile::Builder::new().prefix("saving-").tempdir_in(dir)?;
    let mut undo = Vec::with_capacity(N);
    let result = (|| -> Result<()> {
        for (i, (path, change)) in changes.into_iter().enumerate() {
            let old = temp.path().join(format!("old-{i}"));
            let backup = match change {
                Change::New(bytes) => {
                    let mut staged = tempfile::NamedTempFile::new_in(temp.path())?;
                    staged.write_all(bytes)?;
                    // 未登録の同名ファイルを上書きしない。
                    staged.persist_noclobber(&path).map_err(|e| e.error)?;
                    None
                }
                Change::Link(source) => {
                    fs::hard_link(source, &path)?;
                    None
                }
                Change::Replace(bytes) => {
                    let staged = temp.path().join("next");
                    fs::write(&staged, bytes)?;
                    // 置換前の内容をディスク上で複製せず、リンクだけ残しておく。
                    let exists = path.try_exists()?;
                    if exists {
                        fs::hard_link(&path, &old).or_else(|_| fs::copy(&path, &old).map(|_| ()))?;
                    }
                    fs::rename(staged, &path)?;
                    exists.then_some(old)
                }
                Change::Remove => {
                    if !path.try_exists()? {
                        continue;
                    }
                    if !path.is_file() {
                        return Err(tr_format!(
                            "ファイルを削除できません: {}",
                            "Couldn’t delete {}.",
                            path.display()
                        )
                        .into());
                    }
                    fs::rename(&path, &old)?;
                    Some(old)
                }
            };
            undo.push((path, backup));
        }
        tx.commit()?;
        Ok(())
    })();
    if let Err(error) = result {
        let mut failed = false;
        for (path, backup) in undo.into_iter().rev() {
            let restored = match backup {
                Some(old) => fs::rename(old, path),
                None => fs::remove_file(path),
            };
            failed |= restored.is_err();
        }
        if failed {
            let recovery = temp.keep();
            return Err(tr_format!(
                "保存を元に戻せませんでした。退避先 {}（{error}）",
                "Couldn’t undo the save. Backup at {} ({error}).",
                recovery.display()
            )
            .into());
        }
        return Err(error);
    }
    Ok(())
}
