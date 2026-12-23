fn main() {
    println!("cargo:rerun-if-changed=src/recording/encoder.h");
    println!("cargo:rerun-if-changed=src/recording/reader.h");
    match std::env::var("CARGO_CFG_TARGET_OS").as_deref() {
        Ok("macos") => {
            println!("cargo:rerun-if-changed=src/recording/macos.m");
            println!("cargo:rerun-if-changed=src/recording/reader.m");
            println!("cargo:rerun-if-changed=src/ocr/macos.m");
            cc::Build::new()
                .file("src/recording/macos.m")
                .file("src/recording/reader.m")
                .file("src/ocr/macos.m")
                .flags(["-fobjc-arc", "-fblocks", "-Wno-deprecated-declarations"])
                .compile("pasharu_native");
            for framework in ["Foundation", "AVFoundation", "CoreMedia", "CoreVideo", "CoreGraphics", "Vision"] {
                println!("cargo:rustc-link-lib=framework={framework}");
            }
        }
        Ok("windows") => {
            println!("cargo:rerun-if-changed=src/recording/windows.cpp");
            println!("cargo:rerun-if-changed=src/recording/mf.h");
            println!("cargo:rerun-if-changed=src/recording/reader.cpp");
            cc::Build::new()
                .cpp(true)
                .file("src/recording/windows.cpp")
                .file("src/recording/reader.cpp")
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
