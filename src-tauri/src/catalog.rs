//! Ship catalog download, verification, and offline cache.
//!
//! Catalogs are downloaded only from the fixed public manifest endpoints for
//! each replay client. Every archive is checked against its SHA-256 digest before its
//! single JSON member is decompressed in memory and validated. A validated
//! catalog replaces the per-client cache atomically, and the previous cache is
//! kept as a rollback copy until the replacement succeeds.
//!
//! The bundled catalogs always remain available. Any network, archive, or
//! cache problem leaves the last good catalog in place so the application
//! stays usable offline.

use std::cmp::Ordering;
use std::collections::HashMap;
use std::fmt;
use std::fmt::Write as _;
use std::fs;
use std::io::{self, Cursor, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use tomato_replay::Client;
use zip::ZipArchive;

use crate::progress::{ProgressScope, ProgressSink, ProgressTracker};
use crate::ships::{self, ShipInfo};

/// Version/date source used by a catalog lookup.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CatalogSource {
    /// Data compiled into the application.
    Bundled,
    /// Previously downloaded and validated data stored in the config directory.
    Cache,
}

/// Summary of the catalog that is currently active for one client.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogInfo {
    /// Replay client this catalog belongs to.
    pub client: Client,
    /// Catalog version, for example `15.11`.
    pub version: String,
    /// Catalog date in `YYYYMMDD` form.
    pub date: String,
    /// Number of ship entries.
    pub count: usize,
    /// Whether the data came from the bundle or the validated cache.
    pub source: CatalogSource,
    /// Validated manifest SHA-256 of the cached archive, when one is known.
    ///
    /// Older caches have no recorded digest. The value is used to notice a
    /// republished archive with the same version and date.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub digest: Option<String>,
}

/// Actionable catalog failure. Every message is safe to show in the UI.
#[derive(Debug)]
pub enum CatalogError {
    /// Transport failure while contacting the catalog host.
    Network(String),
    /// The catalog host answered with a non-success status.
    Http(u16),
    /// A response or archive exceeded its hard size limit.
    TooLarge(&'static str),
    /// The downloaded manifest was missing required fields or malformed.
    Manifest(String),
    /// A URL was not on the fixed HTTPS catalog host and path.
    UntrustedUrl,
    /// The downloaded archive did not match the manifest SHA-256.
    Digest,
    /// The zip container could not be read.
    Archive(String),
    /// The archive did not contain the expected JSON member.
    MissingMember(&'static str),
    /// The archive contained the other client's catalog member.
    ClientMismatch,
    /// The catalog JSON itself failed validation.
    InvalidCatalog(String),
    /// The validated catalog could not be stored in the cache directory.
    Cache(String),
}

impl fmt::Display for CatalogError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Network(detail) => {
                write!(
                    formatter,
                    "无法连接舰艇目录服务器：{detail}。请检查网络后重试。"
                )
            }
            Self::Http(status) => write!(
                formatter,
                "舰艇目录服务器返回异常状态（HTTP {status}）。请稍后重试。"
            ),
            Self::TooLarge(what) => {
                write!(formatter, "{what}超过允许大小，已取消更新并保留本地目录。")
            }
            Self::Manifest(detail) => {
                write!(formatter, "舰艇目录清单无效：{detail}。已保留本地目录。")
            }
            Self::UntrustedUrl => {
                write!(formatter, "舰艇目录下载地址不受信任，已取消更新。")
            }
            Self::Digest => write!(
                formatter,
                "舰艇目录 SHA-256 校验失败，已取消更新并保留本地目录。"
            ),
            Self::Archive(detail) => {
                write!(formatter, "舰艇目录压缩包无效：{detail}。已保留本地目录。")
            }
            Self::MissingMember(member) => {
                write!(formatter, "舰艇目录压缩包缺少 {member}，已取消更新。")
            }
            Self::ClientMismatch => {
                write!(formatter, "舰艇目录与所选客户端不匹配，已取消更新。")
            }
            Self::InvalidCatalog(detail) => {
                write!(formatter, "舰艇目录数据无效：{detail}。已保留本地目录。")
            }
            Self::Cache(detail) => write!(
                formatter,
                "无法写入舰艇目录缓存：{detail}。请检查磁盘权限后重试。"
            ),
        }
    }
}

impl std::error::Error for CatalogError {}

