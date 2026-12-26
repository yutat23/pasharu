//! 撮影・常駐・グローバルショートカットの設定。登録中はメインスレッドを待つため、
//! ショートカットの実行や状態表示で使うロックを保持したまま OS を呼ばない。

use std::sync::{Mutex, OnceLock};

use serde::{Deserialize, Serialize};
use tauri::{menu::MenuItem, AppHandle, Emitter, Manager, WebviewWindow};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut};

use crate::i18n::Language;
use crate::{lock, photo::Preferences, store::Store, Action, AppState, Result, ACTIONS, SHORTCUTS};

pub type Keys = [String; ACTIONS.len()];
type Active = [Option<Shortcut>; ACTIONS.len()];
const KEY: &str = "photo_preferences";

fn defaults() -> Keys {
    SHORTCUTS.map(str::to_string)
}

fn read_keys<'de, D: serde::Deserializer<'de>>(input: D) -> std::result::Result<Keys, D::Error> {
    let mut keys = Vec::<String>::deserialize(input)?;
    if keys.len() == 7 {
        // 一時停止の追加前に保存したスクロールと履歴の割り当てを引き継ぐ。
        keys.insert(5, String::new());
    }
    if keys.len() == 8 {
        // 履歴キーの前に追加。使用中の割り当てを優先し、重なった新しいキーだけを無効にする。
        for (index, key) in [(7, SHORTCUTS[7]), (8, SHORTCUTS[8])] {
            let value = if keys.iter().any(|k| k == key) { "" } else { key };
            keys.insert(index, value.to_string());
        }
    }
    keys.try_into().map_err(|_: Vec<String>| {
        serde::de::Error::custom(tr!("キーの件数が不正です", "Invalid shortcut count."))
    })
}

#[derive(Default, Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default, rename_all = "camelCase")]
pub struct Resident {
    pub background: bool,
    pub release_early: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
struct Config {
    #[serde(default)]
    language: Language,
    #[serde(flatten)]
    photo: Preferences,
    #[serde(default = "defaults", deserialize_with = "read_keys")]
    keys: Keys,
    #[serde(default)]
    resident: Resident,
}

impl Config {
    fn read(store: &Store) -> Result<Self> {
        let config: Self = serde_json::from_str(&store.setting(KEY)?.unwrap_or_else(|| "{}".into()))?;
        parse(&config.keys)?;
        Ok(config)
    }

    fn save(&self, store: &Store) -> Result<()> {
        store.set_setting(KEY, &serde_json::to_string(self)?)
    }
}

#[derive(Serialize)]
pub struct Binding {
    action: Action,
    label: &'static str,
    key: String,
    initial: &'static str,
    active: bool,
}

#[derive(Clone)]
struct State {
    config: Config,
    active: Active,
}

pub struct Settings {
    state: Mutex<State>,
    editing: Mutex<()>,
    menus: OnceLock<Vec<MenuItem<tauri::Wry>>>,
}

impl Settings {
    pub fn load(store: &Store) -> Self {
        let config = Config::read(store).unwrap_or_else(|e| {
            eprintln!("pasharu: 撮影設定を読み取れませんでした: {e}");
            Config {
                language: Language::default(),
                photo: Preferences {
                    output: crate::photo::Output::Edit,
                    ..Default::default()
                },
                keys: defaults(),
                resident: Resident::default(),
            }
        });
        Self {
            state: Mutex::new(State {
                config,
                active: [None; ACTIONS.len()],
            }),
            editing: Mutex::default(),
            menus: OnceLock::new(),
        }
    }

    pub fn photo(&self) -> Preferences {
        lock(&self.state).config.photo
    }

    pub fn resident(&self) -> Resident {
        lock(&self.state).config.resident
    }

    pub fn language(&self) -> Language {
        lock(&self.state).config.language
    }

    pub fn bindings(&self) -> Vec<Binding> {
        let current = lock(&self.state);
        ACTIONS
            .iter()
            .enumerate()
            .map(|(i, &(action, _, label))| Binding {
                action,
                label: label.get(),
                key: current.config.keys[i].clone(),
                initial: SHORTCUTS[i],
                active: current.active[i].is_some(),
            })
            .collect()
    }

    pub fn key(&self, action: Action) -> Option<String> {
        let i = ACTIONS.iter().position(|a| a.0 == action)?;
        let state = lock(&self.state);
        state.active[i].map(|_| state.config.keys[i].clone())
    }

