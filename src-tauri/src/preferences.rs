use std::fs;
use std::path::Path;

use serde::{Deserialize, Deserializer, Serialize};
use tomato_replay::Client;
use tomato_stats::Region;

const FILE_NAME: &str = "preferences.json";

/// Color theme used by every screen except the fixed-blue start screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    #[default]
    Dark,
    Light,
}

/// Interface language. `Auto` follows the first supported system language.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Language {
    #[default]
    #[serde(rename = "auto")]
    Auto,
    #[serde(rename = "zh-CN")]
    ZhCn,
    #[serde(rename = "zh-TW")]
    ZhTw,
    #[serde(rename = "en")]
    En,
    #[serde(rename = "ja")]
    Ja,
    #[serde(rename = "de")]
    De,
    #[serde(rename = "es")]
    Es,
    #[serde(rename = "ru")]
    Ru,
}

/// What an ordinary close request of the main window does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum CloseBehavior {
    /// Show the localized close choice above the current interface.
    #[default]
    Ask,
    /// Hide to the native tray when it is available.
    Tray,
    /// Exit the application without asking.
    Exit,
}

/// User-visible settings persisted between sessions.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Preferences {
    /// Replay client used for selected-client JSON files and monitoring.
    #[serde(default = "default_client")]
    pub client: Client,
    /// Last selected Wargaming statistics region (`asia`, `eu`, or `na`).
    ///
    /// Lesta always uses `ru`; this field preserves the Wargaming choice while
    /// an MK replay is open. Invalid Wargaming values normalize to `asia`.
    #[serde(default = "default_region")]
    pub region: Region,
    /// Game root or replay folder used by automatic monitoring.
    #[serde(default)]
    pub game_root: Option<String>,
    /// Saved choices, including the active folder from older settings.
    #[serde(default)]
    pub saved_game_roots: Vec<String>,
    /// Whether automatic monitoring should run.
    #[serde(default)]
    pub monitor_enabled: bool,
    /// Whether player statistics may be requested over the network.
    ///
    /// Fresh installs and older files without this field start with network
    /// statistics on. An explicit saved `false` is always respected, and an
    /// unreadable or corrupt file never grants network access.
    #[serde(
        default = "default_network_enabled",
        deserialize_with = "deserialize_network_enabled"
    )]
    pub network_enabled: bool,
    /// Whether the app checks the signed update channel once at startup.
    ///
    /// Fresh installs and older files without this field check automatically.
    /// An explicit saved `false` is always preserved.
    #[serde(
        default = "default_auto_check_updates",
        deserialize_with = "deserialize_auto_check_updates"
    )]
    pub auto_check_updates: bool,
    /// Whether ship catalogs may update automatically at startup.
    ///
    /// New installs and older files without this field update at startup. An
    /// explicit saved `false` is always preserved, and a damaged value or an
    /// unreadable file never starts a network request. This is independent of
    /// the player-statistics opt-in because catalog updates only download name
    /// tables and never query player data.
    #[serde(
        default = "default_catalog_updates",
        deserialize_with = "deserialize_catalog_updates"
    )]
    pub catalog_updates: bool,
    /// Whether the live World of Warships region may be read from the client
    /// log while monitoring.
    ///
    /// Older files without this field load with automatic detection on. The
    /// saved manual region is never overwritten by a detected value.
    #[serde(
        default = "default_auto_region",
        deserialize_with = "deserialize_auto_region"
    )]
    pub auto_region: bool,
    /// Whether the saved WoWs region was chosen explicitly.
    ///
    /// Older files without this field keep the safe default so an implicit
    /// initial region is not shown as a confirmed connection.
    #[serde(
        default = "default_region_selected",
        deserialize_with = "deserialize_region_selected"
    )]
    pub region_selected: bool,
    /// Whether a metric fades towards a neutral tone while its battle count is
    /// below the matching stable value.
    ///
    /// Older files without this field load with fading on.
    #[serde(
        default = "default_fade_by_battles",
        deserialize_with = "deserialize_fade_by_battles"
    )]
    pub fade_by_battles: bool,
    /// Account battle count that reaches the full grade.
    ///
    /// Stored as a positive integer. A missing or out-of-range value falls
    /// back to the default without discarding the rest of the file.
    #[serde(
        default = "default_account_stable",
        deserialize_with = "deserialize_account_stable"
    )]
    pub account_stable_battles: u32,
    /// Ship battle count that reaches the full grade.
    #[serde(
        default = "default_ship_stable",
        deserialize_with = "deserialize_ship_stable"
    )]
    pub ship_stable_battles: u32,
    /// Color theme for the match, settings, about and confirmation surfaces.
    ///
    /// The start screen always uses the fixed Windows 8 blue. Older files
    /// without this field, and unknown values, load as `dark` without
    /// discarding any other preference.
    #[serde(default = "default_theme", deserialize_with = "deserialize_theme")]
    pub theme: Theme,
    /// Interface language.
    ///
    /// Older files without this field, and unknown values, load as `auto`
    /// without discarding any other preference.
    #[serde(
        default = "default_language",
        deserialize_with = "deserialize_language"
    )]
    pub language: Language,
    /// Language used for map names, modes, ship names and ship class terms.
    ///
    /// `auto` follows the resolved interface language. Older files without
    /// this field, and unknown values, load as `auto` without discarding any
    /// other preference.
    #[serde(
        default = "default_language",
        deserialize_with = "deserialize_language"
    )]
    pub game_language: Language,
    /// Whether real MO ship names are preferred over the ship catalog.
    ///
    /// Fresh installs and older files without this field default to on so
    /// installed, imported, or downloaded MO translations apply uniformly to
    /// ship names. An explicit saved `false` is preserved, and a damaged value
    /// falls back to the default without discarding the rest of the file.
    #[serde(
        default = "default_prefer_game_ship_names",
        deserialize_with = "deserialize_prefer_game_ship_names"
    )]
    pub prefer_game_ship_names: bool,
    /// Whether installed downloaded game text copies update automatically.
    ///
    /// New installs and older files without this field keep automatic checks
    /// on. An explicit saved `false` is preserved, and a damaged value stays
    /// off so it cannot start a network request.
    #[serde(
        default = "default_game_text_auto_update",
        deserialize_with = "deserialize_game_text_auto_update"
    )]
    pub game_text_auto_update: bool,
    /// Whether the one-time download suggestion was permanently dismissed.
    ///
    /// Missing and damaged values keep the suggestion enabled.
    #[serde(
        default = "default_game_text_prompt_dismissed",
        deserialize_with = "deserialize_game_text_prompt_dismissed"
    )]
    pub game_text_prompt_dismissed: bool,
    /// What an ordinary main-window close request does.
    ///
    /// Missing, older and damaged values load as `ask` without discarding the
    /// rest of the file.
    #[serde(
        default = "default_close_behavior",
        deserialize_with = "deserialize_close_behavior"
    )]
    pub close_behavior: CloseBehavior,
    /// Number of automatic retries after a player statistics request fails.
    ///
    /// `0` disables automatic retries. Missing or out-of-range values fall
    /// back to the default without discarding other preferences.
    #[serde(
        default = "default_stats_retry_count",
        deserialize_with = "deserialize_stats_retry_count"
    )]
    pub stats_retry_count: u32,
    /// Whether the read-only LAN companion server is enabled.
    ///
    /// Defaults to `false` so users opt in manually. Missing or damaged values
    /// stay `false` without discarding other preferences.
    #[serde(
        default = "default_lan_share_enabled",
        deserialize_with = "deserialize_lan_share_enabled"
    )]
    pub lan_share_enabled: bool,
    /// Preferred TCP port for the LAN companion server (`1024..=65535`).
    #[serde(
        default = "default_lan_share_port",
        deserialize_with = "deserialize_lan_share_port"
    )]
    pub lan_share_port: u16,
    /// Persistent access token appended to shared LAN companion links.
    #[serde(default, deserialize_with = "deserialize_lan_share_token")]
    pub lan_share_token: Option<String>,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            client: default_client(),
            region: default_region(),
            game_root: None,
            saved_game_roots: Vec::new(),
            monitor_enabled: false,
            network_enabled: default_network_enabled(),
            auto_check_updates: default_auto_check_updates(),
            catalog_updates: default_catalog_updates(),
            auto_region: default_auto_region(),
            region_selected: default_region_selected(),
            fade_by_battles: default_fade_by_battles(),
            account_stable_battles: default_account_stable(),
            ship_stable_battles: default_ship_stable(),
            theme: default_theme(),
            language: default_language(),
            game_language: default_language(),
            prefer_game_ship_names: default_prefer_game_ship_names(),
            game_text_auto_update: default_game_text_auto_update(),
            game_text_prompt_dismissed: default_game_text_prompt_dismissed(),
            close_behavior: default_close_behavior(),
            stats_retry_count: default_stats_retry_count(),
            lan_share_enabled: default_lan_share_enabled(),
            lan_share_port: default_lan_share_port(),
            lan_share_token: None,
        }
    }
}