const ARCHIVE_BASE: &str = "https://dl.vulpestela.dev/openkorabli/tomatoradar/ships/";
const CACHE_DIRECTORY: &str = "ship-catalog";
const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
const MAX_MANIFEST_BYTES: usize = 64 * 1024;
const MAX_ARCHIVE_BYTES: usize = 16 * 1024 * 1024;
const MAX_CATALOG_BYTES: usize = 16 * 1024 * 1024;
const MAX_CACHE_BYTES: usize = 16 * 1024 * 1024;
const MAX_ARCHIVE_ENTRIES: usize = 32;
const MAX_SHIPS: usize = 100_000;
const MAX_TIER: u8 = 11;

/// Path of the validated per-client catalog cache.
pub fn cache_file(config_dir: &Path, client: Client) -> PathBuf {
    cache_directory(config_dir).join(format!("{}.json", client_key(client)))
}

/// Path of the previous cache kept while a replacement is installed.
pub fn backup_file(config_dir: &Path, client: Client) -> PathBuf {
    cache_directory(config_dir).join(format!("{}.json.bak", client_key(client)))
}

fn cache_directory(config_dir: &Path) -> PathBuf {
    config_dir.join(CACHE_DIRECTORY)
}

fn client_key(client: Client) -> &'static str {
    match client {
        Client::Wargaming => "wg",
        Client::Lesta => "lesta",
    }
}

fn manifest_url(client: Client) -> &'static str {
    match client {
        Client::Wargaming => "https://ok-meta.vulpestela.dev/openkorabli/tomatoradar/ships/wg.json",
        Client::Lesta => "https://ok-meta.vulpestela.dev/openkorabli/tomatoradar/ships/lesta.json",
    }
}

fn member_name(client: Client) -> &'static str {
    match client {
        Client::Wargaming => "ships_wg.json",
        Client::Lesta => "ships_lesta.json",
    }
}

fn other_member_name(client: Client) -> &'static str {
    match client {
        Client::Wargaming => "ships_lesta.json",
        Client::Lesta => "ships_wg.json",
    }
}

/// A source of manifest and archive bytes.
///
/// Production uses the fixed HTTPS endpoints; tests and the `check_catalog` example
/// use in-memory fixtures with the exact same validation and cache code.
pub struct Downloader {
    kind: DownloaderKind,
}

enum DownloaderKind {
    Http(reqwest::Client),
    Fixtures(HashMap<String, Vec<u8>>),
}

impl Downloader {
    /// Creates a downloader for the production catalog host.
    ///
    /// # Errors
    ///
    /// Returns [`CatalogError::Network`] when the HTTP client cannot be built.
    pub fn http() -> Result<Self, CatalogError> {
        let client = reqwest::Client::builder()
            .timeout(REQUEST_TIMEOUT)
            .redirect(reqwest::redirect::Policy::none())
            .user_agent(concat!("TomatoRadar/", env!("CARGO_PKG_VERSION")))
            .build()
            .map_err(|error| CatalogError::Network(error.to_string()))?;
        Ok(Self {
            kind: DownloaderKind::Http(client),
        })
    }

    /// Creates a downloader backed by URL-to-bytes fixtures.
    pub fn fixtures<I>(entries: I) -> Self
    where
        I: IntoIterator<Item = (String, Vec<u8>)>,
    {
        Self {
            kind: DownloaderKind::Fixtures(entries.into_iter().collect()),
        }
    }

    async fn get(&self, url: &str, limit: usize) -> Result<Vec<u8>, CatalogError> {
        self.get_observed(url, limit, None).await
    }

    async fn get_observed(
        &self,
        url: &str,
        limit: usize,
        progress: Option<(&ProgressSink, &ProgressScope)>,
    ) -> Result<Vec<u8>, CatalogError> {
        match &self.kind {
            DownloaderKind::Fixtures(entries) => {
                let data = entries
                    .get(url)
                    .ok_or_else(|| CatalogError::Network("离线目录样本缺少所需文件".to_owned()))?;
                if data.len() > limit {
                    return Err(CatalogError::TooLarge("下载内容"));
                }
                if let Some((sink, scope)) = progress {
                    let now = std::time::Instant::now();
                    let mut tracker =
                        ProgressTracker::new(scope, sink, Some(data.len() as u64), now);
                    tracker.advance(now, data.len() as u64);
                    tracker.complete(now);
                }
                Ok(data.clone())
            }
            DownloaderKind::Http(client) => {
                let mut response = client.get(url).send().await.map_err(network_error)?;
                let status = response.status();
                if !status.is_success() {
                    return Err(CatalogError::Http(status.as_u16()));
                }
                if let Some(length) = response.content_length() {
                    if length > limit as u64 {
                        return Err(CatalogError::TooLarge("下载内容"));
                    }
                }
                let total = response.content_length();
                let mut tracker = progress.map(|(sink, scope)| {
                    ProgressTracker::new(scope, sink, total, std::time::Instant::now())
                });
                let mut data = Vec::new();
                while let Some(chunk) = response.chunk().await.map_err(network_error)? {
                    if data.len().saturating_add(chunk.len()) > limit {
                        return Err(CatalogError::TooLarge("下载内容"));
                    }
                    data.extend_from_slice(&chunk);
                    if let Some(tracker) = tracker.as_mut() {
                        tracker.advance(std::time::Instant::now(), chunk.len() as u64);
                    }
                }
                if let Some(tracker) = tracker.as_mut() {
                    tracker.complete(std::time::Instant::now());
                }
                Ok(data)
            }
        }
    }
}

