//! Managed game text files stored inside the application configuration folder.
//!
//! Each client, locale and source owns one MO file and one JSON record. The
//! application never writes to the user's original import or to a game folder:
//! an import is copied into this managed area, and a download is verified in
//! memory before it replaces only the managed download file.
//!
//! Lookup order is implemented by the resolver in [`crate::game_text`]. This
//! module only validates and stores files, reports the effective source, and
//! deletes known managed files. Paths are assembled from fixed components and
//! typed client/locale/source values, never from a webview-supplied path.

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tomato_game_l10n::{
    is_local_layer_id, GameClient, GameLanguage, LocalLayerInfo, LocalText, MoCatalog, MoMetadata,
};
use tomato_replay::Client;

/// Upper bound for a managed MO file read or downloaded in one piece.
pub const MAX_MANAGED_MO_BYTES: usize = 32 * 1024 * 1024;
/// Upper bound for a managed JSON record.
const MAX_RECORD_BYTES: u64 = 64 * 1024;
const MANAGED_DIRECTORY: &str = "game-text";
const IMPORTS_DIRECTORY: &str = "imports";
const SOURCES_FILE: &str = "sources.json";
const LOCAL_SOURCE_ID: &str = "local";
const DOWNLOAD_SOURCE_ID: &str = "download";
const BUNDLED_SOURCE_ID: &str = "bundled";
const LOCAL_SOURCE_NAME: &str = "游戏文件";
const IMPORT_ID_PREFIX: &str = "imp-";
const IMPORT_ID_HEX_LENGTH: usize = 24;
const MAX_IMPORTS: usize = 64;
const MAX_SOURCE_ORDER: usize = 256;
const MAX_LOCAL_LAYER_PREFERENCES: usize = 256;
const MAX_DIRECTORY_DEPTH: usize = 4;
const MAX_DIRECTORY_ENTRIES: usize = 512;

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);
static STORE_LOCK: OnceLock<Mutex<()>> = OnceLock::new();
#[cfg(test)]
thread_local! {
    static TEST_FAIL_RECORD_SWAP: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn store_lock() -> std::sync::MutexGuard<'static, ()> {
    STORE_LOCK
        .get_or_init(|| Mutex::new(()))
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Actionable failure code. The UI maps the code to its own localized text and
/// never displays the internal detail string.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GameTextErrorCode {
    Network,
    Http,
    TooLarge,
    InvalidMo,
    WrongLanguage,
    Unsupported,
    Untrusted,
    Storage,
    Read,
    Picker,
    NotFound,
    Source,
}

impl GameTextErrorCode {
    /// Stable code sent over IPC and matched by the interface.
    pub fn code(self) -> &'static str {
        match self {
            Self::Network => "game-text-network",
            Self::Http => "game-text-http",
            Self::TooLarge => "game-text-too-large",
            Self::InvalidMo => "game-text-invalid",
            Self::WrongLanguage => "game-text-language",
            Self::Unsupported => "game-text-unsupported",
            Self::Untrusted => "game-text-untrusted",
            Self::Storage => "game-text-storage",
            Self::Read => "game-text-read",
            Self::Picker => "game-text-picker",
            Self::NotFound => "game-text-not-found",
            Self::Source => "game-text-source",
        }
    }
}

/// Failure while importing, reading, validating or deleting game text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GameTextError {
    code: GameTextErrorCode,
    detail: String,
}

impl GameTextError {
    /// Creates an error with a stable code and an internal diagnostic.
    pub fn new(code: GameTextErrorCode, detail: impl Into<String>) -> Self {
        Self {
            code,
            detail: detail.into(),
        }
    }

    /// Stable code sent to the interface.
    pub fn code(&self) -> &'static str {
        self.code.code()
    }

    /// Internal diagnostic only used by logs and the diagnostic example.
    pub fn detail(&self) -> &str {
        &self.detail
    }
}

impl fmt::Display for GameTextError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let label = match self.code {
            GameTextErrorCode::Network => "无法连接游戏文本来源",
            GameTextErrorCode::Http => "游戏文本来源返回异常状态",
            GameTextErrorCode::TooLarge => "文件超过允许大小",
            GameTextErrorCode::InvalidMo => "文件不是有效的游戏文本",
            GameTextErrorCode::WrongLanguage => "文件语言与所选语言不一致",
            GameTextErrorCode::Unsupported => "当前语言不支持所选下载来源",
            GameTextErrorCode::Untrusted => "下载地址不受信任",
            GameTextErrorCode::Storage => "无法写入或删除托管游戏文本",
            GameTextErrorCode::Read => "无法读取游戏文本文件",
            GameTextErrorCode::Picker => "无法打开文件选择器",
            GameTextErrorCode::NotFound => "来源中没有所需的游戏文本",
            GameTextErrorCode::Source => "游戏文本来源顺序无效",
        };
        if self.detail.is_empty() {
            formatter.write_str(label)
        } else {
            write!(formatter, "{label}：{}", self.detail)
        }
    }
}

impl std::error::Error for GameTextError {}

/// Which managed copy is addressed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ManagedSource {
    Import,
    Download,
}

impl ManagedSource {
    fn stem(self) -> &'static str {
        match self {
            Self::Import => "import",
            Self::Download => "download",
        }
    }
}

/// Source that actually answers the requested locale's lookups.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GameTextOrigin {
    Import,
    Local,
    Download,
    Bundled,
}

/// Kind of one selectable game text source.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SourceKind {
    Import,
    Local,
    Download,
    Bundled,
}

/// One local MO layer nested inside the local group.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceLayer {
    pub id: String,
    pub name: String,
    pub enabled: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<u64>,
}

/// One selectable source in priority order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceEntry {
    pub id: String,
    pub kind: SourceKind,
    pub enabled: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub layers: Option<Vec<SourceLayer>>,
}

/// Layer toggle sent by the interface for the local source.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceLayerOrder {
    pub id: String,
    pub enabled: bool,
}

/// One source entry sent by the interface. The bundled source is never sent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceOrder {
    pub id: String,
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layers: Option<Vec<SourceLayerOrder>>,
}

/// One per-file result of a multi-file import.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportFileResult {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// Public description of one managed file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ManagedFileInfo {
    pub source: ManagedSource,
    pub size: u64,
    pub sha256: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub original_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mirror: Option<String>,
}

/// Stored record for a user import.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ImportRecord {
    original_name: String,
    size: u64,
    sha256: String,
    language: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    imported_at: Option<u64>,
}

/// Stored record for a downloaded copy. Reads accept older/missing optional
/// fields so a damaged record never discards the validated MO file.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadRecord {
    pub version: String,
    pub size: u64,
    pub sha256: String,
    pub source: String,
    /// Community mirror explicitly selected by the user, retained for later
    /// bulk updates when that mirror is still offered for the language.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preference: Option<String>,
    #[serde(default)]
    pub etag: Option<String>,
    #[serde(default)]
    pub part: Option<String>,
    #[serde(default)]
    pub archive: Option<String>,
}

/// Status of one language row in the manager.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GameTextLanguageStatus {
    pub language: String,
    pub effective: GameTextOrigin,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<u64>,
    pub local: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub local_size: Option<u64>,
    /// Numeric build directory of the installed game that supplied a local MO.
    /// Shown even when an import or download is the effective source.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub local_version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub import: Option<ManagedFileInfo>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub download: Option<ManagedFileInfo>,
    pub bundled: bool,
    /// Community mirrors that actually offer this language. Empty means only
    /// the official game source is offered.
    pub mirrors: Vec<String>,
    /// Selectable sources in priority order, ending with the bundled source.
    pub sources: Vec<SourceEntry>,
}

/// Status of one client tab.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GameTextClientStatus {
    pub client: Client,
    pub languages: Vec<GameTextLanguageStatus>,
}

/// Complete manager payload.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GameTextOverview {
    pub clients: Vec<GameTextClientStatus>,
    pub managed_bytes: u64,
}

/// One enabled lookup target in resolved priority order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SourceAction {
    Import { id: String, legacy: bool },
    Local { layers: Vec<String> },
    Download,
    Bundled,
}

/// Effective source ordering and lookup plan for one client and locale.
#[derive(Debug, Clone)]
pub struct SourceState {
    /// User-visible sources in priority order, including disabled ones and the
    /// always-enabled bundled source at the end.
    pub entries: Vec<SourceEntry>,
    /// Enabled sources ready for lookups, ending with the bundled source.
    pub plan: Vec<SourceAction>,
    /// First enabled source that actually has usable data.
    pub effective: GameTextOrigin,
    /// Bytes of the effective source when it has a meaningful size.
    pub effective_size: Option<u64>,
    /// First available import used for the compatible status field.
    pub first_import: Option<ManagedFileInfo>,
    /// Available managed download used for the compatible status field.
    pub download: Option<ManagedFileInfo>,
    /// Whether the locale has any local layer.
    pub local_available: bool,
}

/// Root of every managed game text file.
pub fn managed_root(config_dir: &Path) -> PathBuf {
    config_dir.join(MANAGED_DIRECTORY)
}

/// Directory for one client and locale.
pub fn locale_dir(config_dir: &Path, client: Client, language: GameLanguage) -> PathBuf {
    managed_root(config_dir)
        .join(game_client(client).key())
        .join(language.tag())
}

/// Managed MO path for one client, locale and source.
pub fn managed_file(
    config_dir: &Path,
    client: Client,
    language: GameLanguage,
    source: ManagedSource,
) -> PathBuf {
    locale_dir(config_dir, client, language).join(format!("{}.mo", source.stem()))
}

fn managed_record(
    config_dir: &Path,
    client: Client,
    language: GameLanguage,
    source: ManagedSource,
) -> PathBuf {
    locale_dir(config_dir, client, language).join(format!("{}.json", source.stem()))
}

