use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::Ordering;

use serde::Deserialize;
use tauri::ipc::Channel;
use tauri::{AppHandle, Manager, State};
use tauri_plugin_dialog::DialogExt;
use tomato_replay::{Client, Roster};
use tomato_stats::{Region, Stats};

use crate::catalog::{self, CatalogInfo};
use crate::detection::{self, GameDirectoryInspection};
use crate::feedback::{self, AboutLink, FeedbackSite};
use crate::game_text::{GameTextRequest, GameTextResponse};
use crate::game_text_download::{
    self, BatchDownloadResult, CommunityMirror, CommunityTransport, DownloadOutcome, UpdateSummary,
};
use crate::game_text_mirrors::MirrorPriorities;
use crate::game_text_store::{
    self, GameTextErrorCode, GameTextOverview, ImportFileResult, ManagedFileInfo, ManagedSource,
    SourceOrder,
};
use crate::lan_share::LanShareStatus;
use crate::monitor::{self, LiveMatch};
use crate::preferences::{self, Language, Preferences};
use crate::profile_links::{self, ProfileSite};
use crate::progress::{sink_from_channel, TransferProgress};
use crate::replay;
use crate::ships::ShipInfo;
use crate::tray;
use crate::AppState;

/// The package controls application updates independently of data downloads.
#[tauri::command]
pub fn store_managed_updates() -> bool {
    cfg!(feature = "msix")
}

#[derive(Debug, Clone, Copy)]
enum DialogKind {
    Replay,
    Directory,
}

/// Normalizes the UI locale into one of the seven supported dialog languages.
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
    for supported in ["en", "ja", "de", "es", "ru"] {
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
        (DialogKind::Replay, "ru") => "Выберите файл реплея или списка",
        (DialogKind::Replay, _) => "选择回放或阵容文件",
        (DialogKind::Directory, "zh-TW") => "選擇遊戲資料夾或重播資料夾",
        (DialogKind::Directory, "en") => "Choose a game or replay folder",
        (DialogKind::Directory, "ja") => "ゲームまたはリプレイのフォルダーを選択",
        (DialogKind::Directory, "de") => "Spiel- oder Replay-Ordner wählen",
        (DialogKind::Directory, "es") => "Elegir una carpeta de juego o repeticiones",
        (DialogKind::Directory, "ru") => "Выберите папку игры или реплеев",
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
        "ru" => "Реплеи и списки",
        _ => "回放与阵容文件",
    }
}

fn mo_dialog_title(locale: &str) -> &'static str {
    match locale {
        "zh-TW" => "選擇遊戲文本檔案（.mo）",
        "en" => "Choose a game text file (.mo)",
        "ja" => "ゲームテキストファイル（.mo）を選択",
        "de" => "Spieltextdatei (.mo) wählen",
        "es" => "Elegir un archivo de texto del juego (.mo)",
        "ru" => "Выберите файл текста игры (.mo)",
        _ => "选择游戏文本文件（.mo）",
    }
}

fn mo_filter_name(locale: &str) -> &'static str {
    match locale {
        "zh-TW" => "MO 翻譯檔案",
        "en" => "MO translation files",
        "ja" => "MO 翻訳ファイル",
        "de" => "MO-Übersetzungsdateien",
        "es" => "Archivos de traducción MO",
        "ru" => "Файлы перевода MO",
        _ => "MO 翻译文件",
    }
}