    pub fn action(&self, shortcut: &Shortcut) -> Option<Action> {
        lock(&self.state)
            .active
            .iter()
            .position(|key| key.as_ref() == Some(shortcut))
            .map(|i| ACTIONS[i].0)
    }

    pub fn menu(&self, action: Action) -> Option<&MenuItem<tauri::Wry>> {
        self.menus.get()?.get(ACTIONS.iter().position(|a| a.0 == action)?)
    }

    pub fn register(&self, app: &AppHandle, menus: Vec<MenuItem<tauri::Wry>>) -> Result<()> {
        let _ = self.menus.set(menus);
        let keys = lock(&self.state).config.keys.clone();
        let mut active = parse(&keys)?;
        for (index, entry) in active.iter_mut().enumerate() {
            if let Some(key) = entry {
                if let Err(e) = app.global_shortcut().register(*key) {
                    eprintln!("pasharu: {} を登録できませんでした: {e}", keys[index]);
                    *entry = None;
                }
            }
        }
        lock(&self.state).active = active;
        self.refresh_menus();
        Ok(())
    }

    fn refresh_menus(&self) {
        let Some(items) = self.menus.get() else { return };
        for (binding, item) in self.bindings().into_iter().zip(items) {
            let key = binding.active.then_some(binding.key.as_str());
            if let Err(e) = item.set_accelerator(key) {
                eprintln!("pasharu: メニューのショートカットを更新できませんでした: {e}");
            }
        }
    }
}

// 英数字だけのキーを常駐アプリで占有しない。画面に表示する組み合わせのみに限定する。
fn parse(keys: &Keys) -> Result<Active> {
    let mut active = [None; ACTIONS.len()];
    for (index, value) in keys.iter().enumerate() {
        if value.is_empty() {
            continue;
        }
        let (prefix, key) = value.rsplit_once('+').unwrap_or(("", value));
        let special = (1..=20).any(|n| key == format!("F{n}")) || (cfg!(windows) && key == "PrintScreen");
        let letter = key.len() == 1 && key.bytes().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit());
        let modified = matches!(
            prefix,
            "Alt" | "Ctrl+Alt" | "Ctrl+Shift" | "Alt+Shift" | "Ctrl+Alt+Shift"
        ) || cfg!(target_os = "macos")
            && matches!(prefix, "Cmd+Shift" | "Cmd+Alt" | "Ctrl+Cmd");
        if !(modified && (special || letter) || special && value == key) {
            return Err(tr_format!(
                "「{}」のキーの組み合わせを確認してください",
                "Check the key combination for “{}”.",
                ACTIONS[index].2
            )
            .into());
        }
        let shortcut = value.parse::<Shortcut>()?;
        if let Some(other) = active.iter().position(|k| *k == Some(shortcut)) {
            return Err(tr_format!(
                "「{}」と「{}」に同じキーは設定できません",
                "“{}” and “{}” can’t share the same shortcut.",
                ACTIONS[other].2,
                ACTIONS[index].2
            )
            .into());
        }
        active[index] = Some(shortcut);
    }
    Ok(active)
}

/// 既存のキーの入れ替えは割り当てだけ変える。新しいキーを先に確保し、失敗時は巻き戻す。
fn exchange(
    current: &State,
    config: Config,
    mut change: impl FnMut(Shortcut, bool) -> Result<()>,
    persist: impl FnOnce(&Config) -> Result<()>,
) -> Result<State> {
    if current.config.keys == config.keys {
        persist(&config)?;
        return Ok(State {
            config,
            active: current.active,
        });
    }
    let mut active = parse(&config.keys)?;
    let mut undo = Vec::new();
    let result = (|| -> Result<()> {
        for (index, entry) in active.iter_mut().enumerate() {
            let Some(key) = *entry else { continue };
            if current.active.contains(&Some(key)) {
                continue;
            }
            if let Err(e) = change(key, true) {
                // 起動時から使えないキーがあっても、ほかのキーは変更できる。
                if config.keys[index] == current.config.keys[index] {
                    *entry = None;
                    continue;
                }
                return Err(tr_format!(
                    "「{}」の {} は登録できません。別のキーを選んでください。{e}",
                    "Couldn’t register “{}” with {}. Choose another shortcut. {e}",
                    ACTIONS[index].2,
                    config.keys[index]
                )
                .into());
            }
            undo.push((key, false));
        }
        for &key in current.active.iter().flatten() {
            if !active.contains(&Some(key)) {
                change(key, false)?;
                undo.push((key, true));
            }
        }
        persist(&config)
    })();
    if let Err(error) = result {
        let mut incomplete = false;
        for (key, on) in undo.into_iter().rev() {
            incomplete |= change(key, on).is_err();
        }
        if incomplete {
            return Err(tr_format!(
                "元のキーを一部復元できませんでした。再起動してください。{error}",
                "Some shortcuts couldn’t be restored. Restart pasharu. {error}",
            )
            .into());
        }
        return Err(error);
    }
    Ok(State { config, active })
}