fn managed_backup(
    config_dir: &Path,
    client: Client,
    language: GameLanguage,
    source: ManagedSource,
) -> PathBuf {
    locale_dir(config_dir, client, language).join(format!("{}.mo.bak", source.stem()))
}

fn record_backup(
    config_dir: &Path,
    client: Client,
    language: GameLanguage,
    source: ManagedSource,
) -> PathBuf {
    locale_dir(config_dir, client, language).join(format!("{}.json.bak", source.stem()))
}

fn imports_dir(config_dir: &Path, client: Client, language: GameLanguage) -> PathBuf {
    locale_dir(config_dir, client, language).join(IMPORTS_DIRECTORY)
}

fn import_mo_path(config_dir: &Path, client: Client, language: GameLanguage, id: &str) -> PathBuf {
    imports_dir(config_dir, client, language).join(format!("{id}.mo"))
}

fn import_record_path(
    config_dir: &Path,
    client: Client,
    language: GameLanguage,
    id: &str,
) -> PathBuf {
    imports_dir(config_dir, client, language).join(format!("{id}.json"))
}

fn sources_path(config_dir: &Path, client: Client, language: GameLanguage) -> PathBuf {
    locale_dir(config_dir, client, language).join(SOURCES_FILE)
}

fn game_client(client: Client) -> GameClient {
    match client {
        Client::Wargaming => GameClient::Wargaming,
        Client::Lesta => GameClient::Lesta,
    }
}

fn replay_client(client: GameClient) -> Client {
    match client {
        GameClient::Wargaming => Client::Wargaming,
        GameClient::Lesta => Client::Lesta,
    }
}

fn storage_error(error: impl fmt::Display) -> GameTextError {
    GameTextError::new(GameTextErrorCode::Storage, error.to_string())
}

fn invalid_mo(detail: impl Into<String>) -> GameTextError {
    GameTextError::new(GameTextErrorCode::InvalidMo, detail)
}

fn wrong_language(detail: impl Into<String>) -> GameTextError {
    GameTextError::new(GameTextErrorCode::WrongLanguage, detail)
}

fn too_large(detail: impl Into<String>) -> GameTextError {
    GameTextError::new(GameTextErrorCode::TooLarge, detail)
}

/// Why a MO metadata block does or does not identify a language.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeclaredLanguage {
    Known(GameLanguage),
    Ambiguous,
    Unsupported,
}

/// Small, deliberate language reader for imported and downloaded MO files.
///
/// `Language:` names a concrete locale when present. A bare `zh` is resolved
/// from the project header. Project headers that name a localization project
/// (for example `Mir Korabley Localization CHS`) also identify a language.
/// Generic project names such as `World Of Warships` and `Mir Korabley` do not
/// claim any language, so the language row the user selected resolves that
/// ambiguity. An explicit unknown language still counts as a conflict.
pub fn declared_language(metadata: &MoMetadata) -> DeclaredLanguage {
    let project = metadata.project_id_version.as_deref().unwrap_or("");
    if let Some(raw) = metadata.language.as_deref() {
        let normalized = raw.trim().replace('_', "-").to_ascii_lowercase();
        if let Some(language) = GameLanguage::from_tag(&normalized) {
            return DeclaredLanguage::Known(language);
        }
        if normalized == "zh" {
            return match project_language(project) {
                Some(language) => DeclaredLanguage::Known(language),
                None => DeclaredLanguage::Ambiguous,
            };
        }
        if !normalized.is_empty() {
            return DeclaredLanguage::Unsupported;
        }
    }
    match project_language(project) {
        Some(language) => DeclaredLanguage::Known(language),
        None => DeclaredLanguage::Ambiguous,
    }
}

fn project_language(project: &str) -> Option<GameLanguage> {
    let upper = project.to_ascii_uppercase();
    let tokens: Vec<&str> = upper
        .split(|character: char| !character.is_ascii_alphanumeric())
        .filter(|token| !token.is_empty())
        .collect();
    if tokens.contains(&"CHT")
        || tokens.contains(&"TRADITIONAL")
        || project.contains("繁體")
        || project.contains("繁体")
    {
        return Some(GameLanguage::ZhTw);
    }
    if tokens.contains(&"CHS")
        || tokens.contains(&"SIMPLIFIED")
        || project.contains("简体")
        || project.contains("簡體")
    {
        return Some(GameLanguage::ZhCn);
    }
    if tokens.contains(&"LOCALIZATION") {
        for token in &tokens {
            let language = match *token {
                "EN" | "ENG" | "ENGLISH" => GameLanguage::En,
                "RU" | "RUS" | "RUSSIAN" => GameLanguage::Ru,
                "DE" | "DEU" | "GERMAN" => GameLanguage::De,
                "JA" | "JPN" | "JAPANESE" => GameLanguage::Ja,
                "ES" | "ESP" | "SPANISH" => GameLanguage::Es,
                _ => continue,
            };
            return Some(language);
        }
    }
    None
}

fn check_language(metadata: &MoMetadata, expected: GameLanguage) -> Result<(), GameTextError> {
    match declared_language(metadata) {
        DeclaredLanguage::Known(language) if language == expected => Ok(()),
        DeclaredLanguage::Known(language) => Err(wrong_language(format!(
            "文件声明为 {}，但选择了 {}",
            language.tag(),
            expected.tag()
        ))),
        DeclaredLanguage::Unsupported => Err(wrong_language("文件声明的语言不在支持的七种语言中")),
        DeclaredLanguage::Ambiguous => Ok(()),
    }
}

/// Parses and validates game text bytes for one selected language.
///
/// The selected language resolves an ambiguous header. A header that names a
/// different supported language is rejected. The catalog must contain at least
/// one `IDS_` game key so an unrelated valid MO is not installed.
pub fn validate_text_bytes(
    bytes: &[u8],
    language: GameLanguage,
) -> Result<MoCatalog, GameTextError> {
    if bytes.is_empty() {
        return Err(invalid_mo("文件为空"));
    }
    if bytes.len() > MAX_MANAGED_MO_BYTES {
        return Err(too_large("MO 文件超过 32 MiB"));
    }
    let catalog = MoCatalog::parse(bytes).map_err(|error| invalid_mo(error.to_string()))?;
    if catalog.is_empty() || !catalog.has_key_prefix("IDS_") {
        return Err(invalid_mo("MO 文件不包含游戏文本"));
    }
    check_language(catalog.metadata(), language)?;
    Ok(catalog)
}

fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut output = String::with_capacity(64);
    for byte in digest {
        use std::fmt::Write as _;
        let _ = write!(output, "{byte:02x}");
    }
    output
}

/// Reads at most `limit` bytes from a regular file.
pub fn read_bounded(path: &Path, limit: usize) -> Result<Vec<u8>, GameTextError> {
    let metadata = fs::metadata(path)
        .map_err(|error| GameTextError::new(GameTextErrorCode::Read, error.to_string()))?;
    if !metadata.is_file() {
        return Err(GameTextError::new(
            GameTextErrorCode::Read,
            "目标不是普通文件",
        ));
    }
    if metadata.len() > limit as u64 {
        return Err(too_large("读取内容超过上限"));
    }
    let file = fs::File::open(path)
        .map_err(|error| GameTextError::new(GameTextErrorCode::Read, error.to_string()))?;
    let mut bytes = Vec::with_capacity(metadata.len() as usize);
    file.take(limit.saturating_add(1) as u64)
        .read_to_end(&mut bytes)
        .map_err(|error| GameTextError::new(GameTextErrorCode::Read, error.to_string()))?;
    if bytes.len() > limit {
        return Err(too_large("读取内容超过上限"));
    }
    Ok(bytes)
}

/// Loads a managed MO for lookups. Invalid or wrongly placed files are
/// ignored so the resolver falls back to the next source.
pub fn load_managed_catalog(
    config_dir: &Path,
    client: GameClient,
    language: GameLanguage,
    source: ManagedSource,
) -> Option<MoCatalog> {
    let replay = replay_client(client);
    let path = managed_file(config_dir, replay, language, source);
    let metadata = fs::metadata(&path).ok()?;
    if !metadata.is_file() || metadata.len() > MAX_MANAGED_MO_BYTES as u64 {
        return None;
    }
    let bytes = read_bounded(&path, MAX_MANAGED_MO_BYTES).ok()?;
    let catalog = validate_text_bytes(&bytes, language).ok()?;
    if !managed_record_allows(config_dir, replay, language, source, &bytes) {
        return None;
    }
    Some(catalog)
}

/// Loads one managed import, validating that the recorded metadata and the
/// content-derived identifier still match the bytes on disk.
pub fn load_import_catalog(
    config_dir: &Path,
    client: GameClient,
    language: GameLanguage,
    id: &str,
    legacy: bool,
) -> Option<MoCatalog> {
    if !is_import_id(id) {
        return None;
    }
    let replay = replay_client(client);
    if legacy {
        let path = managed_file(config_dir, replay, language, ManagedSource::Import);
        let bytes = read_bounded(&path, MAX_MANAGED_MO_BYTES).ok()?;
        let catalog = validate_text_bytes(&bytes, language).ok()?;
        if import_id_from_sha(&sha256_hex(&bytes)) != id {
            return None;
        }
        if !managed_record_allows(config_dir, replay, language, ManagedSource::Import, &bytes) {
            return None;
        }
        return Some(catalog);
    }
    let path = import_mo_path(config_dir, replay, language, id);
    let bytes = read_bounded(&path, MAX_MANAGED_MO_BYTES).ok()?;
    let catalog = validate_text_bytes(&bytes, language).ok()?;
    if import_id_from_sha(&sha256_hex(&bytes)) != id {
        return None;
    }
    match read_stored_record::<ImportRecord>(&import_record_path(config_dir, replay, language, id))
    {
        StoredRecord::Missing => return None,
        StoredRecord::Invalid => return None,
        StoredRecord::Valid(record) => {
            if !import_record_matches(&record, &bytes, language) {
                return None;
            }
        }
    }
    Some(catalog)
}

