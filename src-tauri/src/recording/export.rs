//! 履歴からの一括保存と動画の書き出しは同時に一つだけ実行する。
//! 作業中は履歴の解放・更新の適用・アプリ終了を保留する。

use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
use tauri::{Manager, WebviewWindow};

use super::Recorder;
use crate::{lock, AppState, Result};

pub(super) struct Job {
    ticket: u64,
    cancel: Arc<AtomicBool>,
    pub(super) quit: bool,
}

impl Recorder {
    pub(crate) fn begin_export(&self, ticket: u64) -> Result<Arc<AtomicBool>> {
        let mut inner = lock(&self.inner);
        if inner.active.is_some() || inner.export.is_some() || inner.leaving {
            return Err(tr!(
                "録画やほかの書き出しが完了してからお試しください",
                "Wait for recording or export to finish."
            )
            .into());
        }
        let cancel = Arc::new(AtomicBool::new(false));
        inner.export = Some(Job {
            ticket,
            cancel: cancel.clone(),
            quit: false,
        });
        Ok(cancel)
    }

    pub(crate) fn end_export(&self, ticket: u64) -> bool {
        lock(&self.inner)
            .export
            .take_if(|j| j.ticket == ticket)
            .is_some_and(|j| j.quit)
    }

    fn stop_export(&self, ticket: u64) {
        if let Some(job) = lock(&self.inner).export.as_ref().filter(|j| j.ticket == ticket) {
            job.cancel.store(true, Ordering::Relaxed);
        }
    }
}

#[tauri::command]
pub fn cancel_export(window: WebviewWindow, ticket: u64) {
    if window.label() == "library" {
        window.state::<AppState>().recorder.stop_export(ticket);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 操作を取り違えず動画の確定までアプリを終了しない() {
        let recorder = Recorder::default();
        let cancel = recorder.begin_export(17).unwrap();
        assert!(recorder.reserve(3, Default::default()).is_err());
        assert!(recorder.begin_export(19).is_err());
        assert!(recorder.before_restart().is_err());
        recorder.stop_export(16);
        assert!(!cancel.load(Ordering::Relaxed));
        recorder.stop_export(17);
        assert!(cancel.load(Ordering::Relaxed));
        assert!(!recorder.request_quit());
        assert!(!recorder.end_export(28));
        assert!(recorder.end_export(17));
        assert!(recorder.request_quit());
        assert!(recorder.begin_export(18).is_err());
    }
}