fn default_client() -> Client {
    Client::Wargaming
}

fn default_region() -> Region {
    Region::Asia
}

fn default_network_enabled() -> bool {
    true
}

fn default_auto_check_updates() -> bool {
    true
}

fn default_catalog_updates() -> bool {
    true
}

fn default_game_text_auto_update() -> bool {
    true
}

fn default_game_text_prompt_dismissed() -> bool {
    false
}

fn default_close_behavior() -> CloseBehavior {
    CloseBehavior::Ask
}

fn default_stats_retry_count() -> u32 {
    2
}

const STATS_RETRY_MAX: u32 = 10;

fn normalize_stats_retry_count(value: u32) -> u32 {
    if value <= STATS_RETRY_MAX {
        value
    } else {
        default_stats_retry_count()
    }
}

fn deserialize_stats_retry_count<'de, D>(deserializer: D) -> Result<u32, D::Error>
where
    D: Deserializer<'de>,
{
    let value = serde_json::Value::deserialize(deserializer)?;
    Ok(match value.as_u64() {
        Some(number) if number <= u64::from(STATS_RETRY_MAX) => number as u32,
        _ => default_stats_retry_count(),
    })
}

pub const LAN_SHARE_PORT_MIN: u16 = 1024;
pub const LAN_SHARE_PORT_DEFAULT: u16 = 18642;

fn default_lan_share_enabled() -> bool {
    false
}

fn default_lan_share_port() -> u16 {
    LAN_SHARE_PORT_DEFAULT
}

fn normalize_lan_share_port(value: u16) -> u16 {
    if value >= LAN_SHARE_PORT_MIN {
        value
    } else {
        LAN_SHARE_PORT_DEFAULT
    }
}

pub fn normalize_lan_share_token(token: Option<&str>) -> Option<String> {
    let trimmed = token?.trim();
    if (6..=32).contains(&trimmed.len()) && trimmed.bytes().all(|byte| byte.is_ascii_alphanumeric())
    {
        Some(trimmed.to_owned())
    } else {
        None
    }
}

fn deserialize_lan_share_enabled<'de, D>(deserializer: D) -> Result<bool, D::Error>
where
    D: Deserializer<'de>,
{
    let value = serde_json::Value::deserialize(deserializer)?;
    Ok(value.as_bool().unwrap_or(false))
}

fn deserialize_lan_share_port<'de, D>(deserializer: D) -> Result<u16, D::Error>
where
    D: Deserializer<'de>,
{
    let value = serde_json::Value::deserialize(deserializer)?;
    Ok(match value.as_u64() {
        Some(port) if (u64::from(LAN_SHARE_PORT_MIN)..=u64::from(u16::MAX)).contains(&port) => {
            port as u16
        }
        _ => LAN_SHARE_PORT_DEFAULT,
    })
}

fn deserialize_lan_share_token<'de, D>(deserializer: D) -> Result<Option<String>, D::Error>
where
    D: Deserializer<'de>,
{
    let value = serde_json::Value::deserialize(deserializer)?;
    Ok(normalize_lan_share_token(value.as_str()))
}

/// Reads a stored close behavior without letting one bad value reset the
/// whole file. Only the three fixed values are accepted.
fn deserialize_close_behavior<'de, D>(deserializer: D) -> Result<CloseBehavior, D::Error>
where
    D: Deserializer<'de>,
{
    let value = serde_json::Value::deserialize(deserializer)?;
    Ok(match value.as_str() {
        Some("tray") => CloseBehavior::Tray,
        Some("exit") => CloseBehavior::Exit,
        _ => CloseBehavior::Ask,
    })
}

/// Missing field keeps automatic game text updates on; a non-boolean value
/// stays off so a damaged preference cannot start a download.
fn deserialize_game_text_auto_update<'de, D>(deserializer: D) -> Result<bool, D::Error>
where
    D: Deserializer<'de>,
{
    let value = serde_json::Value::deserialize(deserializer)?;
    Ok(value.as_bool().unwrap_or(false))
}

/// Missing or damaged dismissal markers keep asking after a directory
/// selection. Only an explicit `true` dismisses the suggestion.
fn deserialize_game_text_prompt_dismissed<'de, D>(deserializer: D) -> Result<bool, D::Error>
where
    D: Deserializer<'de>,
{
    let value = serde_json::Value::deserialize(deserializer)?;
    Ok(value.as_bool().unwrap_or(false))
}

/// Reads an explicit catalog-update flag. A missing field uses the on default,
/// while a damaged value stays off so it cannot start a network request.
fn deserialize_catalog_updates<'de, D>(deserializer: D) -> Result<bool, D::Error>
where
    D: Deserializer<'de>,
{
    let value = serde_json::Value::deserialize(deserializer)?;
    Ok(value.as_bool().unwrap_or(false))
}

/// Reads an explicit update-check flag. Older files without the field keep
/// automatic checks on, while an explicit `false` is preserved and a damaged
/// value does not discard the rest of the file.
fn deserialize_auto_check_updates<'de, D>(deserializer: D) -> Result<bool, D::Error>
where
    D: Deserializer<'de>,
{
    let value = serde_json::Value::deserialize(deserializer)?;
    Ok(value.as_bool().unwrap_or_else(default_auto_check_updates))
}

