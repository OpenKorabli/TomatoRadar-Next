use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::Ordering;

use tauri::{AppHandle, Manager, State};
use tauri_plugin_dialog::DialogExt;
use tomato_replay::{Client, Roster};
use tomato_stats::{Region, Stats};

use crate::catalog::{self, CatalogInfo};
use crate::detection::{self, GameDirectoryInspection};
use crate::monitor::{self, LiveMatch};
use crate::preferences::{self, Preferences};
use crate::profile_links::{self, ProfileSite};
use crate::replay;
use crate::ships::ShipInfo;
use crate::AppState;

#[derive(Debug, Clone, Copy)]
enum DialogKind {
    Replay,
    Directory,
}

/// Normalizes the UI locale into one of the six supported dialog languages.
fn normalize_dialog_locale(locale: Option<&str>) -> &'static str {
    let Some(locale) = locale else {
        return "zh-CN";
    };
    let locale = locale.trim().to_ascii_lowercase();
    if locale.starts_with("zh") {
        if ["hant", "tw", "hk", "mo"]
            .iter()
            .any(|part| locale.contains(part))
        {
            return "zh-TW";
        }
        return "zh-CN";
    }
    for supported in ["en", "ja", "de", "es"] {
        if locale.starts_with(supported) {
            return supported;
        }
    }
    "zh-CN"
}

fn dialog_title(kind: DialogKind, locale: &str) -> &'static str {
    match (kind, locale) {
        (DialogKind::Replay, "zh-TW") => "選擇重播或陣容檔案",
        (DialogKind::Replay, "en") => "Choose a replay or roster file",
        (DialogKind::Replay, "ja") => "リプレイまたは陣容ファイルを選択",
        (DialogKind::Replay, "de") => "Replay- oder Aufstellungsdatei wählen",
        (DialogKind::Replay, "es") => "Elegir una repetición o lista",
        (DialogKind::Replay, _) => "选择回放或阵容文件",
        (DialogKind::Directory, "zh-TW") => "選擇遊戲資料夾或重播資料夾",
        (DialogKind::Directory, "en") => "Choose a game or replay folder",
        (DialogKind::Directory, "ja") => "ゲームまたはリプレイのフォルダーを選択",
        (DialogKind::Directory, "de") => "Spiel- oder Replay-Ordner wählen",
        (DialogKind::Directory, "es") => "Elegir una carpeta de juego o repeticiones",
        (DialogKind::Directory, _) => "选择游戏目录或回放文件夹",
    }
}

fn replay_filter_name(locale: &str) -> &'static str {
    match locale {
        "zh-TW" => "重播與陣容檔案",
        "en" => "Replay and roster files",
        "ja" => "リプレイと陣容ファイル",
        "de" => "Replay- und Aufstellungsdateien",
        "es" => "Repeticiones y listas",
        _ => "回放与阵容文件",
    }
}

/// Opens a replay or arena JSON file using extension-based client detection.
#[tauri::command(rename_all = "camelCase")]
pub async fn open_replay(path: String, client: Client) -> Result<Roster, String> {
    tauri::async_runtime::spawn_blocking(move || replay::open_replay_at(Path::new(&path), client))
        .await
        .map_err(|error| format!("读取回放失败：{error}"))?
}

/// Polls a directory once for a new live roster.
#[tauri::command(rename_all = "camelCase")]
pub async fn poll_live(
    directory: String,
    client: Client,
    previous: Option<String>,
    auto_region: Option<bool>,
) -> Result<Option<LiveMatch>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        monitor::poll_live_once_detected(
            Path::new(&directory),
            client,
            previous.as_deref(),
            auto_region.unwrap_or(false),
        )
    })
    .await
    .map_err(|error| format!("监控读取失败：{error}"))?
}

/// Resolves the installed game client from a selected game or replay folder.
///
/// Only fixed executable names in the selected folder and a bounded chain of
/// parents are checked. Nothing is executed and no file is written.
#[tauri::command(rename_all = "camelCase")]
pub async fn inspect_game_directory(directory: String) -> Result<GameDirectoryInspection, String> {
    tauri::async_runtime::spawn_blocking(move || {
        detection::inspect_game_directory(Path::new(&directory))
    })
    .await
    .map_err(|error| format!("无法识别游戏目录：{error}"))
}

/// Reads public player statistics, only after the user opted in to networking.
#[tauri::command(rename_all = "camelCase")]
pub async fn player_stats(
    state: State<'_, AppState>,
    region: Region,
    name: String,
    account_id: Option<String>,
    ship_id: Option<String>,
) -> Result<Stats, String> {
    if !state.network_enabled.load(Ordering::Relaxed) {
        return Err("联网战绩查询未开启。请在设置中明确开启后再试。".to_owned());
    }
    let service = state.stats.clone();
    service
        .fetch(region, &name, account_id.as_deref(), ship_id.as_deref())
        .await
        .map_err(|error| error.to_string())
}

