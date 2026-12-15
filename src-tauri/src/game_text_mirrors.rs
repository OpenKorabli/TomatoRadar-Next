//! Download node priority for the six community-localized MK game texts.
//!
//! The order is independent of whether a text file is already downloaded. It
//! is stored in `game-text-mirrors.json` beside the application preferences.
//! The default order follows the Windows system region; a saved global order
//! or a per-language order replaces only the effective order and never edits
//! the system default.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

use serde::{Deserialize, Serialize};
use tomato_game_l10n::GameLanguage;
use tomato_replay::Client;

use crate::game_text_store::{self, GameTextError, GameTextErrorCode};

const MIRRORS_FILE: &str = "game-text-mirrors.json";
const MAX_CONFIG_BYTES: u64 = 64 * 1024;
const MAX_CONFIG_VERSION: u32 = 1;

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);
static CONFIG_LOCK: OnceLock<Mutex<()>> = OnceLock::new();

fn config_lock() -> std::sync::MutexGuard<'static, ()> {
    CONFIG_LOCK
        .get_or_init(|| Mutex::new(()))
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// One fixed community download node. `auto` is intentionally absent: the
/// frontend never chooses a node directly and the backend applies the saved
/// order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mirror {
    Github,
    Gitlab,
    Gitee,
}

impl Mirror {
    /// Stable identifier stored in settings and sent over IPC.
    pub fn id(self) -> &'static str {
        match self {
            Self::Github => "github",
            Self::Gitlab => "gitlab",
            Self::Gitee => "gitee",
        }
    }

    /// Parses only the three fixed identifiers, never a URL or `auto`.
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "github" => Some(Self::Github),
            "gitlab" => Some(Self::Gitlab),
            "gitee" => Some(Self::Gitee),
            _ => None,
        }
    }

    /// All community nodes.
    pub const ALL: [Self; 3] = [Self::Github, Self::Gitlab, Self::Gitee];
}

/// Effective download node configuration returned to the interface.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MirrorPriorities {
    /// Current Windows region/system-language default.
    pub default_order: Vec<Mirror>,
    /// Saved global order, or `None` when the region default is followed.
    pub global_order: Option<Vec<Mirror>>,
    /// Per-language full orders keyed by locale tag.
    pub overrides: BTreeMap<String, Vec<Mirror>>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StoredMirrorConfig {
    #[serde(default)]
    version: u32,
    #[serde(default)]
    legacy_preferences_migrated: bool,
    #[serde(default)]
    global_order: Option<Vec<Mirror>>,
    #[serde(default)]
    overrides: BTreeMap<String, Vec<Mirror>>,
}

enum LoadedConfig {
    Missing,
    Valid(StoredMirrorConfig),
    Corrupt,
}

fn storage_error(error: impl std::fmt::Display) -> GameTextError {
    GameTextError::new(GameTextErrorCode::Storage, error.to_string())
}

fn invalid_order(detail: impl Into<String>) -> GameTextError {
    GameTextError::new(GameTextErrorCode::Source, detail)
}

fn unsupported_language(detail: impl Into<String>) -> GameTextError {
    GameTextError::new(GameTextErrorCode::Unsupported, detail)
}

fn config_path(config_dir: &Path) -> PathBuf {
    config_dir.join(MIRRORS_FILE)
}

/// Whether a locale has community download nodes in the current app.
pub fn supported_language(language: GameLanguage) -> bool {
    language != GameLanguage::Ru
}

fn supported_tag(tag: &str) -> bool {
    GameLanguage::ALL
        .into_iter()
        .any(|language| supported_language(language) && language.tag() == tag)
}

fn is_complete_order(order: &[Mirror]) -> bool {
    if order.len() != Mirror::ALL.len() {
        return false;
    }
    Mirror::ALL
        .iter()
        .all(|mirror| order.iter().filter(|entry| *entry == mirror).count() == 1)
}

fn validate_order_strings(order: &[String]) -> Result<Vec<Mirror>, GameTextError> {
    if order.len() != Mirror::ALL.len() {
        return Err(invalid_order("下载节点顺序必须完整包含三个节点"));
    }
    let mut parsed = Vec::with_capacity(order.len());
    for raw in order {
        let mirror = Mirror::parse(raw).ok_or_else(|| invalid_order("下载节点标识无效"))?;
        if parsed.contains(&mirror) {
            return Err(invalid_order("下载节点顺序包含重复项"));
        }
        parsed.push(mirror);
    }
    if !is_complete_order(&parsed) {
        return Err(invalid_order("下载节点顺序不完整"));
    }
    Ok(parsed)
}

