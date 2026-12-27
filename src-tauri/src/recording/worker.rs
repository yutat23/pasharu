//! 連続した区間ごとに画面取得を開始し、一時停止中には取得もエンコードも行わない。

use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::{Duration, Instant};

use image::RgbaImage;
use xcap::FrameBufferPool;

use super::{
    audio,
    encoder::Encoder,
    highlight::Ring,
    stream::{Source, Spec},
    Audio, Command, Control, Phase,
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
    ring: Option<Ring>,
    elapsed: Duration,
    limit: Option<Duration>,
    preview: Option<RgbaImage>,
}

impl Movie {
    fn sample_cursor(&mut self) {
        self.encoder.sample_cursor();
        if let Some(ring) = &mut self.ring {
            ring.sample(&self.encoder);
        }
    }

    fn write(&mut self, image: &mut RgbaImage, end: Duration) -> Result<()> {
        if let Some(ring) = &mut self.ring {
            ring.apply(image, |pixels| self.encoder.write(pixels, end))?;
        } else {
            self.encoder.write(image.as_raw(), end)?;
        }
        self.sample_cursor();
        self.elapsed = end;
        Ok(())
    }
}

fn instruction(commands: &Receiver<Command>) -> Option<Command> {
    loop {
        match commands.try_recv() {
            Ok(command @ Command(Control::Stop | Control::Pause, _)) => return Some(command),
            Err(TryRecvError::Disconnected) => return Some(Control::Stop.now()),
            Err(TryRecvError::Empty) => return None,
            _ => {}
        }
    }
}

/// 停止・一時停止までの 1 区間。時刻は最初のフレームから単調時計で測る。
fn segment(
    movie: &mut Movie,
    mut read: impl FnMut() -> Result<Option<RgbaImage>>,
    mut sound: Option<audio::Session<'_>>,
    pool: &FrameBufferPool,
    commands: &Receiver<Command>,
    notify: &mut impl FnMut(Phase, u64),
) -> Result<Control> {
    let mut current = loop {
        if let Some(Command(control, _)) = instruction(commands) {
            return Ok(control);
        }
        if let Some(image) = read()? {
            if let Some(Command(control, _)) = instruction(commands) {
                return Ok(control);
            }
            break image;
        }
    };
    let start = Instant::now();
    let base = movie.elapsed;
    if let Some(audio) = &mut sound {
        audio.begin(base);
    }
    movie.sample_cursor();
    let mut seconds = base.as_secs();
    notify(Phase::Recording, seconds);
    if movie.preview.is_none() {
        movie.preview = Some(store::thumbnail(&current));
    }
    loop {
        let next = read();
        let pending = instruction(commands);
        let now = pending.map_or_else(Instant::now, |command| command.1);
        let mut end =
            (base + now.saturating_duration_since(start)).max(movie.elapsed + Duration::from_millis(1));
        // 保存する動画の長さで判定する。カウントダウンや一時停止、再開の準備は含めない。
        let control = if let Some(limit) = movie.limit.filter(|&limit| end >= limit) {
            end = limit;
            Some(Control::Stop)
        } else {
            pending.map(|command| command.0)
        };
        let mut audio_result = sound.as_mut().map_or(Ok(()), audio::Session::receive);
        let last = control.is_some() || next.is_err() || audio_result.is_err();
        // 画面が静止していても音声は毎回取り込む。映像はシーク用に最低 1 秒に 1 枚送る。
        let since = end.saturating_sub(movie.elapsed);
        if last
            || matches!(&next, Ok(Some(_)))
            || since >= Duration::from_secs(1)
            || movie.encoder.cursor_moved(since)
        {
            movie.write(&mut current, end)?;
        }
        if let Some(audio) = &mut sound {
            if last && audio_result.is_ok() {
                audio_result = audio.drain_until(movie.elapsed);
            }
            audio.write(&mut movie.encoder, movie.elapsed, last)?;
        }
        audio_result?;
        if let Some(control) = control {
            return Ok(control);
        }
        if end.as_secs() != seconds {
            seconds = end.as_secs();
            notify(Phase::Recording, seconds);
        }
        if let Some(image) = next? {
            pool.recycle(current.into_raw());
            current = image;
        }
    }
}