fn network_error(error: reqwest::Error) -> CatalogError {
    if error.is_timeout() {
        CatalogError::Network("连接超时".to_owned())
    } else {
        CatalogError::Network(error.to_string())
    }
}

#[derive(Debug)]
struct Manifest {
    version: String,
    date: String,
    archive_url: String,
    sha256: String,
}

fn parse_manifest(client: Client, bytes: &[u8]) -> Result<Manifest, CatalogError> {
    let bytes = strip_bom(bytes);
    let value: Value = serde_json::from_slice(bytes)
        .map_err(|error| CatalogError::Manifest(format!("JSON 解析失败：{error}")))?;
    let object = value
        .as_object()
        .ok_or_else(|| CatalogError::Manifest("根节点不是对象".to_owned()))?;
    let version = manifest_string(object, "shiplist_latest_version")?;
    validate_version(&version).map_err(|_| CatalogError::Manifest("版本号格式无效".to_owned()))?;
    let date = manifest_string(object, "shiplist_latest_date")?;
    validate_date(&date).map_err(|_| CatalogError::Manifest("日期格式无效".to_owned()))?;
    let archive_url = manifest_string(object, "shiplist_latest_url")?;
    let sha256 = manifest_string(object, "shiplist_latest_sha256")?;
    let sha256 = validate_sha256(&sha256)
        .ok_or_else(|| CatalogError::Manifest("SHA-256 格式无效".to_owned()))?;
    // Both components are validated above. Bind the advertised object to
    // this client and revision before downloading anything from R2.
    let expected = format!(
        "{ARCHIVE_BASE}{}/{version}-{}.zip",
        client_key(client),
        &sha256[..12]
    );
    if archive_url != expected {
        return Err(CatalogError::UntrustedUrl);
    }
    Ok(Manifest {
        version,
        date,
        archive_url,
        sha256,
    })
}

fn manifest_string(object: &Map<String, Value>, key: &str) -> Result<String, CatalogError> {
    optional_string(object, key)
        .map_err(|()| CatalogError::Manifest(format!("{key} 必须是字符串")))?
        .filter(|value| !value.trim().is_empty())
        .map(|value| value.trim().to_owned())
        .ok_or_else(|| CatalogError::Manifest(format!("缺少 {key}")))
}

fn optional_string<'a>(object: &'a Map<String, Value>, key: &str) -> Result<Option<&'a str>, ()> {
    match object.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(value)) => Ok(Some(value.as_str())),
        Some(_) => Err(()),
    }
}

fn validate_sha256(value: &str) -> Option<String> {
    let value = value.trim();
    if value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        Some(value.to_ascii_lowercase())
    } else {
        None
    }
}

fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut output = String::with_capacity(64);
    for byte in digest {
        let _ = write!(output, "{byte:02x}");
    }
    output
}

fn verify_digest(bytes: &[u8], expected: &str) -> Result<(), CatalogError> {
    if sha256_hex(bytes) == expected {
        Ok(())
    } else {
        Err(CatalogError::Digest)
    }
}