fn explicit_game_language(language: Language) -> Result<tomato_game_l10n::GameLanguage, String> {
    if language == Language::Auto {
        return Err(GameTextErrorCode::Unsupported.code().to_owned());
    }
    Ok(crate::game_text::game_language(language))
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

/// Discovers production installs and checks saved paths off the UI thread.
#[tauri::command]
pub async fn list_game_directories(
    saved: Vec<String>,
) -> Result<crate::directories::DirectoryList, String> {
    tauri::async_runtime::spawn_blocking(move || crate::directories::discover(saved))
        .await
        .map_err(|error| error.to_string())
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
    state.set_close_behavior(preferences.close_behavior);
    Ok(())
}

/// Shows, unminimizes and focuses the main window.
#[tauri::command(rename_all = "camelCase")]
pub fn show_main_window(app: AppHandle) {
    tray::reveal_main(&app);
}

/// Hides the main window only while the native tray is available.
#[tauri::command(rename_all = "camelCase")]
pub fn hide_main_window(app: AppHandle) -> Result<(), String> {
    tray::hide_main(&app)
}

/// Explicit application exit that bypasses the ordinary close prompt.
#[tauri::command(rename_all = "camelCase")]
pub fn quit_app(app: AppHandle) {
    tray::request_exit(&app);
}

/// Mirrors the resolved UI locale and real monitoring state into the native
/// tray tooltip and menu labels.
#[tauri::command(rename_all = "camelCase")]
pub fn sync_tray(state: State<'_, AppState>, locale: String, monitoring_active: bool) {
    state.tray.sync(&locale, monitoring_active);
}

/// Returns current LAN companion server status and available local IPv4 interfaces.
#[tauri::command(rename_all = "camelCase")]
pub fn lan_share_status(state: State<'_, AppState>) -> LanShareStatus {
    state.lan_share.status()
}

/// Enables, disables or reconfigures the read-only LAN companion server.
#[tauri::command(rename_all = "camelCase")]
pub fn lan_share_configure(
    state: State<'_, AppState>,
    enabled: bool,
    port: u16,
    token: Option<String>,
) -> Result<LanShareStatus, String> {
    state.lan_share.configure(enabled, port, token)
}

/// Rotates the active LAN companion access token immediately.
#[tauri::command(rename_all = "camelCase")]
pub fn lan_share_rotate_token(state: State<'_, AppState>) -> Result<LanShareStatus, String> {
    state.lan_share.rotate_token()
}

/// Publishes the latest serialized match snapshot to LAN companion viewers.
#[tauri::command(rename_all = "camelCase")]
pub fn lan_share_update_snapshot(
    state: State<'_, AppState>,
    snapshot_json: String,
) -> Result<(), String> {
    serde_json::from_str::<serde_json::Value>(&snapshot_json)
        .map_err(|error| format!("invalid snapshot json: {error}"))?;
    state.lan_share.update_snapshot(snapshot_json);
    Ok(())
}

/// Opens one fixed feedback destination in the default browser.
#[tauri::command(rename_all = "camelCase")]
pub async fn open_feedback_link(site: FeedbackSite) -> Result<(), String> {
    feedback::open_feedback(site).await
}

/// Opens one fixed project or origin link in the default browser.
#[tauri::command(rename_all = "camelCase")]
pub async fn open_about_link(link: AboutLink) -> Result<(), String> {
    feedback::open_about_link(link).await
}

/// Returns the active localized ship catalog for a client.
#[tauri::command(rename_all = "camelCase")]
pub fn ship_catalog(state: State<'_, AppState>, client: Client) -> HashMap<String, ShipInfo> {
    catalog::effective_ships(&state.config_dir, client)
}

/// Returns only the game text needed for one roster, reading the installed
/// client's files off the UI thread. A missing or corrupt game file yields an
/// empty field for that entry and never fails the command.
#[tauri::command(rename_all = "camelCase")]
pub async fn game_text(
    state: State<'_, AppState>,
    request: GameTextRequest,
) -> Result<GameTextResponse, String> {
    let cache = state.game_text.clone();
    tauri::async_runtime::spawn_blocking(move || cache.resolve(&request))
        .await
        .map_err(|error| format!("读取游戏文本失败：{error}"))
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
    channel: Channel<TransferProgress>,
) -> Result<CatalogInfo, String> {
    let config_dir = state.config_dir.clone();
    let progress = sink_from_channel(channel);
    catalog::refresh_progress(&config_dir, client, Some(&progress))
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

/// Returns managed and local game text status without touching the network.
#[tauri::command(rename_all = "camelCase")]
pub async fn game_text_status(state: State<'_, AppState>) -> Result<GameTextOverview, String> {
    let config_dir = state.config_dir.clone();
    tauri::async_runtime::spawn_blocking(move || game_text_store::overview(&config_dir))
        .await
        .map_err(|_| GameTextErrorCode::Read.code().to_owned())
}

/// Replaces the source order and enabled flags for one client and language.
/// `null` restores the default order and enables every source without deleting
/// any managed data.
#[tauri::command(rename_all = "camelCase")]
pub async fn set_game_text_sources(
    state: State<'_, AppState>,
    client: Client,
    language: Language,
    order: Option<Vec<SourceOrder>>,
) -> Result<(), String> {
    let language = explicit_game_language(language)?;
    let config_dir = state.config_dir.clone();
    let cache = state.game_text.clone();
    tauri::async_runtime::spawn_blocking(move || {
        game_text_store::set_sources(&config_dir, client, language, order)
    })
    .await
    .map_err(|_| GameTextErrorCode::Storage.code().to_owned())?
    .map_err(|error| error.code().to_owned())?;
    cache.invalidate();
    Ok(())
}

/// Returns the region default, saved global order and per-language overrides
/// for MK community download nodes. Loading never touches the network or any
/// downloaded game text file.
#[tauri::command(rename_all = "camelCase")]
pub async fn get_game_text_mirror_priorities(
    state: State<'_, AppState>,
) -> Result<MirrorPriorities, String> {
    let config_dir = state.config_dir.clone();
    tauri::async_runtime::spawn_blocking(move || crate::game_text_mirrors::priorities(&config_dir))
        .await
        .map_err(|_| GameTextErrorCode::Read.code().to_owned())
}

/// Saves a complete global or per-language download node order. `language =
/// null` addresses the global order; `order = null` restores the region
/// default or makes one language follow the global order. Invalid input is
/// rejected without changing the stored configuration.
#[tauri::command(rename_all = "camelCase")]
pub async fn set_game_text_mirror_priority(
    state: State<'_, AppState>,
    language: Option<String>,
    order: Option<Vec<String>>,
) -> Result<MirrorPriorities, String> {
    let config_dir = state.config_dir.clone();
    tauri::async_runtime::spawn_blocking(move || {
        crate::game_text_mirrors::set_priority(&config_dir, language.as_deref(), order)
    })
    .await
    .map_err(|_| GameTextErrorCode::Storage.code().to_owned())?
    .map_err(|error| error.code().to_owned())
}

/// Downloads or updates one language from its fixed official or community
/// source after an explicit user action. Only the managed download file for
/// that client and language is written.
#[tauri::command(rename_all = "camelCase")]
pub async fn download_game_text(
    state: State<'_, AppState>,
    client: Client,
    language: Language,
    mirror: Option<CommunityMirror>,
    channel: Channel<TransferProgress>,
) -> Result<DownloadOutcome, String> {
    let language = explicit_game_language(language)?;
    let mirror = mirror.unwrap_or_default();
    let config_dir = state.config_dir.clone();
    let cache = state.game_text.clone();
    let transport = CommunityTransport::http().map_err(|error| error.code().to_owned())?;
    let progress = sink_from_channel(channel);
    let outcome = game_text_download::download_with_progress(
        &config_dir,
        client,
        language,
        mirror,
        &transport,
        Some(&progress),
    )
    .await
    .map_err(|error| error.code().to_owned())?;
    cache.invalidate();
    Ok(outcome)
}

/// One language requested by a bulk download action.
#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GameTextBatchItem {
    pub language: Language,
    #[serde(default)]
    pub mirror: Option<CommunityMirror>,
}

/// Downloads or updates several languages of one client in one batch.
///
/// The native side shares official game resolution, manifest and archive
/// indexes across the official languages of this batch, keeps one lock per
/// language, and reports one result for every requested language. Progress
/// still arrives per language on the single channel.
#[tauri::command(rename_all = "camelCase")]
pub async fn download_game_text_batch(
    state: State<'_, AppState>,
    client: Client,
    items: Vec<GameTextBatchItem>,
    channel: Channel<TransferProgress>,
) -> Result<Vec<BatchDownloadResult>, String> {
    let mut parsed = Vec::with_capacity(items.len());
    for item in items {
        let language = explicit_game_language(item.language)?;
        parsed.push((language, item.mirror.unwrap_or_default()));
    }
    let config_dir = state.config_dir.clone();
    let cache = state.game_text.clone();
    let transport = CommunityTransport::http().map_err(|error| error.code().to_owned())?;
    let progress = sink_from_channel(channel);
    let results = game_text_download::download_batch_with_progress(
        &config_dir,
        client,
        &parsed,
        &transport,
        Some(&progress),
    )
    .await;
    if results
        .iter()
        .any(|item| item.outcome.as_ref().is_some_and(|outcome| outcome.updated))
    {
        cache.invalidate();
    }
    Ok(results)
}

/// Opens the native `.mo` picker and imports the chosen original file into
/// the managed import slot for one explicit client and language.
///
/// The webview supplies no path: the backend picker returns the selected file
/// directly to this command, which only reads the original and writes the
/// managed copy. The original and game files stay untouched.
#[tauri::command(rename_all = "camelCase")]
pub async fn import_game_text(
    app: AppHandle,
    state: State<'_, AppState>,
    client: Client,
    language: Language,
    locale: Option<String>,
) -> Result<Option<ManagedFileInfo>, String> {
    let language = explicit_game_language(language)?;
    let config_dir = state.config_dir.clone();
    let cache = state.game_text.clone();
    let dialog_locale = normalize_dialog_locale(locale.as_deref());
    let picked = tauri::async_runtime::spawn_blocking(move || {
        let mut dialog = app
            .dialog()
            .file()
            .set_title(mo_dialog_title(dialog_locale));
        if let Some(window) = app.get_webview_window("main") {
            dialog = dialog.set_parent(&window);
        }
        dialog
            .add_filter(mo_filter_name(dialog_locale), &["mo"])
            .blocking_pick_file()
            .and_then(|file| file.into_path().ok())
    })
    .await
    .map_err(|_| GameTextErrorCode::Picker.code().to_owned())?;
    let Some(path) = picked else {
        return Ok(None);
    };
    let _guard = game_text_store::lock_file(client, language, ManagedSource::Import).await;
    let info = tauri::async_runtime::spawn_blocking(move || {
        game_text_store::import_file(&config_dir, client, language, &path)
    })
    .await
    .map_err(|_| GameTextErrorCode::Storage.code().to_owned())?
    .map_err(|error| error.code().to_owned())?;
    cache.invalidate();
    Ok(Some(info))
}

/// Opens the native multi-file `.mo` picker and imports every chosen file as a
/// separate managed import source.
///
/// The webview supplies no paths. Each failed file is reported with a stable
/// error code and does not stop the remaining files. Cancelling returns an
/// empty list.
#[tauri::command(rename_all = "camelCase")]
pub async fn import_game_text_files(
    app: AppHandle,
    state: State<'_, AppState>,
    client: Client,
    language: Language,
    locale: Option<String>,
) -> Result<Vec<ImportFileResult>, String> {
    let language = explicit_game_language(language)?;
    let config_dir = state.config_dir.clone();
    let cache = state.game_text.clone();
    let dialog_locale = normalize_dialog_locale(locale.as_deref());
    let picked = tauri::async_runtime::spawn_blocking(move || {
        let mut dialog = app
            .dialog()
            .file()
            .set_title(mo_dialog_title(dialog_locale));
        if let Some(window) = app.get_webview_window("main") {
            dialog = dialog.set_parent(&window);
        }
        dialog
            .add_filter(mo_filter_name(dialog_locale), &["mo"])
            .blocking_pick_files()
            .map(|files| {
                files
                    .into_iter()
                    .filter_map(|file| file.into_path().ok())
                    .collect::<Vec<_>>()
            })
    })
    .await
    .map_err(|_| GameTextErrorCode::Picker.code().to_owned())?;
    let Some(paths) = picked else {
        return Ok(Vec::new());
    };
    if paths.is_empty() {
        return Ok(Vec::new());
    }
    let _guard = game_text_store::lock_file(client, language, ManagedSource::Import).await;
    let results = tauri::async_runtime::spawn_blocking(move || {
        game_text_store::import_files(&config_dir, client, language, &paths)
    })
    .await
    .map_err(|_| GameTextErrorCode::Storage.code().to_owned())?;
    if results.iter().any(|result| result.error.is_none()) {
        cache.invalidate();
    }
    Ok(results)
}

/// Deletes only the known managed copy for one client, language and source.
/// The interface asks for confirmation before calling this command.
#[tauri::command(rename_all = "camelCase")]
pub async fn delete_game_text(
    state: State<'_, AppState>,
    client: Client,
    language: Language,
    source: ManagedSource,
    id: Option<String>,
) -> Result<(), String> {
    let language = explicit_game_language(language)?;
    let config_dir = state.config_dir.clone();
    let cache = state.game_text.clone();
    let _guard = game_text_store::lock_file(client, language, source).await;
    tauri::async_runtime::spawn_blocking(move || match (source, id) {
        (ManagedSource::Import, Some(id)) => {
            game_text_store::delete_import(&config_dir, client, language, &id)
        }
        _ => game_text_store::delete_managed(&config_dir, client, language, source),
    })
    .await
    .map_err(|_| GameTextErrorCode::Storage.code().to_owned())?
    .map_err(|error| error.code().to_owned())?;
    cache.invalidate();
    Ok(())
}

/// Manually checks and updates every installed downloaded copy. Languages
/// without an installed download are never fetched and imports are ignored.
#[tauri::command(rename_all = "camelCase")]
pub async fn check_game_text_updates(
    state: State<'_, AppState>,
    channel: Channel<TransferProgress>,
) -> Result<UpdateSummary, String> {
    let config_dir = state.config_dir.clone();
    let cache = state.game_text.clone();
    let transport = CommunityTransport::http().map_err(|error| error.code().to_owned())?;
    let progress = sink_from_channel(channel);
    let summary =
        game_text_download::run_check_updates_with(&config_dir, &transport, Some(&progress))
            .await
            .map_err(|error| error.code().to_owned())?;
    if summary.updated > 0 {
        cache.invalidate();
    }
    Ok(summary)
}

/// Automatic update check. The backend enforces the persisted once-per-day
/// limit and only updates installed downloaded copies. It never imports a
/// file, never downloads absent languages, and leaves imports untouched.
#[tauri::command(rename_all = "camelCase")]
pub async fn auto_update_game_text(
    state: State<'_, AppState>,
    channel: Channel<TransferProgress>,
) -> Result<UpdateSummary, String> {
    let config_dir = state.config_dir.clone();
    let cache = state.game_text.clone();
    let transport = CommunityTransport::http().map_err(|error| error.code().to_owned())?;
    let progress = sink_from_channel(channel);
    let summary = game_text_download::run_auto_update_with(
        &config_dir,
        game_text_download::current_day(),
        &transport,
        Some(&progress),
    )
    .await
    .map_err(|error| error.code().to_owned())?;
    if summary.updated > 0 {
        cache.invalidate();
    }
    Ok(summary)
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
        assert_eq!(normalize_dialog_locale(Some("ru-RU")), "ru");
        assert_eq!(normalize_dialog_locale(Some("fr-FR")), "zh-CN");
    }

    #[test]
    fn dialog_captions_are_localized_and_non_empty() {
        for locale in ["zh-CN", "zh-TW", "en", "ja", "de", "es", "ru"] {
            for kind in [DialogKind::Replay, DialogKind::Directory] {
                assert!(!dialog_title(kind, locale).is_empty());
            }
            assert!(!replay_filter_name(locale).is_empty());
            assert!(!mo_dialog_title(locale).is_empty());
            assert!(!mo_filter_name(locale).is_empty());
        }
        assert_eq!(
            dialog_title(DialogKind::Replay, "de"),
            "Replay- oder Aufstellungsdatei wählen"
        );
        assert_eq!(replay_filter_name("es"), "Repeticiones y listas");
        assert_eq!(normalize_dialog_locale(Some("ru")), "ru");
        assert_eq!(replay_filter_name("ru"), "Реплеи и списки");
    }

    #[test]
    fn explicit_import_language_rejects_auto() {
        assert_eq!(
            explicit_game_language(Language::Auto).unwrap_err(),
            "game-text-unsupported"
        );
        assert_eq!(
            explicit_game_language(Language::Ru).unwrap(),
            tomato_game_l10n::GameLanguage::Ru
        );
    }
}
