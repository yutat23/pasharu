//! 表示言語だけを切り替える。履歴、OCR の言語、ショートカットの識別子は変えない。
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    #[default]
    System,
    Ja,
    En,
}

static ENGLISH: AtomicBool = AtomicBool::new(false);

#[cfg(target_os = "macos")]
fn japanese_system() -> bool {
    objc2_foundation::NSLocale::preferredLanguages()
        .firstObject()
        .is_some_and(|lang| lang.to_string().split(['-', '_']).next() == Some("ja"))
}

#[cfg(windows)]
fn japanese_system() -> bool {
    // LANGID の下位 10 ビットが主言語。地域設定やキーボード配列には依存しない。
    unsafe { windows::Win32::Globalization::GetUserDefaultUILanguage() & 0x03ff == 0x11 }
}

#[cfg(not(any(target_os = "macos", windows)))]
fn japanese_system() -> bool {
    false
}

impl Language {
    fn english(self, japanese_system: impl FnOnce() -> bool) -> bool {
        match self {
            Self::System => !japanese_system(),
            Self::Ja => false,
            Self::En => true,
        }
    }

    /// UI の更新が必要なときだけ true を返す。
    pub fn apply(self) -> bool {
        let next = self.english(japanese_system);
        ENGLISH.swap(next, Ordering::Relaxed) != next
    }
}

pub fn english() -> bool {
    ENGLISH.load(Ordering::Relaxed)
}

#[tauri::command]
pub fn ui_language() -> &'static str {
    if english() {
        "en"
    } else {
        "ja"
    }
}

#[derive(Clone, Copy)]
pub struct Label(pub &'static str, pub &'static str);

impl Label {
    pub fn get(self) -> &'static str {
        if english() {
            self.1
        } else {
            self.0
        }
    }
}

impl std::fmt::Display for Label {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.get())
    }
}

macro_rules! tr {
    ($ja:literal, $en:literal $(,)?) => {
        $crate::i18n::Label($ja, $en).get()
    };
}

// 両方の言語で書式と引数をコンパイル時に検査する。
macro_rules! tr_format {
    ($ja:literal, $en:literal $(, $value:expr)* $(,)?) => {
        if $crate::i18n::english() {
            format!($en $(, $value)*)
        } else {
            format!($ja $(, $value)*)
        }
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn システム設定と明示的な言語選択を区別する() {
        assert!(!Language::System.english(|| true));
        assert!(Language::System.english(|| false));
        assert!(Language::En.english(|| panic!()));
        assert!(!Language::Ja.english(|| panic!()));
    }
}