fn extract_member(
    archive: &[u8],
    client: Client,
    expected: &'static str,
) -> Result<Vec<u8>, CatalogError> {
    let mut zip = ZipArchive::new(Cursor::new(archive))
        .map_err(|error| CatalogError::Archive(error.to_string()))?;
    if zip.len() > MAX_ARCHIVE_ENTRIES {
        return Err(CatalogError::Archive("压缩包条目过多".to_owned()));
    }
    let names: Vec<String> = zip.file_names().map(str::to_owned).collect();
    if !names.iter().any(|name| name == expected) {
        if names.iter().any(|name| name == other_member_name(client)) {
            return Err(CatalogError::ClientMismatch);
        }
        return Err(CatalogError::MissingMember(expected));
    }
    let file = zip
        .by_name(expected)
        .map_err(|error| CatalogError::Archive(error.to_string()))?;
    if file.size() > MAX_CATALOG_BYTES as u64 {
        return Err(CatalogError::TooLarge("舰艇目录数据"));
    }
    let mut data = Vec::new();
    file.take((MAX_CATALOG_BYTES + 1) as u64)
        .read_to_end(&mut data)
        .map_err(|error| CatalogError::Archive(error.to_string()))?;
    if data.len() > MAX_CATALOG_BYTES {
        return Err(CatalogError::TooLarge("舰艇目录数据"));
    }
    Ok(data)
}

struct ParsedCatalog {
    version: String,
    date: String,
    ships: HashMap<String, ShipInfo>,
}

fn parse_catalog(bytes: &[u8]) -> Result<ParsedCatalog, CatalogError> {
    let bytes = strip_bom(bytes);
    let value: Value = serde_json::from_slice(bytes)
        .map_err(|error| CatalogError::InvalidCatalog(format!("JSON 解析失败：{error}")))?;
    let object = value
        .as_object()
        .ok_or_else(|| CatalogError::InvalidCatalog("根节点不是对象".to_owned()))?;
    let version = catalog_string(object, "version")?;
    validate_version(&version)?;
    let date = catalog_string(object, "date")?;
    validate_date(&date)?;
    let entries = object
        .get("ships")
        .and_then(Value::as_object)
        .ok_or_else(|| CatalogError::InvalidCatalog("缺少 ships 对象".to_owned()))?;
    if entries.is_empty() {
        return Err(CatalogError::InvalidCatalog("ships 列表为空".to_owned()));
    }
    if entries.len() > MAX_SHIPS {
        return Err(CatalogError::InvalidCatalog("ships 数量过多".to_owned()));
    }
    let mut ships = HashMap::with_capacity(entries.len());
    for (id, entry) in entries {
        ships.insert(id.clone(), parse_ship(id, entry)?);
    }
    Ok(ParsedCatalog {
        version,
        date,
        ships,
    })
}

fn catalog_string(object: &Map<String, Value>, key: &str) -> Result<String, CatalogError> {
    optional_string(object, key)
        .map_err(|()| CatalogError::InvalidCatalog(format!("{key} 必须是字符串")))?
        .map(str::to_owned)
        .ok_or_else(|| CatalogError::InvalidCatalog(format!("缺少 {key}")))
}

fn parse_ship(id: &str, value: &Value) -> Result<ShipInfo, CatalogError> {
    validate_ship_id(id)?;
    let object = value
        .as_object()
        .ok_or_else(|| CatalogError::InvalidCatalog(format!("舰艇 {id} 不是对象")))?;
    let translations = object
        .get("translations")
        .and_then(Value::as_object)
        .ok_or_else(|| {
            CatalogError::InvalidCatalog(format!("舰艇 {id} 的 translations 必须是对象"))
        })?;
    let names = resolve_names(id, translations)?;
    // The top-level name is the internal index used for game text lookups.
    let internal = optional_string(object, "name")
        .map_err(|()| CatalogError::InvalidCatalog(format!("舰艇 {id} 的 name 不是字符串")))?
        .map(str::trim)
        .filter(|value| !value.is_empty());
    let name = names
        .get("zh-CN")
        .or_else(|| names.get("en"))
        .map(String::as_str)
        .or(internal)
        .unwrap_or(id)
        .to_owned();
    Ok(ShipInfo {
        name,
        class: resolve_class(object)?,
        tier: resolve_tier(object)?,
        names,
        index: internal
            .filter(|value| valid_ship_index(value))
            .map(str::to_owned),
    })
}

fn valid_ship_index(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 32
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
}

fn validate_ship_id(id: &str) -> Result<(), CatalogError> {
    if id.is_empty() || id.len() > 20 || !id.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(CatalogError::InvalidCatalog(
            "舰艇 ID 必须是十进制字符串".to_owned(),
        ));
    }
    Ok(())
}