enum StoredRecord<T> {
    Missing,
    Invalid,
    Valid(T),
}

/// Reads an optional record while keeping "absent" separate from "damaged".
/// A damaged record is never treated as an older record that can be ignored.
fn optional_record_bytes(path: &Path) -> Option<Option<Vec<u8>>> {
    match fs::metadata(path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Some(None),
        Ok(metadata) if metadata.is_file() && metadata.len() <= MAX_RECORD_BYTES => {
            read_bounded(path, MAX_RECORD_BYTES as usize).ok().map(Some)
        }
        _ => None,
    }
}

fn read_stored_record<T: for<'de> Deserialize<'de>>(path: &Path) -> StoredRecord<T> {
    match optional_record_bytes(path) {
        None => StoredRecord::Invalid,
        Some(None) => StoredRecord::Missing,
        Some(Some(bytes)) => match serde_json::from_slice(&bytes) {
            Ok(record) => StoredRecord::Valid(record),
            Err(_) => StoredRecord::Invalid,
        },
    }
}

fn hash_matches(recorded: &str, bytes: &[u8]) -> bool {
    recorded.eq_ignore_ascii_case(&sha256_hex(bytes))
}

fn import_record_matches(record: &ImportRecord, bytes: &[u8], language: GameLanguage) -> bool {
    record.size == bytes.len() as u64
        && record.language == language.tag()
        && hash_matches(&record.sha256, bytes)
}

fn download_record_matches(record: &DownloadRecord, bytes: &[u8]) -> bool {
    record.size == bytes.len() as u64 && hash_matches(&record.sha256, bytes)
}

/// A persisted record, when present, must describe the bytes on disk. A
/// missing record only occurs for an older or hand-created managed copy.
fn managed_record_allows(
    config_dir: &Path,
    client: Client,
    language: GameLanguage,
    source: ManagedSource,
    bytes: &[u8],
) -> bool {
    let path = managed_record(config_dir, client, language, source);
    match source {
        ManagedSource::Import => match read_stored_record::<ImportRecord>(&path) {
            StoredRecord::Missing => true,
            StoredRecord::Invalid => false,
            StoredRecord::Valid(record) => import_record_matches(&record, bytes, language),
        },
        ManagedSource::Download => match read_stored_record::<DownloadRecord>(&path) {
            StoredRecord::Missing => true,
            StoredRecord::Invalid => false,
            StoredRecord::Valid(record) => download_record_matches(&record, bytes),
        },
    }
}

fn import_id_from_sha(sha256: &str) -> String {
    let prefix: String = sha256.chars().take(IMPORT_ID_HEX_LENGTH).collect();
    format!("{IMPORT_ID_PREFIX}{prefix}")
}

