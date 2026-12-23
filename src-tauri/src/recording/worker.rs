//! 連続した区間ごとに画面取得を開始し、一時停止中には取得もエンコードも行わない。

use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::{Duration, Instant};

use image::RgbaImage;
use xcap::FrameBufferPool;

use super::{
    encoder::Encoder,
    stream::{Source, Spec},
    Control, Phase,
};
use crate::{
    store::{self, Store},
    Error, Result,
};

pub struct Saved {
    pub id: i64,
    /// 途中でディスプレイが切断された場合などは、それまでの映像を保存して知らせる。
    pub interruption: Option<Error>,
}

struct Movie {
    encoder: Encoder,
    elapsed: Duration,
    limit: Option<Duration>,
    preview: Option<RgbaImage>,
}

impl Movie {
    fn write(&mut self, image: &RgbaImage, end: Duration) -> Result<()> {
        self.encoder.write(image.as_raw(), end)?;
        self.encoder.sample_cursor();
        self.elapsed = end;
        Ok(())
    }
}

fn instruction(commands: &Receiver<Control>) -> Option<Control> {
    loop {
        match commands.try_recv() {
            Ok(control @ (Control::Stop | Control::Pause)) => return Some(control),
            Err(TryRecvError::Disconnected) => return Some(Control::Stop),
            Err(TryRecvError::Empty) => return None,
            _ => {}
        }
    }
}

/// 停止・一時停止までの 1 区間。時刻は最初のフレームから単調時計で測る。
fn segment(
    movie: &mut Movie,
    mut read: impl FnMut() -> Result<Option<RgbaImage>>,
    pool: &FrameBufferPool,
    commands: &Receiver<Control>,
    notify: &mut impl FnMut(Phase, u64),
) -> Result<Control> {
    let mut current = loop {
        if let Some(control) = instruction(commands) {
            return Ok(control);
        }
        if let Some(image) = read()? {
            break image;
        }
    };
    let start = Instant::now();
    movie.encoder.sample_cursor();
    let base = movie.elapsed;
    let mut seconds = base.as_secs();
    notify(Phase::Recording, seconds);
    if movie.preview.is_none() {
        movie.preview = Some(store::thumbnail(&current));
    }
    loop {
        let next = read();
        let end = (base + start.elapsed()).max(movie.elapsed + Duration::from_millis(1));
        // 保存する動画の長さで判定する。カウントダウンや一時停止、再開の準備は含めない。
        if let Some(limit) = movie.limit.filter(|&limit| end >= limit) {
            movie.write(&current, limit)?;
            return Ok(Control::Stop);
        }
        if let Some(control) = instruction(commands) {
            movie.write(&current, end)?;
            return Ok(control);
        }
        if end.as_secs() != seconds {
            seconds = end.as_secs();
            notify(Phase::Recording, seconds);
        }
        match next {
            Ok(Some(image)) => {
                movie.write(&current, end)?;
                pool.recycle(current.into_raw());
                current = image;
            }
            Ok(None) => {
                // 画面が静止しているときは、シークのために 1 秒ごとに 1 枚だけ送る。
                let since = end.saturating_sub(movie.elapsed);
                if since >= Duration::from_secs(1) || movie.encoder.cursor_moved(since) {
                    movie.write(&current, end)?;
                }
            }
            Err(e) => {
                movie.write(&current, end)?;
                return Err(e);
            }
        }
    }
}