/// Opens the native replay-file picker.
#[tauri::command(rename_all = "camelCase")]
pub async fn pick_replay_file(
    app: AppHandle,
    locale: Option<String>,
) -> Result<Option<String>, String> {
    let dialog_locale = normalize_dialog_locale(locale.as_deref());
    tauri::async_runtime::spawn_blocking(move || {
        let mut dialog = app
            .dialog()
            .file()
            .set_title(dialog_title(DialogKind::Replay, dialog_locale));
        if let Some(window) = app.get_webview_window("main") {
            dialog = dialog.set_parent(&window);
        }
        dialog
            .add_filter(
                replay_filter_name(dialog_locale),
                &["wowsreplay", "korablireplay", "json"],
            )
            .blocking_pick_file()
            .and_then(|file| file.into_path().ok())
            .map(|path| path.to_string_lossy().into_owned())
    })
    .await
    .map_err(|error| format!("无法打开文件选择器：{error}"))
}

/// Opens the native directory picker.
#[tauri::command(rename_all = "camelCase")]
pub async fn pick_directory(
    app: AppHandle,
    locale: Option<String>,
) -> Result<Option<String>, String> {
    let dialog_locale = normalize_dialog_locale(locale.as_deref());
    tauri::async_runtime::spawn_blocking(move || {
        let mut dialog = app
            .dialog()
            .file()
            .set_title(dialog_title(DialogKind::Directory, dialog_locale));
        if let Some(window) = app.get_webview_window("main") {
            dialog = dialog.set_parent(&window);
        }
        dialog
            .blocking_pick_folder()
            .and_then(|file| file.into_path().ok())
            .map(|path| path.to_string_lossy().into_owned())
    })
    .await
    .map_err(|error| format!("无法打开目录选择器：{error}"))
}

/// Loads persisted preferences.
#[tauri::command(rename_all = "camelCase")]
pub fn load_preferences(state: State<'_, AppState>) -> Preferences {
    preferences::load(&state.config_dir)
}

/// Persists preferences and applies the network flag immediately.
#[tauri::command(rename_all = "camelCase")]
pub fn save_preferences(
    state: State<'_, AppState>,
    preferences: Preferences,
) -> Result<(), String> {
    preferences::save(&state.config_dir, &preferences)?;
    state
        .network_enabled
        .store(preferences.network_enabled, Ordering::Relaxed);
    Ok(())
}

/// Returns the active localized ship catalog for a client.
#[tauri::command(rename_all = "camelCase")]
pub fn ship_catalog(state: State<'_, AppState>, client: Client) -> HashMap<String, ShipInfo> {
    catalog::effective_ships(&state.config_dir, client)
}

/// Returns the currently active catalog summary without touching the network.
#[tauri::command(rename_all = "camelCase")]
pub async fn catalog_info(
    state: State<'_, AppState>,
    client: Client,
) -> Result<CatalogInfo, String> {
    let config_dir = state.config_dir.clone();
    Ok(catalog::info(&config_dir, client))
}

/// Downloads and installs the latest catalog for a client after explicit user action.
#[tauri::command(rename_all = "camelCase")]
pub async fn refresh_catalog(
    state: State<'_, AppState>,
    client: Client,
) -> Result<CatalogInfo, String> {
    let config_dir = state.config_dir.clone();
    catalog::refresh(&config_dir, client)
        .await
        .map_err(|error| error.to_string())
}

/// Opens one allowlisted public profile page in the default browser.
///
/// The interface supplies only the loaded replay client, the effective region,
/// a fixed destination, a numeric account id and the nickname. The URL is
/// assembled and validated on this side. Nothing is opened until the user
/// activates a destination, and an offline replay with a valid account id is
/// enough.
#[tauri::command(rename_all = "camelCase")]
pub async fn open_player_profile(
    client: Client,
    region: Region,
    destination: ProfileSite,
    account_id: String,
    name: String,
) -> Result<(), String> {
    let url = profile_links::profile_url(client, region, destination, &account_id, &name)
        .map_err(|error| error.to_string())?;
    tauri::async_runtime::spawn_blocking(move || profile_links::open_in_default_browser(&url))
        .await
        .map_err(|error| format!("无法打开外部浏览器：{error}"))?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dialog_locales_cover_every_supported_language() {
        assert_eq!(normalize_dialog_locale(None), "zh-CN");
        assert_eq!(normalize_dialog_locale(Some("zh-CN")), "zh-CN");
        assert_eq!(normalize_dialog_locale(Some("zh-TW")), "zh-TW");
        assert_eq!(normalize_dialog_locale(Some("zh-Hant-HK")), "zh-TW");
        assert_eq!(normalize_dialog_locale(Some("zh-Hans-SG")), "zh-CN");
        assert_eq!(normalize_dialog_locale(Some("en-US")), "en");
        assert_eq!(normalize_dialog_locale(Some("ja-JP")), "ja");
        assert_eq!(normalize_dialog_locale(Some("de-AT")), "de");
        assert_eq!(normalize_dialog_locale(Some("es-MX")), "es");
        assert_eq!(normalize_dialog_locale(Some("fr-FR")), "zh-CN");
    }

    #[test]
    fn dialog_captions_are_localized_and_non_empty() {
        for locale in ["zh-CN", "zh-TW", "en", "ja", "de", "es"] {
            for kind in [DialogKind::Replay, DialogKind::Directory] {
                assert!(!dialog_title(kind, locale).is_empty());
            }
            assert!(!replay_filter_name(locale).is_empty());
        }
        assert_eq!(
            dialog_title(DialogKind::Replay, "de"),
            "Replay- oder Aufstellungsdatei wählen"
        );
        assert_eq!(replay_filter_name("es"), "Repeticiones y listas");
    }
}
