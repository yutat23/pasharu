//! タスクバーの配色はアプリのライト・ダーク設定と別に変更できる。
use tauri::{tray::TrayIcon, AppHandle};
use windows::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, WPARAM},
    Graphics::Gdi::{GetSysColor, COLOR_WINDOW},
    UI::{
        Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW},
        HiDpi::{GetDpiForSystem, GetSystemMetricsForDpi},
        Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
        WindowsAndMessaging::{
            SystemParametersInfoW, SM_CXSMICON, SPI_GETHIGHCONTRAST, WM_DISPLAYCHANGE,
            WM_DPICHANGED, WM_NCDESTROY, WM_SETTINGCHANGE, WM_SYSCOLORCHANGE, WM_THEMECHANGED,
        },
    },
};
use winreg::{enums::*, RegKey};

pub(super) fn icon_size() -> u32 {
    let size = unsafe { GetSystemMetricsForDpi(SM_CXSMICON, GetDpiForSystem()) };
    size.clamp(16, 64) as u32
}

pub(super) fn light_taskbar() -> bool {
    // コントラストテーマでは通常の配色設定よりも実際の背景色を優先する。
    let mut contrast = HIGHCONTRASTW {
        cbSize: size_of::<HIGHCONTRASTW>() as u32,
        ..Default::default()
    };
    let result = unsafe {
        SystemParametersInfoW(
            SPI_GETHIGHCONTRAST,
            contrast.cbSize,
            Some((&raw mut contrast).cast()),
            Default::default(),
        )
    };
    if result.is_ok() && contrast.dwFlags.contains(HCF_HIGHCONTRASTON) {
        let [r, g, b, _] = unsafe { GetSysColor(COLOR_WINDOW) }.to_le_bytes();
        return 299 * r as u32 + 587 * g as u32 + 114 * b as u32 >= 128_000;
    }
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey_with_flags(
            r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize",
            KEY_QUERY_VALUE,
        )
        .and_then(|key| key.get_value::<u32, _>("SystemUsesLightTheme"))
        .unwrap_or(0)
        != 0
}

// 履歴を開かずに常駐している間も通知を受けられるよう、トレイ自身のウィンドウを使う。
pub(super) fn observe(tray: &TrayIcon) {
    let app = tray.app_handle().clone();
    let installed = tray.with_inner_tray_icon(move |icon| {
        let hwnd = HWND(icon.window_handle());
        let data = Box::into_raw(Box::new(app));
        // 所有スレッド上で登録し、成功時は WM_NCDESTROY で一度だけ解放する。
        if unsafe { SetWindowSubclass(hwnd, Some(on_message), 1, data as usize) }.as_bool() {
            return true;
        }
        unsafe { drop(Box::from_raw(data)) };
        false
    });
    if !matches!(installed, Ok(true)) {
        eprintln!("pasharu: タスクバーの配色変更を監視できませんでした");
    }
}

unsafe extern "system" fn on_message(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    id: usize,
    data: usize,
) -> LRESULT {
    let handle = data as *mut AppHandle;
    match message {
        WM_SETTINGCHANGE | WM_THEMECHANGED | WM_SYSCOLORCHANGE | WM_DPICHANGED
        | WM_DISPLAYCHANGE => {
            // シェルからの同期通知に応答している間にアイコンを更新しない。
            let app = unsafe { &*handle }.clone();
            tauri::async_runtime::spawn(async move { super::redraw(&app) });
        }
        WM_NCDESTROY => unsafe {
            let _ = RemoveWindowSubclass(hwnd, Some(on_message), id);
            drop(Box::from_raw(handle));
        },
        _ => {}
    }
    unsafe { DefSubclassProc(hwnd, message, wparam, lparam) }
}