#[tauri::command(async)]
pub fn set_preferences(
    window: WebviewWindow,
    prefs: Preferences,
    keys: Keys,
    resident: Resident,
    launch: Option<bool>,
    language: Language,
) -> std::result::Result<(), String> {
    if launch.is_some() && window.label() != "settings" {
        return Err(tr!(
            "自動起動は設定画面から変更してください",
            "Use Settings to change launch at login."
        )
        .into());
    }
    let app = window.app_handle();
    let state = app.state::<AppState>();
    let settings = &state.settings;
    let _editing = settings
        .editing
        .try_lock()
        .map_err(|_| tr!("設定の保存中です", "Settings are being saved."))?;
    let before = lock(&settings.state).clone();
    let mut approval = false;
    let new = exchange(
        &before,
        Config {
            language,
            photo: prefs,
            keys,
            resident,
        },
        |key, on| {
            if on {
                app.global_shortcut().register(key)?;
            } else {
                app.global_shortcut().unregister(key)?;
            }
            Ok(())
        },
        |cfg| {
            cfg.save(&state.store)?;
            // 明示的に変更した場合だけ登録する。OS が拒否したら設定とキーを元に戻す。
            if let Some(enabled) = launch {
                match crate::login::set(app, enabled) {
                    Ok(result) => approval = result == crate::login::Status::Approval,
                    Err(e) => {
                        before.config.save(&state.store)?;
                        return Err(e);
                    }
                }
            }
            Ok(())
        },
    )
    .map_err(|e| e.to_string())?;
    let changed = before.active != new.active;
    *lock(&settings.state) = new;
    if before.config.photo.output != prefs.output {
        if let Some(last) = lock(&state.last_region).as_mut() {
            last.output = prefs.output;
        }
        if let Some(last) = lock(&state.last_window).as_mut() {
            last.output = prefs.output;
        }
    }
    if before.config.language != language && language.apply() {
        crate::refresh_tray_language(app);
        let _ = app.emit("language-changed", crate::i18n::ui_language());
    }
    if changed {
        settings.refresh_menus();
    }
    if approval {
        use tauri_plugin_dialog::DialogExt;
        app.dialog()
            .message(tr!(
                "システム設定の「ログイン項目」で pasharu の起動を許可してください。",
                "Allow pasharu under Login Items in System Settings.",
            ))
            .title("pasharu")
            .show(|_| {});
    }
    app.emit("status-changed", ()).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn original() -> State {
        let config = Config {
            language: Language::default(),
            keys: defaults(),
            photo: Preferences::default(),
            resident: Resident::default(),
        };
        State {
            active: parse(&config.keys).unwrap(),
            config,
        }
    }

    #[test]
    fn 英数字だけの常駐や重複は禁止し無効化とファンクションキーは許可する() {
        let mut keys = defaults();
        for value in ["A", "4", "Ctrl+C", "Shift+P", "Ctrl+Alt+", "Alt++", "+F1", "F21"] {
            keys[0] = value.into();
            assert!(parse(&keys).is_err());
        }
        keys[0] = keys[2].clone();
        assert!(parse(&keys).is_err());
        keys[0].clear();
        keys[1].clear();
        keys[2] = "F12".into();
        keys[3] = "Ctrl+Alt+Shift+F20".into();
        #[cfg(windows)]
        {
            keys[4] = "PrintScreen".into();
        }
        assert!(parse(&keys).is_ok());
    }

    #[test]
    fn 交換は再登録不要で解除した分だけ解放する() -> Result<()> {
        let current = original();
        let mut new = current.config.clone();
        new.keys.swap(0, 1);
        new.keys[4].clear();
        let mut calls = vec![];
        let next = exchange(
            &current,
            new,
            |key, on| {
                calls.push((key, on));
                Ok(())
            },
            |_| Ok(()),
        )?;
        assert_eq!(calls, [(current.active[4].unwrap(), false)]);
        assert_eq!(next.active[0], current.active[1]);
        assert_eq!(next.active[1], current.active[0]);
        assert_eq!(next.active[4], None);
        Ok(())
    }

    #[test]
    fn 登録失敗時は追加分だけ戻して設定を書き込まない() {
        let current = original();
        let mut new = current.config.clone();
        new.keys[0] = "F8".into();
        new.keys[2] = "F9".into();
        let mut calls = vec![];
        let add = "F8".parse::<Shortcut>().unwrap();
        let fail = "F9".parse::<Shortcut>().unwrap();
        let result = exchange(
            &current,
            new,
            |key, on| {
                calls.push((key, on));
                if key == fail {
                    return Err("busy".into());
                }
                Ok(())
            },
            |_| panic!(),
        );
        assert!(result.is_err());
        assert_eq!(calls, [(add, true), (fail, true), (add, false)]);
    }

    #[test]
    fn 設定の保存に失敗したら解除したキーも再登録する() {
        let current = original();
        let mut new = current.config.clone();
        new.keys[4] = "F10".into();
        let mut actual: std::collections::HashSet<_> = current.active.iter().flatten().copied().collect();
        let before = actual.clone();
        let result = exchange(
            &current,
            new,
            |key, on| {
                if on {
                    assert!(actual.insert(key));
                } else {
                    assert!(actual.remove(&key));
                }
                Ok(())
            },
            |_| Err("disk".into()),
        );
        assert!(result.is_err());
        assert_eq!(actual, before);
    }

    #[test]
    fn 一時停止の追加前に割り当てたキーを変更しない() -> Result<()> {
        let cfg: Config =
            serde_json::from_str(r#"{"keys":["F9","","Ctrl+Alt+8","F11","F16","Ctrl+Alt+S","Ctrl+Alt+B"]}"#)?;
        assert_eq!(cfg.keys[4], "F16");
        assert_eq!(cfg.keys[5], "");
        assert_eq!(cfg.keys[6], "Ctrl+Alt+S");
        assert_eq!(cfg.keys[9], "Ctrl+Alt+B");
        assert!(parse(&cfg.keys).is_ok());
        assert!(serde_json::from_str::<Config>(r#"{"keys":["F9"]}"#).is_err());
        Ok(())
    }

    #[test]
    fn ウィンドウ撮影のキーと重なった旧設定と履歴キーを維持する() -> Result<()> {
        let mut keys = defaults().to_vec();
        keys.drain(7..9);
        keys[0] = SHORTCUTS[7].into();
        keys[7] = "F16".into();
        let cfg: Config = serde_json::from_value(serde_json::json!({"keys":keys, "output":"copyOnly"}))?;
        assert_eq!(cfg.keys[0], SHORTCUTS[7]);
        assert_eq!(cfg.keys[7], "");
        assert_eq!(cfg.keys[8], SHORTCUTS[8]);
        assert_eq!(cfg.keys[9], "F16");
        assert_eq!(cfg.photo.output, crate::photo::Output::CopyOnly);
        parse(&cfg.keys)?;
        Ok(())
    }

    #[test]
    fn 初期値と旧設定を読み込み再起動後も撮影方法とキーを保持する() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let store = Store::open(dir.path())?;
        assert_eq!(Config::read(&store)?, original().config);
        store.set_setting(KEY, r#"{"output":"historyOnly","quick":true,"preview":false}"#)?;
        let mut cfg = Config::read(&store)?;
        assert_eq!(cfg.keys, defaults());
        assert_eq!(cfg.resident, Resident::default());
        assert_eq!(cfg.language, Language::System);
        cfg.language = Language::En;
        cfg.resident = Resident {
            background: true,
            release_early: true,
        };
        assert_eq!(cfg.photo.output, crate::photo::Output::HistoryOnly);
        assert!(cfg.photo.quick && !cfg.photo.preview);
        cfg.keys[0] = "Ctrl+Shift+F16".to_owned();
        cfg.keys[1].clear();
        cfg.save(&store)?;
        drop(store);
        assert_eq!(Config::read(&Store::open(dir.path())?)?, cfg);
        Ok(())
    }
}
