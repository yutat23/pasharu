//! OS ごとに実装が異なる処理。

use tauri::{AppHandle, WebviewWindow};

use crate::Result;

#[cfg(target_os = "macos")]
mod imp {
    use super::*;
    use objc2::MainThreadMarker;
    use objc2_app_kit::{
        NSApplication, NSApplicationActivationOptions, NSRunningApplication, NSScreen, NSWindow,
        NSWindowAnimationBehavior, NSWindowCollectionBehavior, NSWorkspace,
    };
    use objc2_foundation::{NSPoint, NSRect, NSSize};
    use std::ffi::c_void;

    #[repr(C)]
    struct CGPoint {
        x: f64,
        y: f64,
    }

    #[link(name = "CoreGraphics", kind = "framework")]
    extern "C" {
        fn CGPreflightScreenCaptureAccess() -> bool;
        fn CGRequestScreenCaptureAccess() -> bool;
        fn CGEventCreate(source: *const c_void) -> *const c_void;
        fn CGEventGetLocation(event: *const c_void) -> CGPoint;
    }

    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        fn CFRelease(value: *const c_void);
    }

    pub fn can_capture() -> bool {
        unsafe { CGPreflightScreenCaptureAccess() }
    }

    pub fn request_capture_access(identifier: &str) {
        // アプリを入れ替えると、設定ではオンのまま許可が効かなくなることがある。古い許可を消して選び直せるようにする。
        // 許可は再起動するまで効かないので、続けて押したときに新しい許可まで消さないよう、起動ごとに 1 回だけ行う
        static RESET: std::sync::Once = std::sync::Once::new();
        RESET.call_once(|| {
            let _ = std::process::Command::new("tccutil").args(["reset", "ScreenCapture", identifier]).status();
        });
        // 初回は OS の確認画面が出て、設定の一覧にアプリが載る
        unsafe { CGRequestScreenCaptureAccess() };
        let _ = std::process::Command::new("open")
            .arg("x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture")
            .spawn();
    }

    pub fn cursor(_app: &AppHandle) -> (f64, f64) {
        cursor_position().unwrap_or_default()
    }

    pub fn cursor_position() -> Option<(f64, f64)> {
        unsafe {
            let event = CGEventCreate(std::ptr::null());
            if event.is_null() {
                return None;
            }
            let p = CGEventGetLocation(event);
            CFRelease(event);
            Some((p.x, p.y))
        }
    }

    pub fn window_at((x, y): (i32, i32)) -> Option<(u32, u32, [i32; 4])> {
        extern "C" {
            fn pasharu_window_at(x: i32, y: i32, window: *mut u32, pid: *mut u32, rect: *mut i32) -> bool;
        }
        let (mut window, mut pid, mut rect) = (0, 0, [0; 4]);
        let found = unsafe { pasharu_window_at(x, y, &mut window, &mut pid, rect.as_mut_ptr()) };
        found.then_some((window, pid, rect))
    }

    /// 撮影前に使っていたアプリ。自分自身なら `None`。
    pub fn frontmost_app() -> Option<i32> {
        let pid = NSWorkspace::sharedWorkspace().frontmostApplication()?.processIdentifier();
        (pid != std::process::id() as i32).then_some(pid)
    }

    pub fn activate_app(pid: i32) {
        if let Some(app) = NSRunningApplication::runningApplicationWithProcessIdentifier(pid) {
            app.activateWithOptions(NSApplicationActivationOptions::empty());
        }
    }

    fn with_ns_window(window: &WebviewWindow, f: impl FnOnce(&NSWindow) + Send + 'static) {
        let w = window.clone();
        let _ = window.run_on_main_thread(move || {
            if let Ok(ptr) = w.ns_window() {
                // ウィンドウが生きている間、メインスレッドでだけ参照する
                f(unsafe { &*ptr.cast::<NSWindow>() });
            }
        });
    }

    /// 画面いっぱいに広げ、メニューバーや全画面アプリよりも手前に出す。
    pub fn place_overlay(window: &WebviewWindow, (x, y, width, height): (i32, i32, u32, u32)) -> Result<()> {
        with_ns_window(window, move |w| {
            let Some(mtm) = MainThreadMarker::new() else { return };
            // AppKit の座標は、主画面の左下が原点で上向き
            let Some(primary) = NSScreen::screens(mtm).firstObject() else { return };
            let (width, height) = (f64::from(width), f64::from(height));
            let bottom = primary.frame().size.height - f64::from(y) - height;
            w.setFrame_display(
                NSRect::new(NSPoint::new(f64::from(x), bottom), NSSize::new(width, height)),
                false,
            );
            w.setLevel(1000);
            w.setAnimationBehavior(NSWindowAnimationBehavior::None);
            w.setCollectionBehavior(
                NSWindowCollectionBehavior::CanJoinAllSpaces
                    | NSWindowCollectionBehavior::FullScreenAuxiliary
                    | NSWindowCollectionBehavior::Stationary
                    | NSWindowCollectionBehavior::IgnoresCycle,
            );
        });
        Ok(())
    }

    /// 作業中のアプリから操作を奪わずに表示する。
    pub fn show_passive(window: &WebviewWindow) {
        with_ns_window(window, |w| {
            w.setCollectionBehavior(
                NSWindowCollectionBehavior::CanJoinAllSpaces
                    | NSWindowCollectionBehavior::FullScreenAuxiliary,
            );
            w.orderFrontRegardless();
        });
    }

    pub fn activate_self(app: &AppHandle) {
        let _ = app.run_on_main_thread(|| {
            if let Some(mtm) = MainThreadMarker::new() {
                #[allow(deprecated)]
                NSApplication::sharedApplication(mtm).activateIgnoringOtherApps(true);
            }
        });
    }
}

