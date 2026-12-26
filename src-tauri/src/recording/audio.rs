//! 映像と同じ単調時計に音声を合わせる。保存する PCM は 48 kHz・16 ビット・ステレオ。
//! 入力機器と未処理のデータは録画の 1 区間だけが所有し、一時停止時に手放す。

use std::{
    collections::VecDeque,
    ffi::c_void,
    ptr::NonNull,
    time::{Duration, Instant},
};

use super::{encoder::Encoder, Audio};
use crate::{Error, Result};

#[cfg(all(windows, feature = "webview-test"))]
mod fixture;

type Frame = [i16; 2];
pub const RATE: i64 = 48_000;

pub fn frames(time: Duration) -> i64 {
    (time.as_nanos() * RATE as u128 / 1_000_000_000) as i64
}

extern "C" {
    #[cfg(target_os = "macos")]
    fn pasharu_mic_permission(request: i32) -> i32;
    fn pasharu_input_clock() -> i64;
    fn pasharu_input_open(source: i32, display: u32, out: *mut *mut c_void) -> i32;
    fn pasharu_input_next(
        handle: *mut c_void,
        pcm: *mut i16,
        capacity: u32,
        position: *mut i64,
        count: *mut u32,
    ) -> i32;
    fn pasharu_input_close(handle: *mut c_void);
}

fn failure(source: Audio, code: i32) -> Error {
    if source == Audio::Microphone {
        #[cfg(target_os = "macos")]
        match code {
            -101 => return tr!("マイクを使うには pasharu.app から起動してください", "Launch pasharu.app to use the microphone.").into(),
            -102 => return tr!(
                "マイクへのアクセスが許可されていません。システム設定の「プライバシーとセキュリティ」→「マイク」で pasharu を許可してください",
                "Microphone access is off. Allow pasharu in System Settings → Privacy & Security → Microphone.",
            ).into(),
            _ => {}
        }
        #[cfg(windows)]
        if code == 0x80070005u32 as i32 {
            return tr!(
                "Windows の設定でマイクへのアクセスと、デスクトップアプリのマイク使用を許可してください",
                "Allow microphone access and desktop app access in Windows Settings.",
            )
                .into();
        }
        tr_format!(
            "マイクを使用できません。既定の入力機器とマイクの許可を確認してください（{code:#010X}）",
            "Microphone unavailable. Check the default input device and microphone permissions ({code:#010X}).",
        )
            .into()
    } else {
        #[cfg(target_os = "macos")]
        let hint = tr!(
            "「システム設定」で画面収録とシステムオーディオの許可を確認してください",
            "Check Screen & System Audio Recording in System Settings.",
        );
        #[cfg(windows)]
        let hint = tr!(
            "Windows の既定の出力機器と、ほかのアプリによる排他使用を確認してください",
            "Check the default output device and whether another app has exclusive access in Windows.",
        );
        tr_format!(
            "PCの音を取得できません。{hint}（{code:#010X}）",
            "Couldn’t capture system audio. {hint} ({code:#010X})"
        )
        .into()
    }
}

pub(super) fn clock() -> i64 {
    unsafe { pasharu_input_clock() }
}

#[cfg(target_os = "macos")]
pub fn authorize(mode: Audio, commands: &std::sync::mpsc::Receiver<super::Command>) -> Result<bool> {
    use super::{Command, Control};
    use std::sync::mpsc::RecvTimeoutError;
    if !matches!(mode, Audio::Microphone | Audio::Both) {
        return Ok(true);
    }
    // OS の初回ダイアログを待っている間も、パネルの中止やアプリ終了に応答する。
    let mut request = 1;
    loop {
        match unsafe { pasharu_mic_permission(request) } {
            0 => return Ok(true),
            1 => request = 0,
            code => return Err(failure(Audio::Microphone, code)),
        }
        match commands.recv_timeout(Duration::from_millis(100)) {
            Ok(Command(Control::Stop, _)) | Err(RecvTimeoutError::Disconnected) => return Ok(false),
            _ => {}
        }
    }
}

struct Device {
    source: Audio,
    handle: NonNull<c_void>,
}