pub fn record(
    spec: Spec,
    store: &Store,
    commands: &Receiver<Control>,
    mut notify: impl FnMut(Phase, u64),
) -> Result<Option<Saved>> {
    notify(Phase::Starting, 0);
    let dir = store.recording_dir()?;
    let path = dir.path().join("recording.mp4");
    let created = chrono::Local::now();
    let mut movie = Movie {
        encoder: Encoder::open(&path, spec.size.0, spec.size.1, spec.fps)?,
        elapsed: Duration::ZERO,
        limit: spec.limit,
        preview: None,
    };
    let mut interruption = None;
    #[cfg(windows)]
    if spec.cursor {
        movie.encoder.enable_cursor(spec);
    }
    'record: loop {
        if instruction(commands) == Some(Control::Stop) {
            break;
        }
        let pool = FrameBufferPool::new(2);
        let result = Source::open(spec, pool.clone())
            .and_then(|mut source| segment(&mut movie, || source.next_frame(), &pool, commands, &mut notify));
        drop(pool);
        match result {
            Ok(Control::Pause) => {
                notify(Phase::Paused, movie.elapsed.as_secs());
                loop {
                    match commands.recv() {
                        Ok(Control::Resume) => break,
                        Ok(Control::Stop) | Err(_) => break 'record,
                        _ => {}
                    }
                }
                notify(Phase::Starting, movie.elapsed.as_secs());
            }
            Ok(_) => break,
            Err(e) if movie.elapsed.is_zero() => return Err(e),
            Err(e) => {
                interruption = Some(e);
                break;
            }
        }
    }
    let Some(preview) = movie.preview else {
        return Ok(None);
    };
    notify(Phase::Saving, movie.elapsed.as_secs());
    movie.encoder.finish()?;
    let duration = i64::try_from(movie.elapsed.as_millis())?;
    let id = store
        .insert_video(&path, &preview, spec.size, created, duration, spec.fps)
        .map_err(|e| {
            // 変換は完了したので、DB への登録に失敗しても動画を捨てない。
            let _ = dir.keep();
            format!(
                "録画を履歴に追加できませんでした。動画は次の場所にあります。\n{}\n{e}",
                path.display()
            )
        })?;
    Ok(Some(Saved { id, interruption }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    #[test]
    fn 最初の映像を待つ間も停止できる() {
        let (tx, rx) = mpsc::channel();
        tx.send(Control::Ready).unwrap();
        assert_eq!(instruction(&rx), None);
        tx.send(Control::Stop).unwrap();
        assert_eq!(instruction(&rx), Some(Control::Stop));
        drop(tx);
        assert_eq!(instruction(&rx), Some(Control::Stop));
    }

    #[test]
    #[ignore = "OS の H.264 エンコーダを使う結合テスト"]
    fn 一時停止の時間を除き静止区間と切断前の映像を残す() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("pause.mp4");
        let mut movie = Movie {
            encoder: Encoder::open(&path, 320, 180, 15)?,
            elapsed: Duration::ZERO,
            limit: None,
            preview: None,
        };
        let (tx, rx) = mpsc::channel();
        let pool = FrameBufferPool::new(1);
        let mut times = Vec::new();
        for i in 0..2 {
            let mut first = true;
            let read = || {
                if std::mem::take(&mut first) {
                    return Ok(Some(RgbaImage::from_pixel(
                        320,
                        180,
                        image::Rgba([0, 90, 180, 255]),
                    )));
                }
                std::thread::sleep(Duration::from_millis(80));
                if i == 0 {
                    tx.send(Control::Pause)?;
                    Ok(None)
                } else {
                    Err("切断".into())
                }
            };
            let result = segment(&mut movie, read, &pool, &rx, &mut |phase, _| {
                assert_eq!(phase, Phase::Recording)
            });
            if i == 0 {
                assert_eq!(result?, Control::Pause);
                std::thread::sleep(Duration::from_millis(300));
            } else {
                assert!(result.is_err());
            }
            times.push(movie.elapsed);
        }
        assert!(times[0] >= Duration::from_millis(80));
        assert!((Duration::from_millis(80)..Duration::from_millis(300)).contains(&(times[1] - times[0])));
        movie.encoder.finish()?;
        assert!(path.metadata()?.len() > 100);
        Ok(())
    }

    #[test]
    #[ignore = "テスト用の色見本ウィンドウが必要。通常のテストでは画面を取得しない"]
    fn screen_fixture() -> Result<()> {
        use crate::capture::{Display, Region};
        let pid: u32 = std::env::var("PASHARU_TEST_PATTERN_PID")?.parse()?;
        let pattern = xcap::Window::all()?
            .into_iter()
            .find(|w| {
                w.pid().ok() == Some(pid) && w.title().as_deref().ok() == Some("Pasharu Recording Fixture")
            })
            .ok_or("テスト用のウィンドウが見つかりません")?;
        let monitor = pattern.current_monitor()?;
        let display = Display {
            id: monitor.id()?,
            x: monitor.x()?,
            y: monitor.y()?,
            width: monitor.width()?,
            height: monitor.height()?,
        };
        let (w, h) = (pattern.width()?, pattern.height()?);
        assert!(w >= 440 && h >= 260 && !pattern.is_minimized()?);
        let region = Region {
            x: (pattern.x()? - display.x + (w as i32 - 400) / 2) as f64 / display.width as f64,
            y: (pattern.y()? - display.y + (h as i32 - 220) / 2) as f64 / display.height as f64,
            width: 400.0 / f64::from(display.width),
            height: 220.0 / f64::from(display.height),
        };
        let spec = Spec::new(
            display,
            region,
            crate::recording::Options {
                cursor: false,
                limit_seconds: Some(2),
                ..Default::default()
            },
        )?;
        assert_eq!(spec.size, (400, 220));
        // ロック画面などで色見本が見えていないときは、録画を開始しない。
        let a = spec.area;
        let check = monitor.capture_region(a.x, a.y, a.width, a.height)?;
        let top = check.get_pixel(10, 10);
        let bottom = check.get_pixel(10, check.height() - 10);
        if top[0] < 150 || top[2] > 90 || bottom[0] > 90 || bottom[2] < 140 {
            return Err("テスト用の色見本を表示できません".into());
        }
        drop(check);
        let dir = tempfile::tempdir()?;
        let store = Store::open(dir.path())?;
        let (tx, rx) = mpsc::channel();
        let mut paused = false;
        let started = Instant::now();
        let result = record(spec, &store, &rx, |phase, seconds| {
            println!("{phase:?}: {seconds} at {:?}", started.elapsed());
            match phase {
                Phase::Recording if !paused && seconds >= 1 => tx.send(Control::Pause).unwrap(),
                Phase::Paused => {
                    paused = true;
                    std::thread::sleep(Duration::from_millis(450));
                    tx.send(Control::Resume).unwrap();
                }
                Phase::Recording if seconds >= 3 => tx.send(Control::Stop).unwrap(),
                _ => {}
            }
        })?
        .ok_or("録画結果がありません")?;
        if let Some(error) = result.interruption {
            return Err(error);
        }
        let shot = store.get(result.id)?;
        let video = shot.video.unwrap();
        assert!(paused && started.elapsed() >= Duration::from_millis(2450));
        assert_eq!(video.duration_ms, 2000);
        assert_eq!((shot.width, shot.height), spec.size);
        let preview = image::open(store.thumb_path(shot.id))?.into_rgb8();
        let top = preview.get_pixel(10, 10);
        let bottom = preview.get_pixel(10, 210);
        assert!(
            top[0] > 150 && top[2] < 90 && bottom[0] < 90 && bottom[2] > 140,
            "色見本が一致しません（上 {top:?}、下 {bottom:?}）"
        );
        if let Some(dest) = std::env::var_os("PASHARU_TEST_PATTERN_VIDEO") {
            let mut file = std::fs::File::create_new(dest)?;
            std::io::copy(&mut std::fs::File::open(store.video_path(shot.id))?, &mut file)?;
        }
        println!("{video:?}");
        Ok(())
    }
}
