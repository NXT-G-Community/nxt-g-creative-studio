//! The settings of the application, in `app_config_dir()/settings.json`, and what the launcher shows about it.
use std::{
    path::PathBuf,
    sync::{Mutex, PoisonError},
};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, State};

use crate::{brand, error::Result, setup::install, state::AppState, updates, workspaces::write_private_json};

#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    #[default]
    System,
    Light,
    Dark,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub theme: Theme,
    pub check_updates: bool,
    /// The launcher has shown that Claude is connected. It does so once.
    pub claude_welcomed: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self { theme: Theme::System, check_updates: true, claude_welcomed: false }
    }
}

pub struct SettingsStore {
    path: PathBuf,
    current: Mutex<Settings>,
}

impl SettingsStore {
    /// A file that cannot be read counts as missing: no setting is worth a failed start.
    pub fn load(path: PathBuf) -> Self {
        let stored = std::fs::read(&path).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok());
        Self { path, current: Mutex::new(stored.unwrap_or_default()) }
    }

    pub fn get(&self) -> Settings {
        self.current.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    pub fn change(&self, change: impl FnOnce(&mut Settings)) -> Result<()> {
        let mut current = self.current.lock().unwrap_or_else(PoisonError::into_inner);
        let mut next = current.clone();
        change(&mut next);
        if next != *current {
            write_private_json(&self.path, &next)?;
            *current = next;
        }
        Ok(())
    }
}

#[derive(Serialize)]
pub struct AppInfo {
    version: &'static str,
    theme: Theme,
    autostart: bool,
    autostart_supported: bool,
    check_updates: bool,
    /// Only a copy that the setup installed and that knows an address can replace itself.
    updates_available_here: bool,
}

#[tauri::command]
pub fn app_info(state: State<'_, AppState>) -> AppInfo {
    let settings = state.settings.get();
    let program = std::env::current_exe().unwrap_or_default();
    AppInfo {
        version: brand::VERSION,
        theme: settings.theme,
        autostart: cfg!(windows) && install::autostart(&program),
        autostart_supported: cfg!(windows),
        check_updates: settings.check_updates,
        updates_available_here: updates::available(),
    }
}

#[derive(Deserialize)]
pub struct Change {
    theme: Option<Theme>,
    autostart: Option<bool>,
    check_updates: Option<bool>,
}

#[tauri::command]
pub fn change_settings(app: AppHandle, state: State<'_, AppState>, change: Change) -> Result<AppInfo> {
    if let Some(on) = change.autostart {
        install::set_autostart(&std::env::current_exe()?, on)?;
    }
    state.settings.change(|s| {
        s.theme = change.theme.unwrap_or(s.theme);
        s.check_updates = change.check_updates.unwrap_or(s.check_updates);
    })?;
    if change.check_updates == Some(true) {
        updates::check_soon(&app);
    }
    Ok(app_info(state))
}

#[tauri::command]
pub fn claude_seen(state: State<'_, AppState>) -> Result<()> {
    state.settings.change(|s| s.claude_welcomed = true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_survive_a_restart_and_a_damaged_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let store = SettingsStore::load(path.clone());
        assert_eq!(store.get(), Settings::default());
        store.change(|s| s.theme = Theme::Dark).unwrap();
        assert_eq!(SettingsStore::load(path.clone()).get().theme, Theme::Dark);
        std::fs::write(&path, r#"{"theme":"light"}"#).unwrap();
        assert_eq!(SettingsStore::load(path.clone()).get(), Settings { theme: Theme::Light, ..Settings::default() });
        std::fs::write(&path, "{").unwrap();
        assert_eq!(SettingsStore::load(path).get(), Settings::default());
    }
}