impl Device {
    fn open(source: Audio, display: u32) -> Result<Self> {
        let mut raw = std::ptr::null_mut();
        // 成功時にだけ所有権を受け取り、同じ録画スレッドで読み出しと解放を行う。
        let code = unsafe { pasharu_input_open(source as i32, display, &mut raw) };
        if code != 0 {
            return Err(failure(source, code));
        }
        Ok(Self {
            source,
            handle: NonNull::new(raw).ok_or(tr!(
                "音声入力を開始できませんでした",
                "Couldn’t start audio input."
            ))?,
        })
    }
}

pub(super) trait Input {
    fn next(&mut self, pcm: &mut [Frame]) -> Result<Option<(i64, usize)>>;
}

impl Input for Device {
    fn next(&mut self, pcm: &mut [Frame]) -> Result<Option<(i64, usize)>> {
        let mut position = 0;
        let mut count = 0;
        // 両 OS でコピー前に容量を照合する。バッファは呼び出し後に保持されない。
        let code = unsafe {
            pasharu_input_next(
                self.handle.as_ptr(),
                pcm.as_mut_ptr().cast(),
                pcm.len() as u32,
                &mut position,
                &mut count,
            )
        };
        match code {
            0 if count > 0 && count as usize <= pcm.len() => Ok(Some((position, count as usize))),
            1 => Ok(None),
            _ => Err(failure(self.source, code)),
        }
    }
}

impl Drop for Device {
    fn drop(&mut self) {
        unsafe { pasharu_input_close(self.handle.as_ptr()) };
    }
}

/// 先頭は常に書き出し済みの直後。機器ごとに無音区間や届く時刻が違っても混ぜる位置を保つ。
#[derive(Default)]
struct Track {
    data: VecDeque<Frame>,
    peak: u16,
}

impl Track {
    fn push(&mut self, cursor: i64, mut start: i64, data: &[Frame]) -> Result<()> {
        let tail = cursor + self.data.len() as i64;
        // パケットごとの小さな時刻の揺れはつなぐ。ずれが積み重なれば実時刻に戻す。
        if !self.data.is_empty() && start.abs_diff(tail) <= 96 {
            start = tail;
        }
        let skip = tail.saturating_sub(start).max(0) as usize;
        if skip >= data.len() {
            return Ok(());
        }
        if start.saturating_sub(cursor) + data.len() as i64 > RATE * 2 {
            return Err(tr!(
                "音声の処理が追いつきません。録画サイズかフレームレートを下げてください",
                "Audio processing fell behind. Reduce the recording resolution or frame rate.",
            )
            .into());
        }
        if start > tail {
            // PC の音は何も再生していない間、パケット自体が届かないことがある。
            self.data.resize((start - cursor) as usize, [0; 2]);
        }
        let samples = &data[skip..];
        let peak = samples
            .iter()
            .flatten()
            .map(|s| s.unsigned_abs())
            .max()
            .unwrap_or(0);
        self.peak = self.peak.max(peak);
        self.data.extend(samples);
        Ok(())
    }

    fn level(&mut self) -> u8 {
        // 小さな声も分かるよう、約 -48 dB から 0 dB までを 0〜100 に収める。
        let peak = f32::from(std::mem::take(&mut self.peak).max(1));
        (100. + (peak / 32768.).log10() * (2000. / 48.)).clamp(0., 100.) as u8
    }

    fn pop(&mut self) -> Frame {
        self.data.pop_front().unwrap_or_default()
    }
}

type Inputs = [Option<Box<dyn Input>>; 2];

pub struct Session<'a> {
    inputs: Inputs,
    tracks: [Track; 2],
    scratch: Vec<Frame>,
    origin: i64,
    cursor: i64,
    last_mic: Instant,
    last_report: Instant,
    report: &'a mut dyn FnMut([u8; 2]),
}

impl<'a> Session<'a> {
    pub fn open(mode: Audio, display: u32, report: &'a mut dyn FnMut([u8; 2])) -> Result<Option<Self>> {
        if mode == Audio::None {
            return Ok(None);
        }
        let device = |kind| -> Result<Option<Box<dyn Input>>> {
            if mode != kind && mode != Audio::Both {
                return Ok(None);
            }
            #[cfg(all(windows, feature = "webview-test"))]
            if crate::webview_test::panel_fixture() {
                return Ok(Some(Box::new(fixture::Packet::new(kind))));
            }
            Ok(Some(Box::new(Device::open(kind, display)?)))
        };
        let inputs = [device(Audio::Microphone)?, device(Audio::System)?];
        Ok(Some(Self::new(inputs, report)))
    }