#[cfg(not(target_os = "macos"))]
mod imp {
    use super::*;

    pub fn can_capture() -> bool {
        true
    }

    pub fn request_capture_access(_identifier: &str) {}

    pub fn cursor(app: &AppHandle) -> (f64, f64) {
        app.cursor_position().map(|p| (p.x, p.y)).unwrap_or_default()
    }

    /// 選択画面を閉じると、直前のウィンドウに自動で戻る。
    pub fn frontmost_app() -> Option<i32> {
        None
    }

    pub fn activate_app(_pid: i32) {}

    pub fn place_overlay(window: &WebviewWindow, (x, y, width, height): (i32, i32, u32, u32)) -> Result<()> {
        // 倍率の違う画面へ移ると大きさが変わるので、位置を先に決める
        window.set_position(tauri::PhysicalPosition::new(x, y))?;
        window.set_size(tauri::PhysicalSize::new(width, height))?;
        Ok(())
    }

    pub fn show_passive(window: &WebviewWindow) {
        let _ = window.show();
    }

    pub fn activate_self(_app: &AppHandle) {}
}

pub use imp::*;

/// OS で MP4 に関連付けられた再生アプリに渡す。
pub fn play_video(path: &std::path::Path) -> Result<()> {
    if !path.is_file() {
        return Err(tr!("録画ファイルが見つかりません", "Recording file not found.").into());
    }
    #[cfg(windows)]
    {
        use std::{os::windows::ffi::OsStrExt, ptr::null};
        #[link(name = "shell32")]
        extern "system" {
            fn ShellExecuteW(hwnd: isize, op: *const u16, file: *const u16, params: *const u16,
                dir: *const u16, show: i32) -> isize;
        }
        let name: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
        if unsafe { ShellExecuteW(0, null(), name.as_ptr(), null(), null(), 1) } > 32 {
            return Ok(());
        }
    }
    #[cfg(target_os = "macos")]
    if std::process::Command::new("/usr/bin/open").arg(path).status()?.success() {
        return Ok(());
    }
    Err(tr!(
        "録画を再生できませんでした。MP4 を保存して再生してください",
        "Couldn’t play this recording. Save the MP4 and play it externally."
    )
    .into())
}