fn is_import_id(value: &str) -> bool {
    value.len() == IMPORT_ID_PREFIX.len() + IMPORT_ID_HEX_LENGTH
        && value.starts_with(IMPORT_ID_PREFIX)
        && value.as_bytes()[IMPORT_ID_PREFIX.len()..]
            .iter()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

#[derive(Debug, Clone)]
struct ImportEntry {
    id: String,
    legacy: bool,
    info: ManagedFileInfo,
    imported_at: u64,
}

fn legacy_import_entry(
    config_dir: &Path,
    client: Client,
    language: GameLanguage,
) -> Option<ImportEntry> {
    let bytes = read_bounded(
        &managed_file(config_dir, client, language, ManagedSource::Import),
        MAX_MANAGED_MO_BYTES,
    )
    .ok()?;
    validate_text_bytes(&bytes, language).ok()?;
    let size = bytes.len() as u64;
    let sha256 = sha256_hex(&bytes);
    let (original_name, imported_at) = match read_stored_record::<ImportRecord>(&managed_record(
        config_dir,
        client,
        language,
        ManagedSource::Import,
    )) {
        StoredRecord::Missing => (None, 0),
        StoredRecord::Invalid => return None,
        StoredRecord::Valid(record) => {
            if !import_record_matches(&record, &bytes, language) {
                return None;
            }
            (Some(record.original_name), record.imported_at.unwrap_or(0))
        }
    };
    let id = import_id_from_sha(&sha256);
    Some(ImportEntry {
        id,
        legacy: true,
        info: ManagedFileInfo {
            source: ManagedSource::Import,
            size,
            sha256,
            version: None,
            original_name,
            mirror: None,
        },
        imported_at,
    })
}

fn multi_import_entries(
    config_dir: &Path,
    client: Client,
    language: GameLanguage,
) -> Vec<ImportEntry> {
    let directory = imports_dir(config_dir, client, language);
    let Ok(entries) = fs::read_dir(&directory) else {
        return Vec::new();
    };
    let mut found = Vec::new();
    for entry in entries.flatten().take(MAX_DIRECTORY_ENTRIES) {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let Some(id) = path
            .file_stem()
            .and_then(|stem| stem.to_str())
            .map(str::to_owned)
        else {
            continue;
        };
        if !is_import_id(&id) || !path_suffix_is(&path, "mo") {
            continue;
        }
        let bytes = match read_bounded(&path, MAX_MANAGED_MO_BYTES) {
            Ok(bytes) => bytes,
            Err(_) => continue,
        };
        if validate_text_bytes(&bytes, language).is_err() {
            continue;
        }
        let sha256 = sha256_hex(&bytes);
        if import_id_from_sha(&sha256) != id {
            continue;
        }
        let (original_name, imported_at) = match read_stored_record::<ImportRecord>(
            &import_record_path(config_dir, client, language, &id),
        ) {
            StoredRecord::Missing => continue,
            StoredRecord::Invalid => continue,
            StoredRecord::Valid(record) => {
                if !import_record_matches(&record, &bytes, language) {
                    continue;
                }
                (Some(record.original_name), record.imported_at.unwrap_or(0))
            }
        };
        found.push(ImportEntry {
            id,
            legacy: false,
            info: ManagedFileInfo {
                source: ManagedSource::Import,
                size: bytes.len() as u64,
                sha256,
                version: None,
                original_name,
                mirror: None,
            },
            imported_at,
        });
    }
    found.sort_by(|left, right| {
        right
            .imported_at
            .cmp(&left.imported_at)
            .then_with(|| left.id.cmp(&right.id))
    });
    found
}

fn path_suffix_is(path: &Path, extension: &str) -> bool {
    path.extension()
        .and_then(|value| value.to_str())
        .is_some_and(|value| value.eq_ignore_ascii_case(extension))
}

/// All valid imports for one locale, newest first by default.
fn read_valid_imports(
    config_dir: &Path,
    client: Client,
    language: GameLanguage,
) -> Vec<ImportEntry> {
    let mut imports = multi_import_entries(config_dir, client, language);
    if let Some(legacy) = legacy_import_entry(config_dir, client, language) {
        if !imports.iter().any(|entry| entry.id == legacy.id) {
            imports.push(legacy);
        }
    }
    imports.sort_by(|left, right| {
        right
            .imported_at
            .cmp(&left.imported_at)
            .then_with(|| left.id.cmp(&right.id))
    });
    imports.truncate(MAX_IMPORTS);
    imports
}

fn download_info(
    config_dir: &Path,
    client: Client,
    language: GameLanguage,
) -> Option<ManagedFileInfo> {
    let bytes = read_bounded(
        &managed_file(config_dir, client, language, ManagedSource::Download),
        MAX_MANAGED_MO_BYTES,
    )
    .ok()?;
    validate_text_bytes(&bytes, language).ok()?;
    let size = bytes.len() as u64;
    let sha256 = sha256_hex(&bytes);
    let (version, mirror) = match read_stored_record::<DownloadRecord>(&managed_record(
        config_dir,
        client,
        language,
        ManagedSource::Download,
    )) {
        StoredRecord::Missing => (None, None),
        StoredRecord::Invalid => return None,
        StoredRecord::Valid(record) => {
            if !download_record_matches(&record, &bytes) {
                return None;
            }
            (Some(record.version), Some(record.source))
        }
    };
    Some(ManagedFileInfo {
        source: ManagedSource::Download,
        size,
        sha256,
        version,
        original_name: None,
        mirror,
    })
}

fn default_enabled() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct SourcePreferences {
    #[serde(default)]
    version: u32,
    #[serde(default)]
    order: Vec<SourcePreference>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SourcePreference {
    id: String,
    #[serde(default = "default_enabled")]
    enabled: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    layers: Vec<LayerPreference>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct LayerPreference {
    id: String,
    #[serde(default = "default_enabled")]
    enabled: bool,
}

fn valid_source_id(id: &str) -> bool {
    id == LOCAL_SOURCE_ID || id == DOWNLOAD_SOURCE_ID || is_import_id(id)
}

fn sanitize_preferences(preferences: SourcePreferences) -> SourcePreferences {
    let mut seen = HashSet::new();
    let mut order = Vec::new();
    for preference in preferences.order.into_iter().take(MAX_SOURCE_ORDER) {
        if !valid_source_id(&preference.id) || !seen.insert(preference.id.clone()) {
            continue;
        }
        let layers = if preference.id == LOCAL_SOURCE_ID {
            let mut seen_layers = HashSet::new();
            preference
                .layers
                .into_iter()
                .take(MAX_LOCAL_LAYER_PREFERENCES)
                .filter(|layer| {
                    is_local_layer_id(&layer.id) && seen_layers.insert(layer.id.clone())
                })
                .collect()
        } else {
            Vec::new()
        };
        order.push(SourcePreference {
            id: preference.id,
            enabled: preference.enabled,
            layers,
        });
    }
    SourcePreferences { version: 1, order }
}

fn read_source_preferences(
    config_dir: &Path,
    client: Client,
    language: GameLanguage,
) -> Option<SourcePreferences> {
    let path = sources_path(config_dir, client, language);
    let bytes = match optional_record_bytes(&path) {
        Some(Some(bytes)) => bytes,
        _ => return None,
    };
    let parsed: SourcePreferences = serde_json::from_slice(&bytes).ok()?;
    Some(sanitize_preferences(parsed))
}

fn atomic_write(path: &Path, bytes: &[u8]) -> Result<(), GameTextError> {
    let directory = path
        .parent()
        .ok_or_else(|| storage_error("托管路径没有父目录"))?;
    fs::create_dir_all(directory).map_err(storage_error)?;
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("record");
    let temporary = write_temp_file(directory, name, bytes).map_err(storage_error)?;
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

fn write_source_preferences(
    config_dir: &Path,
    client: Client,
    language: GameLanguage,
    preferences: &SourcePreferences,
) -> Result<(), GameTextError> {
    let bytes = serde_json::to_vec_pretty(preferences).map_err(storage_error)?;
    if bytes.len() as u64 > MAX_RECORD_BYTES {
        return Err(storage_error("记录过大"));
    }
    atomic_write(&sources_path(config_dir, client, language), &bytes)
}

#[derive(Debug, Clone)]
struct ResolvedLayer {
    info: LocalLayerInfo,
    enabled: bool,
}

#[derive(Debug, Clone)]
struct ResolvedSource {
    id: String,
    kind: SourceKind,
    enabled: bool,
    legacy: bool,
    import: Option<ManagedFileInfo>,
    download: Option<ManagedFileInfo>,
    layers: Vec<ResolvedLayer>,
}

fn resolve_layers(
    preferences: Option<&[LayerPreference]>,
    available: &[LocalLayerInfo],
) -> Vec<ResolvedLayer> {
    let by_id: HashMap<&str, &LocalLayerInfo> = available
        .iter()
        .map(|layer| (layer.id.as_str(), layer))
        .collect();
    let mut seen = HashSet::new();
    let mut resolved = Vec::new();
    if let Some(preferences) = preferences {
        for preference in preferences {
            if let Some(info) = by_id.get(preference.id.as_str()) {
                if seen.insert(preference.id.clone()) {
                    resolved.push(ResolvedLayer {
                        info: (*info).clone(),
                        enabled: preference.enabled,
                    });
                }
            }
        }
    }
    for info in available {
        if seen.insert(info.id.clone()) {
            resolved.push(ResolvedLayer {
                info: info.clone(),
                enabled: true,
            });
        }
    }
    resolved
}

fn resolved_import(entry: &ImportEntry, enabled: bool) -> ResolvedSource {
    ResolvedSource {
        id: entry.id.clone(),
        kind: SourceKind::Import,
        enabled,
        legacy: entry.legacy,
        import: Some(entry.info.clone()),
        download: None,
        layers: Vec::new(),
    }
}

fn resolved_local(
    enabled: bool,
    preferences: Option<&[LayerPreference]>,
    available: &[LocalLayerInfo],
) -> ResolvedSource {
    ResolvedSource {
        id: LOCAL_SOURCE_ID.to_owned(),
        kind: SourceKind::Local,
        enabled,
        legacy: false,
        import: None,
        download: None,
        layers: resolve_layers(preferences, available),
    }
}

fn resolved_download(info: &ManagedFileInfo, enabled: bool) -> ResolvedSource {
    ResolvedSource {
        id: DOWNLOAD_SOURCE_ID.to_owned(),
        kind: SourceKind::Download,
        enabled,
        legacy: false,
        import: None,
        download: Some(info.clone()),
        layers: Vec::new(),
    }
}

fn resolve_source_order(
    imports: &[ImportEntry],
    download: Option<&ManagedFileInfo>,
    local_layers: &[LocalLayerInfo],
    preferences: Option<&SourcePreferences>,
) -> Vec<ResolvedSource> {
    if preferences.is_none() {
        let mut order: Vec<ResolvedSource> = imports
            .iter()
            .map(|entry| resolved_import(entry, true))
            .collect();
        if !local_layers.is_empty() {
            order.push(resolved_local(true, None, local_layers));
        }
        if let Some(info) = download {
            order.push(resolved_download(info, true));
        }
        return order;
    }

    let imports_by_id: HashMap<&str, &ImportEntry> = imports
        .iter()
        .map(|entry| (entry.id.as_str(), entry))
        .collect();
    let mut order = Vec::new();
    let mut used_imports = HashSet::new();
    let mut used_local = false;
    let mut used_download = false;
    if let Some(preferences) = preferences {
        for preference in &preferences.order {
            if preference.id == LOCAL_SOURCE_ID {
                if !used_local && !local_layers.is_empty() {
                    let layers = if preference.layers.is_empty() {
                        None
                    } else {
                        Some(preference.layers.as_slice())
                    };
                    order.push(resolved_local(preference.enabled, layers, local_layers));
                    used_local = true;
                }
            } else if preference.id == DOWNLOAD_SOURCE_ID {
                if !used_download {
                    if let Some(info) = download {
                        order.push(resolved_download(info, preference.enabled));
                        used_download = true;
                    }
                }
            } else if let Some(entry) = imports_by_id.get(preference.id.as_str()) {
                if used_imports.insert(preference.id.clone()) {
                    order.push(resolved_import(entry, preference.enabled));
                }
            }
        }
    }

    let mut missing_imports: Vec<ResolvedSource> = imports
        .iter()
        .filter(|entry| !used_imports.contains(&entry.id))
        .map(|entry| resolved_import(entry, true))
        .collect();
    if !missing_imports.is_empty() {
        missing_imports.extend(order);
        order = missing_imports;
    }
    if !local_layers.is_empty() && !used_local {
        let local = resolved_local(true, None, local_layers);
        let position = order
            .iter()
            .position(|source| source.kind == SourceKind::Download)
            .unwrap_or(order.len());
        order.insert(position, local);
    }
    if !used_download {
        if let Some(info) = download {
            order.push(resolved_download(info, true));
        }
    }
    order
}

fn build_source_state(
    imports: &[ImportEntry],
    download: Option<ManagedFileInfo>,
    local_layers: &[LocalLayerInfo],
    preferences: Option<&SourcePreferences>,
) -> SourceState {
    let order = resolve_source_order(imports, download.as_ref(), local_layers, preferences);
    let mut entries = Vec::new();
    let mut plan = Vec::new();
    let mut effective = GameTextOrigin::Bundled;
    let mut effective_size = None;
    let mut effective_set = false;
    let mut first_import: Option<ManagedFileInfo> = None;
    let mut first_import_enabled: Option<ManagedFileInfo> = None;
    let mut download_info: Option<ManagedFileInfo> = None;
    for source in &order {
        match source.kind {
            SourceKind::Import => {
                let Some(info) = &source.import else {
                    continue;
                };
                entries.push(SourceEntry {
                    id: source.id.clone(),
                    kind: SourceKind::Import,
                    enabled: source.enabled,
                    name: info.original_name.clone(),
                    size: Some(info.size),
                    version: None,
                    layers: None,
                });
                if first_import.is_none() {
                    first_import = Some(info.clone());
                }
                if source.enabled {
                    if first_import_enabled.is_none() {
                        first_import_enabled = Some(info.clone());
                    }
                    plan.push(SourceAction::Import {
                        id: source.id.clone(),
                        legacy: source.legacy,
                    });
                    if !effective_set {
                        effective = GameTextOrigin::Import;
                        effective_size = Some(info.size);
                        effective_set = true;
                    }
                }
            }
            SourceKind::Local => {
                let enabled_bytes = source
                    .layers
                    .iter()
                    .filter(|layer| layer.enabled)
                    .fold(0u64, |total, layer| total.saturating_add(layer.info.size));
                let layers: Vec<SourceLayer> = source
                    .layers
                    .iter()
                    .map(|layer| SourceLayer {
                        id: layer.info.id.clone(),
                        name: layer.info.name.clone(),
                        enabled: layer.enabled,
                        size: Some(layer.info.size),
                    })
                    .collect();
                entries.push(SourceEntry {
                    id: LOCAL_SOURCE_ID.to_owned(),
                    kind: SourceKind::Local,
                    enabled: source.enabled,
                    name: Some(LOCAL_SOURCE_NAME.to_owned()),
                    size: Some(enabled_bytes),
                    version: None,
                    layers: Some(layers),
                });
                if source.enabled {
                    let ids: Vec<String> = source
                        .layers
                        .iter()
                        .filter(|layer| layer.enabled)
                        .map(|layer| layer.info.id.clone())
                        .collect();
                    if !ids.is_empty() {
                        plan.push(SourceAction::Local { layers: ids });
                        if !effective_set {
                            effective = GameTextOrigin::Local;
                            effective_size = Some(enabled_bytes);
                            effective_set = true;
                        }
                    }
                }
            }
            SourceKind::Download => {
                let Some(info) = &source.download else {
                    continue;
                };
                download_info = Some(info.clone());
                entries.push(SourceEntry {
                    id: DOWNLOAD_SOURCE_ID.to_owned(),
                    kind: SourceKind::Download,
                    enabled: source.enabled,
                    name: None,
                    size: Some(info.size),
                    version: info.version.clone(),
                    layers: None,
                });
                if source.enabled {
                    plan.push(SourceAction::Download);
                    if !effective_set {
                        effective = GameTextOrigin::Download;
                        effective_size = Some(info.size);
                        effective_set = true;
                    }
                }
            }
            SourceKind::Bundled => {}
        }
    }
    entries.push(SourceEntry {
        id: BUNDLED_SOURCE_ID.to_owned(),
        kind: SourceKind::Bundled,
        enabled: true,
        name: None,
        size: None,
        version: None,
        layers: None,
    });
    plan.push(SourceAction::Bundled);
    SourceState {
        entries,
        plan,
        effective,
        effective_size,
        first_import: first_import_enabled.or(first_import),
        download: download_info,
        local_available: !local_layers.is_empty(),
    }
}

/// Resolves source ordering and availability for one client and locale.
pub fn source_state(
    config_dir: &Path,
    client: Client,
    language: GameLanguage,
    local_layers: &[LocalLayerInfo],
) -> SourceState {
    let imports = read_valid_imports(config_dir, client, language);
    let download = download_info(config_dir, client, language);
    let preferences = read_source_preferences(config_dir, client, language);
    build_source_state(&imports, download, local_layers, preferences.as_ref())
}

/// Source ordering when only a local game inventory and bundled data exist.
pub fn local_source_state(local_layers: &[LocalLayerInfo]) -> SourceState {
    build_source_state(&[], None, local_layers, None)
}

/// Returns the stored download record when its MO file is still usable.
pub fn read_valid_download_record(
    config_dir: &Path,
    client: Client,
    language: GameLanguage,
) -> Option<DownloadRecord> {
    let info = download_info(config_dir, client, language)?;
    let record = match read_stored_record::<DownloadRecord>(&managed_record(
        config_dir,
        client,
        language,
        ManagedSource::Download,
    )) {
        StoredRecord::Valid(record) => record,
        _ => return None,
    };
    if info.version.is_none() || record.version.trim().is_empty() {
        return None;
    }
    Some(record)
}

/// Whether a managed download file exists, usable or not.
pub fn download_file_exists(config_dir: &Path, client: Client, language: GameLanguage) -> bool {
    fs::metadata(managed_file(
        config_dir,
        client,
        language,
        ManagedSource::Download,
    ))
    .map(|metadata| metadata.is_file())
    .unwrap_or(false)
}

fn sum_directory(directory: &Path, depth: usize, total: &mut u64) {
    if depth > MAX_DIRECTORY_DEPTH {
        return;
    }
    let Ok(entries) = fs::read_dir(directory) else {
        return;
    };
    for entry in entries.flatten().take(MAX_DIRECTORY_ENTRIES) {
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if file_type.is_dir() {
            sum_directory(&entry.path(), depth + 1, total);
        } else if file_type.is_file() {
            if let Ok(metadata) = entry.metadata() {
                *total = total.saturating_add(metadata.len());
            }
        }
    }
}

/// Bytes used by all managed files, including records and rollback copies.
pub fn managed_bytes(config_dir: &Path) -> u64 {
    let mut total = 0u64;
    sum_directory(&managed_root(config_dir), 0, &mut total);
    total
}

/// Builds the manager overview without touching the network.
pub fn overview(config_dir: &Path) -> GameTextOverview {
    let preferences = crate::preferences::load(config_dir);
    let game_root = preferences
        .game_root
        .as_deref()
        .map(Path::new)
        .filter(|root| !root.as_os_str().is_empty());
    let local_wargaming =
        game_root.and_then(|root| LocalText::discover(GameClient::Wargaming, root));
    let local_lesta = game_root.and_then(|root| LocalText::discover(GameClient::Lesta, root));

    let mut clients = Vec::with_capacity(2);
    for client in [Client::Wargaming, Client::Lesta] {
        let local = match client {
            Client::Wargaming => local_wargaming.as_ref(),
            Client::Lesta => local_lesta.as_ref(),
        };
        let mut languages = Vec::with_capacity(GameLanguage::ALL.len());
        for language in GameLanguage::ALL {
            let local_available = local
                .map(|text| text.layer_count(language) > 0)
                .unwrap_or(false);
            let local_size = local.and_then(|text| text.language_bytes(language));
            let local_version = if local_available {
                local.map(|text| text.build().to_owned())
            } else {
                None
            };
            let layer_infos = local
                .map(|text| text.layer_infos(language))
                .unwrap_or_default();
            let state = source_state(config_dir, client, language, &layer_infos);
            languages.push(GameTextLanguageStatus {
                language: language.tag().to_owned(),
                effective: state.effective,
                size: state.effective_size,
                local: local_available,
                local_size,
                local_version,
                import: state.first_import,
                download: state.download,
                bundled: true,
                mirrors: crate::game_text_download::community_mirrors(client, language)
                    .into_iter()
                    .map(str::to_owned)
                    .collect(),
                sources: state.entries,
            });
        }
        clients.push(GameTextClientStatus { client, languages });
    }
    GameTextOverview {
        clients,
        managed_bytes: managed_bytes(config_dir),
    }
}

fn unique_temp_path(directory: &Path, stem: &str) -> PathBuf {
    let counter = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    directory.join(format!(".{stem}.{}.{counter}.tmp", std::process::id()))
}

fn write_temp_file(directory: &Path, stem: &str, bytes: &[u8]) -> io::Result<PathBuf> {
    let temporary = unique_temp_path(directory, stem);
    let mut file = fs::File::create(&temporary)?;
    if let Err(error) = file.write_all(bytes).and_then(|_| file.sync_all()) {
        drop(file);
        let _ = fs::remove_file(&temporary);
        return Err(error);
    }
    Ok(temporary)
}

fn remove_quietly(path: &Path) {
    let _ = fs::remove_file(path);
}

fn backup_path(path: &Path) -> PathBuf {
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("file");
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    parent.join(format!("{name}.bak"))
}

fn store_pair(
    target: &Path,
    record_target: &Path,
    bytes: &[u8],
    record: &serde_json::Value,
) -> Result<(), GameTextError> {
    let record_bytes = serde_json::to_vec_pretty(record).map_err(storage_error)?;
    if record_bytes.len() as u64 > MAX_RECORD_BYTES {
        return Err(storage_error("记录过大"));
    }
    let directory = target
        .parent()
        .ok_or_else(|| storage_error("托管路径没有父目录"))?;
    fs::create_dir_all(directory).map_err(storage_error)?;
    let mo_name = target
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("text");
    let record_name = record_target
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("record");
    let mo_temp = write_temp_file(directory, mo_name, bytes).map_err(storage_error)?;
    let record_temp = match write_temp_file(directory, record_name, &record_bytes) {
        Ok(path) => path,
        Err(error) => {
            remove_quietly(&mo_temp);
            return Err(storage_error(error));
        }
    };
    let mo_backup = backup_path(target);
    let record_backup_path = backup_path(record_target);
    for backup in [&mo_backup, &record_backup_path] {
        if backup.exists() {
            if let Err(error) = fs::remove_file(backup) {
                remove_quietly(&mo_temp);
                remove_quietly(&record_temp);
                return Err(storage_error(error));
            }
        }
    }
    let mo_existed = target.exists();
    let record_existed = record_target.exists();
    if mo_existed {
        if let Err(error) = fs::rename(target, &mo_backup) {
            remove_quietly(&mo_temp);
            remove_quietly(&record_temp);
            return Err(storage_error(error));
        }
    }
    if record_existed {
        if let Err(error) = fs::rename(record_target, &record_backup_path) {
            if mo_existed && mo_backup.exists() {
                let _ = fs::rename(&mo_backup, target);
            }
            remove_quietly(&mo_temp);
            remove_quietly(&record_temp);
            return Err(storage_error(error));
        }
    }
    if let Err(error) = fs::rename(&mo_temp, target) {
        if mo_existed && mo_backup.exists() {
            let _ = fs::rename(&mo_backup, target);
        }
        if record_existed && record_backup_path.exists() {
            let _ = fs::rename(&record_backup_path, record_target);
        }
        remove_quietly(&mo_temp);
        remove_quietly(&record_temp);
        return Err(storage_error(error));
    }
    #[cfg(test)]
    if TEST_FAIL_RECORD_SWAP.with(|flag| flag.replace(false)) {
        remove_quietly(target);
        if mo_existed && mo_backup.exists() {
            let _ = fs::rename(&mo_backup, target);
        }
        if record_existed && record_backup_path.exists() {
            let _ = fs::rename(&record_backup_path, record_target);
        }
        remove_quietly(&record_temp);
        return Err(storage_error("注入的记录交换失败"));
    }
    if let Err(error) = fs::rename(&record_temp, record_target) {
        remove_quietly(target);
        if mo_existed && mo_backup.exists() {
            let _ = fs::rename(&mo_backup, target);
        }
        if record_existed && record_backup_path.exists() {
            let _ = fs::rename(&record_backup_path, record_target);
        }
        remove_quietly(&record_temp);
        return Err(storage_error(error));
    }
    remove_quietly(&mo_backup);
    remove_quietly(&record_backup_path);
    Ok(())
}

fn store_managed(
    config_dir: &Path,
    client: Client,
    language: GameLanguage,
    source: ManagedSource,
    bytes: &[u8],
    record: &serde_json::Value,
) -> Result<(), GameTextError> {
    store_pair(
        &managed_file(config_dir, client, language, source),
        &managed_record(config_dir, client, language, source),
        bytes,
        record,
    )
}

fn source_label(path: &Path) -> String {
    path.file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("global.mo")
        .chars()
        .filter(|character| !character.is_control())
        .take(160)
        .collect()
}

/// Copies a validated MO into the managed import file.
///
/// The source path is only read. The original file and every game file stay
/// untouched. Only the fixed managed import file for this client and locale is
/// replaced, using a temporary file and an atomic rename.
pub fn import_file(
    config_dir: &Path,
    client: Client,
    language: GameLanguage,
    source_path: &Path,
) -> Result<ManagedFileInfo, GameTextError> {
    let _guard = store_lock();
    let bytes = match read_bounded(source_path, MAX_MANAGED_MO_BYTES) {
        Ok(bytes) => bytes,
        Err(error) if error.code() == "game-text-too-large" => return Err(error),
        Err(error) => {
            return Err(GameTextError::new(
                GameTextErrorCode::Read,
                error.to_string(),
            ))
        }
    };
    validate_text_bytes(&bytes, language)?;
    let sha256 = sha256_hex(&bytes);
    let record = ImportRecord {
        original_name: source_label(source_path),
        size: bytes.len() as u64,
        sha256: sha256.clone(),
        language: language.tag().to_owned(),
        imported_at: None,
    };
    let value = serde_json::to_value(&record).map_err(storage_error)?;
    store_managed(
        config_dir,
        client,
        language,
        ManagedSource::Import,
        &bytes,
        &value,
    )?;
    Ok(ManagedFileInfo {
        source: ManagedSource::Import,
        size: bytes.len() as u64,
        sha256,
        version: None,
        original_name: Some(record.original_name),
        mirror: None,
    })
}

fn source_error(detail: impl Into<String>) -> GameTextError {
    GameTextError::new(GameTextErrorCode::Source, detail)
}

fn remove_file_if_exists(path: &Path) -> Result<(), GameTextError> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(storage_error(error)),
    }
}

fn remove_temp_files(directory: &Path, prefix: &str) {
    let Ok(entries) = fs::read_dir(directory) else {
        return;
    };
    for entry in entries.flatten().take(MAX_DIRECTORY_ENTRIES) {
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        if name.starts_with(prefix) && name.ends_with(".tmp") {
            let _ = fs::remove_file(entry.path());
        }
    }
}

fn remove_import_files(
    config_dir: &Path,
    client: Client,
    language: GameLanguage,
    id: &str,
) -> Result<(), GameTextError> {
    let directory = imports_dir(config_dir, client, language);
    let mo = import_mo_path(config_dir, client, language, id);
    let record = import_record_path(config_dir, client, language, id);
    for path in [
        mo.clone(),
        record.clone(),
        backup_path(&mo),
        backup_path(&record),
    ] {
        remove_file_if_exists(&path)?;
    }
    remove_temp_files(&directory, &format!(".{id}."));
    let _ = fs::remove_dir(&directory);
    Ok(())
}

fn remove_legacy_import_files(
    config_dir: &Path,
    client: Client,
    language: GameLanguage,
) -> Result<(), GameTextError> {
    let directory = locale_dir(config_dir, client, language);
    for path in [
        managed_file(config_dir, client, language, ManagedSource::Import),
        managed_record(config_dir, client, language, ManagedSource::Import),
        managed_backup(config_dir, client, language, ManagedSource::Import),
        record_backup(config_dir, client, language, ManagedSource::Import),
    ] {
        remove_file_if_exists(&path)?;
    }
    remove_temp_files(&directory, ".import.");
    Ok(())
}

fn next_import_timestamp(imports: &[ImportEntry]) -> u64 {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_nanos().min(u128::from(u64::MAX)) as u64)
        .unwrap_or(0);
    match imports.iter().map(|entry| entry.imported_at).max() {
        Some(latest) => now.max(latest.saturating_add(1)),
        None => now,
    }
}

fn add_import_bytes_locked(
    config_dir: &Path,
    client: Client,
    language: GameLanguage,
    bytes: &[u8],
    original_name: String,
    sha256: String,
) -> Result<ManagedFileInfo, GameTextError> {
    let existing = read_valid_imports(config_dir, client, language);
    if let Some(entry) = existing
        .iter()
        .find(|entry| entry.info.sha256.eq_ignore_ascii_case(&sha256))
    {
        return Ok(entry.info.clone());
    }
    if existing.len() >= MAX_IMPORTS {
        return Err(storage_error("导入数量超过上限"));
    }
    let id = import_id_from_sha(&sha256);
    let imported_at = next_import_timestamp(&existing);
    let record = ImportRecord {
        original_name: original_name.clone(),
        size: bytes.len() as u64,
        sha256: sha256.clone(),
        language: language.tag().to_owned(),
        imported_at: Some(imported_at),
    };
    let value = serde_json::to_value(&record).map_err(storage_error)?;
    let target = import_mo_path(config_dir, client, language, &id);
    let record_target = import_record_path(config_dir, client, language, &id);
    store_pair(&target, &record_target, bytes, &value)?;
    if let Err(error) = add_import_preference(config_dir, client, language, &id, &existing) {
        let _ = remove_import_files(config_dir, client, language, &id);
        return Err(error);
    }
    Ok(ManagedFileInfo {
        source: ManagedSource::Import,
        size: bytes.len() as u64,
        sha256,
        version: None,
        original_name: Some(original_name),
        mirror: None,
    })
}

fn add_import_preference(
    config_dir: &Path,
    client: Client,
    language: GameLanguage,
    id: &str,
    existing: &[ImportEntry],
) -> Result<(), GameTextError> {
    let new_preference = SourcePreference {
        id: id.to_owned(),
        enabled: true,
        layers: Vec::new(),
    };
    let preferences = match read_source_preferences(config_dir, client, language) {
        Some(mut preferences) => {
            preferences.order.retain(|entry| entry.id != id);
            preferences.order.insert(0, new_preference);
            let mut present: HashSet<String> = preferences
                .order
                .iter()
                .map(|entry| entry.id.clone())
                .collect();
            let insert_at = preferences
                .order
                .iter()
                .position(|entry| !is_import_id(&entry.id))
                .unwrap_or(preferences.order.len());
            let mut offset = insert_at;
            for entry in existing {
                if entry.id == id || present.contains(&entry.id) {
                    continue;
                }
                preferences.order.insert(
                    offset,
                    SourcePreference {
                        id: entry.id.clone(),
                        enabled: true,
                        layers: Vec::new(),
                    },
                );
                present.insert(entry.id.clone());
                offset += 1;
            }
            preferences
        }
        None => {
            let mut order: Vec<SourcePreference> = Vec::new();
            order.push(new_preference);
            for entry in existing {
                if entry.id == id {
                    continue;
                }
                order.push(SourcePreference {
                    id: entry.id.clone(),
                    enabled: true,
                    layers: Vec::new(),
                });
            }
            order.push(SourcePreference {
                id: LOCAL_SOURCE_ID.to_owned(),
                enabled: true,
                layers: Vec::new(),
            });
            order.push(SourcePreference {
                id: DOWNLOAD_SOURCE_ID.to_owned(),
                enabled: true,
                layers: Vec::new(),
            });
            SourcePreferences { version: 1, order }
        }
    };
    if preferences.order.len() > MAX_SOURCE_ORDER {
        return Err(storage_error("来源顺序过长"));
    }
    write_source_preferences(config_dir, client, language, &preferences)
}

fn import_new_file_locked(
    config_dir: &Path,
    client: Client,
    language: GameLanguage,
    source_path: &Path,
) -> Result<ManagedFileInfo, GameTextError> {
    let bytes = match read_bounded(source_path, MAX_MANAGED_MO_BYTES) {
        Ok(bytes) => bytes,
        Err(error) if error.code() == "game-text-too-large" => return Err(error),
        Err(error) => {
            return Err(GameTextError::new(
                GameTextErrorCode::Read,
                error.to_string(),
            ))
        }
    };
    validate_text_bytes(&bytes, language)?;
    let sha256 = sha256_hex(&bytes);
    add_import_bytes_locked(
        config_dir,
        client,
        language,
        &bytes,
        source_label(source_path),
        sha256,
    )
}

/// Adds one imported MO as a new managed import source.
///
/// The source file is only read. Identical content is deduplicated, while a
/// different file with the same basename becomes a separate import. No other
/// import or the original file is overwritten.
pub fn import_new_file(
    config_dir: &Path,
    client: Client,
    language: GameLanguage,
    source_path: &Path,
) -> Result<ManagedFileInfo, GameTextError> {
    let _guard = store_lock();
    import_new_file_locked(config_dir, client, language, source_path)
}

/// Imports several selected MO files, returning one result per file.
///
/// A failed file does not stop the remaining files. Each error carries the
/// stable code that the interface maps to localized text.
pub fn import_files(
    config_dir: &Path,
    client: Client,
    language: GameLanguage,
    paths: &[PathBuf],
) -> Vec<ImportFileResult> {
    let _guard = store_lock();
    paths
        .iter()
        .map(|path| {
            let name = source_label(path);
            match import_new_file_locked(config_dir, client, language, path) {
                Ok(_) => ImportFileResult { name, error: None },
                Err(error) => ImportFileResult {
                    name,
                    error: Some(error.code().to_owned()),
                },
            }
        })
        .collect()
}

/// Deletes exactly one managed import by its opaque identifier.
///
/// The original file and every sibling import are left untouched. Source
/// preferences for the deleted identifier are removed while the order of all
/// other sources is preserved.
pub fn delete_import(
    config_dir: &Path,
    client: Client,
    language: GameLanguage,
    id: &str,
) -> Result<(), GameTextError> {
    let _guard = store_lock();
    if !is_import_id(id) {
        return Err(source_error("导入标识无效"));
    }
    let imports = read_valid_imports(config_dir, client, language);
    let exists = imports.iter().any(|entry| entry.id == id);
    if !exists {
        return Err(GameTextError::new(
            GameTextErrorCode::NotFound,
            "没有该导入来源",
        ));
    }
    remove_import_files(config_dir, client, language, id)?;
    let legacy_matches =
        legacy_import_entry(config_dir, client, language).is_some_and(|entry| entry.id == id);
    if legacy_matches {
        remove_legacy_import_files(config_dir, client, language)?;
    }
    if let Some(mut preferences) = read_source_preferences(config_dir, client, language) {
        let before = preferences.order.len();
        preferences.order.retain(|entry| entry.id != id);
        if preferences.order.len() != before {
            write_source_preferences(config_dir, client, language, &preferences)?;
        }
    }
    Ok(())
}

fn current_local_layers(
    config_dir: &Path,
    client: Client,
    language: GameLanguage,
) -> Vec<LocalLayerInfo> {
    let preferences = crate::preferences::load(config_dir);
    let Some(root) = preferences
        .game_root
        .as_deref()
        .map(Path::new)
        .filter(|root| !root.as_os_str().is_empty())
    else {
        return Vec::new();
    };
    LocalText::discover(game_client(client), root)
        .map(|local| local.layer_infos(language))
        .unwrap_or_default()
}

fn merge_local_layers(
    provided: Option<&[LayerPreference]>,
    old: &[LayerPreference],
    available: &[LocalLayerInfo],
) -> Vec<LayerPreference> {
    let mut result = Vec::new();
    let mut seen = HashSet::new();
    let base: Vec<LayerPreference> = match provided {
        Some(layers) => layers.to_vec(),
        None => old.to_vec(),
    };
    for layer in base {
        if seen.insert(layer.id.clone()) {
            result.push(layer);
        }
    }
    for layer in old {
        if seen.insert(layer.id.clone()) {
            result.push(layer.clone());
        }
    }
    for info in available {
        if seen.insert(info.id.clone()) {
            result.push(LayerPreference {
                id: info.id.clone(),
                enabled: true,
            });
        }
    }
    result.truncate(MAX_LOCAL_LAYER_PREFERENCES);
    result
}

fn validate_and_merge_order(
    order: &[SourceOrder],
    imports: &[ImportEntry],
    local_layers: &[LocalLayerInfo],
    download_available: bool,
    old: Option<&SourcePreferences>,
) -> Result<Vec<SourcePreference>, GameTextError> {
    if order.len() > MAX_SOURCE_ORDER {
        return Err(source_error("来源顺序过长"));
    }
    let import_ids: HashSet<&str> = imports.iter().map(|entry| entry.id.as_str()).collect();
    let layer_ids: HashSet<&str> = local_layers.iter().map(|layer| layer.id.as_str()).collect();
    let mut seen_sources = HashSet::new();
    struct ProvidedSource {
        id: String,
        enabled: bool,
        layers: Option<Vec<LayerPreference>>,
        layers_provided: bool,
    }
    let mut provided = Vec::new();
    for entry in order {
        if entry.id.is_empty() || entry.id.len() > 128 {
            return Err(source_error("来源标识无效"));
        }
        if entry.id == BUNDLED_SOURCE_ID {
            return Err(source_error("内置来源不可修改"));
        }
        if !valid_source_id(&entry.id) {
            return Err(source_error("未知来源标识"));
        }
        if !seen_sources.insert(entry.id.clone()) {
            return Err(source_error("来源标识重复"));
        }
        if entry.id == LOCAL_SOURCE_ID {
            let mut layer_preferences = Vec::new();
            if let Some(layers) = &entry.layers {
                if layers.len() > MAX_LOCAL_LAYER_PREFERENCES {
                    return Err(source_error("本地层数量过多"));
                }
                let mut seen_layers = HashSet::new();
                for layer in layers {
                    if !is_local_layer_id(&layer.id) || !layer_ids.contains(layer.id.as_str()) {
                        return Err(source_error("未知或无效的本地层标识"));
                    }
                    if !seen_layers.insert(layer.id.clone()) {
                        return Err(source_error("本地层标识重复"));
                    }
                    layer_preferences.push(LayerPreference {
                        id: layer.id.clone(),
                        enabled: layer.enabled,
                    });
                }
            }
            provided.push(ProvidedSource {
                id: entry.id.clone(),
                enabled: entry.enabled,
                layers: Some(layer_preferences),
                layers_provided: entry.layers.is_some(),
            });
            continue;
        }
        if entry.layers.is_some() {
            return Err(source_error("该来源不支持本地层"));
        }
        if entry.id != DOWNLOAD_SOURCE_ID && !import_ids.contains(entry.id.as_str()) {
            return Err(source_error("未知导入来源"));
        }
        provided.push(ProvidedSource {
            id: entry.id.clone(),
            enabled: entry.enabled,
            layers: None,
            layers_provided: false,
        });
    }

    let old_local_layers: Vec<LayerPreference> = old
        .and_then(|preferences| {
            preferences
                .order
                .iter()
                .find(|entry| entry.id == LOCAL_SOURCE_ID)
        })
        .map(|entry| entry.layers.clone())
        .unwrap_or_default();
    let mut result = Vec::new();
    let mut present = HashSet::new();
    for source in provided {
        let layers = if source.id == LOCAL_SOURCE_ID {
            let provided_layers = if source.layers_provided {
                source.layers.as_deref()
            } else {
                None
            };
            merge_local_layers(provided_layers, &old_local_layers, local_layers)
        } else {
            Vec::new()
        };
        result.push(SourcePreference {
            id: source.id.clone(),
            enabled: source.enabled,
            layers,
        });
        present.insert(source.id);
    }
    if let Some(preferences) = old {
        for preference in &preferences.order {
            if present.contains(&preference.id) {
                continue;
            }
            let layers = if preference.id == LOCAL_SOURCE_ID {
                merge_local_layers(None, &preference.layers, local_layers)
            } else {
                Vec::new()
            };
            result.push(SourcePreference {
                id: preference.id.clone(),
                enabled: preference.enabled,
                layers,
            });
            present.insert(preference.id.clone());
        }
    }
    let mut missing_imports: Vec<SourcePreference> = imports
        .iter()
        .filter(|entry| !present.contains(&entry.id))
        .map(|entry| SourcePreference {
            id: entry.id.clone(),
            enabled: true,
            layers: Vec::new(),
        })
        .collect();
    if !missing_imports.is_empty() {
        for entry in &missing_imports {
            present.insert(entry.id.clone());
        }
        missing_imports.extend(result);
        result = missing_imports;
    }
    if !local_layers.is_empty() && !present.contains(LOCAL_SOURCE_ID) {
        let layers = merge_local_layers(None, &old_local_layers, local_layers);
        let local = SourcePreference {
            id: LOCAL_SOURCE_ID.to_owned(),
            enabled: true,
            layers,
        };
        let position = result
            .iter()
            .position(|entry| entry.id == DOWNLOAD_SOURCE_ID)
            .unwrap_or(result.len());
        result.insert(position, local);
        present.insert(LOCAL_SOURCE_ID.to_owned());
    }
    if download_available && !present.contains(DOWNLOAD_SOURCE_ID) {
        result.push(SourcePreference {
            id: DOWNLOAD_SOURCE_ID.to_owned(),
            enabled: true,
            layers: Vec::new(),
        });
    }
    result.truncate(MAX_SOURCE_ORDER);
    Ok(result)
}

/// Replaces the source order and enabled flags for one client and locale.
///
/// `None` restores the default order and enables every source without deleting
/// any managed data. `Some` validates every identifier against the available
/// sources and the local layer inventory; unknown, duplicate, wrong-level or
/// bundled identifiers are rejected and leave the stored order untouched.
pub fn set_sources(
    config_dir: &Path,
    client: Client,
    language: GameLanguage,
    order: Option<Vec<SourceOrder>>,
) -> Result<(), GameTextError> {
    let _guard = store_lock();
    let Some(order) = order else {
        let path = sources_path(config_dir, client, language);
        remove_file_if_exists(&path)?;
        let _ = fs::remove_file(backup_path(&path));
        remove_temp_files(
            &locale_dir(config_dir, client, language),
            &format!(".{SOURCES_FILE}."),
        );
        return Ok(());
    };
    let imports = read_valid_imports(config_dir, client, language);
    let local_layers = current_local_layers(config_dir, client, language);
    let download_available = download_info(config_dir, client, language).is_some();
    let old = read_source_preferences(config_dir, client, language);
    let merged = validate_and_merge_order(
        &order,
        &imports,
        &local_layers,
        download_available,
        old.as_ref(),
    )?;
    write_source_preferences(
        config_dir,
        client,
        language,
        &SourcePreferences {
            version: 1,
            order: merged,
        },
    )
}

/// Validates and installs downloaded bytes into the managed download file.
///
/// The previous download stays in place until all validation succeeded and the
/// new file was written to a temporary file. A failed rename restores the old
/// file, so a failed transfer never removes the last usable version. Imports
/// are stored under a separate name and are never touched by this function.
#[allow(clippy::too_many_arguments)]
pub fn install_download(
    config_dir: &Path,
    client: Client,
    language: GameLanguage,
    bytes: &[u8],
    version: &str,
    source: &str,
    etag: Option<String>,
    part: Option<String>,
    archive: Option<String>,
) -> Result<ManagedFileInfo, GameTextError> {
    install_download_with_preference(
        config_dir, client, language, bytes, version, source, None, etag, part, archive,
    )
}

/// Same as [`install_download`], retaining the explicitly selected community
/// mirror separately from the mirror that actually answered the request.
#[allow(clippy::too_many_arguments)]
pub fn install_download_with_preference(
    config_dir: &Path,
    client: Client,
    language: GameLanguage,
    bytes: &[u8],
    version: &str,
    source: &str,
    preference: Option<&str>,
    etag: Option<String>,
    part: Option<String>,
    archive: Option<String>,
) -> Result<ManagedFileInfo, GameTextError> {
    validate_text_bytes(bytes, language)?;
    let version = version.trim();
    if version.is_empty()
        || version.len() > 200
        || version
            .chars()
            .any(|character| character.is_control() && character != '\n')
        || version.split('\n').count() > 2
        || version.split('\n').any(|line| line.trim().is_empty())
    {
        return Err(invalid_mo("下载版本标记无效"));
    }
    let source = source.trim();
    if source.is_empty() || source.len() > 32 || source.chars().any(char::is_control) {
        return Err(invalid_mo("下载来源标记无效"));
    }
    let preference = match preference.map(str::trim) {
        None | Some("") | Some("auto") => None,
        Some(value) if value.len() > 32 || value.chars().any(char::is_control) => {
            return Err(invalid_mo("下载来源偏好无效"));
        }
        Some(value) => Some(value.to_owned()),
    };
    let sha256 = sha256_hex(bytes);
    let record = DownloadRecord {
        version: version.to_owned(),
        size: bytes.len() as u64,
        sha256: sha256.clone(),
        source: source.to_owned(),
        preference,
        etag,
        part,
        archive,
    };
    let value = serde_json::to_value(&record).map_err(storage_error)?;
    store_managed(
        config_dir,
        client,
        language,
        ManagedSource::Download,
        bytes,
        &value,
    )?;
    Ok(ManagedFileInfo {
        source: ManagedSource::Download,
        size: bytes.len() as u64,
        sha256,
        version: Some(record.version),
        original_name: None,
        mirror: Some(record.source),
    })
}

/// Records a newly selected community mirror without changing the installed
/// bytes, version or source. Used when an explicit selection finds the same
/// version already installed.
pub fn set_download_preference(
    config_dir: &Path,
    client: Client,
    language: GameLanguage,
    preference: Option<&str>,
) -> Result<(), GameTextError> {
    let record = read_valid_download_record(config_dir, client, language)
        .ok_or_else(|| invalid_mo("没有可用的下载副本"))?;
    let bytes = read_bounded(
        &managed_file(config_dir, client, language, ManagedSource::Download),
        MAX_MANAGED_MO_BYTES,
    )?;
    install_download_with_preference(
        config_dir,
        client,
        language,
        &bytes,
        &record.version,
        &record.source,
        preference,
        record.etag,
        record.part,
        record.archive,
    )?;
    Ok(())
}

/// Deletes only the known managed files for one client, locale and source.
///
/// The original import, game files and the other source are left alone.
pub fn delete_managed(
    config_dir: &Path,
    client: Client,
    language: GameLanguage,
    source: ManagedSource,
) -> Result<(), GameTextError> {
    let _guard = store_lock();
    let directory = locale_dir(config_dir, client, language);
    for path in [
        managed_file(config_dir, client, language, source),
        managed_record(config_dir, client, language, source),
        managed_backup(config_dir, client, language, source),
        record_backup(config_dir, client, language, source),
    ] {
        match fs::remove_file(&path) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(storage_error(error)),
        }
    }
    // Remove abandoned temporary files belonging to this source only.
    let prefix = format!(".{}.", source.stem());
    if let Ok(entries) = fs::read_dir(&directory) {
        for entry in entries.flatten().take(MAX_DIRECTORY_ENTRIES) {
            let name = entry.file_name();
            let Some(name) = name.to_str() else {
                continue;
            };
            if name.starts_with(&prefix) && name.ends_with(".tmp") {
                let _ = fs::remove_file(entry.path());
            }
        }
    }
    let _ = fs::remove_dir(&directory);
    let _ = fs::remove_dir(managed_root(config_dir).join(game_client(client).key()));
    Ok(())
}