fn validate_order(order: &[Mirror]) -> Option<Vec<Mirror>> {
    is_complete_order(order).then(|| order.to_vec())
}

fn sanitize(mut config: StoredMirrorConfig) -> StoredMirrorConfig {
    config.version = MAX_CONFIG_VERSION;
    config.global_order = config.global_order.as_deref().and_then(validate_order);
    config
        .overrides
        .retain(|tag, order| supported_tag(tag) && is_complete_order(order.as_slice()));
    config
}

fn load_file(config_dir: &Path) -> LoadedConfig {
    let path = config_path(config_dir);
    let metadata = match fs::metadata(&path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return LoadedConfig::Missing,
        Err(_) => return LoadedConfig::Corrupt,
    };
    if !metadata.is_file() || metadata.len() > MAX_CONFIG_BYTES {
        return LoadedConfig::Corrupt;
    }
    let bytes = match fs::read(&path) {
        Ok(bytes) => bytes,
        Err(_) => return LoadedConfig::Corrupt,
    };
    match serde_json::from_slice::<StoredMirrorConfig>(&bytes) {
        Ok(config) => LoadedConfig::Valid(sanitize(config)),
        Err(_) => LoadedConfig::Corrupt,
    }
}

fn unique_temp_path(config_dir: &Path) -> PathBuf {
    let counter = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    config_dir.join(format!(
        ".{MIRRORS_FILE}.{}.{counter}.tmp",
        std::process::id()
    ))
}

fn backup_path(path: &Path) -> PathBuf {
    let mut name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or(MIRRORS_FILE)
        .to_owned();
    name.push_str(".bak");
    path.with_file_name(name)
}

fn remove_quietly(path: &Path) {
    let _ = fs::remove_file(path);
}

fn atomic_write(path: &Path, bytes: &[u8]) -> Result<(), GameTextError> {
    let directory = path
        .parent()
        .ok_or_else(|| storage_error("下载节点配置没有父目录"))?;
    fs::create_dir_all(directory).map_err(storage_error)?;
    let temporary = unique_temp_path(directory);
    fs::write(&temporary, bytes).map_err(|error| {
        remove_quietly(&temporary);
        storage_error(error)
    })?;
    let backup = backup_path(path);
    if backup.exists() {
        if let Err(error) = fs::remove_file(&backup) {
            remove_quietly(&temporary);
            return Err(storage_error(error));
        }
    }
    let existed = path.exists();
    if existed {
        if let Err(error) = fs::rename(path, &backup) {
            remove_quietly(&temporary);
            return Err(storage_error(error));
        }
    }
    if let Err(error) = fs::rename(&temporary, path) {
        if existed && backup.exists() {
            let _ = fs::rename(&backup, path);
        }
        remove_quietly(&temporary);
        return Err(storage_error(error));
    }
    remove_quietly(&backup);
    Ok(())
}

fn persist(config_dir: &Path, config: &StoredMirrorConfig) -> Result<(), GameTextError> {
    let bytes = serde_json::to_vec_pretty(config).map_err(storage_error)?;
    if bytes.len() as u64 > MAX_CONFIG_BYTES {
        return Err(storage_error("下载节点配置过大"));
    }
    atomic_write(&config_path(config_dir), &bytes)
}

fn migrate_legacy_preferences(
    config_dir: &Path,
    config: &mut StoredMirrorConfig,
    default_order: &[Mirror],
) {
    let base = config
        .global_order
        .clone()
        .unwrap_or_else(|| default_order.to_vec());
    for language in GameLanguage::ALL {
        if !supported_language(language) {
            continue;
        }
        let tag = language.tag();
        if config.overrides.contains_key(tag) {
            continue;
        }
        let Some(record) =
            game_text_store::read_valid_download_record(config_dir, Client::Lesta, language)
        else {
            continue;
        };
        let Some(preference) = record
            .preference
            .as_deref()
            .map(str::trim)
            .and_then(Mirror::parse)
        else {
            continue;
        };
        let mut order = vec![preference];
        order.extend(base.iter().copied().filter(|mirror| *mirror != preference));
        config.overrides.insert(tag.to_owned(), order);
    }
    config.legacy_preferences_migrated = true;
}