/// Map archive language keys to the locale codes used by the UI and cache.
/// Keep the map sparse. The publisher omits zh-tw when it equals zh-cn and
/// ja-jp/de-de/ru-ru when they equal en-us. shipNameFor applies these defaults.
fn resolve_names(
    id: &str,
    translations: &Map<String, Value>,
) -> Result<HashMap<String, String>, CatalogError> {
    let mut names = HashMap::new();
    for (locale, field) in [
        ("zh-CN", "zh-cn"),
        ("zh-TW", "zh-tw"),
        ("en", "en-us"),
        ("ja", "ja-jp"),
        ("de", "de-de"),
        ("ru", "ru-ru"),
        ("es", "es-es"),
        ("es", "es-mx"),
    ] {
        if let Some(value) = optional_string(translations, field)
            .map_err(|()| {
                CatalogError::InvalidCatalog(format!(
                    "舰艇 {id} 的 translations.{field} 不是字符串"
                ))
            })?
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            names
                .entry(locale.to_owned())
                .or_insert_with(|| value.to_owned());
        }
    }
    Ok(names)
}

fn resolve_class(object: &Map<String, Value>) -> Result<String, CatalogError> {
    let raw = optional_string(object, "type")
        .map_err(|()| CatalogError::InvalidCatalog("舰艇 type 不是字符串".to_owned()))?;
    let class = match raw.map(str::trim).filter(|value| !value.is_empty()) {
        Some("Cruiser") => "巡洋舰",
        Some("AirCarrier") => "航空母舰",
        Some("Battleship") => "战列舰",
        Some("Destroyer") => "驱逐舰",
        Some("Submarine") => "潜艇",
        Some("Auxiliary") => "辅助舰",
        Some(other) => other,
        None => "未知舰种",
    };
    Ok(class.to_owned())
}

fn resolve_tier(object: &Map<String, Value>) -> Result<u8, CatalogError> {
    match object.get("tier") {
        None | Some(Value::Null) => Ok(0),
        Some(Value::Number(number)) => {
            let tier = number
                .as_u64()
                .and_then(|tier| u8::try_from(tier).ok())
                .filter(|tier| *tier <= MAX_TIER)
                .ok_or_else(|| CatalogError::InvalidCatalog("舰艇 tier 超出范围".to_owned()))?;
            Ok(tier)
        }
        Some(_) => Err(CatalogError::InvalidCatalog(
            "舰艇 tier 必须是整数".to_owned(),
        )),
    }
}

fn strip_bom(bytes: &[u8]) -> &[u8] {
    bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes)
}

fn validate_version(value: &str) -> Result<(), CatalogError> {
    if value.is_empty() || value.len() > 32 || value.trim() != value {
        return Err(CatalogError::InvalidCatalog("版本号格式无效".to_owned()));
    }
    let parts: Vec<&str> = value.split('.').collect();
    if parts.len() > 4
        || parts.iter().any(|part| {
            part.is_empty() || part.len() > 6 || !part.bytes().all(|byte| byte.is_ascii_digit())
        })
    {
        return Err(CatalogError::InvalidCatalog("版本号格式无效".to_owned()));
    }
    Ok(())
}

fn version_parts(value: &str) -> Vec<u64> {
    value
        .split('.')
        .map(|part| part.parse().unwrap_or(0))
        .collect()
}

fn compare_versions(left: &str, right: &str) -> Ordering {
    let left = version_parts(left);
    let right = version_parts(right);
    let length = left.len().max(right.len());
    for index in 0..length {
        let left = left.get(index).copied().unwrap_or(0);
        let right = right.get(index).copied().unwrap_or(0);
        match left.cmp(&right) {
            Ordering::Equal => {}
            ordering => return ordering,
        }
    }
    Ordering::Equal
}

fn validate_date(value: &str) -> Result<u32, CatalogError> {
    if value.len() != 8 || !value.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(CatalogError::InvalidCatalog("日期格式无效".to_owned()));
    }
    let year: i32 = value[0..4]
        .parse()
        .map_err(|_| CatalogError::InvalidCatalog("日期格式无效".to_owned()))?;
    let month: u32 = value[4..6]
        .parse()
        .map_err(|_| CatalogError::InvalidCatalog("日期格式无效".to_owned()))?;
    let day: u32 = value[6..8]
        .parse()
        .map_err(|_| CatalogError::InvalidCatalog("日期格式无效".to_owned()))?;
    if !(1970..=9999).contains(&year) || !(1..=12).contains(&month) {
        return Err(CatalogError::InvalidCatalog("日期格式无效".to_owned()));
    }
    let maximum = days_in_month(year, month);
    if day == 0 || day > maximum {
        return Err(CatalogError::InvalidCatalog("日期格式无效".to_owned()));
    }
    value
        .parse()
        .map_err(|_| CatalogError::InvalidCatalog("日期格式无效".to_owned()))
}