pub fn record(
    spec: Spec,
    store: &Store,
    commands: &Receiver<Command>,
    mut notify: impl FnMut(Phase, u64),
    mut levels: impl FnMut([u8; 2]),
) -> Result<Option<Saved>> {
    notify(Phase::Starting, 0);
    if instruction(commands).is_some() {
        return Ok(None);
    }
    #[cfg(target_os = "macos")]
    if !audio::authorize(spec.audio, commands)? {
        return Ok(None);
    }
    let dir = store.recording_dir()?;
    let path = dir.path().join("recording.mp4");
    let created = chrono::Local::now();
    let mut movie = Movie {
        encoder: Encoder::open_tracks(
            &path,
            spec.size.0,
            spec.size.1,
            spec.fps,
            spec.audio != Audio::None,
        )?,
        ring: spec.highlight.then(|| Ring::new(spec)),
        elapsed: Duration::ZERO,
        limit: spec.limit,
        preview: None,
    };
    let mut interruption = None;
    #[cfg(windows)]
    if spec.cursor && spec.window.is_none() {
        movie.encoder.enable_cursor(spec);
    }
    'record: loop {
        if instruction(commands).is_some() {
            break;
        }
        let pool = spec.output_pool();
        let result = audio::Session::open(spec.audio, spec.display.id, &mut levels).and_then(|sound| {
            if instruction(commands).is_some() {
                return Ok(Control::Stop);
            }
            let mut source = Source::open(spec, pool.clone())?;
            segment(
                &mut movie,
                || source.next_frame(),
                sound,
                &pool,
                commands,
                &mut notify,
            )
        });
        drop(pool);
        match result {
            Ok(Control::Pause) => {
                notify(Phase::Paused, movie.elapsed.as_secs());
                loop {
                    match commands.recv() {
                        Ok(Command(Control::Resume, _)) => break,
                        Ok(Command(Control::Stop, _)) | Err(_) => break 'record,
                        _ => {}
                    }
                }
                // 1 秒未満で一時停止しても、すでに撮った映像がある。停止時は保存する。
                notify(Phase::Resuming, movie.elapsed.as_secs());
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
        .insert_video(
            &path,
            &preview,
            spec.size,
            created,
            duration,
            (spec.fps, spec.audio),
        )
        .map_err(|e| {
            // 変換は完了したので、DB への登録に失敗しても動画を捨てない。
            let _ = dir.keep();
            tr_format!(
                "録画を履歴に追加できませんでした。動画は次の場所にあります。\n{}\n{e}",
                "Couldn’t add the recording to History. The video is at\n{}\n{e}",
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
        tx.send(Control::Ready.now()).unwrap();
        assert_eq!(instruction(&rx), None);
        let stop = Control::Stop.now();
        tx.send(stop).unwrap();
        assert_eq!(instruction(&rx), Some(stop));
        drop(tx);
        assert!(matches!(instruction(&rx), Some(Command(Control::Stop, _))));
    }

    #[test]
    #[ignore = "OS の H.264 エンコーダを使う結合テスト"]
    fn 一時停止の時間を除き静止区間と切断前の映像を残す() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("pause.mp4");
        let mut movie = Movie {
            encoder: Encoder::open(&path, 320, 180, 15)?,
            ring: None,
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
                    tx.send(Control::Pause.now())?;
                    Ok(None)
                } else {
                    Err("切断".into())
                }
            };
            let result = segment(&mut movie, read, None, &pool, &rx, &mut |phase, _| {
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
    #[ignore = "OS の AAC で停止操作の前後に遅れて届いた音声を検証する"]
    fn 操作の直前までの音を残し画面の取得待ちに入った音を除く() -> Result<()> {
        use crate::recording::reader::AudioReader;
        use std::{cell::Cell, rc::Rc};

        struct LatePacket(Rc<Cell<Option<i64>>>, bool);
        impl audio::Input for LatePacket {
            fn next(&mut self, pcm: &mut [[i16; 2]]) -> Result<Option<(i64, usize)>> {
                let Some(stop) = self.0.get() else { return Ok(None) };
                // 停止の処理を始めた時点では未着で、最終フレームを圧縮してから届く。
                if !std::mem::replace(&mut self.1, true) {
                    return Ok(None);
                }
                self.0.set(None);
                pcm[..4800].fill([0; 2]);
                pcm[960] = [30_000, 0]; // 30 ms 前
                pcm[3840] = [0, 30_000]; // 30 ms 後
                Ok(Some((stop - 2400, 4800)))
            }
        }

        let dir = tempfile::tempdir()?;
        let path = dir.path().join("stop.mp4");
        let mut movie = Movie {
            encoder: Encoder::open_tracks(&path, 320, 180, 15, true)?,
            ring: None,
            elapsed: Duration::ZERO,
            limit: None,
            preview: None,
        };
        let (tx, rx) = mpsc::channel();
        let stop = Rc::new(Cell::new(None));
        let mut ignore = |_| {};
        let packet = Box::new(LatePacket(stop.clone(), false));
        let session = audio::Session::new([Some(packet), None], &mut ignore);
        let mut first = true;
        let mut requested = None;
        let read = || {
            if std::mem::take(&mut first) {
                return Ok(Some(RgbaImage::new(320, 180)));
            }
            std::thread::sleep(Duration::from_millis(100));
            let action = Control::Stop.now();
            stop.set(Some(audio::clock()));
            requested = Some(action.1);
            tx.send(action)?;
            std::thread::sleep(Duration::from_millis(70));
            Ok(None)
        };
        let before = Instant::now();
        let result = segment(
            &mut movie,
            read,
            Some(session),
            &FrameBufferPool::new(0),
            &rx,
            &mut |_, _| {},
        )?;
        assert_eq!(result, Control::Stop);
        assert!(movie.elapsed <= requested.unwrap().duration_since(before));
        movie.encoder.finish()?;
        let mut reader = AudioReader::open(&path, 0)?;
        let end = audio::frames(movie.elapsed);
        let mut tail = vec![[0; 2]; 2880];
        reader.read(end - 2880, &mut tail)?;
        assert!(tail[1200..1680].iter().any(|v| v[0].unsigned_abs() > 1_000));
        assert!(tail.iter().all(|v| v[1].unsigned_abs() < 500));
        Ok(())
    }

    #[test]
    #[ignore = "移動するテスト用のウィンドウだけを録画する"]
    fn window_screen_fixture() -> Result<()> {
        if !crate::platform::can_capture() {
            return Err("実行元の画面収録が許可されていません".into());
        }
        let (target, display, _) = crate::capture::fixture("Pasharu Window Fixture")?;
        let spec = Spec::window(
            display,
            target,
            crate::recording::Options {
                cursor: false,
                limit_seconds: Some(2),
                ..Default::default()
            },
        )?;
        let dir = tempfile::tempdir()?;
        let store = Store::open(dir.path())?;
        let (tx, rx) = mpsc::channel();
        let mut paused = false;
        let mut moved = false;
        let saved = record(
            spec,
            &store,
            &rx,
            |phase, seconds| {
                if phase == Phase::Recording && seconds == 1 && !paused {
                    let (now, _, _) = crate::capture::fixture("Pasharu Window Fixture").unwrap();
                    assert_eq!(now.identity(), target.identity());
                    moved = now != target;
                    tx.send(Control::Pause.now()).unwrap();
                } else if phase == Phase::Paused {
                    paused = true;
                    std::thread::sleep(Duration::from_millis(200));
                    tx.send(Control::Resume.now()).unwrap();
                }
            },
            |_| unreachable!(),
        )?
        .ok_or("録画結果がありません")?;
        if let Some(error) = saved.interruption {
            return Err(error);
        }
        assert!(paused && moved);
        let shot = store.get(saved.id)?;
        assert_eq!(shot.video.unwrap().duration_ms, 2000);
        assert_eq!((shot.width, shot.height), spec.size);
        let (w, h) = spec.size;
        let mut image = RgbaImage::new(w, h);
        let mut reader =
            super::super::reader::Reader::open(&store.video_path(saved.id), spec.size, Duration::ZERO)?;
        let mut count = 0;
        let mut positions = std::collections::BTreeSet::new();
        while reader.next(&mut image)?.is_some() {
            // 手前の別ウィンドウは紫。後ろの色見本だけが録画されていることを確認する。
            let top = image.get_pixel(50, 50);
            let bottom = image.get_pixel(50, h - 50);
            assert!(
                top[0] > 150 && top[2] < 100 && bottom[0] < 100 && bottom[2] > 135,
                "対象外の色 {count}: {top:?} {bottom:?}"
            );
            if let Some(x) = (0..w).find(|x| image.get_pixel(*x, h / 2)[1] > 140) {
                positions.insert(x);
            }
            count += 1;
        }
        println!(
            "ウィンドウ録画 {w}×{h}: {count} フレーム、移動位置 {} 通り",
            positions.len()
        );
        assert!(positions.len() >= 4);
        #[cfg(windows)]
        check_resize_and_minimize(spec, &store)?;
        Ok(())
    }

    #[cfg(windows)]
    fn check_resize_and_minimize(mut spec: Spec, store: &Store) -> Result<()> {
        use windows::Win32::{
            Foundation::{HWND, LPARAM, WPARAM},
            UI::WindowsAndMessaging::{PostMessageW, WM_APP},
        };
        let target = spec.window.unwrap();
        spec.limit = Some(Duration::from_secs(4));
        let (_tx, rx) = mpsc::channel();
        let saved = record(
            spec,
            store,
            &rx,
            |phase, seconds| {
                if phase != Phase::Recording || seconds > 1 {
                    return;
                }
                let (now, _, _) = crate::capture::fixture("Pasharu Window Fixture").unwrap();
                assert_eq!(now.identity(), target.identity());
                let hwnd = HWND(now.identity().0 as usize as _);
                unsafe {
                    PostMessageW(Some(hwnd), WM_APP + 42, WPARAM(seconds as usize), LPARAM(0)).unwrap();
                }
            },
            |_| unreachable!(),
        )?
        .ok_or("最小化する前の映像が保存されていません")?;
        let shot = store.get(saved.id)?;
        let duration = shot.video.unwrap().duration_ms;
        assert!(
            saved.interruption.is_some() && (1000..4000).contains(&duration),
            "最小化時の中断に失敗 {duration} ms, {:?}",
            saved.interruption
        );
        let (w, h) = spec.size;
        assert_eq!((shot.width, shot.height), (w, h));
        let mut image = RgbaImage::new(w, h);
        let mut reader =
            super::super::reader::Reader::open(&store.video_path(saved.id), spec.size, Duration::ZERO)?;
        let mut resized = 0;
        while reader.next(&mut image)?.is_some() {
            // 正方形への変更後は左右に余白ができ、色見本の上下は欠けない。
            let black = |x| image.get_pixel(x, 45).0[..3].iter().all(|v| *v < 40);
            if black(35) && black(w - 35) {
                assert!(image.get_pixel(w / 2, 45)[0] > 150);
                assert!(image.get_pixel(w / 2, h - 45)[2] > 135);
                resized += 1;
            }
        }
        assert!(resized > 0);
        println!("リサイズ後の余白と映像 {resized} 枚、最小化による中断と {duration} ms 分の保存を確認");
        Ok(())
    }

    #[test]
    #[ignore = "テスト用の色見本ウィンドウが必要。通常のテストでは画面を取得しない"]
    fn screen_fixture() -> Result<()> {
        let (_, display, region) = crate::capture::fixture("Pasharu Recording Fixture")?;
        let monitor = display.monitor()?;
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
        let result = record(
            spec,
            &store,
            &rx,
            |phase, seconds| {
                println!("{phase:?}: {seconds} at {:?}", started.elapsed());
                match phase {
                    Phase::Recording if !paused && seconds >= 1 => tx.send(Control::Pause.now()).unwrap(),
                    Phase::Paused => {
                        paused = true;
                        std::thread::sleep(Duration::from_millis(450));
                        tx.send(Control::Resume.now()).unwrap();
                    }
                    Phase::Recording if seconds >= 3 => tx.send(Control::Stop.now()).unwrap(),
                    _ => {}
                }
            },
            |_| unreachable!(),
        )?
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
        super::super::clip::check_pattern(&store, shot.id)?;
        if let Some(dest) = std::env::var_os("PASHARU_TEST_PATTERN_VIDEO") {
            let mut file = std::fs::File::create_new(dest)?;
            std::io::copy(&mut std::fs::File::open(store.video_path(shot.id))?, &mut file)?;
        }
        println!("{video:?}");
        Ok(())
    }
}