static FILE_LOCKS: OnceLock<Vec<tokio::sync::Mutex<()>>> = OnceLock::new();

fn language_index(language: GameLanguage) -> usize {
    match language {
        GameLanguage::ZhCn => 0,
        GameLanguage::ZhTw => 1,
        GameLanguage::En => 2,
        GameLanguage::Ru => 3,
        GameLanguage::De => 4,
        GameLanguage::Ja => 5,
        GameLanguage::Es => 6,
    }
}

fn lock_index(client: Client, language: GameLanguage, source: ManagedSource) -> usize {
    let client_index = match client {
        Client::Wargaming => 0,
        Client::Lesta => 1,
    };
    let source_index = match source {
        ManagedSource::Import => 0,
        ManagedSource::Download => 1,
    };
    client_index * GameLanguage::ALL.len() * 2 + language_index(language) * 2 + source_index
}

/// Serializes every read-modify-write operation for one managed file.
pub async fn lock_file(
    client: Client,
    language: GameLanguage,
    source: ManagedSource,
) -> tokio::sync::MutexGuard<'static, ()> {
    let locks = FILE_LOCKS.get_or_init(|| {
        (0..2 * GameLanguage::ALL.len() * 2)
            .map(|_| tokio::sync::Mutex::new(()))
            .collect()
    });
    locks[lock_index(client, language, source)].lock().await
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    static COUNTER: AtomicU64 = AtomicU64::new(0);

    fn temp_dir(label: &str) -> PathBuf {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "tomato-radar-game-text-store-{label}-{}-{stamp}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&path).expect("temp directory");
        path
    }

    fn mo_bytes(metadata: &str, entries: &[(&str, &str)]) -> Vec<u8> {
        let mut all = Vec::new();
        all.push(("", metadata));
        all.extend_from_slice(entries);
        let count = all.len();
        let mut keys = Vec::new();
        let mut values = Vec::new();
        for (key, value) in &all {
            keys.extend_from_slice(key.as_bytes());
            keys.push(0);
            values.extend_from_slice(value.as_bytes());
            values.push(0);
        }
        let mut key_offsets = Vec::new();
        let mut value_offsets = Vec::new();
        let mut cursor = 28 + count * 16;
        for (key, _) in &all {
            key_offsets.push((cursor, key.len()));
            cursor += key.len() + 1;
        }
        for (_, value) in &all {
            value_offsets.push((cursor, value.len()));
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
        for (offset, length) in &key_offsets {
            push(*length as u32);
            push(*offset as u32);
        }
        for (offset, length) in &value_offsets {
            push(*length as u32);
            push(*offset as u32);
        }
        out.extend_from_slice(&keys);
        out.extend_from_slice(&values);
        out
    }

    #[test]
    fn declared_language_uses_language_project_and_explicit_row() {
        let wows = MoMetadata {
            language: None,
            project_id_version: Some(
                "World Of WarshipsReport-Msgid-Bugs-To: MIME-Version: 1.0".to_owned(),
            ),
            content_type: None,
        };
        assert_eq!(declared_language(&wows), DeclaredLanguage::Ambiguous);
        let chs = MoMetadata {
            language: Some("zh".to_owned()),
            project_id_version: Some("Mir Korabley Localization CHS by test".to_owned()),
            content_type: None,
        };
        assert_eq!(
            declared_language(&chs),
            DeclaredLanguage::Known(GameLanguage::ZhCn)
        );
        let wrong = MoMetadata {
            language: Some("en".to_owned()),
            project_id_version: Some("Mir Korabley Localization EN by test".to_owned()),
            content_type: None,
        };
        assert_eq!(
            declared_language(&wrong),
            DeclaredLanguage::Known(GameLanguage::En)
        );
        let unsupported = MoMetadata {
            language: Some("fr".to_owned()),
            project_id_version: None,
            content_type: None,
        };
        assert_eq!(
            declared_language(&unsupported),
            DeclaredLanguage::Unsupported
        );
    }

    #[test]
    fn validation_rejects_unrelated_empty_wrong_language_and_oversized_files() {
        let unrelated = mo_bytes("Language: en\n", &[("HELLO", "world")]);
        assert_eq!(
            validate_text_bytes(&unrelated, GameLanguage::En)
                .unwrap_err()
                .code(),
            "game-text-invalid"
        );
        assert_eq!(
            validate_text_bytes(&[], GameLanguage::En)
                .unwrap_err()
                .code(),
            "game-text-invalid"
        );
        let english = mo_bytes("Language: en\n", &[("IDS_A", "hello")]);
        assert_eq!(
            validate_text_bytes(&english, GameLanguage::Ru)
                .unwrap_err()
                .code(),
            "game-text-language"
        );
        assert!(validate_text_bytes(&english, GameLanguage::En).is_ok());
        let mut oversized = english.clone();
        oversized.resize(MAX_MANAGED_MO_BYTES + 1, 0);
        assert_eq!(
            validate_text_bytes(&oversized, GameLanguage::En)
                .unwrap_err()
                .code(),
            "game-text-too-large"
        );
    }

    #[test]
    fn bounded_reader_rejects_a_file_above_the_limit_before_reading_it() {
        let directory = temp_dir("bounded");
        let path = directory.join("sample.mo");
        fs::write(&path, b"0123456789").expect("write");
        assert_eq!(read_bounded(&path, 10).expect("equal limit").len(), 10);
        assert_eq!(
            read_bounded(&path, 9).unwrap_err().code(),
            "game-text-too-large"
        );
        let _ = fs::remove_dir_all(&directory);
    }

    #[test]
    fn failed_record_swap_restores_previous_mo_and_record() {
        let directory = temp_dir("rollback");
        let config = directory.join("config");
        let first = mo_bytes("Language: en\n", &[("IDS_A", "first")]);
        let second = mo_bytes("Language: en\n", &[("IDS_A", "second")]);
        install_download(
            &config,
            Client::Wargaming,
            GameLanguage::En,
            &first,
            "v1",
            "wgc",
            None,
            None,
            None,
        )
        .expect("initial download");
        let target = managed_file(
            &config,
            Client::Wargaming,
            GameLanguage::En,
            ManagedSource::Download,
        );
        let record_path = managed_record(
            &config,
            Client::Wargaming,
            GameLanguage::En,
            ManagedSource::Download,
        );
        let previous_record = fs::read(&record_path).expect("previous record");
        TEST_FAIL_RECORD_SWAP.with(|flag| flag.set(true));
        let failed = install_download(
            &config,
            Client::Wargaming,
            GameLanguage::En,
            &second,
            "v2",
            "wgc",
            None,
            None,
            None,
        );
        TEST_FAIL_RECORD_SWAP.with(|flag| flag.set(false));
        assert!(failed.is_err());
        assert_eq!(fs::read(&target).expect("restored MO"), first);
        assert_eq!(
            fs::read(&record_path).expect("restored record"),
            previous_record
        );
        let restored = match read_stored_record::<DownloadRecord>(&record_path) {
            StoredRecord::Valid(record) => record,
            _ => panic!("previous record was not restored"),
        };
        assert_eq!(restored.version, "v1");

        install_download(
            &config,
            Client::Wargaming,
            GameLanguage::En,
            &second,
            "v2",
            "wgc",
            None,
            None,
            None,
        )
        .expect("retry after rollback");
        assert_eq!(fs::read(&target).expect("new MO"), second);
        let record = read_valid_download_record(&config, Client::Wargaming, GameLanguage::En)
            .expect("valid record after retry");
        assert_eq!(record.version, "v2");
        let _ = fs::remove_dir_all(&directory);
    }
}