fn days_in_month(year: i32, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if is_leap_year(year) => 29,
        2 => 28,
        _ => 0,
    }
}

fn is_leap_year(year: i32) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

#[derive(Debug, Serialize, Deserialize)]
struct CacheRecord {
    version: String,
    date: String,
    /// SHA-256 of the validated archive this cache was installed from.
    ///
    /// Older caches written before digest tracking load without this field.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    digest: Option<String>,
    ships: HashMap<String, ShipInfo>,
}

struct EffectiveCatalog {
    info: CatalogInfo,
    ships: HashMap<String, ShipInfo>,
    digest: Option<String>,
}

fn effective(config_dir: &Path, client: Client) -> EffectiveCatalog {
    for path in [
        cache_file(config_dir, client),
        backup_file(config_dir, client),
    ] {
        if let Some(record) = load_cache_record(&path) {
            if cache_is_fresh(client, &record) {
                let mut ships = record.ships;
                fill_ship_indexes(client, &mut ships);
                return EffectiveCatalog {
                    info: CatalogInfo {
                        client,
                        version: record.version,
                        date: record.date,
                        count: ships.len(),
                        source: CatalogSource::Cache,
                        digest: record.digest.clone(),
                    },
                    ships,
                    digest: record.digest,
                };
            }
        }
    }
    let bundled = ships::bundled(client);
    let mut bundled_ships = bundled.ships.clone();
    fill_ship_indexes(client, &mut bundled_ships);
    EffectiveCatalog {
        info: CatalogInfo {
            client,
            version: bundled.version.clone(),
            date: bundled.date.clone(),
            count: bundled.ships.len(),
            source: CatalogSource::Bundled,
            digest: None,
        },
        ships: bundled_ships,
        digest: None,
    }
}

fn fill_ship_indexes(client: Client, ships: &mut HashMap<String, ShipInfo>) {
    let game_client = match client {
        Client::Wargaming => tomato_game_l10n::GameClient::Wargaming,
        Client::Lesta => tomato_game_l10n::GameClient::Lesta,
    };
    for (id, ship) in ships.iter_mut() {
        if ship.index.is_none() {
            ship.index = tomato_game_l10n::bundled_ship_index(game_client, id).map(str::to_owned);
        }
    }
}

/// Returns the catalog summary that would be used for lookups right now.
pub fn info(config_dir: &Path, client: Client) -> CatalogInfo {
    effective(config_dir, client).info
}

/// Returns the catalog entries that would be used for lookups right now.
pub fn effective_ships(config_dir: &Path, client: Client) -> HashMap<String, ShipInfo> {
    effective(config_dir, client).ships
}

fn load_cache_record(path: &Path) -> Option<CacheRecord> {
    let metadata = fs::metadata(path).ok()?;
    if metadata.len() > MAX_CACHE_BYTES as u64 {
        return None;
    }
    let bytes = fs::read(path).ok()?;
    let mut record: CacheRecord = serde_json::from_slice(strip_bom(&bytes)).ok()?;
    for ship in record.ships.values_mut() {
        if ship
            .index
            .as_deref()
            .is_some_and(|index| !valid_ship_index(index))
        {
            ship.index = None;
        }
    }
    // An older or hand-edited cache may carry a malformed digest. Dropping it
    // makes the next refresh download and verify the archive once instead of
    // trusting an unverifiable value.
    record.digest = record.digest.and_then(|digest| validate_sha256(&digest));
    if validate_version(&record.version).is_err() || validate_date(&record.date).is_err() {
        return None;
    }
    if record.ships.is_empty() || record.ships.len() > MAX_SHIPS {
        return None;
    }
    if record.ships.keys().any(|id| validate_ship_id(id).is_err()) {
        return None;
    }
    if record.ships.values().any(|ship| {
        ship.name.trim().is_empty() || ship.class.trim().is_empty() || ship.tier > MAX_TIER
    }) {
        return None;
    }
    Some(record)
}

fn cache_is_fresh(client: Client, record: &CacheRecord) -> bool {
    let bundled = ships::bundled(client);
    let record_date = match validate_date(&record.date) {
        Ok(date) => date,
        Err(_) => return false,
    };
    let bundled_date = match validate_date(&bundled.date) {
        Ok(date) => date,
        Err(_) => return false,
    };
    record_date > bundled_date
        || (record_date == bundled_date
            && compare_versions(&record.version, &bundled.version) != Ordering::Less)
}