    pub(super) fn new(inputs: Inputs, report: &'a mut dyn FnMut([u8; 2])) -> Self {
        Self {
            inputs,
            tracks: Default::default(),
            scratch: vec![[0; 2]; 16_384],
            origin: 0,
            cursor: 0,
            last_mic: Instant::now(),
            last_report: Instant::now(),
            report,
        }
    }

    /// 初回も再開時も、最初の画面が届いた時刻より前の音を含めない。
    pub fn begin(&mut self, base: Duration) {
        self.cursor = frames(base);
        self.origin = clock() - self.cursor;
        self.last_mic = Instant::now();
        self.last_report = self.last_mic;
    }

    pub fn receive(&mut self) -> Result<()> {
        for (idx, stream) in self.inputs.iter_mut().enumerate() {
            let Some(stream) = stream else { continue };
            for _ in 0..128 {
                let Some((pts, count)) = stream.next(&mut self.scratch)? else {
                    break;
                };
                if idx == 0 {
                    self.last_mic = Instant::now();
                }
                self.tracks[idx].push(self.cursor, pts - self.origin, &self.scratch[..count])?;
            }
        }
        if self.inputs[0].is_some() && self.last_mic.elapsed() > Duration::from_secs(2) {
            return Err(tr!(
                "マイクからデータが届きません。入力機器とマイクの許可を確認してください",
                "No microphone input. Check the input device and microphone permission.",
            )
            .into());
        }
        if self.last_report.elapsed() >= Duration::from_millis(125) {
            (self.report)([self.tracks[0].level(), self.tracks[1].level()]);
            self.last_report = Instant::now();
        }
        Ok(())
    }

    /// 末尾を含むパケットは停止操作より遅れて届くことがある。
    /// 再生が止まった出力機器を待ち続けず、保存は write で停止時刻までに限る。
    pub fn drain_until(&mut self, until: Duration) -> Result<()> {
        let end = frames(until);
        let deadline = Instant::now() + Duration::from_millis(80);
        while self
            .inputs
            .iter()
            .zip(&self.tracks)
            .any(|(input, track)| input.is_some() && self.cursor + (track.data.len() as i64) < end)
        {
            self.receive()?;
            if Instant::now() >= deadline {
                break;
            }
            std::thread::sleep(Duration::from_millis(3));
        }
        Ok(())
    }

    fn mix(&mut self, count: usize) {
        let [mic, system] = &mut self.tracks;
        let both = self.inputs.iter().all(Option::is_some);
        for out in &mut self.scratch[..count] {
            let a = mic.pop();
            let b = system.pop();
            // 両方を選んだ場合は等量で合成し、同時に大きな音が入っても飽和させない。
            *out = std::array::from_fn(|i| {
                let sum = i32::from(a[i]) + i32::from(b[i]);
                (if both { sum / 2 } else { sum }) as i16
            });
        }
    }

