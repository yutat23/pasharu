//! 空の履歴だけを開いて、WebView 作成前・読み込み後・解放後を同じプロセスで比較する。
//! トレイ・更新確認を含まないテスト用プロセス。実アプリ全体の使用量ではない。

use std::{
    process::Command,
    sync::mpsc,
    time::{Duration, Instant},
};
use tauri::{Listener, Manager, RunEvent, WebviewUrl, WebviewWindowBuilder};

use crate::{bridge, idle, store, AppState, Result};

fn sample(stage: &str) -> Result<()> {
    std::thread::sleep(Duration::from_secs(4));
    let pid = std::process::id().to_string();
    // macOS の WebKit ヘルパーは直接の子プロセスではないため、ホストだけを測る。
    #[cfg(not(windows))]
    let output = Command::new("ps").args(["-o", "rss=", "-p", &pid]).output()?;
    #[cfg(windows)]
    let output = Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            r#"
          $ErrorActionPreference = 'Stop'
          $ids = @([int]$env:PASHARU_SAMPLE_PID)
          $children = Get-CimInstance Win32_Process -Filter "Name='msedgewebview2.exe'"
          do {
            $previous = $ids.Count
            foreach ($item in $children) {
              if ($item.ParentProcessId -in $ids -and $item.ProcessId -notin $ids) {
                $ids += $item.ProcessId
              }
            }
          } until ($previous -eq $ids.Count)
          $processes = @(Get-Process -Id $ids)
          $bytes = ($processes | Measure-Object -Property PrivateMemorySize64 -Sum).Sum
          Write-Output ("processes={0} privateBytes={1}" -f $processes.Count,$bytes)
        "#,
        ])
        .env("PASHARU_SAMPLE_PID", &pid)
        .output()?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).into_owned().into());
    }
    let value = String::from_utf8(output.stdout)?;
    #[cfg(not(windows))]
    println!("常駐 {stage} hostRssKiB={}", value.trim());
    #[cfg(windows)]
    println!("常駐 {stage} {}", value.trim());
    Ok(())
}

fn measure(handle: tauri::AppHandle, profile: std::path::PathBuf) -> Result<()> {
    if !handle.webview_windows().is_empty() {
        return Err("待機中にウィンドウが作成されました".into());
    }
    sample("作成前")?;
    let (event, ready) = mpsc::channel();
    handle.once("resident-ready", move |_| {
        let _ = event.send(());
    });
    let builder = WebviewWindowBuilder::new(&handle, "library", WebviewUrl::App("index.html".into()))
        .visible(false)
        .inner_size(1120.0, 740.0)
        .initialization_script(r#"
          addEventListener('DOMContentLoaded', () => {
            const timer = setInterval(() => {
              if (!document.querySelector('#preferences')) return;
              if (!document.querySelector('#grid .empty img')?.naturalWidth) return;
              clearInterval(timer);
              window.__TAURI_INTERNALS__.invoke('plugin:event|emit', {event: 'resident-ready', payload: null});
            }, 50);
          });
        "#);
    #[cfg(windows)]
    let builder = builder.data_directory(profile);
    #[cfg(not(windows))]
    let builder = {
        drop(profile);
        builder.incognito(true)
    };
    builder.build()?;
    ready.recv_timeout(Duration::from_secs(25))?;
    sample("履歴読み込み後")?;
    let start = Instant::now();
    idle::schedule(&handle, idle::Group::Library);
    while handle.get_webview_window("library").is_some() {
        if start.elapsed() > Duration::from_secs(8) {
            return Err("履歴の解放がタイムアウトしました".into());
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    println!("履歴の解放まで {:?}", start.elapsed());
    sample("解放後")
}

pub(super) fn run() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let store = store::Store::open(dir.path())?;
    store.set_setting(
        "photo_preferences",
        r#"{"resident":{"background":true,"releaseEarly":true}}"#,
    )?;
    let profile = dir.path().join("profile");
    let (tx, rx) = mpsc::channel();
    let app = bridge(tauri::Builder::default())
        .manage(AppState::new(store))
        .setup(move |app| {
            #[cfg(target_os = "macos")]
            app.set_activation_policy(tauri::ActivationPolicy::Accessory);
            let handle = app.handle().clone();
            std::thread::spawn(move || {
                let result = measure(handle.clone(), profile);
                let _ = tx.send(result);
                handle.exit(0);
            });
            Ok(())
        })
        .build(tauri::generate_context!())?;
    app.run_return(|_, event| {
        if let RunEvent::ExitRequested { code: None, api, .. } = event {
            api.prevent_exit();
        }
    });
    rx.recv_timeout(Duration::from_secs(1))?
}