fn write_cache(
    config_dir: &Path,
    client: Client,
    record: &CacheRecord,
) -> Result<(), CatalogError> {
    let directory = cache_directory(config_dir);
    fs::create_dir_all(&directory).map_err(cache_error)?;
    let target = cache_file(config_dir, client);
    let backup = backup_file(config_dir, client);
    let temporary = directory.join(format!("{}.json.tmp", client_key(client)));
    let bytes = serde_json::to_vec(record)
        .map_err(|error| CatalogError::Cache(format!("序列化失败：{error}")))?;
    {
        let mut file = fs::File::create(&temporary).map_err(cache_error)?;
        file.write_all(&bytes).map_err(cache_error)?;
        file.sync_all().map_err(cache_error)?;
    }
    if target.exists() {
        if backup.exists() {
            if let Err(error) = fs::remove_file(&backup) {
                let _ = fs::remove_file(&temporary);
                return Err(cache_error(error));
            }
        }
        if let Err(error) = fs::rename(&target, &backup) {
            let _ = fs::remove_file(&temporary);
            return Err(cache_error(error));
        }
    }
    if let Err(error) = fs::rename(&temporary, &target) {
        if !target.exists() && backup.exists() {
            let _ = fs::rename(&backup, &target);
        }
        let _ = fs::remove_file(&temporary);
        return Err(cache_error(error));
    }
    let _ = fs::remove_file(&backup);
    Ok(())
}

fn cache_error(error: io::Error) -> CatalogError {
    CatalogError::Cache(error.to_string())
}

static REFRESH_LOCKS: OnceLock<[tokio::sync::Mutex<()>; 2]> = OnceLock::new();

fn refresh_lock(client: Client) -> &'static tokio::sync::Mutex<()> {
    let locks =
        REFRESH_LOCKS.get_or_init(|| [tokio::sync::Mutex::new(()), tokio::sync::Mutex::new(())]);
    match client {
        Client::Wargaming => &locks[0],
        Client::Lesta => &locks[1],
    }
}

/// Downloads, verifies, and installs the latest catalog for one client.
///
/// A successful refresh returns the newly active summary. When the remote
/// catalog is not newer than the active one, it returns the current summary
/// without downloading an archive. Any failure leaves the previous catalog
/// untouched.
///
/// # Errors
///
/// Returns [`CatalogError`] for transport, manifest, URL, digest, archive,
/// catalog validation, and cache write failures.
pub async fn refresh(config_dir: &Path, client: Client) -> Result<CatalogInfo, CatalogError> {
    let downloader = Downloader::http()?;
    refresh_with(config_dir, client, &downloader).await
}

/// Same as [`refresh`], reporting real archive transfer progress.
pub async fn refresh_progress(
    config_dir: &Path,
    client: Client,
    progress: Option<&ProgressSink>,
) -> Result<CatalogInfo, CatalogError> {
    let downloader = Downloader::http()?;
    refresh_with_progress(config_dir, client, &downloader, progress).await
}

/// Same as [`refresh`], but accepts an explicit byte source.
///
/// This is used by offline tests and the `check_catalog` example while
/// exercising the exact production validation and cache path.
///
/// # Errors
///
/// Returns [`CatalogError`] under the same conditions as [`refresh`].
pub async fn refresh_with(
    config_dir: &Path,
    client: Client,
    downloader: &Downloader,
) -> Result<CatalogInfo, CatalogError> {
    refresh_with_progress(config_dir, client, downloader, None).await
}

