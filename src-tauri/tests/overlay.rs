//! 非表示の撮影バーを操作し、実際に送信された撮影対象と保存方法を確認する。
//! 画面取得やクリップボード操作を行う本番のコマンドは登録しない。
use std::{sync::mpsc, time::Duration};

use serde_json::{json, Value};
use tauri::{ipc::InvokeBody, Emitter, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

fn check(window: WebviewWindow, calls: mpsc::Receiver<(String, Value)>) -> Result<()> {
    let next = |expected: &str| -> Result<Value> {
        let (cmd, payload) = calls
            .recv_timeout(Duration::from_secs(10))
            .map_err(|_| format!("{expected} を受信できませんでした"))?;
        if cmd != expected {
            return Err(format!("{expected} を待機中に {cmd} を受信: {payload}").into());
        }
        Ok(payload)
    };
    next("overlay_session")?;
    window.eval(r#"
        const button = id => document.getElementById(id);
        const mod = { metaKey: navigator.platform.startsWith('Mac'), ctrlKey: !navigator.platform.startsWith('Mac') };
        const key = (key, keys = {}) => dispatchEvent(new KeyboardEvent('keydown', { key, ...keys }));
        const point = (type, keys = {}, fraction = 0.5) => document.body.dispatchEvent(new PointerEvent(type, {
            bubbles: true, clientX: innerWidth * fraction, clientY: innerHeight * fraction, ...keys
        }));
        function click(id, keys) {
            const control = button(id);
            if (control.disabled || !control.offsetWidth) throw Error(id + ' を押せません');
            if (keys) control.dispatchEvent(new MouseEvent('click', {bubbles:true, ...keys}));
            else control.click();
        }
        // 合成イベントには OS のポインターがないため、ドラッグ中の配送先を固定する処理だけ省く。
        document.body.setPointerCapture = () => {};
        function drag(keys = {}) {
            point('pointerdown', keys, 0.25);
            point('pointermove', keys, 0.75);
            point('pointerup', keys, 0.75);
        }
        function pick(keys = {}) {
            point('pointerdown', keys);
            point('click', keys);
        }
        function run(test) {
            try {
                if (document.body.classList.contains('windows') && button('shoot').disabled)
                    return setTimeout(() => run(test), 20);
                test();
            } catch (error) {
                window.__TAURI_INTERNALS__.invoke('test_error', {message:String(error)});
            }
        }
    "#)?;
    let mut session = 0;
    let mut capture = |mode: &str, script: &str, output: Option<&str>, target: &str| -> Result<()> {
        session += 1;
        window.emit("overlay-begin", json!({
            "id":session, "mode":if mode == "quick" { "region" } else { mode }, "mac":cfg!(target_os = "macos"),
            "photo":{"output":"historyOnly", "quick":mode == "quick", "preview":true}
        }))?;
        next("overlay_ready")?;
        window.eval(format!("run(() => {{ {script} }})"))?;
        let args = next("finish_region").map_err(|e| format!("{script}: {e}"))?;
        let region = if target == "screen" {
            json!({"x":0,"y":0,"width":1,"height":1})
        } else {
            json!({"x":0.25,"y":0.25,"width":0.5,"height":0.5})
        };
        let expected = json!({
            "session":session, "index":0, "region":region, "target":(target == "window").then_some(17),
            "output":output
        });
        if args != expected {
            return Err(format!("{script}: 期待値 {expected} 実際 {args}").into());
        }
        Ok(())
    };
    let copy = Some("copyOnly");
    let edit = Some("edit");
    let draft = Some("editCopy");
    capture("region", "drag(); click('edit-copy')", draft, "region")?;
    capture("region", "drag(); key('E', {shiftKey:true})", draft, "region")?;
    capture("region", "click('full'); click('edit-copy')", draft, "screen")?;
    capture("window", "click('edit-copy'); pick()", draft, "window")?;
    capture("window", "point('pointermove'); key('E', {shiftKey:true})", draft, "window")?;
    capture("region", "drag(); click('copy')", copy, "region")?;
    capture("region", "drag(); key('Enter', mod)", copy, "region")?;
    capture(
        "region",
        "drag(); button('shoot').focus(); key('Enter', mod)",
        copy,
        "region",
    )?;
    capture("region", "drag(); click('shoot', mod)", copy, "region")?;
    capture("region", "drag(); click('edit')", edit, "region")?;
    capture("region", "drag(); key('Enter')", None, "region")?;
    capture("quick", "drag(mod)", copy, "region")?;
    capture("quick", "drag()", None, "region")?;
    capture("quick", "drag({shiftKey:true}); click('copy')", copy, "region")?;
    capture("region", "click('full'); click('copy')", copy, "screen")?;
    capture("window", "click('copy'); pick()", copy, "window")?;
    capture("window", "click('edit'); pick()", edit, "window")?;
    capture("window", "click('copy'); click('shoot'); pick()", None, "window")?;
    capture("window", "pick(mod)", copy, "window")?;
    capture("window", "point('pointermove'); key('c', mod)", copy, "window")?;
    capture("window", "pick({shiftKey:true})", edit, "window")?;
    capture("window", "pick()", None, "window")?;
    capture(
        "window",
        "point('pointermove'); click('full'); click('copy')",
        copy,
        "screen",
    )?;
    println!("WebView: 撮影バーの対象選択、コピーのみ、編集、通常の確定 {session} 件に成功");
    Ok(())
}

fn main() -> Result<()> {
    let (sent, calls) = mpsc::channel();
    let (result, done) = mpsc::channel();
    #[cfg(windows)]
    let profile = tempfile::tempdir()?;
    #[cfg(windows)]
    let profile_path = profile.path().to_owned();
    let app = tauri::Builder::default()
        .register_uri_scheme_protocol("shot", |_, _| {
            tauri::http::Response::builder()
                .header("Content-Type", "image/png")
                .header("Access-Control-Allow-Origin", "*")
                .body(include_bytes!("../icons/128x128.png").to_vec())
                .unwrap()
        })
        .invoke_handler(move |invoke| {
            let cmd = invoke.message.command();
            if cmd == "ui_language" {
                let english = std::env::var("PASHARU_TEST_LANG").as_deref() == Ok("en");
                invoke.resolver.resolve(if english { "en" } else { "ja" });
            } else if cmd == "window_targets" {
                invoke
                    .resolver
                    .resolve(json!([[17, {"x":0.25,"y":0.25,"width":0.5,"height":0.5}]]));
            } else {
                let InvokeBody::Json(args) = invoke.message.payload() else {
                    return false;
                };
                let _ = sent.send((cmd.to_owned(), args.clone()));
                invoke.resolver.resolve(());
            }
            true
        })
        .setup(move |app| {
            #[cfg(target_os = "macos")]
            app.set_activation_policy(tauri::ActivationPolicy::Accessory);
            let builder =
                WebviewWindowBuilder::new(app, "overlay-0", WebviewUrl::App("overlay.html?index=0".into()))
                    .inner_size(1024., 768.)
                    .visible(false);
            #[cfg(windows)]
            let builder = builder.data_directory(profile_path);
            #[cfg(target_os = "macos")]
            let builder = builder
                .incognito(true)
                .background_throttling(tauri::utils::config::BackgroundThrottlingPolicy::Disabled);
            let window = builder.build()?;
            let handle = app.handle().clone();
            std::thread::spawn(move || {
                let _ = result.send(check(window, calls));
                handle.exit(0);
            });
            Ok(())
        })
        .build(tauri::generate_context!())?;
    app.run_return(|_, _| {});
    done.recv_timeout(Duration::from_secs(1))?
}