/// Reads an explicitly stored network flag.
///
/// A value that is not a boolean is treated as off so a damaged file cannot
/// silently enable network requests. A missing field uses the on default.
fn deserialize_network_enabled<'de, D>(deserializer: D) -> Result<bool, D::Error>
where
    D: Deserializer<'de>,
{
    let value = serde_json::Value::deserialize(deserializer)?;
    Ok(value.as_bool().unwrap_or(false))
}

fn default_theme() -> Theme {
    Theme::Dark
}

fn default_auto_region() -> bool {
    true
}

fn default_region_selected() -> bool {
    false
}

fn deserialize_region_selected<'de, D>(deserializer: D) -> Result<bool, D::Error>
where
    D: Deserializer<'de>,
{
    let value = serde_json::Value::deserialize(deserializer)?;
    Ok(value.as_bool().unwrap_or(false))
}

fn default_fade_by_battles() -> bool {
    true
}

fn deserialize_fade_by_battles<'de, D>(deserializer: D) -> Result<bool, D::Error>
where
    D: Deserializer<'de>,
{
    let value = serde_json::Value::deserialize(deserializer)?;
    Ok(match value.as_bool() {
        Some(flag) => flag,
        None => default_fade_by_battles(),
    })
}

fn default_account_stable() -> u32 {
    2000
}

fn default_ship_stable() -> u32 {
    60
}

/// Inclusive allowed range for the configurable fade thresholds.
const STABLE_MIN: u32 = 1;
const STABLE_MAX: u32 = 1_000_000;

fn normalize_stable(value: u32, fallback: u32) -> u32 {
    if (STABLE_MIN..=STABLE_MAX).contains(&value) {
        value
    } else {
        fallback
    }
}

fn deserialize_stable<'de, D>(deserializer: D, fallback: u32) -> Result<u32, D::Error>
where
    D: Deserializer<'de>,
{
    let value = serde_json::Value::deserialize(deserializer)?;
    Ok(match value.as_u64() {
        Some(number) if (1..=u64::from(STABLE_MAX)).contains(&number) => number as u32,
        _ => fallback,
    })
}

fn deserialize_account_stable<'de, D>(deserializer: D) -> Result<u32, D::Error>
where
    D: Deserializer<'de>,
{
    deserialize_stable(deserializer, default_account_stable())
}

fn deserialize_ship_stable<'de, D>(deserializer: D) -> Result<u32, D::Error>
where
    D: Deserializer<'de>,
{
    deserialize_stable(deserializer, default_ship_stable())
}

/// Reads a stored automatic-region flag without letting one bad value reset
/// the whole file.
fn deserialize_auto_region<'de, D>(deserializer: D) -> Result<bool, D::Error>
where
    D: Deserializer<'de>,
{
    let value = serde_json::Value::deserialize(deserializer)?;
    Ok(match value.as_bool() {
        Some(flag) => flag,
        None => default_auto_region(),
    })
}

fn default_language() -> Language {
    Language::Auto
}

fn default_prefer_game_ship_names() -> bool {
    true
}

/// Reads the optional game-ship-name preference without discarding the rest
/// of the file when the value has the wrong type.
fn deserialize_prefer_game_ship_names<'de, D>(deserializer: D) -> Result<bool, D::Error>
where
    D: Deserializer<'de>,
{
    let value = serde_json::Value::deserialize(deserializer)?;
    Ok(value
        .as_bool()
        .unwrap_or_else(default_prefer_game_ship_names))
}

/// Reads a stored theme without letting one bad value reset the whole file.
fn deserialize_theme<'de, D>(deserializer: D) -> Result<Theme, D::Error>
where
    D: Deserializer<'de>,
{
    let value = serde_json::Value::deserialize(deserializer)?;
    Ok(match value.as_str() {
        Some("light") => Theme::Light,
        _ => Theme::Dark,
    })
}

/// Reads a stored language without letting one bad value reset the whole file.
fn deserialize_language<'de, D>(deserializer: D) -> Result<Language, D::Error>
where
    D: Deserializer<'de>,
{
    let value = serde_json::Value::deserialize(deserializer)?;
    Ok(match value.as_str() {
        Some("zh-CN") => Language::ZhCn,
        Some("zh-TW") => Language::ZhTw,
        Some("en") => Language::En,
        Some("ja") => Language::Ja,
        Some("de") => Language::De,
        Some("es") => Language::Es,
        Some("ru") => Language::Ru,
        _ => Language::Auto,
    })
}

/// Normalizes a stored Wargaming region.
///
/// Wargaming only supports `asia`, `eu`, and `na`. A stored `ru` value (for
/// example from an older build that allowed four regions) falls back to `asia`.
pub fn normalize_wg_region(region: Region) -> Region {
    match region {
        Region::Asia | Region::Eu | Region::Na => region,
        Region::Ru => Region::Asia,
    }
}

/// Reads preferences, falling back to offline defaults on any error.
pub fn load(config_dir: &Path) -> Preferences {
    let path = config_dir.join(FILE_NAME);
    let mut preferences = match fs::read(&path) {
        Ok(bytes) => match serde_json::from_slice(&bytes) {
            Ok(preferences) => preferences,
            // An existing file that cannot be parsed may belong to an older or
            // damaged install. Keep the safe offline defaults instead of
            // turning an opt-out into network access.
            Err(_) => offline_defaults(),
        },
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Preferences::default(),
        Err(_) => offline_defaults(),
    };
    preferences.region = normalize_wg_region(preferences.region);
    preferences.lan_share_port = normalize_lan_share_port(preferences.lan_share_port);
    preferences.lan_share_token = normalize_lan_share_token(preferences.lan_share_token.as_deref());
    crate::directories::normalize_saved(
        &mut preferences.saved_game_roots,
        preferences.game_root.as_deref(),
    );
    preferences
}

fn offline_defaults() -> Preferences {
    Preferences {
        network_enabled: false,
        catalog_updates: false,
        game_text_auto_update: false,
        ..Preferences::default()
    }
}

