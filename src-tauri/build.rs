fn main() {
    println!("cargo:rerun-if-changed=icons");
    println!("cargo:rerun-if-changed=src/recording/encoder.h");
    println!("cargo:rerun-if-changed=src/recording/reader.h");
    println!("cargo:rerun-if-changed=src/recording/input.h");
    match std::env::var("CARGO_CFG_TARGET_OS").as_deref() {
        Ok("macos") => {
            println!("cargo:rerun-if-changed=Info.plist");
            println!("cargo:rerun-if-changed=Entitlements.plist");
            println!("cargo:rerun-if-changed=src/recording/input.m");
            println!("cargo:rerun-if-changed=src/recording/macos.m");
            println!("cargo:rerun-if-changed=src/recording/window/macos.m");
            println!("cargo:rerun-if-changed=src/platform.m");
            println!("cargo:rerun-if-changed=src/recording/reader.m");
            println!("cargo:rerun-if-changed=src/ocr/macos.m");
            println!("cargo:rerun-if-changed=src/login.m");
            let mut native = cc::Build::new();
            native
                .file("src/login.m")
                .file("src/recording/macos.m")
                .file("src/recording/window/macos.m")
                .file("src/platform.m")
                .file("src/recording/reader.m")
                .file("src/recording/input.m")
                .file("src/ocr/macos.m")
                .flags(["-fobjc-arc", "-fblocks", "-Wno-deprecated-declarations"])
                .compile("pasharu_native");
            // Rust は -nodefaultlibs でリンクする。macOS 13 向けの @available が使う
            // __isPlatformVersionAtLeast を、コンパイルに使った Clang のランタイムから補う。
            let runtime = native
                .get_compiler()
                .to_command()
                .arg("--print-file-name=libclang_rt.osx.a")
                .output()
                .expect("Clang のランタイムを検索できません");
            let path = String::from_utf8(runtime.stdout).expect("Clang の出力が不正です");
            let path = path.trim();
            assert!(
                runtime.status.success() && std::path::Path::new(path).is_file(),
                "macOS 用の Clang ランタイムが見つかりません: {path}"
            );
            println!("cargo:rustc-link-arg={path}");
            for framework in [
                "Foundation",
                "AppKit",
                "AVFoundation",
                "CoreMedia",
                "CoreVideo",
                "CoreGraphics",
                "ScreenCaptureKit",
                "Vision",
                "ServiceManagement",
            ] {
                println!("cargo:rustc-link-lib=framework={framework}");
            }
        }
        Ok("windows") => {
            println!("cargo:rerun-if-changed=src/recording/input.cpp");
            println!("cargo:rerun-if-changed=src/recording/windows.cpp");
            println!("cargo:rerun-if-changed=src/recording/mf.h");
            println!("cargo:rerun-if-changed=src/recording/reader.cpp");
            cc::Build::new()
                .cpp(true)
                .file("src/recording/windows.cpp")
                .file("src/recording/reader.cpp")
                .file("src/recording/input.cpp")
                .flag_if_supported("/utf-8")
                .compile("pasharu_video");
            println!("cargo:rustc-link-lib=mfuuid");
            println!("cargo:rustc-link-lib=ole32");
            println!("cargo:rustc-link-lib=gdi32");
            println!("cargo:rustc-link-lib=user32");
        }
        _ => {}
    }
    tauri_build::build();
    // テストにもアプリと同じ Common Controls v6 のマニフェストをリンクする。
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows")
        && std::env::var_os("CARGO_FEATURE_WEBVIEW_TEST").is_some()
    {
        let out = std::env::var("OUT_DIR").unwrap();
        println!("cargo:rustc-link-arg-tests={out}/resource.lib");
    }
}
