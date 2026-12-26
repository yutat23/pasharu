//! 静止画のタイマー。操作パネルの準備完了後に数え始め、中止した場合は画面を取得しない。

use std::{
    sync::{atomic::Ordering, mpsc},
    time::{Duration, Instant},
};
use tauri::{AppHandle, Emitter, Manager, WebviewWindow};

use crate::{capture, lock, platform, windows, AppState, Result};

pub struct Timer {
    id: u64,
    signal: mpsc::Sender<Signal>,
}

enum Signal {
    Ready,
    Cancel,
}

pub fn cancel(app: &AppHandle, id: Option<u64>) -> bool {
    let state = app.state::<AppState>();
    let timer = lock(&state.timer);
    let Some(timer) = timer.as_ref().filter(|t| id.is_none_or(|n| n == t.id)) else {
        return false;
    };
    let _ = timer.signal.send(Signal::Cancel);
    true
}

#[tauri::command]
pub fn timer_ready(window: WebviewWindow) {
    let Some(label) = window.label().strip_prefix("countdown-") else {
        return;
    };
    let state = window.state::<AppState>();
    let timer = lock(&state.timer);
    if let Some(timer) = timer.as_ref().filter(|t| label.parse().ok() == Some(t.id)) {
        let _ = timer.signal.send(Signal::Ready);
    }
}

fn countdown(
    rx: &mpsc::Receiver<Signal>,
    seconds: u32,
    step: Duration,
    tick: impl Fn(u32) -> Result<()>,
) -> Result<bool> {
    match rx.recv_timeout(Duration::from_secs(8)) {
        Ok(Signal::Cancel) => return Ok(false),
        Ok(Signal::Ready) => {}
        Err(_) => {
            return Err(tr!(
                "撮影タイマーを開始できませんでした",
                "Couldn’t start the capture timer."
            )
            .into())
        }
    }
    let start = Instant::now();
    for elapsed in 0..seconds {
        tick(seconds - elapsed)?;
        let wait = (step * (elapsed + 1)).saturating_sub(start.elapsed());
        if !matches!(rx.recv_timeout(wait), Err(mpsc::RecvTimeoutError::Timeout)) {
            return Ok(false);
        }
    }
    Ok(true)
}

/// 呼び出し元は撮影用のワーカースレッド。タイマーは最後の撮影画面に映り込ませない。
pub fn wait(app: &AppHandle, seconds: u32) -> Result<bool> {
    if !matches!(seconds, 3 | 5 | 10) {
        return Err(tr!(
            "タイマーは 3 秒、5 秒、10 秒から選んでください",
            "Choose 3, 5, or 10 seconds for the timer."
        )
        .into());
    }
    let state = app.state::<AppState>();
    let id = state.next_session.fetch_add(1, Ordering::Relaxed);
    let label = format!("countdown-{id}");
    let (signal, rx) = mpsc::channel();
    {
        let mut timer = lock(&state.timer);
        if timer.is_some() || lock(&state.session).is_some() {
            return Err(tr!(
                "進行中の撮影を終了してください",
                "Finish the current capture first."
            )
            .into());
        }
        *timer = Some(Timer { id, signal });
    }
    let result = (|| {
        windows::hide_library(app)?;
        windows::hide_preview(app);
        let display = capture::display_at(platform::cursor(app))?;
        windows::open_controls(app, id, display, windows::Controls::Countdown)?;
        countdown(&rx, seconds, Duration::from_secs(1), |left| {
            Ok(app.emit_to(&label, "countdown", left)?)
        })
    })();
    let panel = app.get_webview_window(&label);
    let hidden = panel.as_ref().map(|w| w.hide()).transpose();
    // 中止が最後の表示更新と重なった場合も優先する。
    lock(&state.timer).take_if(|timer| timer.id == id);
    let cancelled = rx.try_recv().is_ok();
    let Some(panel) = panel else {
        return result.map(|_| false);
    };
    let _ = panel.destroy();
    if !result? || cancelled {
        return Ok(false);
    }
    hidden?;
    std::thread::sleep(Duration::from_millis(120));
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 撮影直前まで中止できて中止時に残り時間の通知を打ち切る() {
        let (tx, rx) = mpsc::channel();
        tx.send(Signal::Cancel).unwrap();
        assert!(!countdown(&rx, 10, Duration::ZERO, |_| unreachable!()).unwrap());
        tx.send(Signal::Ready).unwrap();
        let steps = std::cell::RefCell::new(Vec::new());
        assert!(!countdown(&rx, 5, Duration::ZERO, |n| {
            steps.borrow_mut().push(n);
            if n == 2 {
                tx.send(Signal::Cancel)?;
            }
            Ok(())
        })
        .unwrap());
        assert_eq!(steps.into_inner(), [5, 4, 3, 2]);
    }

    #[test]
    fn パネルの準備が済むと指定秒数から一秒まで数える() {
        let (tx, rx) = mpsc::channel();
        tx.send(Signal::Ready).unwrap();
        let steps = std::cell::RefCell::new(Vec::new());
        assert!(countdown(&rx, 3, Duration::ZERO, |n| {
            steps.borrow_mut().push(n);
            Ok(())
        })
        .unwrap());
        assert_eq!(steps.into_inner(), [3, 2, 1]);
    }
}