    pub fn write(&mut self, encoder: &mut Encoder, until: Duration, last: bool) -> Result<()> {
        // 通常は遅れて届くパケットを少し待つ。区間の末尾は映像と同じ時刻で厳密に打ち切る。
        let end = frames(until) - if last { 0 } else { RATE / 8 };
        while self.cursor < end {
            let count = (end - self.cursor).min(2048) as usize;
            if count < 960 && !last {
                break;
            }
            self.mix(count);
            encoder.write_audio(&self.scratch[..count])?;
            self.cursor += count as i64;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fake(VecDeque<(i64, Vec<Frame>)>);
    impl Input for Fake {
        fn next(&mut self, pcm: &mut [Frame]) -> Result<Option<(i64, usize)>> {
            let Some((pos, frames)) = self.0.pop_front() else {
                return Ok(None);
            };
            pcm[..frames.len()].copy_from_slice(&frames);
            Ok(Some((pos, frames.len())))
        }
    }

    fn input(first: i64, samples: Vec<Frame>) -> Option<Box<dyn Input>> {
        Some(Box::new(Fake(VecDeque::from([(first, samples)]))))
    }

    #[test]
    fn 音声なしなら機器を使わずメーターも動かさない() -> Result<()> {
        assert!(Session::open(Audio::None, 0, &mut |_| unreachable!())?.is_none());
        #[cfg(target_os = "macos")]
        for mode in [Audio::None, Audio::System] {
            let (_tx, rx) = std::sync::mpsc::channel();
            assert!(authorize(mode, &rx)?);
        }
        Ok(())
    }

    #[test]
    fn マイクと出力を時刻で合わせて左右別に合成する() -> Result<()> {
        let a = input(960, vec![[12_000, 12_000]; 240]);
        let b = input(1_100, vec![[i16::MAX, i16::MIN]; 200]);
        let mut levels = [0; 2];
        let mut report = |value| levels = value;
        let mut session = Session::new([a, b], &mut report);
        session.origin = 1_000;
        session.last_report -= Duration::from_millis(150);
        session.receive()?;
        session.mix(500);
        for (i, &frame) in session.scratch[..500].iter().enumerate() {
            let expected = match i {
                0..100 => [6000, 6000],
                100..200 => [22383, -10384],
                200..300 => [16383, -16384],
                _ => [0, 0],
            };
            assert_eq!(frame, expected);
        }
        drop(session);
        assert!(levels[0] > 0 && levels[0] < levels[1] && levels[1] == 100);
        Ok(())
    }

    #[test]
    fn 単独の入力は音量を保ち開始前の音と重複を除く() -> Result<()> {
        for idx in 0..2 {
            let mut devices: Inputs = [None, None];
            devices[idx] = Some(Box::new(Fake(VecDeque::from([
                (0, vec![[999; 2]; 100]),
                (999, vec![[1, 2]; 501]),
                (1_300, vec![[3, 4]; 400]),
                (2_000, vec![[5, 6]; 200]),
                (2_201, vec![[7, 8]; 100]),
            ]))));
            let mut ignore = |_| {};
            let mut session = Session::new(devices, &mut ignore);
            session.cursor = 1000;
            session.receive()?;
            session.mix(1300);
            assert_eq!(&session.scratch[..500], &[[1, 2]; 500]);
            assert_eq!(&session.scratch[500..700], &[[3, 4]; 200]);
            assert_eq!(&session.scratch[700..1000], &[[0, 0]; 300]);
            assert_eq!(&session.scratch[1000..1200], &[[5, 6]; 200]);
            assert_eq!(&session.scratch[1200..1300], &[[7, 8]; 100]);
        }
        Ok(())
    }

    #[test]
    fn 入力停止と異常な時刻を検出し無制限にキューを増やさない() {
        let mut ignore = |_| {};
        let mut mic = Session::new([input(0, vec![[0; 2]]), None], &mut ignore);
        mic.receive().unwrap();
        mic.last_mic -= Duration::from_secs(3);
        assert!(mic.receive().is_err());
        let mut ignore = |_| {};
        let mut system = Session::new([None, input(0, vec![[0; 2]])], &mut ignore);
        system.last_mic -= Duration::from_secs(3);
        assert!(system.receive().is_ok());
        let mut track = Track::default();
        assert!(track.push(0, 48_000 * 500, &[[1; 2]; 16]).is_err());
        assert_eq!(track.data.capacity(), 0);
    }

    #[test]
    #[ignore = "OS の AAC で 1 分の静止画面と少しずつずれる入力時計を検証する"]
    fn 静止画面でも入力のずれを補正して未処理の音声をため込まない() -> Result<()> {
        use crate::recording::reader::AudioReader;
        use std::{cell::Cell, rc::Rc};

        struct Packets {
            available: Rc<Cell<i64>>,
            next: i64,
            channel: usize,
        }
        impl Input for Packets {
            fn next(&mut self, pcm: &mut [Frame]) -> Result<Option<(i64, usize)>> {
                // PC で何も再生していない 35 秒間はパケット自体が届かない。
                if self.channel == 1 && self.next == 7 * RATE {
                    self.next = 42 * RATE;
                }
                if self.next + 480 > self.available.get() {
                    return Ok(None);
                }
                let pos = self.next;
                self.next += 480;
                pcm[..480].fill([0; 2]);
                if pos % RATE == [14_400, 38_400][self.channel] {
                    pcm[0][self.channel] = 30_000;
                }
                // 1 分で約 6 ms ずれる時計を左右反対の方向に進める。
                let drift = pos / 9_600;
                let pts = if self.channel == 0 {
                    pos + drift
                } else {
                    pos - drift
                };
                Ok(Some((pts, 480)))
            }
        }
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("still.mp4");
        let available = Rc::new(Cell::new(0));
        let inputs: Inputs = std::array::from_fn(|channel| {
            let source = Packets {
                available: available.clone(),
                next: 0,
                channel,
            };
            Some(Box::new(source) as Box<dyn Input>)
        });
        let mut report = |_| {};
        let mut session = Session::new(inputs, &mut report);
        let mut encoder = Encoder::open_tracks(&path, 320, 180, 30, true)?;
        let pixels = vec![0; 320 * 180 * 4];
        let mut peak = 0;
        // 40 ms ごとに音声を受け取り、画面は 1 秒間に 1 枚だけ送る。
        for tick in 1..=1500 {
            available.set(tick * 1920);
            session.receive()?;
            let capacity = session.tracks.iter().map(|t| t.data.capacity()).sum::<usize>();
            peak = peak.max(capacity + session.scratch.capacity());
            if tick % 25 == 0 {
                let end = Duration::from_secs((tick / 25) as u64);
                encoder.write(&pixels, end)?;
                session.write(&mut encoder, end, tick == 1500)?;
            }
        }
        encoder.finish()?;
        assert_eq!(session.cursor, 60 * RATE);
        let bytes = peak * size_of::<Frame>();
        println!("ミキサーのバッファー容量の最大値 {bytes} B");
        assert!(bytes <= 1024 * 1024);

        let mut reader = AudioReader::open(&path, 0)?;
        let mut second = vec![[0; 2]; RATE as usize];
        let mut worst = 0;
        for n in 0..60 {
            reader.read(n * RATE, &mut second)?;
            for (ch, expected) in [(0, 14_400), (1, 38_400)] {
                let (idx, sample) = second
                    .iter()
                    .enumerate()
                    .max_by_key(|(_, v)| v[ch].unsigned_abs())
                    .unwrap();
                if ch == 1 && (7..42).contains(&n) {
                    assert!(sample[ch].unsigned_abs() < 500);
                } else {
                    assert!(sample[ch].unsigned_abs() > 1000);
                    let offset = (n * RATE + expected) / 9_600;
                    let expected = if ch == 0 {
                        expected + offset
                    } else {
                        expected - offset
                    };
                    worst = worst.max(idx.abs_diff(expected as usize));
                }
            }
        }
        println!("入力時刻と復号後の目印の最大差 {} ms", worst as f64 / 48.);
        assert!(worst <= 48 * 3);
        Ok(())
    }

    #[test]
    #[ignore = "OS の AAC で録画中の合成・一時停止・再開をテストする"]
    fn 一時停止をまたいで同期し開始前と停止後の音を含めない() -> Result<()> {
        use crate::recording::reader::AudioReader;
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("mix.mp4");
        let mut encoder = Encoder::open_tracks(&path, 320, 180, 30, true)?;
        let pixels = vec![0; 320 * 180 * 4];
        let mut base = Duration::ZERO;
        // 録画は 153.3 ms と 171.7 ms。間の 2 秒間は機器ごと破棄した状態を模擬。
        for (index, ms) in [153_300, 171_700].into_iter().enumerate() {
            let host = 4_000_000 + index as i64 * 96_000;
            let end = base + Duration::from_micros(ms);
            let mut mic = vec![[0; 2]; 12_000];
            let mut system = mic.clone();
            mic[300] = [30_000; 2]; // 映像の開始より前
            mic[3_400] = [30_000, 0];
            system[5_800] = [0, 30_000];
            system[11_000] = [30_000; 2]; // 停止より後
            let sources = [input(host - 1000, mic), input(host - 1000, system)];
            let mut ignore = |_| {};
            let mut session = Session::new(sources, &mut ignore);
            session.begin(base);
            session.origin = host - frames(base);
            session.receive()?;
            encoder.write(&pixels, end)?;
            session.write(&mut encoder, end, false)?;
            session.write(&mut encoder, end, true)?;
            assert_eq!(session.cursor, frames(end));
            base = end;
        }
        encoder.finish()?;
        let mut reader = AudioReader::open(&path, 0)?;
        let mut pcm = vec![[0; 2]; 325 * 48];
        reader.read(0, &mut pcm)?;
        for base in [0, 7358] {
            for (ch, pos) in [(0, 2400), (1, 4800)] {
                let at = base + pos;
                assert!(pcm[at][ch].unsigned_abs() > 1000);
                for sample in &mut pcm[at - 500..at + 500] {
                    sample[ch] = 0;
                }
            }
        }
        assert!(pcm.iter().flatten().all(|v| v.unsigned_abs() < 500));
        Ok(())
    }
}