/// Writes preferences as pretty JSON, creating the configuration directory.
pub fn save(config_dir: &Path, preferences: &Preferences) -> Result<(), String> {
    let mut normalized = preferences.clone();
    normalized.region = normalize_wg_region(normalized.region);
    crate::directories::normalize_saved(
        &mut normalized.saved_game_roots,
        normalized.game_root.as_deref(),
    );
    normalized.account_stable_battles =
        normalize_stable(normalized.account_stable_battles, default_account_stable());
    normalized.ship_stable_battles =
        normalize_stable(normalized.ship_stable_battles, default_ship_stable());
    normalized.stats_retry_count = normalize_stats_retry_count(normalized.stats_retry_count);
    normalized.lan_share_port = normalize_lan_share_port(normalized.lan_share_port);
    normalized.lan_share_token = normalize_lan_share_token(normalized.lan_share_token.as_deref());
    fs::create_dir_all(config_dir).map_err(|error| format!("无法创建配置目录：{error}"))?;
    let bytes = serde_json::to_vec_pretty(&normalized)
        .map_err(|error| format!("无法序列化设置：{error}"))?;
    fs::write(config_dir.join(FILE_NAME), bytes).map_err(|error| format!("无法保存设置：{error}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(label: &str) -> PathBuf {
        let timestamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system clock")
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "tomato-radar-preferences-{label}-{}-{timestamp}",
            std::process::id()
        ));
        fs::create_dir_all(&path).expect("create temp directory");
        path
    }

    #[test]
    fn preferences_round_trip_through_disk() {
        let directory = temp_dir("round-trip");
        let preferences = Preferences {
            client: Client::Lesta,
            region: Region::Eu,
            game_root: Some("C:\\Games\\replays".to_owned()),
            saved_game_roots: vec![r"C:\Games\replays".into(), r"D:\Korabli".into()],
            monitor_enabled: true,
            network_enabled: true,
            auto_check_updates: false,
            catalog_updates: true,
            auto_region: false,
            region_selected: true,
            fade_by_battles: false,
            account_stable_battles: 3200,
            ship_stable_battles: 120,
            theme: Theme::Light,
            language: Language::ZhTw,
            game_language: Language::Ru,
            prefer_game_ship_names: false,
            game_text_auto_update: false,
            game_text_prompt_dismissed: true,
            close_behavior: CloseBehavior::Tray,
            stats_retry_count: 4,
            lan_share_enabled: true,
            lan_share_port: 28642,
            lan_share_token: Some("ABCD1234".to_owned()),
        };
        save(&directory, &preferences).expect("save preferences");
        assert_eq!(load(&directory), preferences);
        let _ = fs::remove_dir_all(&directory);
    }

    #[test]
    fn invalid_wargaming_region_normalizes_to_asia_on_disk() {
        assert_eq!(normalize_wg_region(Region::Ru), Region::Asia);
        assert_eq!(normalize_wg_region(Region::Na), Region::Na);

        let directory = temp_dir("region-normalization");
        let preferences = Preferences {
            region: Region::Ru,
            ..Preferences::default()
        };
        save(&directory, &preferences).expect("save preferences");
        let raw = fs::read_to_string(directory.join(FILE_NAME)).expect("read preferences");
        assert!(raw.contains("\"region\": \"asia\""), "{raw}");
        assert_eq!(load(&directory).region, Region::Asia);
        let _ = fs::remove_dir_all(&directory);
    }

    #[test]
    fn fresh_install_defaults_to_network_on_and_catalog_on() {
        let directory = temp_dir("defaults");
        let defaults = load(&directory);
        assert_eq!(defaults, Preferences::default());
        assert!(defaults.network_enabled);
        assert!(defaults.auto_check_updates);
        assert!(defaults.catalog_updates);
        assert!(defaults.auto_region);
        assert!(!defaults.region_selected);
        assert_eq!(defaults.client, Client::Wargaming);
        assert_eq!(defaults.region, Region::Asia);
        assert_eq!(defaults.theme, Theme::Dark);
        assert_eq!(defaults.language, Language::Auto);
        assert_eq!(defaults.game_language, Language::Auto);
        let _ = fs::remove_dir_all(&directory);
    }

    #[test]
    fn malformed_or_unreadable_preferences_stay_offline() {
        let directory = temp_dir("malformed");
        fs::write(directory.join(FILE_NAME), b"{ not json").expect("write malformed file");
        let loaded = load(&directory);
        assert_eq!(loaded.client, Preferences::default().client);
        assert_eq!(loaded.theme, Preferences::default().theme);
        assert!(!loaded.network_enabled);
        assert!(!loaded.catalog_updates);

        // A directory in place of the file is a read failure, not a fresh
        // install, so it must not enable any network request.
        let unreadable = temp_dir("unreadable");
        fs::create_dir(unreadable.join(FILE_NAME)).expect("create directory in place of file");
        let loaded = load(&unreadable);
        assert!(!loaded.network_enabled);
        assert!(!loaded.catalog_updates);
        let _ = fs::remove_dir_all(&unreadable);

        // A corrupt value must not be interpreted as permission either.
        fs::write(
            directory.join(FILE_NAME),
            br#"{"client":"lesta","networkEnabled":"yes"}"#,
        )
        .expect("write invalid network flag");
        let loaded = load(&directory);
        assert_eq!(loaded.client, Client::Lesta);
        assert!(!loaded.network_enabled);
        let _ = fs::remove_dir_all(&directory);
    }

    #[test]
    fn legacy_files_without_a_network_flag_enable_statistics() {
        let directory = temp_dir("legacy-network");
        fs::write(
            directory.join(FILE_NAME),
            br#"{"client":"wargaming","region":"na","theme":"light"}"#,
        )
        .expect("write legacy preferences");
        let loaded = load(&directory);
        assert!(loaded.network_enabled);
        assert!(loaded.catalog_updates);
        assert!(!loaded.region_selected);
        assert_eq!(loaded.region, Region::Na);
        assert_eq!(loaded.theme, Theme::Light);
        let _ = fs::remove_dir_all(&directory);
    }

    #[test]
    fn explicit_network_opt_out_survives_save_and_restart() {
        let directory = temp_dir("network-opt-out");
        let preferences = Preferences {
            network_enabled: false,
            ..Preferences::default()
        };
        save(&directory, &preferences).expect("save opt-out");
        let raw = fs::read_to_string(directory.join(FILE_NAME)).expect("read preferences");
        assert!(raw.contains("\"networkEnabled\": false"), "{raw}");
        let loaded = load(&directory);
        assert!(!loaded.network_enabled);
        assert_eq!(loaded, preferences);
        let _ = fs::remove_dir_all(&directory);
    }

    #[test]
    fn older_preferences_without_catalog_updates_enable_updates() {
        let directory = temp_dir("legacy-catalog");
        fs::write(
            directory.join(FILE_NAME),
            br#"{"client":"wargaming","region":"eu","networkEnabled":true}"#,
        )
        .expect("write legacy preferences");
        let loaded = load(&directory);
        assert!(loaded.network_enabled);
        assert!(loaded.catalog_updates);
        assert!(loaded.auto_region);
        assert!(!loaded.region_selected);
        assert_eq!(loaded.theme, Theme::Dark);
        assert_eq!(loaded.language, Language::Auto);
        assert_eq!(loaded.region, Region::Eu);
        let _ = fs::remove_dir_all(&directory);
    }

    #[test]
    fn automatic_region_defaults_on_for_older_preferences() {
        let directory = temp_dir("legacy-auto-region");
        fs::write(
            directory.join(FILE_NAME),
            br#"{"client":"wargaming","region":"na","monitorEnabled":true}"#,
        )
        .expect("write legacy preferences");
        let loaded = load(&directory);
        assert!(loaded.auto_region);
        assert!(loaded.auto_check_updates);
        assert!(loaded.monitor_enabled);
        assert_eq!(loaded.region, Region::Na);
        let _ = fs::remove_dir_all(&directory);
    }

    #[test]
    fn invalid_automatic_region_value_keeps_other_preferences() {
        let directory = temp_dir("invalid-auto-region");
        fs::write(
            directory.join(FILE_NAME),
            br#"{"client":"lesta","region":"eu","networkEnabled":true,"autoRegion":"no"}"#,
        )
        .expect("write invalid flag");
        let loaded = load(&directory);
        assert!(loaded.auto_region);
        assert_eq!(loaded.client, Client::Lesta);
        assert_eq!(loaded.region, Region::Eu);
        assert!(loaded.network_enabled);
        let _ = fs::remove_dir_all(&directory);
    }

    #[test]
    fn unknown_theme_falls_back_and_preserves_other_preferences() {
        let directory = temp_dir("unknown-theme");
        fs::write(
            directory.join(FILE_NAME),
            br#"{
                "client": "lesta",
                "region": "eu",
                "gameRoot": "C:\\Games\\replays",
                "monitorEnabled": true,
                "networkEnabled": true,
                "catalogUpdates": true,
                "autoRegion": false,
                "theme": "sepia"
            }"#,
        )
        .expect("write unknown theme preferences");

        let loaded = load(&directory);
        assert_eq!(loaded.theme, Theme::Dark);
        assert_eq!(loaded.client, Client::Lesta);
        assert_eq!(loaded.region, Region::Eu);
        assert_eq!(loaded.game_root.as_deref(), Some("C:\\Games\\replays"));
        assert_eq!(loaded.saved_game_roots, [r"C:\Games\replays"]);
        assert!(loaded.monitor_enabled);
        assert!(loaded.network_enabled);
        assert!(loaded.catalog_updates);
        assert!(!loaded.auto_region);
        assert_eq!(loaded.language, Language::Auto);

        save(&directory, &loaded).expect("save normalized preferences");
        let raw = fs::read_to_string(directory.join(FILE_NAME)).expect("read preferences");
        assert!(raw.contains("\"theme\": \"dark\""), "{raw}");
        assert_eq!(load(&directory), loaded);
        let _ = fs::remove_dir_all(&directory);
    }

    #[test]
    fn invalid_theme_type_does_not_reset_other_preferences() {
        let directory = temp_dir("invalid-theme-type");
        fs::write(
            directory.join(FILE_NAME),
            br#"{"client":"lesta","region":"na","networkEnabled":true,"theme":7}"#,
        )
        .expect("write invalid theme type");
        let loaded = load(&directory);
        assert_eq!(loaded.theme, Theme::Dark);
        assert_eq!(loaded.client, Client::Lesta);
        assert_eq!(loaded.region, Region::Na);
        assert!(loaded.network_enabled);
        let _ = fs::remove_dir_all(&directory);
    }

    #[test]
    fn every_language_round_trips_and_serializes_its_tag() {
        for (language, tag) in [
            (Language::Auto, "auto"),
            (Language::ZhCn, "zh-CN"),
            (Language::ZhTw, "zh-TW"),
            (Language::En, "en"),
            (Language::Ja, "ja"),
            (Language::De, "de"),
            (Language::Es, "es"),
            (Language::Ru, "ru"),
        ] {
            let directory = temp_dir(&format!("language-{tag}"));
            let preferences = Preferences {
                language,
                ..Preferences::default()
            };
            save(&directory, &preferences).expect("save language");
            let raw = fs::read_to_string(directory.join(FILE_NAME)).expect("read preferences");
            assert!(
                raw.contains(&format!("\"language\": \"{tag}\"")),
                "{tag}: {raw}"
            );
            assert_eq!(load(&directory).language, language);
            let _ = fs::remove_dir_all(&directory);
        }
    }

    #[test]
    fn every_game_language_round_trips_and_serializes_its_tag() {
        for (language, tag) in [
            (Language::Auto, "auto"),
            (Language::ZhCn, "zh-CN"),
            (Language::ZhTw, "zh-TW"),
            (Language::En, "en"),
            (Language::Ja, "ja"),
            (Language::De, "de"),
            (Language::Es, "es"),
            (Language::Ru, "ru"),
        ] {
            let directory = temp_dir(&format!("game-language-{tag}"));
            let preferences = Preferences {
                language: Language::ZhCn,
                game_language: language,
                ..Preferences::default()
            };
            save(&directory, &preferences).expect("save game language");
            let raw = fs::read_to_string(directory.join(FILE_NAME)).expect("read preferences");
            assert!(
                raw.contains(&format!("\"gameLanguage\": \"{tag}\"")),
                "{tag}: {raw}"
            );
            let loaded = load(&directory);
            assert_eq!(loaded.game_language, language);
            assert_eq!(loaded.language, Language::ZhCn);
            let _ = fs::remove_dir_all(&directory);
        }
    }

    #[test]
    fn missing_or_invalid_game_language_falls_back_without_losing_other_preferences() {
        let directory = temp_dir("invalid-game-language");
        fs::write(
            directory.join(FILE_NAME),
            br#"{
                "client": "lesta",
                "region": "na",
                "networkEnabled": true,
                "theme": "light",
                "language": "ru"
            }"#,
        )
        .expect("write legacy preferences");
        let loaded = load(&directory);
        assert_eq!(loaded.language, Language::Ru);
        assert_eq!(loaded.game_language, Language::Auto);
        assert_eq!(loaded.client, Client::Lesta);
        assert_eq!(loaded.region, Region::Na);
        assert_eq!(loaded.theme, Theme::Light);
        assert!(loaded.network_enabled);

        fs::write(
            directory.join(FILE_NAME),
            br#"{"client":"lesta","region":"eu","networkEnabled":true,"language":"de","gameLanguage":"fr-FR"}"#,
        )
        .expect("write invalid game language");
        let loaded = load(&directory);
        assert_eq!(loaded.language, Language::De);
        assert_eq!(loaded.game_language, Language::Auto);
        assert_eq!(loaded.client, Client::Lesta);
        assert_eq!(loaded.region, Region::Eu);
        assert!(loaded.network_enabled);

        fs::write(
            directory.join(FILE_NAME),
            br#"{"client":"wargaming","region":"asia","gameLanguage":12}"#,
        )
        .expect("write invalid game language type");
        let loaded = load(&directory);
        assert_eq!(loaded.game_language, Language::Auto);
        assert_eq!(loaded.client, Client::Wargaming);
        let _ = fs::remove_dir_all(&directory);
    }

    #[test]
    fn prefer_game_ship_names_defaults_on_and_round_trips() {
        let defaults = Preferences::default();
        assert!(defaults.prefer_game_ship_names);
        let directory = temp_dir("prefer-game-ship-names");
        let preferences = Preferences {
            prefer_game_ship_names: false,
            ..Preferences::default()
        };
        save(&directory, &preferences).expect("save preference");
        let raw = fs::read_to_string(directory.join(FILE_NAME)).expect("read preferences");
        assert!(raw.contains("\"preferGameShipNames\": false"), "{raw}");
        assert_eq!(load(&directory), preferences);
        let _ = fs::remove_dir_all(&directory);
    }

    #[test]
    fn missing_or_invalid_prefer_game_ship_names_defaults_on() {
        let directory = temp_dir("invalid-prefer-game-ship-names");
        fs::write(
            directory.join(FILE_NAME),
            br#"{"client":"lesta","region":"eu","networkEnabled":true,"language":"de"}"#,
        )
        .expect("write legacy preferences");
        let loaded = load(&directory);
        assert!(loaded.prefer_game_ship_names);
        assert_eq!(loaded.language, Language::De);
        assert_eq!(loaded.region, Region::Eu);

        fs::write(
            directory.join(FILE_NAME),
            br#"{"client":"lesta","region":"na","networkEnabled":true,"language":"ru","preferGameShipNames":"yes"}"#,
        )
        .expect("write invalid preference");
        let loaded = load(&directory);
        assert!(loaded.prefer_game_ship_names);
        assert_eq!(loaded.language, Language::Ru);
        assert_eq!(loaded.region, Region::Na);
        assert!(loaded.network_enabled);
        let _ = fs::remove_dir_all(&directory);
    }

    #[test]
    fn invalid_language_falls_back_without_losing_other_preferences() {
        let directory = temp_dir("invalid-language");
        fs::write(
            directory.join(FILE_NAME),
            br#"{
                "client": "lesta",
                "region": "na",
                "gameRoot": "C:\\Games\\replays",
                "monitorEnabled": true,
                "networkEnabled": true,
                "catalogUpdates": true,
                "autoRegion": false,
                "theme": "light",
                "language": "fr-FR"
            }"#,
        )
        .expect("write invalid language");
        let loaded = load(&directory);
        assert_eq!(loaded.language, Language::Auto);
        assert_eq!(loaded.client, Client::Lesta);
        assert_eq!(loaded.region, Region::Na);
        assert_eq!(loaded.game_root.as_deref(), Some("C:\\Games\\replays"));
        assert_eq!(loaded.saved_game_roots, [r"C:\Games\replays"]);
        assert!(loaded.monitor_enabled);
        assert!(loaded.network_enabled);
        assert!(loaded.catalog_updates);
        assert!(!loaded.auto_region);
        assert_eq!(loaded.theme, Theme::Light);

        save(&directory, &loaded).expect("save normalized preferences");
        let raw = fs::read_to_string(directory.join(FILE_NAME)).expect("read preferences");
        assert!(raw.contains("\"language\": \"auto\""), "{raw}");
        assert_eq!(load(&directory), loaded);
        let _ = fs::remove_dir_all(&directory);
    }

    #[test]
    fn invalid_language_type_keeps_other_preferences() {
        let directory = temp_dir("invalid-language-type");
        fs::write(
            directory.join(FILE_NAME),
            br#"{"client":"lesta","region":"eu","networkEnabled":true,"language":12}"#,
        )
        .expect("write invalid language type");
        let loaded = load(&directory);
        assert_eq!(loaded.language, Language::Auto);
        assert_eq!(loaded.client, Client::Lesta);
        assert_eq!(loaded.region, Region::Eu);
        assert!(loaded.network_enabled);
        let _ = fs::remove_dir_all(&directory);
    }

    #[test]
    fn appearance_fade_defaults_are_on_with_stable_counts() {
        let defaults = Preferences::default();
        assert!(defaults.fade_by_battles);
        assert_eq!(defaults.account_stable_battles, 2000);
        assert_eq!(defaults.ship_stable_battles, 60);
    }

    #[test]
    fn update_checks_default_on_and_explicit_false_round_trips() {
        let defaults = Preferences::default();
        assert!(defaults.auto_check_updates);

        let directory = temp_dir("update-check-false");
        let preferences = Preferences {
            auto_check_updates: false,
            ..Preferences::default()
        };
        save(&directory, &preferences).expect("save update preference");
        let raw = fs::read_to_string(directory.join(FILE_NAME)).expect("read preferences");
        assert!(raw.contains("\"autoCheckUpdates\": false"), "{raw}");
        let loaded = load(&directory);
        assert!(!loaded.auto_check_updates);
        assert_eq!(loaded, preferences);
        let _ = fs::remove_dir_all(&directory);
    }

    #[test]
    fn older_preferences_enable_update_checks_without_losing_settings() {
        let directory = temp_dir("legacy-update-check");
        fs::write(
            directory.join(FILE_NAME),
            br#"{"client":"lesta","region":"eu","networkEnabled":true,"autoRegion":false}"#,
        )
        .expect("write legacy preferences");
        let loaded = load(&directory);
        assert!(loaded.auto_check_updates);
        assert!(loaded.network_enabled);
        assert!(!loaded.auto_region);
        assert_eq!(loaded.client, Client::Lesta);
        assert_eq!(loaded.region, Region::Eu);

        fs::write(
            directory.join(FILE_NAME),
            br#"{"client":"lesta","region":"na","autoCheckUpdates":"no"}"#,
        )
        .expect("write damaged update preference");
        let loaded = load(&directory);
        assert!(loaded.auto_check_updates);
        assert_eq!(loaded.client, Client::Lesta);
        assert_eq!(loaded.region, Region::Na);
        let _ = fs::remove_dir_all(&directory);
    }

    #[test]
    fn older_preferences_enable_fading_with_default_counts() {
        let directory = temp_dir("legacy-fade");
        fs::write(
            directory.join(FILE_NAME),
            br#"{"client":"lesta","region":"eu","networkEnabled":true,"autoRegion":false}"#,
        )
        .expect("write legacy preferences");
        let loaded = load(&directory);
        assert!(loaded.fade_by_battles);
        assert_eq!(loaded.account_stable_battles, 2000);
        assert_eq!(loaded.ship_stable_battles, 60);
        assert!(!loaded.auto_region);
        assert!(loaded.network_enabled);
        let _ = fs::remove_dir_all(&directory);
    }

    #[test]
    fn invalid_fade_values_fall_back_without_losing_other_preferences() {
        let directory = temp_dir("invalid-fade");
        fs::write(
            directory.join(FILE_NAME),
            br#"{
                "client": "lesta",
                "region": "na",
                "networkEnabled": true,
                "fadeByBattles": "no",
                "accountStableBattles": 0,
                "shipStableBattles": 1000001
            }"#,
        )
        .expect("write invalid fade preferences");
        let loaded = load(&directory);
        assert!(loaded.fade_by_battles);
        assert_eq!(loaded.account_stable_battles, 2000);
        assert_eq!(loaded.ship_stable_battles, 60);
        assert_eq!(loaded.client, Client::Lesta);
        assert_eq!(loaded.region, Region::Na);
        assert!(loaded.network_enabled);
        let _ = fs::remove_dir_all(&directory);
    }

    #[test]
    fn fade_thresholds_round_trip_at_the_allowed_bounds() {
        for (account, ship) in [(1, 1), (1_000_000, 1_000_000), (2500, 90)] {
            let directory = temp_dir(&format!("fade-{account}-{ship}"));
            let preferences = Preferences {
                fade_by_battles: false,
                account_stable_battles: account,
                ship_stable_battles: ship,
                ..Preferences::default()
            };
            save(&directory, &preferences).expect("save fade preferences");
            assert_eq!(load(&directory), preferences);
            let raw = fs::read_to_string(directory.join(FILE_NAME)).expect("read preferences");
            assert!(raw.contains("\"fadeByBattles\": false"), "{raw}");
            assert!(
                raw.contains(&format!("\"accountStableBattles\": {account}")),
                "{raw}"
            );
            assert!(
                raw.contains(&format!("\"shipStableBattles\": {ship}")),
                "{raw}"
            );
            let _ = fs::remove_dir_all(&directory);
        }
    }

    #[test]
    fn saving_out_of_range_thresholds_writes_the_defaults() {
        let directory = temp_dir("fade-save-normalization");
        let preferences = Preferences {
            account_stable_battles: 0,
            ship_stable_battles: 5_000_000,
            ..Preferences::default()
        };
        save(&directory, &preferences).expect("save fade preferences");
        let loaded = load(&directory);
        assert_eq!(loaded.account_stable_battles, 2000);
        assert_eq!(loaded.ship_stable_battles, 60);
        let _ = fs::remove_dir_all(&directory);
    }

    #[test]
    fn explicit_catalog_opt_out_survives_save_and_restart() {
        let directory = temp_dir("catalog-opt-out");
        let preferences = Preferences {
            catalog_updates: false,
            ..Preferences::default()
        };
        save(&directory, &preferences).expect("save catalog preference");
        let raw = fs::read_to_string(directory.join(FILE_NAME)).expect("read preferences");
        assert!(raw.contains("\"catalogUpdates\": false"), "{raw}");
        let loaded = load(&directory);
        assert!(!loaded.catalog_updates);
        assert_eq!(loaded, preferences);
        let _ = fs::remove_dir_all(&directory);
    }

    #[test]
    fn damaged_catalog_flag_never_starts_updates() {
        let directory = temp_dir("invalid-catalog");
        fs::write(
            directory.join(FILE_NAME),
            br#"{"client":"lesta","region":"eu","networkEnabled":true,"catalogUpdates":"yes"}"#,
        )
        .expect("write invalid catalog flag");
        let loaded = load(&directory);
        assert!(!loaded.catalog_updates);
        assert!(loaded.network_enabled);
        assert_eq!(loaded.client, Client::Lesta);
        assert_eq!(loaded.region, Region::Eu);

        fs::write(
            directory.join(FILE_NAME),
            br#"{"client":"wargaming","region":"na","catalogUpdates":1}"#,
        )
        .expect("write invalid catalog value");
        let loaded = load(&directory);
        assert!(!loaded.catalog_updates);
        assert_eq!(loaded.region, Region::Na);
        let _ = fs::remove_dir_all(&directory);
    }

    #[test]
    fn explicit_region_selection_round_trips() {
        let directory = temp_dir("region-selected");
        let preferences = Preferences {
            region: Region::Eu,
            region_selected: true,
            ..Preferences::default()
        };
        save(&directory, &preferences).expect("save region selection");
        let raw = fs::read_to_string(directory.join(FILE_NAME)).expect("read preferences");
        assert!(raw.contains("\"regionSelected\": true"), "{raw}");
        let loaded = load(&directory);
        assert!(loaded.region_selected);
        assert_eq!(loaded.region, Region::Eu);
        assert_eq!(loaded, preferences);
        let _ = fs::remove_dir_all(&directory);
    }

    #[test]
    fn older_preferences_do_not_claim_an_explicit_region() {
        let directory = temp_dir("legacy-region-selected");
        fs::write(
            directory.join(FILE_NAME),
            br#"{"client":"wargaming","region":"na","autoRegion":true}"#,
        )
        .expect("write legacy preferences");
        let loaded = load(&directory);
        assert!(!loaded.region_selected);
        assert_eq!(loaded.region, Region::Na);
        assert!(loaded.auto_region);
        let _ = fs::remove_dir_all(&directory);
    }

    #[test]
    fn damaged_region_selection_value_stays_unconfirmed() {
        let directory = temp_dir("invalid-region-selected");
        fs::write(
            directory.join(FILE_NAME),
            br#"{"client":"wargaming","region":"eu","networkEnabled":true,"regionSelected":"yes"}"#,
        )
        .expect("write invalid region selection");
        let loaded = load(&directory);
        assert!(!loaded.region_selected);
        assert_eq!(loaded.region, Region::Eu);
        assert!(loaded.network_enabled);
        let _ = fs::remove_dir_all(&directory);
    }

    #[test]
    fn game_text_defaults_are_auto_update_on_and_prompt_enabled() {
        let defaults = Preferences::default();
        assert!(defaults.game_text_auto_update);
        assert!(!defaults.game_text_prompt_dismissed);

        let directory = temp_dir("game-text-legacy");
        fs::write(
            directory.join(FILE_NAME),
            br#"{"client":"lesta","region":"ru","networkEnabled":false,"language":"ru"}"#,
        )
        .expect("write older preferences");
        let loaded = load(&directory);
        assert!(loaded.game_text_auto_update);
        assert!(!loaded.game_text_prompt_dismissed);
        assert_eq!(loaded.language, Language::Ru);
        assert!(!loaded.network_enabled);
        let _ = fs::remove_dir_all(&directory);
    }

    #[test]
    fn game_text_auto_update_and_prompt_dismissal_round_trip() {
        let directory = temp_dir("game-text-round-trip");
        let preferences = Preferences {
            game_text_auto_update: false,
            game_text_prompt_dismissed: true,
            ..Preferences::default()
        };
        save(&directory, &preferences).expect("save game text preferences");
        let raw = fs::read_to_string(directory.join(FILE_NAME)).expect("read preferences");
        assert!(raw.contains("\"gameTextAutoUpdate\": false"), "{raw}");
        assert!(raw.contains("\"gameTextPromptDismissed\": true"), "{raw}");
        let loaded = load(&directory);
        assert!(!loaded.game_text_auto_update);
        assert!(loaded.game_text_prompt_dismissed);
        assert_eq!(loaded, preferences);
        let _ = fs::remove_dir_all(&directory);
    }

    #[test]
    fn damaged_game_text_preferences_stay_safe_and_keep_other_fields() {
        let directory = temp_dir("game-text-damaged");
        fs::write(
            directory.join(FILE_NAME),
            br#"{"client":"wargaming","region":"na","networkEnabled":true,"language":"de","gameTextAutoUpdate":"yes","gameTextPromptDismissed":"yes"}"#,
        )
        .expect("write damaged game text preferences");
        let loaded = load(&directory);
        assert!(!loaded.game_text_auto_update);
        assert!(!loaded.game_text_prompt_dismissed);
        assert_eq!(loaded.language, Language::De);
        assert_eq!(loaded.region, Region::Na);
        assert!(loaded.network_enabled);
        let _ = fs::remove_dir_all(&directory);
    }

    #[test]
    fn unreadable_preferences_disable_automatic_game_text_network_checks() {
        let directory = temp_dir("game-text-corrupt");
        fs::write(directory.join(FILE_NAME), b"{not json").expect("write corrupt preferences");
        let loaded = load(&directory);
        assert!(!loaded.game_text_auto_update);
        assert!(!loaded.network_enabled);
        assert!(!loaded.catalog_updates);
        let _ = fs::remove_dir_all(&directory);
    }

    #[test]
    fn close_behavior_defaults_to_ask_for_missing_preferences() {
        assert_eq!(Preferences::default().close_behavior, CloseBehavior::Ask);
        let directory = temp_dir("close-legacy");
        fs::write(
            directory.join(FILE_NAME),
            br#"{"client":"lesta","region":"eu","networkEnabled":true,"language":"de","theme":"light"}"#,
        )
        .expect("write legacy preferences");
        let loaded = load(&directory);
        assert_eq!(loaded.close_behavior, CloseBehavior::Ask);
        assert_eq!(loaded.client, Client::Lesta);
        assert_eq!(loaded.region, Region::Eu);
        assert_eq!(loaded.language, Language::De);
        assert_eq!(loaded.theme, Theme::Light);
        assert!(loaded.network_enabled);
        let _ = fs::remove_dir_all(&directory);
    }

    #[test]
    fn close_behavior_round_trips_each_fixed_value() {
        for (behavior, tag) in [
            (CloseBehavior::Ask, "ask"),
            (CloseBehavior::Tray, "tray"),
            (CloseBehavior::Exit, "exit"),
        ] {
            let directory = temp_dir(&format!("close-{tag}"));
            let preferences = Preferences {
                close_behavior: behavior,
                language: Language::Ja,
                ..Preferences::default()
            };
            save(&directory, &preferences).expect("save close preference");
            let raw = fs::read_to_string(directory.join(FILE_NAME)).expect("read preferences");
            assert!(
                raw.contains(&format!("\"closeBehavior\": \"{tag}\"")),
                "{tag}: {raw}"
            );
            let loaded = load(&directory);
            assert_eq!(loaded.close_behavior, behavior);
            assert_eq!(loaded.language, Language::Ja);
            let _ = fs::remove_dir_all(&directory);
        }
    }

    #[test]
    fn malformed_close_behavior_falls_back_to_ask_and_keeps_other_preferences() {
        let directory = temp_dir("close-malformed");
        for damaged in [
            "{\"client\":\"lesta\",\"region\":\"na\",\"networkEnabled\":true,\"closeBehavior\":\"minimize\"}",
            "{\"client\":\"lesta\",\"region\":\"na\",\"networkEnabled\":true,\"closeBehavior\":7}",
            "{\"client\":\"lesta\",\"region\":\"na\",\"networkEnabled\":true,\"closeBehavior\":null}",
            "{\"client\":\"lesta\",\"region\":\"na\",\"networkEnabled\":true,\"closeBehavior\":\"exit \"}",
        ] {
            fs::write(directory.join(FILE_NAME), damaged).expect("write damaged preferences");
            let loaded = load(&directory);
            assert_eq!(loaded.close_behavior, CloseBehavior::Ask, "{damaged}");
            assert_eq!(loaded.client, Client::Lesta);
            assert_eq!(loaded.region, Region::Na);
            assert!(loaded.network_enabled);
        }
        let _ = fs::remove_dir_all(&directory);
    }

    #[test]
    fn stats_retry_count_defaults_to_two_round_trips_and_validates_bounds() {
        assert_eq!(Preferences::default().stats_retry_count, 2);

        for count in [0, 2, 10] {
            let directory = temp_dir(&format!("retry-{count}"));
            let preferences = Preferences {
                stats_retry_count: count,
                ..Preferences::default()
            };
            save(&directory, &preferences).expect("save retry count");
            let raw = fs::read_to_string(directory.join(FILE_NAME)).expect("read preferences");
            assert!(
                raw.contains(&format!("\"statsRetryCount\": {count}")),
                "{count}: {raw}"
            );
            assert_eq!(load(&directory), preferences);
            let _ = fs::remove_dir_all(&directory);
        }

        let directory = temp_dir("retry-legacy-and-invalid");
        fs::write(
            directory.join(FILE_NAME),
            br#"{"client":"lesta","region":"eu","networkEnabled":true}"#,
        )
        .expect("write legacy preferences");
        assert_eq!(load(&directory).stats_retry_count, 2);

        for damaged in [
            "{\"client\":\"lesta\",\"statsRetryCount\":-1}",
            "{\"client\":\"lesta\",\"statsRetryCount\":11}",
            "{\"client\":\"lesta\",\"statsRetryCount\":\"2\"}",
            "{\"client\":\"lesta\",\"statsRetryCount\":null}",
        ] {
            fs::write(directory.join(FILE_NAME), damaged).expect("write damaged retry count");
            let loaded = load(&directory);
            assert_eq!(loaded.stats_retry_count, 2, "{damaged}");
            assert_eq!(loaded.client, Client::Lesta);
        }

        let over_limit = Preferences {
            stats_retry_count: 25,
            ..Preferences::default()
        };
        save(&directory, &over_limit).expect("save normalized retry count");
        assert_eq!(load(&directory).stats_retry_count, 2);
        let _ = fs::remove_dir_all(&directory);
    }

    #[test]
    fn lan_share_preferences_default_off_round_trip_and_recover_safely() {
        let defaults = Preferences::default();
        assert!(!defaults.lan_share_enabled);
        assert_eq!(defaults.lan_share_port, LAN_SHARE_PORT_DEFAULT);
        assert_eq!(defaults.lan_share_token, None);

        let directory = temp_dir("lan-share-round-trip");
        let preferences = Preferences {
            lan_share_enabled: true,
            lan_share_port: 24567,
            lan_share_token: Some("TOKEN789".to_owned()),
            ..Preferences::default()
        };
        save(&directory, &preferences).expect("save lan share preferences");
        let raw = fs::read_to_string(directory.join(FILE_NAME)).expect("read preferences");
        assert!(raw.contains("\"lanShareEnabled\": true"), "{raw}");
        assert!(raw.contains("\"lanSharePort\": 24567"), "{raw}");
        assert!(raw.contains("\"lanShareToken\": \"TOKEN789\""), "{raw}");
        assert_eq!(load(&directory), preferences);

        for damaged in [
            "{\"client\":\"lesta\",\"lanShareEnabled\":\"yes\",\"lanSharePort\":80,\"lanShareToken\":\"bad token\"}",
            "{\"client\":\"lesta\",\"lanShareEnabled\":1,\"lanSharePort\":99999,\"lanShareToken\":\"123\"}",
            "{\"client\":\"lesta\",\"lanShareEnabled\":null,\"lanSharePort\":\"abc\",\"lanShareToken\":42}",
        ] {
            fs::write(directory.join(FILE_NAME), damaged).expect("write damaged lan share fields");
            let loaded = load(&directory);
            assert!(!loaded.lan_share_enabled, "{damaged}");
            assert_eq!(loaded.lan_share_port, LAN_SHARE_PORT_DEFAULT, "{damaged}");
            assert_eq!(loaded.lan_share_token, None, "{damaged}");
            assert_eq!(loaded.client, Client::Lesta, "{damaged}");
        }

        let normalized = Preferences {
            lan_share_port: 80,
            lan_share_token: Some("  short ".to_owned()),
            ..Preferences::default()
        };
        save(&directory, &normalized).expect("save normalized lan share preferences");
        let loaded = load(&directory);
        assert_eq!(loaded.lan_share_port, LAN_SHARE_PORT_DEFAULT);
        assert_eq!(loaded.lan_share_token, None);
        let _ = fs::remove_dir_all(&directory);
    }
}