/// Same as [`refresh_with`], reporting real archive transfer progress.
pub async fn refresh_with_progress(
    config_dir: &Path,
    client: Client,
    downloader: &Downloader,
    progress: Option<&ProgressSink>,
) -> Result<CatalogInfo, CatalogError> {
    let _guard = refresh_lock(client).lock().await;
    let local = effective(config_dir, client);
    let manifest_bytes = downloader
        .get(manifest_url(client), MAX_MANIFEST_BYTES)
        .await?;
    let manifest = parse_manifest(client, &manifest_bytes)?;
    let remote_date = validate_date(&manifest.date)?;
    let local_date = validate_date(&local.info.date).unwrap_or(0);
    let ordering = remote_date
        .cmp(&local_date)
        .then_with(|| compare_versions(&manifest.version, &local.info.version));
    let needs_archive = match ordering {
        Ordering::Greater => true,
        // The public archives can be republished with the same version and
        // date. A cache without the recorded digest, or with a different one,
        // is downloaded once so translated names are not left stale.
        Ordering::Equal => {
            local.info.source == CatalogSource::Cache
                && local.digest.as_deref() != Some(manifest.sha256.as_str())
        }
        Ordering::Less => false,
    };
    if !needs_archive {
        return Ok(local.info);
    }
    let scope = ProgressScope::catalog(client);
    let archive = downloader
        .get_observed(
            &manifest.archive_url,
            MAX_ARCHIVE_BYTES,
            progress.map(|sink| (sink, &scope)),
        )
        .await?;
    verify_digest(&archive, &manifest.sha256)?;
    let member = extract_member(&archive, client, member_name(client))?;
    let parsed = parse_catalog(&member)?;
    if parsed.version != manifest.version || parsed.date != manifest.date {
        return Err(CatalogError::InvalidCatalog(
            "内部版本或日期与清单不一致".to_owned(),
        ));
    }
    let record = CacheRecord {
        version: parsed.version,
        date: parsed.date,
        digest: Some(manifest.sha256),
        ships: parsed.ships,
    };
    let info = CatalogInfo {
        client,
        version: record.version.clone(),
        date: record.date.clone(),
        count: record.ships.len(),
        source: CatalogSource::Cache,
        digest: record.digest.clone(),
    };
    write_cache(config_dir, client, &record)?;
    Ok(info)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_order_numerically() {
        assert_eq!(compare_versions("15.9", "15.11"), Ordering::Less);
        assert_eq!(compare_versions("15.11", "15.11"), Ordering::Equal);
        assert_eq!(compare_versions("26.12", "26.5"), Ordering::Greater);
        assert_eq!(compare_versions("15.11.1", "15.11"), Ordering::Greater);
    }

    #[test]
    fn dates_require_a_real_calendar_day() {
        assert_eq!(validate_date("20260228").expect("valid date"), 20260228);
        assert!(validate_date("20260229").is_err());
        assert_eq!(validate_date("20240229").expect("leap date"), 20240229);
        assert!(validate_date("20261301").is_err());
        assert!(validate_date("2026121").is_err());
        assert!(validate_date("2026-12-14").is_err());
    }

    #[test]
    fn archive_path_is_bound_to_client_version_and_digest() {
        let url =
            "https://dl.vulpestela.dev/openkorabli/tomatoradar/ships/wg/15.11-abcdef012345.zip";
        let manifest = |url: &str| {
            serde_json::to_vec(&serde_json::json!({
                "shiplist_latest_version": "15.11",
                "shiplist_latest_date": "20261214",
                "shiplist_latest_sha256": "ABCDEF0123456789".repeat(4),
                "shiplist_latest_url": url,
            }))
            .unwrap()
        };
        assert!(parse_manifest(Client::Wargaming, &manifest(url)).is_ok());
        assert!(matches!(
            parse_manifest(Client::Lesta, &manifest(url)),
            Err(CatalogError::UntrustedUrl)
        ));
        for other in [
            url.replace("dl.", "ok-meta."),
            url.replace("/openkorabli/", "/"),
            url.replace("15.11", "15.12"),
            url.replace("abcdef", "abcdee"),
            url.replace("/wg/", "/wg/../wg/"),
            format!("{url}?redirect=1"),
            format!("{url}#fragment"),
        ] {
            assert!(matches!(
                parse_manifest(Client::Wargaming, &manifest(&other)),
                Err(CatalogError::UntrustedUrl)
            ));
        }
    }

    #[test]
    fn classes_include_auxiliary_and_unknown_labels() {
        let object = |value: &str| -> Map<String, Value> {
            serde_json::from_str::<Value>(value)
                .expect("object")
                .as_object()
                .expect("map")
                .clone()
        };
        assert_eq!(
            resolve_class(&object(r#"{"type":"Auxiliary"}"#)).expect("class"),
            "辅助舰"
        );
        assert_eq!(
            resolve_class(&object(r#"{"type":"Cruiser"}"#)).expect("class"),
            "巡洋舰"
        );
        assert_eq!(
            resolve_class(&object(r#"{"type":"Weird"}"#)).expect("class"),
            "Weird"
        );
        assert_eq!(resolve_class(&object(r#"{}"#)).expect("class"), "未知舰种");
    }
}