fn read_locked(config_dir: &Path) -> StoredMirrorConfig {
    let default = default_order();
    match load_file(config_dir) {
        LoadedConfig::Corrupt => StoredMirrorConfig {
            version: MAX_CONFIG_VERSION,
            ..StoredMirrorConfig::default()
        },
        LoadedConfig::Missing => {
            let mut config = StoredMirrorConfig {
                version: MAX_CONFIG_VERSION,
                ..StoredMirrorConfig::default()
            };
            migrate_legacy_preferences(config_dir, &mut config, &default);
            if !config.overrides.is_empty() {
                let _ = persist(config_dir, &config);
            }
            config
        }
        LoadedConfig::Valid(mut config) => {
            if !config.legacy_preferences_migrated {
                migrate_legacy_preferences(config_dir, &mut config, &default);
                let _ = persist(config_dir, &config);
            }
            config
        }
    }
}

fn read_for_write(config_dir: &Path) -> Result<StoredMirrorConfig, GameTextError> {
    let default = default_order();
    let mut config = match load_file(config_dir) {
        LoadedConfig::Corrupt | LoadedConfig::Missing => StoredMirrorConfig {
            version: MAX_CONFIG_VERSION,
            ..StoredMirrorConfig::default()
        },
        LoadedConfig::Valid(config) => config,
    };
    if !config.legacy_preferences_migrated {
        migrate_legacy_preferences(config_dir, &mut config, &default);
    }
    Ok(config)
}

fn response(config: &StoredMirrorConfig, default_order: Vec<Mirror>) -> MirrorPriorities {
    MirrorPriorities {
        default_order,
        global_order: config.global_order.clone(),
        overrides: config.overrides.clone(),
    }
}

/// Reads the effective download node configuration without changing the
/// default order. A damaged file falls back to the region default.
pub fn priorities(config_dir: &Path) -> MirrorPriorities {
    let _guard = config_lock();
    let config = read_locked(config_dir);
    response(&config, default_order())
}

/// Saves one complete order or clears an override.
///
/// `language = None` addresses the global order; `order = None` restores the
/// region default for the global order or follows the global order for one
/// language. Unknown languages, incomplete orders, duplicates, URLs and
/// official-only Russian are rejected before the file is touched.
pub fn set_priority(
    config_dir: &Path,
    language: Option<&str>,
    order: Option<Vec<String>>,
) -> Result<MirrorPriorities, GameTextError> {
    let _guard = config_lock();
    let validated_language = match language {
        None => None,
        Some(raw) => {
            if !supported_tag(raw) {
                return Err(unsupported_language("该语言没有社区下载节点"));
            }
            Some(raw.to_owned())
        }
    };
    let validated_order = match order {
        None => None,
        Some(order) => Some(validate_order_strings(&order)?),
    };
    let mut config = read_for_write(config_dir)?;
    match (validated_language, validated_order) {
        (None, None) => {
            config.global_order = None;
        }
        (None, Some(order)) => {
            config.global_order = Some(order);
        }
        (Some(language), None) => {
            config.overrides.remove(&language);
        }
        (Some(language), Some(order)) => {
            config.overrides.insert(language, order);
        }
    }
    config.version = MAX_CONFIG_VERSION;
    config.legacy_preferences_migrated = true;
    persist(config_dir, &config)?;
    Ok(response(&config, default_order()))
}

/// Effective full order for one supported community language. The saved
/// per-language order wins, then the saved global order, then the current
/// Windows region default.
pub fn effective_order(
    config_dir: &Path,
    language: GameLanguage,
) -> Result<Vec<Mirror>, GameTextError> {
    if !supported_language(language) {
        return Err(unsupported_language("该语言没有社区下载节点"));
    }
    let _guard = config_lock();
    let default = default_order();
    let config = read_locked(config_dir);
    if let Some(order) = config.overrides.get(language.tag()) {
        return Ok(order.clone());
    }
    if let Some(order) = config.global_order {
        return Ok(order);
    }
    Ok(default)
}

fn cn_order() -> Vec<Mirror> {
    vec![Mirror::Gitee, Mirror::Gitlab, Mirror::Github]
}

fn international_order() -> Vec<Mirror> {
    vec![Mirror::Github, Mirror::Gitlab, Mirror::Gitee]
}

fn valid_geo_name(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.len() != 2 || !trimmed.bytes().all(|byte| byte.is_ascii_alphabetic()) {
        return None;
    }
    let upper = trimmed.to_ascii_uppercase();
    if upper == "ZZ" || upper == "XX" {
        return None;
    }
    Some(upper)
}

