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
        async function waitFor(ready) {
            const start = performance.now();
            while (!ready()) {
                if (performance.now() - start > 5000) throw Error('待機時間超過 ' + ready);
                await new Promise(resolve => setTimeout(resolve, 20));
            }
        }
        function checkAsync(test) {
            test().catch(error => window.__TAURI_INTERNALS__.invoke('test_error', {message:String(error)}));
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
    capture(
        "window",
        "point('pointermove'); key('E', {shiftKey:true})",
        draft,
        "window",
    )?;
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
    let mut begin = |mode: &str, script: &str| -> Result<u64> {
        session += 1;
        window.emit(
            "overlay-begin",
            json!({
                "id":session, "mode":mode, "mac":cfg!(target_os = "macos"),
                "photo":{"output":"historyOnly", "quick":false, "preview":true}
            }),
        )?;
        next("overlay_ready")?;
        window.eval(format!("checkAsync(async () => {{ {script} }})"))?;
        Ok(session)
    };
    let pick_window = r#"
        await waitFor(() => document.body.classList.contains('windows') && document.body.classList.contains('video'));
        await waitFor(() => { point('pointermove'); return !button('size').hidden; });
        if (!button('shoot').disabled) throw Error('対象の確定前に録画できます');
        pick();
        point('pointermove', {}, 0.9);
        if (!button('size').textContent.includes('806 × 480')) throw Error(button('size').textContent);
        const audio = button('audio');
        audio.value = 'system';
        audio.dispatchEvent(new Event('change'));
        click('shoot');
    "#;
    for (mode, switch) in [
        ("record", "click('window')"),
        ("window", "click('video')"),
        ("record", "key(' ')"),
    ] {
        let id = begin(mode, &format!("{switch}; {pick_window}"))?;
        let args = next("start_recording")?;
        assert_eq!(args["session"], id);
        assert_eq!(args["target"], 17);
        assert_eq!(args["options"]["audio"], "system");
        assert_eq!(
            args["region"],
            json!({"x":0.25,"y":0.25,"width":0.5,"height":0.5})
        );
    }
    for (script, width) in [
        ("drag(); key('Enter')", 0.5),
        ("click('full'); click('shoot')", 1.0),
    ] {
        let id = begin("record", script)?;
        let args = next("start_recording")?;
        assert_eq!(args["session"], id);
        assert!(args["target"].is_null());
        assert_eq!(args["options"]["audio"], "none");
        assert_eq!(args["region"]["width"].as_f64(), Some(width));
    }
    for action in ["key('q')", "click('qr')"] {
        let id = begin(
            "region",
            &format!(
                "drag(); {action}; {}",
                r#"
            // 非表示の WebView2 では、前のダイアログの close イベントがまだ届かない場合がある。
            await waitFor(() => document.querySelector('dialog.qr[open] select')?.options.length === 2);
            const dialog = document.querySelector('dialog.qr[open]');
            const select = dialog.querySelector('select');
            select.selectedIndex = 1;
            select.dispatchEvent(new Event('change'));
            if (dialog.querySelector('img, a') || dialog.querySelector('textarea').value !== '<img src=x>日本語')
                throw Error('コードの内容が不正です');
            const copy = dialog.querySelector('button.primary');
            if (copy.disabled) throw Error('QR のコピーが無効です');
            copy.click();
        "#
            ),
        )?;
        let args = next("read_qr")?;
        assert_eq!(
            args["source"],
            json!({
                "kind":"region","session":id,"index":0,"region":{"x":0.25,"y":0.25,"width":0.5,"height":0.5}
            })
        );
        let copied = next("copy_text").map_err(|e| format!("{action}: {e}"))?;
        assert_eq!(copied["value"], "<img src=x>日本語");
        let end = next("cancel_region").map_err(|e| format!("{action}: {e}"))?;
        assert_eq!(end["session"], id);
    }
    let id = begin("scroll", "drag(); click('shoot')")?;
    assert_eq!(next("start_scroll")?["session"], id);
    println!("WebView: ウィンドウ・範囲・全画面の録画、QR の選択とコピー、スクロール開始に成功");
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
                .body(include_bytes!("../icons/icon.png").to_vec())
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
                    .resolve(json!([[17, {"x":0.25,"y":0.25,"width":0.5,"height":0.5}, [807,481]]]));
            } else {
                let InvokeBody::Json(args) = invoke.message.payload() else {
                    return false;
                };
                let _ = sent.send((cmd.to_owned(), args.clone()));
                if cmd == "read_qr" {
                    invoke
                        .resolver
                        .resolve(["https://example.org/", "<img src=x>日本語"]);
                } else {
                    invoke.resolver.resolve(());
                }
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
