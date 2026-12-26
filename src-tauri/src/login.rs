//! ログイン時の起動は OS が管理する。アプリの設定値で OS 側の変更を上書きしない。
use crate::Result;
use serde::Serialize;
use tauri::AppHandle;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Status {
    Off,
    On,
    Approval,
    #[cfg(target_os = "macos")]
    NotFound,
}

impl Status {
    fn registered(self) -> bool {
        matches!(self, Self::On | Self::Approval)
    }
}

#[cfg(target_os = "macos")]
mod platform {
    use super::*;

    extern "C" {
        fn pasharu_login_status() -> i32;
        fn pasharu_set_login(enabled: i32) -> i32;
    }

    pub fn status() -> Result<Status> {
        match unsafe { pasharu_login_status() } {
            0 => Ok(Status::Off),
            1 => Ok(Status::On),
            2 => Ok(Status::Approval),
            // 初回登録前にも返る。明示的にオンにしたときだけ登録を試し、結果を再確認する。
            3 => Ok(Status::NotFound),
            _ => Err(tr!(
                "アプリケーションフォルダに pasharu.app をインストールしてから設定してください。",
                "Install pasharu.app in the Applications folder to use this option.",
            )
            .into()),
        }
    }

    pub fn set(enabled: bool) -> Result<()> {
        let code = unsafe { pasharu_set_login(i32::from(enabled)) };
        if code != 0 {
            return Err(tr_format!(
                "ログイン項目を変更できませんでした。システム設定を確認してください（{code}）",
                "Couldn’t change Login Items. Check System Settings ({code})."
            )
            .into());
        }
        Ok(())
    }
}

#[cfg(windows)]
mod platform {
    use super::*;
    use std::{ffi::OsString, io::ErrorKind};
    use winreg::{enums::*, RegKey};

    // 現在のユーザーだけを対象にする。別の場所にインストールされたアプリは変更しない。
    const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
    const NAME: &str = "pasharu";

    fn command() -> Result<OsString> {
        let mut quoted = OsString::from("\"");
        quoted.push(std::env::current_exe()?);
        quoted.push("\"");
        Ok(quoted)
    }

    pub fn status() -> Result<Status> {
        let current = RegKey::predef(HKEY_CURRENT_USER);
        let value = current
            .open_subkey_with_flags(RUN, KEY_QUERY_VALUE)
            .and_then(|key| key.get_value::<OsString, _>(NAME));
        match value {
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(Status::Off),
            Err(e) => Err(e.into()),
            Ok(value) if value == command()? => Ok(Status::On),
            Ok(_) => Err(tr!(
                "別の場所にある pasharu がスタートアップに登録されています。",
                "Another copy of pasharu is registered for startup.",
            )
            .into()),
        }
    }

    pub fn set(enabled: bool) -> Result<()> {
        let current = RegKey::predef(HKEY_CURRENT_USER);
        if enabled {
            let (key, _) = current.create_subkey_with_flags(RUN, KEY_SET_VALUE)?;
            key.set_value(NAME, &command()?)?;
        } else {
            current
                .open_subkey_with_flags(RUN, KEY_SET_VALUE)?
                .delete_value(NAME)?;
        }
        Ok(())
    }
}

fn read(app: &AppHandle) -> Result<Status> {
    #[cfg(feature = "webview-test")]
    if let Some(value) = tauri::Manager::try_state::<MockLogin>(app) {
        return Ok(*crate::lock(&value.0));
    }
    let _ = app;
    platform::status()
}

#[tauri::command(async)]
pub fn login_status(app: AppHandle) -> std::result::Result<Status, String> {
    read(&app).map_err(|e| e.to_string())
}

#[cfg(feature = "webview-test")]
pub(crate) struct MockLogin(pub std::sync::Mutex<Status>);

pub(crate) fn set(app: &AppHandle, enabled: bool) -> Result<Status> {
    let current = read(app)?;
    if current.registered() == enabled {
        return Ok(current);
    }
    #[cfg(feature = "webview-test")]
    if let Some(value) = tauri::Manager::try_state::<MockLogin>(app) {
        let next = if enabled { Status::On } else { Status::Off };
        *crate::lock(&value.0) = next;
        return Ok(next);
    }
    platform::set(enabled)?;
    let next = read(app)?;
    if next.registered() != enabled {
        return Err(tr!(
            "自動起動の設定が反映されませんでした。OS の設定を確認してください。",
            "The startup setting didn’t take effect. Check your system settings.",
        )
        .into());
    }
    Ok(next)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 承認待ちは登録済みとして扱い繰り返し登録しない() {
        assert!(!Status::Off.registered());
        #[cfg(target_os = "macos")]
        assert!(!Status::NotFound.registered());
        assert!(Status::On.registered() && Status::Approval.registered());
    }
}