fn locale_region(raw: &str) -> Option<String> {
    let normalized = raw.trim().replace('_', "-");
    let mut parts = normalized.split('-');
    parts.next()?;
    for part in parts {
        if part.len() == 2 && part.bytes().all(|byte| byte.is_ascii_alphabetic()) {
            return Some(part.to_ascii_uppercase());
        }
        if part.len() == 3 && part.bytes().all(|byte| byte.is_ascii_digit()) {
            return Some(part.to_owned());
        }
    }
    None
}

/// Chooses the default order from explicit system region and locale inputs.
///
/// A valid two-letter Windows region decides the default, including regions
/// outside China. Only a missing or invalid region falls back to the region
/// subtag of the system locale tag.
pub fn default_order_for(geo_name: Option<&str>, locale_name: Option<&str>) -> Vec<Mirror> {
    if let Some(region) = geo_name.and_then(valid_geo_name) {
        return if region == "CN" {
            cn_order()
        } else {
            international_order()
        };
    }
    if let Some(region) = locale_name.and_then(locale_region) {
        return if region == "CN" {
            cn_order()
        } else {
            international_order()
        };
    }
    international_order()
}

#[cfg(windows)]
fn system_geo_name() -> Option<String> {
    use windows::Win32::Globalization::GetUserDefaultGeoName;
    let mut buffer = [0u16; 32];
    let written = unsafe { GetUserDefaultGeoName(&mut buffer) };
    if written <= 0 {
        return None;
    }
    let length = (written as usize).saturating_sub(1).min(buffer.len());
    Some(String::from_utf16_lossy(&buffer[..length]))
}

#[cfg(not(windows))]
fn system_geo_name() -> Option<String> {
    None
}

#[cfg(windows)]
fn system_locale_name() -> Option<String> {
    use windows::Win32::Globalization::GetUserDefaultLocaleName;
    let mut buffer = [0u16; 85];
    let written = unsafe { GetUserDefaultLocaleName(&mut buffer) };
    if written <= 0 {
        return None;
    }
    let length = (written as usize).saturating_sub(1).min(buffer.len());
    Some(String::from_utf16_lossy(&buffer[..length]))
}

#[cfg(not(windows))]
fn system_locale_name() -> Option<String> {
    None
}

/// Current default order from the Windows region and locale names.
pub fn default_order() -> Vec<Mirror> {
    let geo = system_geo_name();
    let locale = system_locale_name();
    default_order_for(geo.as_deref(), locale.as_deref())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::sync::{Arc, Barrier};
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_config(label: &str) -> PathBuf {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "tomato-radar-game-text-mirrors-{label}-{}-{stamp}",
            std::process::id()
        ));
        fs::create_dir_all(&path).expect("temp config");
        path
    }

    fn simple_mo(language: &str, value: &str) -> Vec<u8> {
        let metadata = format!("Language: {language}\n");
        let entries = [("", metadata.as_str()), ("IDS_MAP", value)];
        let count = entries.len();
        let mut keys = Vec::new();
        let mut values = Vec::new();
        for (key, value) in entries {
            keys.extend_from_slice(key.as_bytes());
            keys.push(0);
            values.extend_from_slice(value.as_bytes());
            values.push(0);
        }
        let mut origins = Vec::new();
        let mut translations = Vec::new();
        let mut cursor = 28 + count * 16;
        for (key, _) in entries {
            origins.push((cursor, key.len()));
            cursor += key.len() + 1;
        }
        for (_, value) in entries {
            translations.push((cursor, value.len()));
            cursor += value.len() + 1;
        }
        let mut out = Vec::with_capacity(cursor);
        let mut push = |value: u32| out.extend_from_slice(&value.to_le_bytes());
        push(0x9504_12de);
        push(0);
        push(count as u32);
        push(28);
        push((28 + count * 8) as u32);
        push(0);
        push(0);
        for (offset, length) in origins {
            push(length as u32);
            push(offset as u32);
        }
        for (offset, length) in translations {
            push(length as u32);
            push(offset as u32);
        }
        out.extend_from_slice(&keys);
        out.extend_from_slice(&values);
        out
    }

    fn strings(order: &[Mirror]) -> Vec<String> {
        order.iter().map(|mirror| mirror.id().to_owned()).collect()
    }

    #[test]
    fn default_order_uses_region_before_locale_and_falls_back_safely() {
        let cn = vec![Mirror::Gitee, Mirror::Gitlab, Mirror::Github];
        let international = vec![Mirror::Github, Mirror::Gitlab, Mirror::Gitee];
        assert_eq!(default_order_for(Some("CN"), Some("en-US")), cn);
        for region in ["TW", "HK", "MO", "SG", "US", "DE", "JP"] {
            assert_eq!(
                default_order_for(Some(region), Some("zh-CN")),
                international,
                "{region}"
            );
        }
        assert_eq!(default_order_for(None, Some("zh-CN")), cn);
        assert_eq!(default_order_for(None, Some("zh-Hans-CN")), cn);
        assert_eq!(default_order_for(None, Some("zh_TW")), international);
        assert_eq!(default_order_for(Some("ZZ"), Some("zh-CN")), cn);
        assert_eq!(default_order_for(Some(""), Some("zh-Hans-CN")), cn);
        assert_eq!(default_order_for(Some("not-a-region"), Some("zh-CN")), cn);
        assert_eq!(default_order_for(None, Some("zh-Hans")), international);
        assert_eq!(default_order_for(None, Some("en-US")), international);
        assert_eq!(default_order_for(None, None), international);
        assert_eq!(default_order_for(Some("ZZ"), None), international);
    }

    #[test]
    fn settings_survive_reopen_and_inherit_independent_and_reset() {
        let config = temp_config("settings");
        let base = priorities(&config);
        let custom = strings(&[Mirror::Gitlab, Mirror::Gitee, Mirror::Github]);
        let saved = set_priority(&config, None, Some(custom.clone())).expect("save global");
        assert_eq!(
            strings(saved.global_order.as_deref().expect("global")),
            custom
        );
        let reopened = priorities(&config);
        assert_eq!(
            reopened.global_order,
            Some(vec![Mirror::Gitlab, Mirror::Gitee, Mirror::Github])
        );
        assert_eq!(
            effective_order(&config, GameLanguage::En).expect("inherit"),
            reopened.global_order.clone().expect("global")
        );

        let override_order = strings(&[Mirror::Gitee, Mirror::Github, Mirror::Gitlab]);
        let saved = set_priority(&config, Some("zh-CN"), Some(override_order.clone()))
            .expect("save override");
        assert_eq!(
            strings(saved.overrides.get("zh-CN").expect("override")),
            override_order
        );
        assert_eq!(
            effective_order(&config, GameLanguage::ZhCn).expect("override"),
            vec![Mirror::Gitee, Mirror::Github, Mirror::Gitlab]
        );
        assert_eq!(
            effective_order(&config, GameLanguage::De).expect("inherit still"),
            reopened.global_order.clone().expect("global")
        );

        let followed = set_priority(&config, Some("zh-CN"), None).expect("follow");
        assert!(!followed.overrides.contains_key("zh-CN"));
        assert_eq!(
            effective_order(&config, GameLanguage::ZhCn).expect("follow effective"),
            followed.global_order.clone().expect("global")
        );
        let defaulted = set_priority(&config, None, None).expect("restore default");
        assert!(defaulted.global_order.is_none());
        assert_eq!(
            effective_order(&config, GameLanguage::De).expect("default effective"),
            base.default_order
        );
        assert!(!fs::read_to_string(config_path(&config))
            .expect("file")
            .is_empty());
        let _ = fs::remove_dir_all(&config);
    }

    #[test]
    fn invalid_orders_and_languages_are_rejected_without_changing_the_file() {
        let config = temp_config("invalid");
        let initial = set_priority(
            &config,
            Some("en"),
            Some(strings(&[Mirror::Gitee, Mirror::Gitlab, Mirror::Github])),
        )
        .expect("baseline");
        let before = fs::read(config_path(&config)).expect("baseline file");
        let invalid_orders = vec![
            vec![],
            vec!["github".to_owned()],
            vec!["github".to_owned(), "gitlab".to_owned()],
            vec![
                "github".to_owned(),
                "gitlab".to_owned(),
                "gitee".to_owned(),
                "github".to_owned(),
            ],
            vec!["github".to_owned(), "github".to_owned(), "gitee".to_owned()],
            vec!["github".to_owned(), "gitlab".to_owned(), "auto".to_owned()],
            vec![
                "github".to_owned(),
                "gitlab".to_owned(),
                "https://github.com".to_owned(),
            ],
            vec!["GitHub".to_owned(), "gitlab".to_owned(), "gitee".to_owned()],
            vec![
                "github".to_owned(),
                "gitlab".to_owned(),
                "unknown".to_owned(),
            ],
        ];
        for order in invalid_orders {
            let error = set_priority(&config, None, Some(order)).expect_err("invalid order");
            assert_eq!(error.code(), "game-text-source");
            assert_eq!(fs::read(config_path(&config)).expect("unchanged"), before);
        }
        for language in ["ru", "auto", "zh-cn", "fr", "", "zh-CN:1"] {
            let error = set_priority(
                &config,
                Some(language),
                Some(strings(&[Mirror::Github, Mirror::Gitlab, Mirror::Gitee])),
            )
            .expect_err("invalid language");
            assert_eq!(error.code(), "game-text-unsupported", "{language}");
            assert_eq!(fs::read(config_path(&config)).expect("unchanged"), before);
        }
        assert_eq!(priorities(&config), initial);
        let _ = fs::remove_dir_all(&config);
    }

    #[test]
    fn explicit_legacy_preference_migrates_once_and_follow_does_not_resurrect_it() {
        let config = temp_config("legacy");
        let mo = simple_mo("zh_CN", "Legacy");
        game_text_store::install_download_with_preference(
            &config,
            Client::Lesta,
            GameLanguage::ZhCn,
            &mo,
            "v1",
            "github",
            Some("gitee"),
            None,
            None,
            None,
        )
        .expect("legacy download");
        let migrated = priorities(&config);
        let mut expected = vec![Mirror::Gitee];
        expected.extend(
            migrated
                .default_order
                .iter()
                .copied()
                .filter(|mirror| *mirror != Mirror::Gitee),
        );
        assert_eq!(migrated.overrides.get("zh-CN"), Some(&expected));

        set_priority(&config, Some("zh-CN"), None).expect("follow global");
        let followed = priorities(&config);
        assert!(!followed.overrides.contains_key("zh-CN"));
        let again = priorities(&config);
        assert!(
            !again.overrides.contains_key("zh-CN"),
            "the old record preference must not restore the override"
        );
        let _ = fs::remove_dir_all(&config);
    }

    #[test]
    fn historical_source_without_explicit_preference_is_not_migrated() {
        let config = temp_config("no-preference");
        let mo = simple_mo("en", "Historical");
        game_text_store::install_download(
            &config,
            Client::Lesta,
            GameLanguage::En,
            &mo,
            "v1",
            "gitee",
            None,
            None,
            None,
        )
        .expect("historical download");
        let loaded = priorities(&config);
        assert!(!loaded.overrides.contains_key("en"));
        let _ = fs::remove_dir_all(&config);
    }

    #[test]
    fn corrupt_configuration_falls_back_to_the_default_order() {
        let config = temp_config("corrupt");
        fs::write(config_path(&config), b"{ not json").expect("corrupt file");
        let loaded = priorities(&config);
        assert!(loaded.global_order.is_none());
        assert!(loaded.overrides.is_empty());
        assert_eq!(loaded.default_order, default_order());
        let _ = fs::remove_dir_all(&config);
    }

    #[test]
    fn concurrent_overrides_do_not_lose_writes() {
        let config = Arc::new(temp_config("concurrent"));
        let barrier = Arc::new(Barrier::new(3));
        let mut handles = Vec::new();
        for (language, order) in [
            ("en", [Mirror::Gitee, Mirror::Gitlab, Mirror::Github]),
            ("de", [Mirror::Gitlab, Mirror::Gitee, Mirror::Github]),
            ("ja", [Mirror::Github, Mirror::Gitee, Mirror::Gitlab]),
        ] {
            let config = Arc::clone(&config);
            let barrier = Arc::clone(&barrier);
            handles.push(std::thread::spawn(move || {
                barrier.wait();
                set_priority(&config, Some(language), Some(strings(&order))).expect("save");
            }));
        }
        for handle in handles {
            handle.join().expect("thread");
        }
        let loaded = priorities(&config);
        assert_eq!(loaded.overrides.len(), 3);
        assert_eq!(
            loaded.overrides.get("en"),
            Some(&vec![Mirror::Gitee, Mirror::Gitlab, Mirror::Github])
        );
        assert_eq!(
            loaded.overrides.get("de"),
            Some(&vec![Mirror::Gitlab, Mirror::Gitee, Mirror::Github])
        );
        assert_eq!(
            loaded.overrides.get("ja"),
            Some(&vec![Mirror::Github, Mirror::Gitee, Mirror::Gitlab])
        );
        let _ = fs::remove_dir_all(config.as_path());
    }
}
