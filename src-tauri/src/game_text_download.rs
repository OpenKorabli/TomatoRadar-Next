//! Optional full game text downloads and update checks.
//!
//! World of Warships locales come from the official WGC update service and
//! Мир кораблей Russian comes from the official LGC update service. Both use
//! the public `gc-download` Rust APIs: the manifest is read remotely, the
//! locale archive header is indexed with HTTP range requests, and only the
//! requested `LC_MESSAGES/global.mo` entry is fetched and decompressed in
//! memory. No `.dspkg` archive is ever written to disk.
//!
//! Non-Russian Мир кораблей locales come from the fixed LocalizedKorabli
//! GitHub/GitLab/Gitee repositories. All community requests, including
//! redirects, stay on a small fixed HTTPS host allowlist. Every source is
//! tried through a typed route; the webview never supplies a URL or path.
//!
//! Only installed downloaded copies are updated automatically, at most once a
//! day, and imports are never touched.

use std::collections::HashMap;
use std::future::Future;
use std::io;
use std::path::Path;
use std::pin::Pin;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use gc_download::api::{get_manifest, resolve_game};
use gc_download::remote_file::RemoteFile;
use gc_download::sevenz::{extract_entry, parse_archive_index};
use gc_download::types::{ArchiveEntry, Backend, FileEntry, Manifest, PatchPart};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tomato_game_l10n::GameLanguage;
use tomato_replay::Client;

use crate::game_text_mirrors::{self, Mirror};
use crate::game_text_store::{
    self, DownloadRecord, GameTextError, GameTextErrorCode, ManagedSource, MAX_MANAGED_MO_BYTES,
};
use crate::progress::{ProgressScope, ProgressSink, ProgressTracker};

const API_TIMEOUT: Duration = Duration::from_secs(30);
const ARCHIVE_OPEN_TIMEOUT: Duration = Duration::from_secs(60);
const ARCHIVE_MEMBER_TIMEOUT: Duration = Duration::from_secs(90);
const HTTP_TIMEOUT: Duration = Duration::from_secs(60);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const OFFICIAL_MANIFEST_BUDGET: Duration = Duration::from_secs(300);
const OFFICIAL_ATTEMPTS: usize = 3;
const OFFICIAL_RETRY_DELAY: Duration = Duration::from_millis(200);
const FIXED_LGC_API_BASE: &str = "https://lstus-ru.lesta.ru/api/v1";
const MAX_REDIRECTS: usize = 3;
const MAX_VERSION_BYTES: usize = 4096;
const MAX_VERSION_CHARS: usize = 200;
const MAX_LOCALE_ARCHIVE_BYTES: u64 = 128 * 1024 * 1024;
const MAX_COMPRESSED_MO_BYTES: u64 = 64 * 1024 * 1024;
const AUTO_UPDATE_STATE: &str = "game-text-auto-update.json";
const COMMUNITY_HOSTS: [&str; 4] = [
    "github.com",
    "raw.githubusercontent.com",
    "gitlab.com",
    "gitee.com",
];
const GITEE_REDIRECT_HOST: &str = "raw.giteeusercontent.com";
const GITEE_REDIRECT_REPOSITORIES: [&str; 6] = [
    "Korabli-LESTA-L10N",
    "Korabli-L10n-CHT",
    "Korabli-LESTA-I18N",
    "Korabli-I18n-DE",
    "Korabli-I18n-ES",
    "Korabli-I18n-JA",
];

fn redact_url_queries(detail: &str) -> String {
    detail
        .split_whitespace()
        .map(|token| {
            if token.contains("://") {
                let end = token.find(['?', '#']).unwrap_or(token.len());
                &token[..end]
            } else {
                token
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn network_error(detail: impl Into<String>) -> GameTextError {
    let detail = detail.into();
    GameTextError::new(GameTextErrorCode::Network, redact_url_queries(&detail))
}

fn http_error(status: u16) -> GameTextError {
    GameTextError::new(GameTextErrorCode::Http, format!("HTTP {status}"))
}

fn unsupported_error(detail: impl Into<String>) -> GameTextError {
    GameTextError::new(GameTextErrorCode::Unsupported, detail)
}

fn untrusted_error(detail: impl Into<String>) -> GameTextError {
    GameTextError::new(GameTextErrorCode::Untrusted, detail)
}

fn too_large_error(detail: impl Into<String>) -> GameTextError {
    GameTextError::new(GameTextErrorCode::TooLarge, detail)
}

fn invalid_error(detail: impl Into<String>) -> GameTextError {
    GameTextError::new(GameTextErrorCode::InvalidMo, detail)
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

/// Community repository selected by the user. `Auto` tries the configured
/// mirrors in their fixed order and falls back on any failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum CommunityMirror {
    #[default]
    Auto,
    Github,
    Gitlab,
    Gitee,
}

impl CommunityMirror {
    fn id(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Github => "github",
            Self::Gitlab => "gitlab",
            Self::Gitee => "gitee",
        }
    }
}

/// One fixed community route.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommunityRoute {
    pub mirror: &'static str,
    pub mo_url: String,
    pub version_url: String,
}

struct CommunityRepository {
    github: &'static str,
    gitlab: &'static str,
    gitee: Option<&'static str>,
}

fn community_repository(language: GameLanguage) -> Option<CommunityRepository> {
    // Mirrors the regular LIVE repositories published by LocalizedKorabli.
    // Test servers and other mirrors that are not offered are not listed.
    match language {
        GameLanguage::ZhCn => Some(CommunityRepository {
            github: "Korabli-LESTA-L10N",
            gitlab: "korabli-lesta-l10n",
            gitee: Some("Korabli-LESTA-L10N"),
        }),
        GameLanguage::ZhTw => Some(CommunityRepository {
            github: "Korabli-L10n-CHT",
            gitlab: "korabli-l10n-cht",
            gitee: Some("Korabli-L10n-CHT"),
        }),
        GameLanguage::En => Some(CommunityRepository {
            github: "Korabli-LESTA-I18N",
            gitlab: "korabli-lesta-i18n",
            gitee: Some("Korabli-LESTA-I18N"),
        }),
        GameLanguage::De => Some(CommunityRepository {
            github: "Korabli-I18n-DE",
            gitlab: "korabli-i18n-de",
            gitee: Some("Korabli-I18n-DE"),
        }),
        GameLanguage::Es => Some(CommunityRepository {
            github: "Korabli-I18n-ES",
            gitlab: "korabli-i18n-es",
            gitee: Some("Korabli-I18n-ES"),
        }),
        GameLanguage::Ja => Some(CommunityRepository {
            github: "Korabli-I18n-JA",
            gitlab: "korabli-i18n-ja",
            gitee: Some("Korabli-I18n-JA"),
        }),
        GameLanguage::Ru => None,
    }
}

/// Mirrors that actually offer a language. Empty for the official-only
/// languages (all World of Warships locales and Russian Мир кораблей).
pub fn community_mirrors(client: Client, language: GameLanguage) -> Vec<&'static str> {
    if client != Client::Lesta || language == GameLanguage::Ru {
        return Vec::new();
    }
    if community_repository(language).is_none() {
        return Vec::new();
    }
    vec!["github", "gitlab", "gitee"]
}

fn github_base(repository: &str) -> String {
    format!("https://github.com/LocalizedKorabli/{repository}/raw/main/Localizations/latest/")
}

fn gitlab_base(repository: &str) -> String {
    format!("https://gitlab.com/localizedkorabli/{repository}/-/raw/main/Localizations/latest/")
}

fn gitee_base(repository: &str) -> String {
    format!("https://gitee.com/localized-korabli/{repository}/raw/main/Localizations/latest/")
}

fn community_routes(language: GameLanguage) -> Vec<CommunityRoute> {
    let Some(repository) = community_repository(language) else {
        return Vec::new();
    };
    let mut routes = Vec::with_capacity(3);
    let github = github_base(repository.github);
    routes.push(CommunityRoute {
        mirror: "github",
        mo_url: format!("{github}global.mo"),
        version_url: format!("{github}version.info"),
    });
    let gitlab = gitlab_base(repository.gitlab);
    routes.push(CommunityRoute {
        mirror: "gitlab",
        mo_url: format!("{gitlab}global.mo"),
        version_url: format!("{gitlab}version.info"),
    });
    if let Some(repository) = repository.gitee {
        let gitee = gitee_base(repository);
        routes.push(CommunityRoute {
            mirror: "gitee",
            mo_url: format!("{gitee}global.mo"),
            version_url: format!("{gitee}version.info"),
        });
    }
    routes
}

fn prioritize_route(
    routes: Vec<CommunityRoute>,
    mirror: &str,
) -> Result<Vec<CommunityRoute>, GameTextError> {
    let mut selected = None;
    let mut rest = Vec::new();
    for route in routes {
        if route.mirror == mirror {
            selected = Some(route);
        } else {
            rest.push(route);
        }
    }
    let Some(selected) = selected else {
        return Err(unsupported_error(format!(
            "当前语言不提供 {} 下载来源",
            mirror
        )));
    };
    let mut ordered = Vec::with_capacity(rest.len() + 1);
    ordered.push(selected);
    ordered.extend(rest);
    Ok(ordered)
}

/// Orders the actual community routes for one selected mirror.
///
/// A selected mirror is tried first, then the remaining configured mirrors in
/// their fixed order. Gitee is only returned when a route really exists for
/// the language, so it can never be offered misleadingly for other locales.
pub fn ordered_community_routes(
    language: GameLanguage,
    mirror: CommunityMirror,
) -> Result<Vec<CommunityRoute>, GameTextError> {
    let routes = community_routes(language);
    if routes.is_empty() {
        return Err(unsupported_error("当前语言没有社区下载来源"));
    }
    match mirror {
        CommunityMirror::Auto => Ok(routes),
        CommunityMirror::Github => prioritize_route(routes, "github"),
        CommunityMirror::Gitlab => prioritize_route(routes, "gitlab"),
        CommunityMirror::Gitee => prioritize_route(routes, "gitee"),
    }
}

/// Orders the real community routes by one complete user priority list.
///
/// The list is validated as a complete permutation by the priority store
/// before it reaches this function; any route that does not exist for the
/// language is still rejected here so a webview can never target another host.
pub fn ordered_community_routes_for_priority(
    language: GameLanguage,
    order: &[Mirror],
) -> Result<Vec<CommunityRoute>, GameTextError> {
    let mut routes = community_routes(language);
    if routes.is_empty() {
        return Err(unsupported_error("当前语言没有社区下载来源"));
    }
    if order.len() != routes.len() {
        return Err(unsupported_error("下载节点顺序不完整"));
    }
    let mut ordered = Vec::with_capacity(routes.len());
    for mirror in order {
        let id = mirror.id();
        let Some(position) = routes.iter().position(|route| route.mirror == id) else {
            return Err(unsupported_error(format!("当前语言不提供 {} 下载来源", id)));
        };
        ordered.push(routes.remove(position));
    }
    Ok(ordered)
}

fn trusted_community_url(raw: &str) -> bool {
    let Ok(url) = reqwest::Url::parse(raw) else {
        return false;
    };
    if url.scheme() != "https"
        || url.port_or_known_default() != Some(443)
        || !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some()
    {
        return false;
    }
    let Some(host) = url.host_str() else {
        return false;
    };
    if COMMUNITY_HOSTS.contains(&host) {
        return url.query().is_none();
    }
    // Gitee answers raw files with a redirect to a signed URL on this exact
    // host and one of the six known repository paths for global.mo or
    // version.info. The signed query is accepted only there and is never
    // logged; other hosts still reject every query.
    host == GITEE_REDIRECT_HOST && trusted_gitee_redirect_path(url.path())
}

fn trusted_gitee_redirect_path(path: &str) -> bool {
    let Some(rest) = path.strip_prefix("/localized-korabli/") else {
        return false;
    };
    let Some((repository, tail)) = rest.split_once("/raw/main/Localizations/latest/") else {
        return false;
    };
    GITEE_REDIRECT_REPOSITORIES.contains(&repository)
        && matches!(tail, "global.mo" | "version.info")
}

fn community_redirect_policy() -> reqwest::redirect::Policy {
    reqwest::redirect::Policy::custom(|attempt| {
        if attempt.previous().len() >= MAX_REDIRECTS {
            attempt.error(io::Error::other("too many game text redirects"))
        } else if !trusted_community_url(attempt.url().as_str()) {
            attempt.error(io::Error::other("game text redirect left the fixed hosts"))
        } else {
            attempt.follow()
        }
    })
}

/// One mocked or real response for the community transport.
#[derive(Debug, Clone)]
pub struct FixtureResponse {
    pub status: u16,
    pub body: Vec<u8>,
    pub etag: Option<String>,
}

impl FixtureResponse {
    /// Successful body without an ETag.
    pub fn ok(body: impl Into<Vec<u8>>) -> Self {
        Self {
            status: 200,
            body: body.into(),
            etag: None,
        }
    }

    /// Successful body with an ETag.
    pub fn with_etag(mut self, etag: impl Into<String>) -> Self {
        self.etag = Some(etag.into());
        self
    }

    /// Error status.
    pub fn status(status: u16) -> Self {
        Self {
            status,
            body: Vec::new(),
            etag: None,
        }
    }
}

#[derive(Debug, Clone)]
struct Fetched {
    bytes: Vec<u8>,
    etag: Option<String>,
    not_modified: bool,
}

/// Source of community bytes. Production uses the fixed HTTPS hosts; tests
/// and the diagnostic example can use the exact validation and route selection
/// with in-memory fixtures.
pub enum CommunityTransport {
    Http(reqwest::Client),
    Fixtures(HashMap<String, FixtureResponse>),
}

impl CommunityTransport {
    /// Creates the production community client with bounded timeouts and a
    /// redirect policy restricted to the fixed hosts.
    pub fn http() -> Result<Self, GameTextError> {
        let client = reqwest::Client::builder()
            .timeout(HTTP_TIMEOUT)
            .connect_timeout(CONNECT_TIMEOUT)
            .redirect(community_redirect_policy())
            .user_agent(concat!(
                "TomatoRadar/",
                env!("CARGO_PKG_VERSION"),
                " (game text downloader)"
            ))
            .build()
            .map_err(|error| network_error(error.to_string()))?;
        Ok(Self::Http(client))
    }

    /// Creates an in-memory transport keyed by full URL.
    pub fn fixtures<I>(entries: I) -> Self
    where
        I: IntoIterator<Item = (String, FixtureResponse)>,
    {
        Self::Fixtures(entries.into_iter().collect())
    }

    async fn get(
        &self,
        url: &str,
        limit: usize,
        if_none_match: Option<&str>,
    ) -> Result<Fetched, GameTextError> {
        self.get_observed(url, limit, if_none_match, None).await
    }

    async fn get_observed(
        &self,
        url: &str,
        limit: usize,
        if_none_match: Option<&str>,
        progress: Option<(&ProgressSink, &ProgressScope)>,
    ) -> Result<Fetched, GameTextError> {
        if !trusted_community_url(url) {
            return Err(untrusted_error("社区游戏文本地址不在固定主机内"));
        }
        match self {
            Self::Fixtures(entries) => {
                let response = entries
                    .get(url)
                    .ok_or_else(|| network_error("离线样本缺少所需地址"))?;
                if response.status == 304
                    || (if_none_match.is_some()
                        && response.etag.as_deref() == if_none_match
                        && response.status == 200)
                {
                    return Ok(Fetched {
                        bytes: Vec::new(),
                        etag: response.etag.clone(),
                        not_modified: true,
                    });
                }
                if !(200..300).contains(&response.status) {
                    return Err(http_error(response.status));
                }
                if response.body.len() > limit {
                    return Err(too_large_error("下载内容超过允许大小"));
                }
                if let Some((sink, scope)) = progress {
                    let now = Instant::now();
                    let mut tracker =
                        ProgressTracker::new(scope, sink, Some(response.body.len() as u64), now);
                    tracker.advance(now, response.body.len() as u64);
                    tracker.complete(now);
                }
                Ok(Fetched {
                    bytes: response.body.clone(),
                    etag: response.etag.clone(),
                    not_modified: false,
                })
            }
            Self::Http(client) => {
                let mut request = client.get(url);
                if let Some(tag) = if_none_match {
                    request = request.header(reqwest::header::IF_NONE_MATCH, tag);
                }
                let mut response = request.send().await.map_err(reqwest_network_error)?;
                let status = response.status();
                let etag = response
                    .headers()
                    .get(reqwest::header::ETAG)
                    .and_then(|value| value.to_str().ok())
                    .map(str::to_owned);
                if status.as_u16() == 304 {
                    return Ok(Fetched {
                        bytes: Vec::new(),
                        etag,
                        not_modified: true,
                    });
                }
                if !status.is_success() {
                    return Err(http_error(status.as_u16()));
                }
                if let Some(length) = response.content_length() {
                    if length > limit as u64 {
                        return Err(too_large_error("下载内容超过允许大小"));
                    }
                }
                let total = response.content_length();
                let mut tracker = progress
                    .map(|(sink, scope)| ProgressTracker::new(scope, sink, total, Instant::now()));
                let mut bytes = Vec::new();
                while let Some(chunk) = response.chunk().await.map_err(reqwest_network_error)? {
                    if bytes.len().saturating_add(chunk.len()) > limit {
                        return Err(too_large_error("下载内容超过允许大小"));
                    }
                    bytes.extend_from_slice(&chunk);
                    if let Some(tracker) = tracker.as_mut() {
                        tracker.advance(Instant::now(), chunk.len() as u64);
                    }
                }
                if let Some(tracker) = tracker.as_mut() {
                    tracker.complete(Instant::now());
                }
                Ok(Fetched {
                    bytes,
                    etag,
                    not_modified: false,
                })
            }
        }
    }
}

fn reqwest_network_error(error: reqwest::Error) -> GameTextError {
    if error.is_timeout() {
        network_error("连接超时")
    } else {
        // Never carry a URL (and especially a signed Gitee redirect query)
        // into a diagnostic or log line.
        network_error(error.without_url().to_string())
    }
}

fn normalize_version(bytes: &[u8]) -> Result<String, GameTextError> {
    let text = std::str::from_utf8(bytes).map_err(|_| invalid_error("版本信息不是 UTF-8"))?;
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut lines: Vec<&str> = Vec::new();
    let mut total_chars = 0usize;
    for raw_line in text.split('\n') {
        let line = raw_line.strip_suffix('\r').unwrap_or(raw_line).trim();
        if line.is_empty() {
            continue;
        }
        if line.chars().any(char::is_control) {
            return Err(invalid_error("版本信息包含控制字符"));
        }
        let length = line.chars().count();
        total_chars = total_chars.saturating_add(length);
        if length > MAX_VERSION_CHARS || total_chars > MAX_VERSION_CHARS || lines.len() >= 2 {
            return Err(invalid_error("版本信息行数或长度无效"));
        }
        lines.push(line);
    }
    if lines.is_empty() {
        return Err(invalid_error("版本信息无效"));
    }
    Ok(lines.join("\n"))
}

fn strip_etag(etag: &str) -> Option<String> {
    let trimmed = etag
        .trim()
        .trim_start_matches("W/")
        .trim()
        .trim_matches('"');
    if trimmed.is_empty()
        || trimmed.chars().count() > MAX_VERSION_CHARS
        || trimmed.chars().any(char::is_control)
    {
        None
    } else {
        Some(trimmed.to_owned())
    }
}

/// A complete validated game text fetched from one source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FetchedText {
    pub bytes: Vec<u8>,
    pub version: String,
    pub source: String,
    pub etag: Option<String>,
    pub part: Option<String>,
    pub archive: Option<String>,
}

/// Outcome of contacting one source. `Unchanged` uses the manifest/version or
/// ETag/no-change path and does not replace the installed file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FetchedGameText {
    Unchanged {
        version: String,
        source: String,
        size: u64,
    },
    Updated(FetchedText),
}

fn official_source(
    client: Client,
    language: GameLanguage,
) -> Result<(&'static str, Backend, &'static str), GameTextError> {
    match (client, language) {
        (Client::Wargaming, _) => Ok(("wgc", Backend::Wgc, "WOWS.WW.PRODUCTION")),
        (Client::Lesta, GameLanguage::Ru) => Ok(("lgc", Backend::Lgc, "MK.RU.PRODUCTION")),
        (Client::Lesta, _) => Err(unsupported_error("Мир кораблей 的非俄语文本来自社区来源")),
    }
}

fn official_locale_code(
    client: Client,
    language: GameLanguage,
) -> Result<&'static str, GameTextError> {
    match (client, language) {
        (Client::Wargaming, GameLanguage::ZhCn) => Ok("zh_sg"),
        (Client::Wargaming, GameLanguage::ZhTw) => Ok("zh_tw"),
        (Client::Wargaming, GameLanguage::En) => Ok("en"),
        (Client::Wargaming, GameLanguage::Ru) => Ok("ru"),
        (Client::Wargaming, GameLanguage::De) => Ok("de"),
        (Client::Wargaming, GameLanguage::Ja) => Ok("ja"),
        (Client::Wargaming, GameLanguage::Es) => Ok("es"),
        (Client::Lesta, GameLanguage::Ru) => Ok("ru"),
        _ => Err(unsupported_error("官方来源不提供该语言")),
    }
}

fn trusted_official_api_base(backend: Backend, api_base: &str) -> bool {
    let Ok(url) = reqwest::Url::parse(api_base) else {
        return false;
    };
    if url.scheme() != "https"
        || url.port_or_known_default() != Some(443)
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return false;
    }
    let Some(host) = url.host_str() else {
        return false;
    };
    match backend {
        Backend::Wgc => host == "wargaming.net" || host.ends_with(".wargaming.net"),
        Backend::Lgc => {
            host == "lesta.ru" || host.ends_with(".lesta.ru") || host.ends_with(".lesta.net")
        }
        Backend::Cn360 => false,
    }
}

fn trusted_official_download_url(backend: Backend, raw: &str) -> bool {
    let Ok(url) = reqwest::Url::parse(raw.trim()) else {
        return false;
    };
    if url.scheme() != "https"
        || url.port_or_known_default() != Some(443)
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return false;
    }
    let Some(host) = url.host_str() else {
        return false;
    };
    match backend {
        Backend::Wgc => {
            host == "wargaming.net"
                || host.ends_with(".wargaming.net")
                || host == "wargaming.com"
                || host.ends_with(".wargaming.com")
        }
        Backend::Lgc => {
            host == "lesta.ru"
                || host.ends_with(".lesta.ru")
                || host.ends_with(".lesta.net")
                || host.ends_with(".lesta.com")
        }
        Backend::Cn360 => false,
    }
}

fn locale_parts(manifest: &Manifest) -> Vec<&PatchPart> {
    let mut parts: Vec<&PatchPart> = manifest
        .patches
        .values()
        .filter(|part| part.files.iter().any(|file| file.download_url.is_some()))
        .collect();
    parts.sort_by_key(|part| {
        let lower = part.part.to_ascii_lowercase();
        let named = lower.contains("locale") || lower.contains("lang") || lower.contains("text");
        let size: u64 = part.files.iter().map(|file| file.size).sum();
        (if named { 0 } else { 1 }, size, lower)
    });
    parts
}

fn part_version(manifest: &Manifest, part: &PatchPart, file: &FileEntry) -> String {
    let part_version = part.version_to.trim();
    if !part_version.is_empty() {
        return part_version.to_owned();
    }
    if let Some(version) = manifest.latest_version.as_deref().map(str::trim) {
        if !version.is_empty() {
            return version.to_owned();
        }
    }
    file.basename.trim().to_owned()
}

fn build_number(filename: &str) -> u64 {
    let normalized = filename.replace('\\', "/");
    let segments: Vec<&str> = normalized.split('/').collect();
    let mut best = 0u64;
    for pair in segments.windows(2) {
        if pair[0].eq_ignore_ascii_case("bin")
            && !pair[1].is_empty()
            && pair[1].bytes().all(|byte| byte.is_ascii_digit())
        {
            if let Ok(number) = pair[1].parse::<u64>() {
                best = best.max(number);
            }
        }
    }
    best
}

/// Selects the exact `res/texts/<code>/LC_MESSAGES/global.mo` entry inside a
/// locale archive. When old and new build folders are both present, the
/// highest numeric build wins.
pub fn select_global_entry<'a>(
    entries: &'a [ArchiveEntry],
    language_code: &str,
) -> Option<&'a ArchiveEntry> {
    let suffix = format!(
        "res/texts/{}/lc_messages/global.mo",
        language_code.to_ascii_lowercase()
    );
    entries
        .iter()
        .filter(|entry| {
            if entry.compressed_size == 0 {
                return false;
            }
            let normalized = entry.filename.replace('\\', "/").to_ascii_lowercase();
            if !normalized.ends_with(&suffix) {
                return false;
            }
            let start = normalized.len().saturating_sub(suffix.len());
            start == 0 || normalized.as_bytes().get(start - 1) == Some(&b'/')
        })
        .max_by_key(|entry| (build_number(&entry.filename), entry.filename.clone()))
}

/// One resolved official update endpoint.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OfficialEndpoint {
    pub api_base: String,
    pub app_id: String,
}

/// Extraction result for one locale code inside a shared archive.
pub type OfficialArchiveResult = Result<Option<(Vec<u8>, String)>, GameTextError>;

/// One event from a live official archive session.
#[derive(Debug, Clone)]
pub enum OfficialArchiveEvent {
    /// The archive was opened and its index parsed once.
    Opened,
    /// Extraction of one requested locale is starting.
    Started { language_code: String },
    /// Extraction of one requested locale finished or failed on its own.
    Finished {
        language_code: String,
        result: OfficialArchiveResult,
    },
    /// Opening or indexing the archive failed before any locale was extracted.
    Failed(GameTextError),
}

/// One control message sent by the caller to a live archive session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OfficialArchiveControl {
    /// Ask the worker to extract the next requested locale.
    Continue,
}

/// A live worker that owns one `RemoteFile` and one parsed archive index.
///
/// The worker extracts at most one locale at a time and waits for the next
/// `Continue` before touching the archive again. Dropping the session closes
/// both channels, so a slow blocking read can never continue through the
/// remaining language queue after the caller gave up on it.
pub struct OfficialArchiveSession {
    events: tokio::sync::mpsc::UnboundedReceiver<OfficialArchiveEvent>,
    control: tokio::sync::mpsc::UnboundedSender<OfficialArchiveControl>,
}

impl OfficialArchiveSession {
    /// Wraps the worker side of a freshly created session.
    pub fn new(
        events: tokio::sync::mpsc::UnboundedReceiver<OfficialArchiveEvent>,
        control: tokio::sync::mpsc::UnboundedSender<OfficialArchiveControl>,
    ) -> Self {
        Self { events, control }
    }

    /// Requests the next locale from the worker.
    pub fn continue_next(&self) -> bool {
        self.control.send(OfficialArchiveControl::Continue).is_ok()
    }

    /// Waits for the next worker event. `None` means the worker ended.
    pub async fn next_event(&mut self) -> Option<OfficialArchiveEvent> {
        self.events.recv().await
    }
}

type OfficialFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Network boundary for official WGC/LGC checks.
///
/// Production uses the public `gc-download` APIs. Tests and diagnostics can
/// substitute deterministic responses while keeping the same endpoint,
/// validation, retry and shared-archive logic.
pub trait OfficialTransport: Send + Sync {
    fn resolve_game<'a>(
        &'a self,
        backend: Backend,
        app_id: &'a str,
    ) -> OfficialFuture<'a, Result<OfficialEndpoint, GameTextError>>;
    fn manifest<'a>(
        &'a self,
        backend: Backend,
        api_base: &'a str,
        app_id: &'a str,
    ) -> OfficialFuture<'a, Result<Manifest, GameTextError>>;
    fn extract_archive<'a>(
        &'a self,
        url: &'a str,
        language_codes: &'a [String],
    ) -> OfficialFuture<'a, Result<OfficialArchiveSession, GameTextError>>;

    /// Timeout for opening an archive and parsing its index once.
    fn archive_open_timeout(&self) -> Duration {
        ARCHIVE_OPEN_TIMEOUT
    }

    /// Timeout for one locale extraction (including waiting for it to start).
    fn archive_member_timeout(&self) -> Duration {
        ARCHIVE_MEMBER_TIMEOUT
    }

    /// Delay between bounded retries.
    fn retry_delay(&self) -> Duration {
        OFFICIAL_RETRY_DELAY
    }
}

/// Production official transport backed by `gc-download`.
#[derive(Debug, Clone, Copy, Default)]
pub struct GcDownloadTransport;

impl OfficialTransport for GcDownloadTransport {
    fn resolve_game<'a>(
        &'a self,
        backend: Backend,
        app_id: &'a str,
    ) -> OfficialFuture<'a, Result<OfficialEndpoint, GameTextError>> {
        Box::pin(async move {
            match resolve_game(backend, app_id, None).await {
                Ok(game) => Ok(OfficialEndpoint {
                    api_base: game.api_base,
                    app_id: game.app_id,
                }),
                Err(error) => Err(network_error(format!("无法读取游戏目录：{error}"))),
            }
        })
    }

    fn manifest<'a>(
        &'a self,
        backend: Backend,
        api_base: &'a str,
        app_id: &'a str,
    ) -> OfficialFuture<'a, Result<Manifest, GameTextError>> {
        Box::pin(async move {
            match get_manifest(backend, api_base, app_id).await {
                Ok(manifest) => Ok(manifest),
                Err(error) => Err(network_error(format!("无法读取版本清单：{error}"))),
            }
        })
    }

    fn extract_archive<'a>(
        &'a self,
        url: &'a str,
        language_codes: &'a [String],
    ) -> OfficialFuture<'a, Result<OfficialArchiveSession, GameTextError>> {
        let url = url.to_owned();
        let language_codes = language_codes.to_vec();
        Box::pin(async move {
            let (event_tx, event_rx) = tokio::sync::mpsc::unbounded_channel();
            let (control_tx, control_rx) = tokio::sync::mpsc::unbounded_channel();
            tokio::task::spawn_blocking(move || {
                run_archive_worker(url, language_codes, event_tx, control_rx);
            });
            Ok(OfficialArchiveSession::new(event_rx, control_tx))
        })
    }
}

fn run_archive_worker(
    url: String,
    language_codes: Vec<String>,
    events: tokio::sync::mpsc::UnboundedSender<OfficialArchiveEvent>,
    mut control: tokio::sync::mpsc::UnboundedReceiver<OfficialArchiveControl>,
) {
    let mut remote = match RemoteFile::new(&url) {
        Ok(remote) => remote,
        Err(error) => {
            let _ = events.send(OfficialArchiveEvent::Failed(network_error(format!(
                "无法打开游戏补丁：{error}"
            ))));
            return;
        }
    };
    let entries = match parse_archive_index(&mut remote) {
        Ok(entries) => entries,
        Err(error) => {
            let _ = events.send(OfficialArchiveEvent::Failed(network_error(format!(
                "无法读取补丁索引：{error}"
            ))));
            return;
        }
    };
    if events.send(OfficialArchiveEvent::Opened).is_err() {
        return;
    }
    for code in language_codes {
        match control.blocking_recv() {
            Some(OfficialArchiveControl::Continue) => {}
            None => return,
        }
        if events
            .send(OfficialArchiveEvent::Started {
                language_code: code.clone(),
            })
            .is_err()
        {
            return;
        }
        let result = match select_global_entry(&entries, &code) {
            None => Ok(None),
            Some(entry) => {
                if entry.uncompressed_size > MAX_MANAGED_MO_BYTES as u64 {
                    Err(too_large_error("补丁中的游戏文本超过 32 MiB"))
                } else if entry.compressed_size > MAX_COMPRESSED_MO_BYTES {
                    Err(too_large_error("补丁中的压缩条目超过 64 MiB"))
                } else {
                    match extract_entry(&mut remote, &entry.filename) {
                        Ok(bytes) if bytes.len() as u64 == entry.uncompressed_size => {
                            Ok(Some((bytes, entry.filename.clone())))
                        }
                        Ok(_) => Err(invalid_error("解压大小与补丁索引不一致")),
                        Err(error) => Err(network_error(format!("无法解压游戏文本：{error}"))),
                    }
                }
            }
        };
        if events
            .send(OfficialArchiveEvent::Finished {
                language_code: code,
                result,
            })
            .is_err()
        {
            return;
        }
    }
}

fn game_text_error_code(code: &str) -> GameTextErrorCode {
    match code {
        "game-text-network" => GameTextErrorCode::Network,
        "game-text-http" => GameTextErrorCode::Http,
        "game-text-too-large" => GameTextErrorCode::TooLarge,
        "game-text-invalid" => GameTextErrorCode::InvalidMo,
        "game-text-language" => GameTextErrorCode::WrongLanguage,
        "game-text-unsupported" => GameTextErrorCode::Unsupported,
        "game-text-untrusted" => GameTextErrorCode::Untrusted,
        "game-text-storage" => GameTextErrorCode::Storage,
        "game-text-read" => GameTextErrorCode::Read,
        "game-text-picker" => GameTextErrorCode::Picker,
        "game-text-not-found" => GameTextErrorCode::NotFound,
        _ => GameTextErrorCode::Network,
    }
}

fn error_with_detail(error: &GameTextError, detail: impl Into<String>) -> GameTextError {
    GameTextError::new(game_text_error_code(error.code()), detail)
}

fn staged_error(stage: &str, error: GameTextError) -> GameTextError {
    let detail = format!("{stage}：{}", error.detail());
    error_with_detail(&error, detail)
}

fn combine_fallback_errors(first: &GameTextError, second: GameTextError) -> GameTextError {
    let detail = format!("{first}；{second}");
    error_with_detail(&second, detail)
}

fn is_transient_official_error(error: &GameTextError) -> bool {
    matches!(error.code(), "game-text-network" | "game-text-http")
}

async fn retry_pause(deadline: Instant, delay: Duration) {
    let remaining = deadline.saturating_duration_since(Instant::now());
    if !remaining.is_zero() {
        tokio::time::sleep(delay.min(remaining)).await;
    }
}

async fn resolve_official_endpoint(
    transport: &dyn OfficialTransport,
    backend: Backend,
    app_id: &str,
    stage: &str,
    deadline: Instant,
) -> Result<OfficialEndpoint, GameTextError> {
    let mut last_error: Option<GameTextError> = None;
    for attempt in 0..OFFICIAL_ATTEMPTS {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            last_error = Some(network_error("读取游戏目录超时"));
            break;
        }
        let budget = API_TIMEOUT.min(remaining);
        let result =
            match tokio::time::timeout(budget, transport.resolve_game(backend, app_id)).await {
                Ok(result) => result,
                Err(_) => Err(network_error("读取游戏目录超时")),
            };
        match result {
            Ok(endpoint) => return Ok(endpoint),
            Err(error) => {
                let retry = is_transient_official_error(&error)
                    && attempt + 1 < OFFICIAL_ATTEMPTS
                    && Instant::now() < deadline;
                last_error = Some(error);
                if !retry {
                    break;
                }
                retry_pause(deadline, transport.retry_delay()).await;
            }
        }
    }
    Err(staged_error(
        stage,
        last_error.unwrap_or_else(|| network_error("读取游戏目录失败")),
    ))
}

async fn fetch_official_manifest(
    transport: &dyn OfficialTransport,
    backend: Backend,
    api_base: &str,
    app_id: &str,
    stage: &str,
    deadline: Instant,
) -> Result<Manifest, GameTextError> {
    let mut last_error: Option<GameTextError> = None;
    for attempt in 0..OFFICIAL_ATTEMPTS {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            last_error = Some(network_error("读取版本清单超时"));
            break;
        }
        let budget = API_TIMEOUT.min(remaining);
        let result =
            match tokio::time::timeout(budget, transport.manifest(backend, api_base, app_id)).await
            {
                Ok(result) => result,
                Err(_) => Err(network_error("读取版本清单超时")),
            };
        match result {
            Ok(manifest) => return Ok(manifest),
            Err(error) => {
                let retry = is_transient_official_error(&error)
                    && attempt + 1 < OFFICIAL_ATTEMPTS
                    && Instant::now() < deadline;
                last_error = Some(error);
                if !retry {
                    break;
                }
                retry_pause(deadline, transport.retry_delay()).await;
            }
        }
    }
    Err(staged_error(
        stage,
        last_error.unwrap_or_else(|| network_error("读取版本清单失败")),
    ))
}

async fn resolve_official_manifest(
    client: Client,
    backend: Backend,
    app_id: &str,
    transport: &dyn OfficialTransport,
    deadline: Instant,
) -> Result<Manifest, GameTextError> {
    if client == Client::Lesta {
        if !trusted_official_api_base(backend, FIXED_LGC_API_BASE) {
            return Err(untrusted_error("固定官方更新地址不在受信任的域名内"));
        }
        let fixed = fetch_official_manifest(
            transport,
            backend,
            FIXED_LGC_API_BASE,
            app_id,
            "固定官方地址",
            deadline,
        )
        .await;
        match fixed {
            Ok(manifest) => Ok(manifest),
            Err(fixed_error) => {
                let endpoint = match resolve_official_endpoint(
                    transport,
                    backend,
                    app_id,
                    "动态官方地址",
                    deadline,
                )
                .await
                {
                    Ok(endpoint) => endpoint,
                    Err(dynamic_error) => {
                        return Err(combine_fallback_errors(&fixed_error, dynamic_error));
                    }
                };
                if !trusted_official_api_base(backend, &endpoint.api_base) {
                    let dynamic_error = untrusted_error("动态官方地址不在受信任的域名内");
                    return Err(combine_fallback_errors(&fixed_error, dynamic_error));
                }
                match fetch_official_manifest(
                    transport,
                    backend,
                    &endpoint.api_base,
                    &endpoint.app_id,
                    "动态官方地址",
                    deadline,
                )
                .await
                {
                    Ok(manifest) => Ok(manifest),
                    Err(dynamic_error) => Err(combine_fallback_errors(&fixed_error, dynamic_error)),
                }
            }
        }
    } else {
        let endpoint =
            resolve_official_endpoint(transport, backend, app_id, "官方地址", deadline).await?;
        if !trusted_official_api_base(backend, &endpoint.api_base) {
            return Err(untrusted_error("官方更新地址不在受信任的域名内"));
        }
        fetch_official_manifest(
            transport,
            backend,
            &endpoint.api_base,
            &endpoint.app_id,
            "官方地址",
            deadline,
        )
        .await
    }
}

fn official_error_priority(error: &GameTextError) -> u8 {
    match error.code() {
        "game-text-language" => 5,
        "game-text-invalid" => 4,
        "game-text-too-large" => 3,
        "game-text-untrusted" => 2,
        _ => 1,
    }
}

fn record_official_error(slot: &mut Option<GameTextError>, error: GameTextError) {
    match slot {
        Some(existing) if official_error_priority(existing) > official_error_priority(&error) => {}
        _ => *slot = Some(error),
    }
}

fn finish_official_error(
    initial_error: Option<GameTextError>,
    attempted: bool,
    last_error: Option<GameTextError>,
) -> GameTextError {
    let mut merged = initial_error;
    if let Some(error) = last_error {
        record_official_error(&mut merged, error);
    }
    match merged {
        Some(error) => error,
        None if !attempted => {
            GameTextError::new(GameTextErrorCode::NotFound, "官方清单没有该语言的补丁")
        }
        None => GameTextError::new(GameTextErrorCode::NotFound, "官方补丁中缺少所需游戏文本"),
    }
}

#[derive(Debug, Clone)]
struct OfficialCandidate {
    part: String,
    archive: String,
    version: String,
    url: String,
}

#[derive(Debug)]
struct PreparedOfficialLanguage {
    language: GameLanguage,
    source: &'static str,
    code: &'static str,
    candidates: Vec<OfficialCandidate>,
    initial_error: Option<GameTextError>,
}

async fn prepare_official_languages(
    client: Client,
    languages: &[GameLanguage],
    transport: &dyn OfficialTransport,
    deadline: Instant,
) -> Result<Vec<PreparedOfficialLanguage>, GameTextError> {
    let mut prepared = Vec::with_capacity(languages.len());
    let Some(first) = languages.first() else {
        return Ok(prepared);
    };
    let (_, backend, app_id) = official_source(client, *first)?;
    let manifest = resolve_official_manifest(client, backend, app_id, transport, deadline).await?;
    for language in languages {
        let (source, _, _) = official_source(client, *language)?;
        let code = official_locale_code(client, *language)?;
        let mut candidates = Vec::new();
        let mut initial_error: Option<GameTextError> = None;
        for part in locale_parts(&manifest) {
            for file in &part.files {
                let Some(raw_url) = file.download_url.as_deref() else {
                    continue;
                };
                if file.size > MAX_LOCALE_ARCHIVE_BYTES {
                    continue;
                }
                if !trusted_official_download_url(backend, raw_url) {
                    record_official_error(
                        &mut initial_error,
                        untrusted_error("官方补丁下载地址不在受信任的域名内"),
                    );
                    continue;
                }
                candidates.push(OfficialCandidate {
                    part: part.part.clone(),
                    archive: file.basename.clone(),
                    version: part_version(&manifest, part, file),
                    url: raw_url.to_owned(),
                });
            }
        }
        prepared.push(PreparedOfficialLanguage {
            language: *language,
            source,
            code,
            candidates,
            initial_error,
        });
    }
    Ok(prepared)
}

fn official_archive_budget(language_count: usize) -> Duration {
    ARCHIVE_OPEN_TIMEOUT
        .saturating_add(ARCHIVE_MEMBER_TIMEOUT.saturating_mul(language_count as u32))
}

fn start_official_progress(
    states: &mut [OfficialState],
    index: usize,
    client: Client,
    progress: Option<&ProgressSink>,
) {
    let Some(sink) = progress else {
        return;
    };
    if states[index].tracker.is_none() {
        let scope = ProgressScope::game_text(client, states[index].prepared.language);
        states[index].tracker = Some(ProgressTracker::new(&scope, sink, None, Instant::now()));
    }
}

fn fail_official_progress(states: &mut [OfficialState], index: usize) {
    if let Some(mut tracker) = states[index].tracker.take() {
        tracker.fail(Instant::now());
    }
}

fn complete_official_progress(states: &mut [OfficialState], index: usize) {
    if let Some(mut tracker) = states[index].tracker.take() {
        tracker.complete(Instant::now());
    }
}

fn official_member_can_retry(states: &[OfficialState], index: usize, deadline: Instant) -> bool {
    states[index].candidate_attempts + 1 < OFFICIAL_ATTEMPTS && Instant::now() < deadline
}

fn handle_official_group_failure(
    states: &mut [OfficialState],
    unresolved: &mut Vec<usize>,
    error: GameTextError,
    deadline: Instant,
    retry_scheduled: &mut bool,
) {
    let transient = is_transient_official_error(&error);
    let error = staged_error("官方补丁", error);
    let mut next = Vec::new();
    for &index in unresolved.iter() {
        fail_official_progress(states, index);
        if transient && official_member_can_retry(states, index, deadline) {
            states[index].candidate_attempts += 1;
            *retry_scheduled = true;
            next.push(index);
        } else {
            record_official_error(&mut states[index].last_error, error.clone());
            advance_official_candidate(&mut states[index]);
        }
    }
    *unresolved = next;
}

async fn process_official_archive_group(
    transport: &dyn OfficialTransport,
    url: &str,
    members: &[usize],
    states: &mut [OfficialState],
    progress: Option<&ProgressSink>,
    client: Client,
    deadline: Instant,
) {
    let open_timeout = transport.archive_open_timeout();
    let member_timeout = transport.archive_member_timeout();
    let retry_delay = transport.retry_delay();
    let mut unresolved: Vec<usize> = members.to_vec();
    let mut retry_scheduled = false;

    while !unresolved.is_empty() {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            for &index in &unresolved {
                fail_official_progress(states, index);
                record_official_error(
                    &mut states[index].last_error,
                    staged_error("官方补丁", network_error("读取游戏文本补丁超时")),
                );
                advance_official_candidate(&mut states[index]);
            }
            break;
        }
        let codes: Vec<String> = unresolved
            .iter()
            .map(|&index| states[index].prepared.code.to_owned())
            .collect();
        let session = match tokio::time::timeout(
            open_timeout.min(remaining),
            transport.extract_archive(url, &codes),
        )
        .await
        {
            Ok(Ok(session)) => session,
            Ok(Err(error)) => {
                handle_official_group_failure(
                    states,
                    &mut unresolved,
                    error,
                    deadline,
                    &mut retry_scheduled,
                );
                if !unresolved.is_empty() && retry_scheduled {
                    retry_pause(deadline, retry_delay).await;
                    retry_scheduled = false;
                }
                continue;
            }
            Err(_) => {
                handle_official_group_failure(
                    states,
                    &mut unresolved,
                    network_error("读取游戏文本补丁索引超时"),
                    deadline,
                    &mut retry_scheduled,
                );
                if !unresolved.is_empty() && retry_scheduled {
                    retry_pause(deadline, retry_delay).await;
                    retry_scheduled = false;
                }
                continue;
            }
        };
        let mut session = session;
        let open_budget = open_timeout.min(deadline.saturating_duration_since(Instant::now()));
        if open_budget.is_zero() {
            drop(session);
            for &index in &unresolved {
                fail_official_progress(states, index);
                record_official_error(
                    &mut states[index].last_error,
                    staged_error("官方补丁", network_error("读取游戏文本补丁超时")),
                );
                advance_official_candidate(&mut states[index]);
            }
            break;
        }
        match tokio::time::timeout(open_budget, session.next_event()).await {
            Ok(Some(OfficialArchiveEvent::Opened)) => {}
            Ok(Some(OfficialArchiveEvent::Failed(error))) => {
                drop(session);
                handle_official_group_failure(
                    states,
                    &mut unresolved,
                    error,
                    deadline,
                    &mut retry_scheduled,
                );
                if !unresolved.is_empty() && retry_scheduled {
                    retry_pause(deadline, retry_delay).await;
                    retry_scheduled = false;
                }
                continue;
            }
            Ok(Some(_)) => {
                drop(session);
                handle_official_group_failure(
                    states,
                    &mut unresolved,
                    network_error("补丁读取会话事件无效"),
                    deadline,
                    &mut retry_scheduled,
                );
                if !unresolved.is_empty() && retry_scheduled {
                    retry_pause(deadline, retry_delay).await;
                    retry_scheduled = false;
                }
                continue;
            }
            Ok(None) => {
                drop(session);
                handle_official_group_failure(
                    states,
                    &mut unresolved,
                    network_error("补丁读取会话提前结束"),
                    deadline,
                    &mut retry_scheduled,
                );
                if !unresolved.is_empty() && retry_scheduled {
                    retry_pause(deadline, retry_delay).await;
                    retry_scheduled = false;
                }
                continue;
            }
            Err(_) => {
                drop(session);
                handle_official_group_failure(
                    states,
                    &mut unresolved,
                    network_error("读取游戏文本补丁索引超时"),
                    deadline,
                    &mut retry_scheduled,
                );
                if !unresolved.is_empty() && retry_scheduled {
                    retry_pause(deadline, retry_delay).await;
                    retry_scheduled = false;
                }
                continue;
            }
        }

        let mut abort_after_retry = false;
        while !unresolved.is_empty() {
            let index = unresolved[0];
            let code = states[index].prepared.code.to_owned();
            if !session.continue_next() {
                drop(session);
                handle_official_group_failure(
                    states,
                    &mut unresolved,
                    network_error("补丁读取会话提前结束"),
                    deadline,
                    &mut retry_scheduled,
                );
                abort_after_retry = true;
                break;
            }
            let member_budget =
                member_timeout.min(deadline.saturating_duration_since(Instant::now()));
            if member_budget.is_zero() {
                drop(session);
                fail_official_progress(states, index);
                if official_member_can_retry(states, index, deadline) {
                    states[index].candidate_attempts += 1;
                    retry_scheduled = true;
                } else {
                    record_official_error(
                        &mut states[index].last_error,
                        staged_error("官方补丁", network_error("读取游戏文本补丁超时")),
                    );
                    advance_official_candidate(&mut states[index]);
                    unresolved.remove(0);
                }
                abort_after_retry = true;
                break;
            }
            let member_deadline = tokio::time::Instant::now() + member_budget;
            let started = match tokio::time::timeout_at(member_deadline, session.next_event()).await
            {
                Ok(Some(OfficialArchiveEvent::Started { language_code }))
                    if language_code == code =>
                {
                    true
                }
                Ok(Some(OfficialArchiveEvent::Failed(error))) => {
                    drop(session);
                    handle_official_group_failure(
                        states,
                        &mut unresolved,
                        error,
                        deadline,
                        &mut retry_scheduled,
                    );
                    abort_after_retry = true;
                    break;
                }
                Ok(Some(OfficialArchiveEvent::Finished {
                    language_code,
                    result: _,
                })) if language_code == code => {
                    drop(session);
                    handle_official_group_failure(
                        states,
                        &mut unresolved,
                        network_error("补丁读取会话事件无效"),
                        deadline,
                        &mut retry_scheduled,
                    );
                    abort_after_retry = true;
                    break;
                }
                Ok(Some(_)) => {
                    drop(session);
                    handle_official_group_failure(
                        states,
                        &mut unresolved,
                        network_error("补丁读取会话事件无效"),
                        deadline,
                        &mut retry_scheduled,
                    );
                    abort_after_retry = true;
                    break;
                }
                Ok(None) => {
                    drop(session);
                    handle_official_group_failure(
                        states,
                        &mut unresolved,
                        network_error("补丁读取会话提前结束"),
                        deadline,
                        &mut retry_scheduled,
                    );
                    abort_after_retry = true;
                    break;
                }
                Err(_) => {
                    drop(session);
                    fail_official_progress(states, index);
                    if official_member_can_retry(states, index, deadline) {
                        states[index].candidate_attempts += 1;
                        retry_scheduled = true;
                    } else {
                        record_official_error(
                            &mut states[index].last_error,
                            staged_error("官方补丁", network_error("读取游戏文本补丁超时")),
                        );
                        advance_official_candidate(&mut states[index]);
                        unresolved.remove(0);
                    }
                    abort_after_retry = true;
                    break;
                }
            };
            if !started {
                continue;
            }
            start_official_progress(states, index, client, progress);
            let finished =
                match tokio::time::timeout_at(member_deadline, session.next_event()).await {
                    Ok(Some(OfficialArchiveEvent::Finished {
                        language_code,
                        result,
                    })) if language_code == code => result,
                    Ok(Some(OfficialArchiveEvent::Failed(error))) => {
                        drop(session);
                        handle_official_group_failure(
                            states,
                            &mut unresolved,
                            error,
                            deadline,
                            &mut retry_scheduled,
                        );
                        abort_after_retry = true;
                        break;
                    }
                    Ok(Some(_)) => {
                        drop(session);
                        handle_official_group_failure(
                            states,
                            &mut unresolved,
                            network_error("补丁读取会话事件无效"),
                            deadline,
                            &mut retry_scheduled,
                        );
                        abort_after_retry = true;
                        break;
                    }
                    Ok(None) => {
                        drop(session);
                        handle_official_group_failure(
                            states,
                            &mut unresolved,
                            network_error("补丁读取会话提前结束"),
                            deadline,
                            &mut retry_scheduled,
                        );
                        abort_after_retry = true;
                        break;
                    }
                    Err(_) => {
                        drop(session);
                        fail_official_progress(states, index);
                        if official_member_can_retry(states, index, deadline) {
                            states[index].candidate_attempts += 1;
                            retry_scheduled = true;
                        } else {
                            record_official_error(
                                &mut states[index].last_error,
                                staged_error("官方补丁", network_error("读取游戏文本补丁超时")),
                            );
                            advance_official_candidate(&mut states[index]);
                            unresolved.remove(0);
                        }
                        abort_after_retry = true;
                        break;
                    }
                };
            match finished {
                Ok(Some((bytes, _filename))) => {
                    match game_text_store::validate_text_bytes(
                        &bytes,
                        states[index].prepared.language,
                    ) {
                        Ok(_) => {
                            let candidate = states[index].prepared.candidates
                                [states[index].candidate_index]
                                .clone();
                            let sha = sha256_hex(&bytes);
                            let version = if candidate.version.trim().is_empty() {
                                format!("sha256:{}", &sha[..16])
                            } else {
                                candidate.version
                            };
                            complete_official_progress(states, index);
                            states[index].outcome =
                                Some(Ok(FetchedGameText::Updated(FetchedText {
                                    bytes,
                                    version,
                                    source: states[index].prepared.source.to_owned(),
                                    etag: None,
                                    part: Some(candidate.part),
                                    archive: Some(candidate.archive),
                                })));
                            unresolved.remove(0);
                        }
                        Err(error) => {
                            fail_official_progress(states, index);
                            record_official_error(
                                &mut states[index].last_error,
                                staged_error("官方补丁", error),
                            );
                            advance_official_candidate(&mut states[index]);
                            unresolved.remove(0);
                        }
                    }
                }
                Ok(None) => {
                    fail_official_progress(states, index);
                    advance_official_candidate(&mut states[index]);
                    unresolved.remove(0);
                }
                Err(error) => {
                    fail_official_progress(states, index);
                    if is_transient_official_error(&error)
                        && official_member_can_retry(states, index, deadline)
                    {
                        states[index].candidate_attempts += 1;
                        retry_scheduled = true;
                        drop(session);
                        abort_after_retry = true;
                        break;
                    } else {
                        record_official_error(
                            &mut states[index].last_error,
                            staged_error("官方补丁", error),
                        );
                        advance_official_candidate(&mut states[index]);
                        unresolved.remove(0);
                    }
                }
            }
        }
        if abort_after_retry && !unresolved.is_empty() && retry_scheduled {
            retry_pause(deadline, retry_delay).await;
            retry_scheduled = false;
        }
    }
}

struct OfficialState {
    prepared: PreparedOfficialLanguage,
    previous: Option<DownloadRecord>,
    candidate_index: usize,
    candidate_attempts: usize,
    attempted: bool,
    last_error: Option<GameTextError>,
    tracker: Option<ProgressTracker>,
    outcome: Option<Result<FetchedGameText, GameTextError>>,
}

fn advance_official_candidate(state: &mut OfficialState) {
    state.candidate_index += 1;
    state.candidate_attempts = 0;
}

/// Fetches several official locales of one client as one bounded batch.
///
/// The game resolution and manifest are shared per client and every archive
/// URL is indexed once for all requested languages. Languages are processed
/// through the same candidate, retry, validation and unchanged rules as one
/// single-language check; no state is kept after this call returns.
pub async fn fetch_official_many(
    client: Client,
    languages: &[GameLanguage],
    previous: &[Option<DownloadRecord>],
    transport: &dyn OfficialTransport,
    progress: Option<&ProgressSink>,
) -> Vec<Result<FetchedGameText, GameTextError>> {
    if languages.is_empty() {
        return Vec::new();
    }
    let manifest_deadline = Instant::now() + OFFICIAL_MANIFEST_BUDGET;
    let prepared =
        match prepare_official_languages(client, languages, transport, manifest_deadline).await {
            Ok(prepared) => prepared,
            Err(error) => return languages.iter().map(|_| Err(error.clone())).collect(),
        };
    let deadline = Instant::now() + official_archive_budget(languages.len());
    let mut states: Vec<OfficialState> = prepared
        .into_iter()
        .enumerate()
        .map(|(index, prepared)| OfficialState {
            prepared,
            previous: previous.get(index).and_then(|record| record.clone()),
            candidate_index: 0,
            candidate_attempts: 0,
            attempted: false,
            last_error: None,
            tracker: None,
            outcome: None,
        })
        .collect();

    loop {
        let mut groups: Vec<(String, Vec<usize>)> = Vec::new();
        for (index, state) in states.iter_mut().enumerate() {
            if state.outcome.is_some() {
                continue;
            }
            let candidate = state
                .prepared
                .candidates
                .get(state.candidate_index)
                .cloned();
            let Some(candidate) = candidate else {
                let error = finish_official_error(
                    state.prepared.initial_error.take(),
                    state.attempted,
                    state.last_error.take(),
                );
                if let Some(mut tracker) = state.tracker.take() {
                    tracker.fail(Instant::now());
                }
                state.outcome = Some(Err(error));
                continue;
            };
            let unchanged_size = state
                .previous
                .as_ref()
                .filter(|record| {
                    record.source == state.prepared.source
                        && record.part.as_deref() == Some(candidate.part.as_str())
                        && record.archive.as_deref() == Some(candidate.archive.as_str())
                        && record.version == candidate.version
                        && !candidate.version.trim().is_empty()
                })
                .map(|record| record.size);
            if let Some(size) = unchanged_size {
                if let Some(mut tracker) = state.tracker.take() {
                    tracker.complete(Instant::now());
                }
                state.outcome = Some(Ok(FetchedGameText::Unchanged {
                    version: candidate.version,
                    source: state.prepared.source.to_owned(),
                    size,
                }));
                continue;
            }
            state.attempted = true;
            if let Some((_, members)) = groups.iter_mut().find(|(url, _)| url == &candidate.url) {
                members.push(index);
            } else {
                groups.push((candidate.url, vec![index]));
            }
        }
        if groups.is_empty() {
            break;
        }
        for (url, members) in groups {
            process_official_archive_group(
                transport,
                &url,
                &members,
                &mut states,
                progress,
                client,
                deadline,
            )
            .await;
        }
    }

    states
        .into_iter()
        .map(|state| {
            state
                .outcome
                .unwrap_or_else(|| Err(network_error("官方下载未完成")))
        })
        .collect()
}

async fn fetch_official_single(
    client: Client,
    language: GameLanguage,
    previous: Option<&DownloadRecord>,
    progress: Option<&ProgressSink>,
) -> Result<FetchedGameText, GameTextError> {
    let previous = [previous.cloned()];
    let transport = GcDownloadTransport;
    let mut results =
        fetch_official_many(client, &[language], &previous, &transport, progress).await;
    results
        .pop()
        .unwrap_or_else(|| Err(network_error("官方下载未完成")))
}

/// Fetches one official locale file from the WGC or LGC update service.
///
/// The manifest version/part/archive identify an unchanged installed copy
/// before any range request is made. Only the matching MO entry is extracted
/// in memory; no archive file is written.
pub async fn fetch_official(
    client: Client,
    language: GameLanguage,
    previous: Option<&DownloadRecord>,
) -> Result<FetchedGameText, GameTextError> {
    fetch_official_single(client, language, previous, None).await
}

/// Fetches one community global.mo using the actual language-specific route.
///
/// Version information avoids a full MO download when the selected mirror
/// reports the installed version. An ETag from the same mirror is sent as a
/// conditional request when a version file is unavailable. Any failure
/// records the error and falls back to the next configured mirror.
pub async fn fetch_community(
    language: GameLanguage,
    mirror: CommunityMirror,
    previous: Option<&DownloadRecord>,
    transport: &CommunityTransport,
) -> Result<FetchedGameText, GameTextError> {
    let routes = ordered_community_routes(language, mirror)?;
    fetch_community_routes(language, routes, previous, transport, None).await
}

async fn fetch_community_ordered(
    language: GameLanguage,
    order: &[Mirror],
    previous: Option<&DownloadRecord>,
    transport: &CommunityTransport,
    progress: Option<&ProgressSink>,
) -> Result<FetchedGameText, GameTextError> {
    let routes = ordered_community_routes_for_priority(language, order)?;
    fetch_community_routes(language, routes, previous, transport, progress).await
}

async fn fetch_community_routes(
    language: GameLanguage,
    routes: Vec<CommunityRoute>,
    previous: Option<&DownloadRecord>,
    transport: &CommunityTransport,
    progress: Option<&ProgressSink>,
) -> Result<FetchedGameText, GameTextError> {
    let scope = ProgressScope::game_text(Client::Lesta, language);
    let mut last_error: Option<GameTextError> = None;
    for route in routes {
        let mut remote_version: Option<String> = None;
        if let Ok(fetched) = transport
            .get(&route.version_url, MAX_VERSION_BYTES, None)
            .await
        {
            if !fetched.not_modified {
                if let Ok(version) = normalize_version(&fetched.bytes) {
                    remote_version = Some(version);
                }
            }
        }
        if let (Some(version), Some(record)) = (&remote_version, previous) {
            if record.source == route.mirror && record.part.is_none() && record.version == *version
            {
                return Ok(FetchedGameText::Unchanged {
                    version: version.clone(),
                    source: route.mirror.to_owned(),
                    size: record.size,
                });
            }
        }
        let conditional = previous
            .filter(|record| record.source == route.mirror)
            .and_then(|record| record.etag.as_deref());
        let fetched = match transport
            .get_observed(
                &route.mo_url,
                MAX_MANAGED_MO_BYTES,
                conditional,
                progress.map(|sink| (sink, &scope)),
            )
            .await
        {
            Ok(fetched) => fetched,
            Err(error) => {
                last_error = Some(error);
                continue;
            }
        };
        if fetched.not_modified {
            if let Some(record) = previous.filter(|record| record.source == route.mirror) {
                return Ok(FetchedGameText::Unchanged {
                    version: remote_version.unwrap_or_else(|| record.version.clone()),
                    source: route.mirror.to_owned(),
                    size: record.size,
                });
            }
            last_error = Some(invalid_error("来源返回了未修改状态但没有已安装的副本"));
            continue;
        }
        if let Err(error) = game_text_store::validate_text_bytes(&fetched.bytes, language) {
            last_error = Some(error);
            continue;
        }
        let sha = sha256_hex(&fetched.bytes);
        let version = match remote_version {
            Some(version) => version,
            None => fetched
                .etag
                .as_deref()
                .and_then(strip_etag)
                .unwrap_or_else(|| format!("sha256:{}", &sha[..16])),
        };
        return Ok(FetchedGameText::Updated(FetchedText {
            bytes: fetched.bytes,
            version,
            source: route.mirror.to_owned(),
            etag: fetched.etag,
            part: None,
            archive: None,
        }));
    }
    Err(last_error.unwrap_or_else(|| unsupported_error("没有可用的社区下载来源")))
}

/// Result of one explicit download or update.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadOutcome {
    pub updated: bool,
    pub version: String,
    pub source: String,
    pub size: u64,
}

fn community_order_for_request(
    config_dir: &Path,
    language: GameLanguage,
    mirror: CommunityMirror,
) -> Result<Vec<Mirror>, GameTextError> {
    match mirror {
        CommunityMirror::Auto => game_text_mirrors::effective_order(config_dir, language),
        selected => {
            let routes = ordered_community_routes(language, selected)?;
            routes
                .iter()
                .map(|route| {
                    Mirror::parse(route.mirror).ok_or_else(|| unsupported_error("下载节点标识无效"))
                })
                .collect()
        }
    }
}

/// Downloads and installs one language from its fixed source.
///
/// All writes are serialized per managed file. The previous usable download
/// stays in place on every failure before the atomic swap.
async fn download_with_inner(
    config_dir: &Path,
    client: Client,
    language: GameLanguage,
    mirror: CommunityMirror,
    transport: &CommunityTransport,
    progress: Option<&ProgressSink>,
) -> Result<DownloadOutcome, GameTextError> {
    let previous = game_text_store::read_valid_download_record(config_dir, client, language);
    let preference = if client == Client::Lesta
        && language != GameLanguage::Ru
        && mirror != CommunityMirror::Auto
    {
        Some(mirror.id())
    } else {
        None
    };
    let fetched = match (client, language) {
        (Client::Wargaming, _) => {
            if mirror != CommunityMirror::Auto {
                return Err(unsupported_error(format!(
                    "World of Warships 只使用官方来源（{}）",
                    mirror.id()
                )));
            }
            fetch_official_single(client, language, previous.as_ref(), progress).await?
        }
        (Client::Lesta, GameLanguage::Ru) => {
            if mirror != CommunityMirror::Auto {
                return Err(unsupported_error(format!(
                    "俄语只使用官方来源（{}）",
                    mirror.id()
                )));
            }
            fetch_official_single(client, language, previous.as_ref(), progress).await?
        }
        (Client::Lesta, _) => {
            let order = community_order_for_request(config_dir, language, mirror)?;
            fetch_community_ordered(language, &order, previous.as_ref(), transport, progress)
                .await?
        }
    };
    match fetched {
        FetchedGameText::Unchanged {
            version,
            source,
            size,
        } => {
            if let Some(preference) = preference {
                if client == Client::Lesta && language != GameLanguage::Ru {
                    let current = previous
                        .as_ref()
                        .and_then(|record| record.preference.as_deref());
                    if current != Some(preference) {
                        let _ = game_text_store::set_download_preference(
                            config_dir,
                            client,
                            language,
                            Some(preference),
                        );
                    }
                }
            }
            Ok(DownloadOutcome {
                updated: false,
                version,
                source,
                size,
            })
        }
        FetchedGameText::Updated(text) => {
            let info = game_text_store::install_download_with_preference(
                config_dir,
                client,
                language,
                &text.bytes,
                &text.version,
                &text.source,
                preference,
                text.etag,
                text.part,
                text.archive,
            )?;
            Ok(DownloadOutcome {
                updated: true,
                version: text.version,
                source: text.source,
                size: info.size,
            })
        }
    }
}

/// Explicit user download. It may create a new managed copy or replace an
/// existing one.
pub async fn download_with(
    config_dir: &Path,
    client: Client,
    language: GameLanguage,
    mirror: CommunityMirror,
    transport: &CommunityTransport,
) -> Result<DownloadOutcome, GameTextError> {
    download_with_progress(config_dir, client, language, mirror, transport, None).await
}

/// Same as [`download_with`], reporting real transfer progress to `progress`.
pub async fn download_with_progress(
    config_dir: &Path,
    client: Client,
    language: GameLanguage,
    mirror: CommunityMirror,
    transport: &CommunityTransport,
    progress: Option<&ProgressSink>,
) -> Result<DownloadOutcome, GameTextError> {
    let _guard = game_text_store::lock_file(client, language, ManagedSource::Download).await;
    download_with_inner(config_dir, client, language, mirror, transport, progress).await
}

/// Automatic or bulk update of an installed copy.
///
/// The install list may have been read before an earlier language finished.
/// Existence is checked again under the same per-file lock that deletion uses,
/// so a copy deleted in the meantime is never recreated by this request.
pub async fn update_existing_with(
    config_dir: &Path,
    client: Client,
    language: GameLanguage,
    mirror: CommunityMirror,
    transport: &CommunityTransport,
) -> Result<Option<DownloadOutcome>, GameTextError> {
    update_existing_with_progress(config_dir, client, language, mirror, transport, None).await
}

/// Same as [`update_existing_with`], reporting real transfer progress.
pub async fn update_existing_with_progress(
    config_dir: &Path,
    client: Client,
    language: GameLanguage,
    mirror: CommunityMirror,
    transport: &CommunityTransport,
    progress: Option<&ProgressSink>,
) -> Result<Option<DownloadOutcome>, GameTextError> {
    let _guard = game_text_store::lock_file(client, language, ManagedSource::Download).await;
    if !game_text_store::download_file_exists(config_dir, client, language) {
        return Ok(None);
    }
    download_with_inner(config_dir, client, language, mirror, transport, progress)
        .await
        .map(Some)
}

/// Result of one language inside a bulk download command.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchDownloadResult {
    pub language: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub outcome: Option<DownloadOutcome>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

struct BatchItemResult {
    language: GameLanguage,
    result: Result<Option<DownloadOutcome>, GameTextError>,
}

impl BatchItemResult {
    fn into_public(self) -> BatchDownloadResult {
        let error = self
            .result
            .as_ref()
            .err()
            .map(|error| error.code().to_owned());
        let outcome = self
            .result
            .as_ref()
            .ok()
            .and_then(|outcome| outcome.clone());
        BatchDownloadResult {
            language: self.language.tag().to_owned(),
            outcome,
            error,
        }
    }
}

async fn install_official_fetched(
    config_dir: &Path,
    client: Client,
    language: GameLanguage,
    fetched: FetchedGameText,
    update_only: bool,
) -> Result<Option<DownloadOutcome>, GameTextError> {
    let _guard = game_text_store::lock_file(client, language, ManagedSource::Download).await;
    if update_only && !game_text_store::download_file_exists(config_dir, client, language) {
        return Ok(None);
    }
    let current = game_text_store::read_valid_download_record(config_dir, client, language);
    match fetched {
        FetchedGameText::Unchanged {
            version,
            source,
            size,
        } => Ok(Some(DownloadOutcome {
            updated: false,
            version,
            source,
            size,
        })),
        FetchedGameText::Updated(text) => {
            if let Some(record) = &current {
                if record.source == text.source
                    && record.part.as_deref() == text.part.as_deref()
                    && record.archive.as_deref() == text.archive.as_deref()
                    && record.version == text.version
                    && !text.version.trim().is_empty()
                {
                    return Ok(Some(DownloadOutcome {
                        updated: false,
                        version: text.version,
                        source: text.source,
                        size: record.size,
                    }));
                }
            }
            let info = game_text_store::install_download_with_preference(
                config_dir,
                client,
                language,
                &text.bytes,
                &text.version,
                &text.source,
                None,
                text.etag,
                text.part,
                text.archive,
            )?;
            Ok(Some(DownloadOutcome {
                updated: true,
                version: text.version,
                source: text.source,
                size: info.size,
            }))
        }
    }
}

async fn download_batch_inner(
    config_dir: &Path,
    client: Client,
    items: &[(GameLanguage, CommunityMirror)],
    transport: &CommunityTransport,
    official: &dyn OfficialTransport,
    progress: Option<&ProgressSink>,
    update_only: bool,
) -> Vec<BatchItemResult> {
    let mut results: Vec<Option<Result<Option<DownloadOutcome>, GameTextError>>> =
        (0..items.len()).map(|_| None).collect();
    let mut official_indices = Vec::new();
    for (index, (language, mirror)) in items.iter().enumerate() {
        if official_source(client, *language).is_ok() {
            if *mirror != CommunityMirror::Auto {
                let label = if client == Client::Wargaming {
                    "World of Warships"
                } else {
                    "俄语"
                };
                results[index] = Some(Err(unsupported_error(format!(
                    "{label} 只使用官方来源（{}）",
                    mirror.id()
                ))));
            } else {
                official_indices.push(index);
            }
        }
    }

    let mut official_done = false;
    for index in 0..items.len() {
        if results[index].is_some() {
            continue;
        }
        let (language, mirror) = items[index];
        let is_official = official_indices.contains(&index);
        if is_official {
            if official_done {
                continue;
            }
            official_done = true;
            let languages: Vec<GameLanguage> = official_indices
                .iter()
                .map(|&entry| items[entry].0)
                .collect();
            let previous: Vec<Option<DownloadRecord>> = languages
                .iter()
                .map(|language| {
                    game_text_store::read_valid_download_record(config_dir, client, *language)
                })
                .collect();
            let fetched =
                fetch_official_many(client, &languages, &previous, official, progress).await;
            for (result, &item_index) in fetched.into_iter().zip(official_indices.iter()) {
                let language = items[item_index].0;
                let outcome = match result {
                    Ok(fetched) => {
                        install_official_fetched(config_dir, client, language, fetched, update_only)
                            .await
                    }
                    Err(error) => Err(error),
                };
                results[item_index] = Some(outcome);
            }
        } else {
            let outcome = if update_only {
                update_existing_with_progress(
                    config_dir, client, language, mirror, transport, progress,
                )
                .await
            } else {
                download_with_progress(config_dir, client, language, mirror, transport, progress)
                    .await
                    .map(Some)
            };
            results[index] = Some(outcome);
        }
    }

    results
        .into_iter()
        .enumerate()
        .map(|(index, result)| BatchItemResult {
            language: items[index].0,
            result: result.unwrap_or_else(|| Err(network_error("批量下载未完成"))),
        })
        .collect()
}

/// Downloads or updates several languages of one client in one shared batch.
///
/// Official languages share one game resolution, manifest and archive index
/// within this call. Every file keeps its own per-language lock, a failed
/// language never stops later languages, and one result is returned per item
/// in request order. No batch state survives this call.
pub async fn download_batch_with_progress(
    config_dir: &Path,
    client: Client,
    items: &[(GameLanguage, CommunityMirror)],
    transport: &CommunityTransport,
    progress: Option<&ProgressSink>,
) -> Vec<BatchDownloadResult> {
    let official = GcDownloadTransport;
    download_batch_inner(
        config_dir, client, items, transport, &official, progress, false,
    )
    .await
    .into_iter()
    .map(BatchItemResult::into_public)
    .collect()
}

/// Same as [`download_batch_with_progress`] with an explicit official
/// transport, used by deterministic endpoint, retry and batching tests.
pub async fn download_batch_with_transport(
    config_dir: &Path,
    client: Client,
    items: &[(GameLanguage, CommunityMirror)],
    transport: &CommunityTransport,
    official: &dyn OfficialTransport,
    progress: Option<&ProgressSink>,
) -> Vec<BatchDownloadResult> {
    download_batch_inner(
        config_dir, client, items, transport, official, progress, false,
    )
    .await
    .into_iter()
    .map(BatchItemResult::into_public)
    .collect()
}

/// Updates only already installed downloads of one client in one shared batch.
pub async fn update_batch_with_progress(
    config_dir: &Path,
    client: Client,
    items: &[(GameLanguage, CommunityMirror)],
    transport: &CommunityTransport,
    progress: Option<&ProgressSink>,
) -> Vec<BatchDownloadResult> {
    let official = GcDownloadTransport;
    download_batch_inner(
        config_dir, client, items, transport, &official, progress, true,
    )
    .await
    .into_iter()
    .map(BatchItemResult::into_public)
    .collect()
}

/// Same as [`update_batch_with_progress`] with an explicit official transport,
/// used by deterministic update-only tests.
pub async fn update_batch_with_transport(
    config_dir: &Path,
    client: Client,
    items: &[(GameLanguage, CommunityMirror)],
    transport: &CommunityTransport,
    official: &dyn OfficialTransport,
    progress: Option<&ProgressSink>,
) -> Vec<BatchDownloadResult> {
    download_batch_inner(
        config_dir, client, items, transport, official, progress, true,
    )
    .await
    .into_iter()
    .map(BatchItemResult::into_public)
    .collect()
}

/// Summary returned by manual and automatic update checks.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateSummary {
    /// Whether the automatic check actually ran (false when already checked
    /// today).
    pub ran: bool,
    pub checked: usize,
    pub updated: usize,
    /// Stable failure codes for installed copies that could not be updated.
    pub failed: Vec<String>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct AutoUpdateState {
    last_checked_day: u64,
}

fn auto_state_path(config_dir: &Path) -> std::path::PathBuf {
    config_dir.join(AUTO_UPDATE_STATE)
}

fn read_last_day(config_dir: &Path) -> Option<u64> {
    let bytes = std::fs::read(auto_state_path(config_dir)).ok()?;
    let state: AutoUpdateState = serde_json::from_slice(&bytes).ok()?;
    Some(state.last_checked_day)
}

fn write_last_day(config_dir: &Path, day: u64) -> Result<(), GameTextError> {
    std::fs::create_dir_all(config_dir)
        .map_err(|error| GameTextError::new(GameTextErrorCode::Storage, error.to_string()))?;
    let bytes = serde_json::to_vec(&AutoUpdateState {
        last_checked_day: day,
    })
    .map_err(|error| GameTextError::new(GameTextErrorCode::Storage, error.to_string()))?;
    let target = auto_state_path(config_dir);
    let temporary = config_dir.join(format!(
        ".{AUTO_UPDATE_STATE}.{}.{}.tmp",
        std::process::id(),
        day
    ));
    std::fs::write(&temporary, bytes).map_err(|error| {
        let _ = std::fs::remove_file(&temporary);
        GameTextError::new(GameTextErrorCode::Storage, error.to_string())
    })?;
    match std::fs::rename(&temporary, &target) {
        Ok(()) => Ok(()),
        Err(error) => {
            let _ = std::fs::remove_file(&temporary);
            Err(GameTextError::new(
                GameTextErrorCode::Storage,
                error.to_string(),
            ))
        }
    }
}

/// UTC day number used to limit automatic checks to once per day.
pub fn current_day() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs() / 86_400)
        .unwrap_or(0)
}

fn installed_downloads(config_dir: &Path) -> Vec<(Client, GameLanguage)> {
    let mut installed = Vec::new();
    for client in [Client::Wargaming, Client::Lesta] {
        for language in GameLanguage::ALL {
            if game_text_store::download_file_exists(config_dir, client, language) {
                installed.push((client, language));
            }
        }
    }
    installed
}

/// Mirror request used by automatic and bulk updates for an installed copy.
///
/// The configured global/per-language priority order is applied by the
/// download path itself. The historical last source and the legacy explicit
/// record preference no longer override that order; explicit legacy
/// preferences are migrated once into the priority configuration instead.
fn preferred_bulk_mirror(
    _config_dir: &Path,
    _client: Client,
    _language: GameLanguage,
) -> CommunityMirror {
    CommunityMirror::Auto
}

async fn update_installed(
    config_dir: &Path,
    transport: &CommunityTransport,
    progress: Option<&ProgressSink>,
) -> UpdateSummary {
    let installed = installed_downloads(config_dir);
    let mut summary = UpdateSummary {
        ran: true,
        checked: 0,
        updated: 0,
        failed: Vec::new(),
    };
    for client in [Client::Wargaming, Client::Lesta] {
        let items: Vec<(GameLanguage, CommunityMirror)> = installed
            .iter()
            .filter(|(installed_client, _)| *installed_client == client)
            .map(|(_, language)| {
                (
                    *language,
                    preferred_bulk_mirror(config_dir, client, *language),
                )
            })
            .collect();
        if items.is_empty() {
            continue;
        }
        let results =
            update_batch_with_progress(config_dir, client, &items, transport, progress).await;
        for result in results {
            match (result.outcome, result.error) {
                (Some(outcome), _) => {
                    summary.checked += 1;
                    if outcome.updated {
                        summary.updated += 1;
                    }
                }
                (None, Some(error)) => {
                    summary.checked += 1;
                    summary.failed.push(error);
                }
                (None, None) => {}
            }
        }
    }
    summary
}

/// Automatic update pass. Checks only installed downloaded copies, never
/// imports, and runs at most once per persisted UTC day. A day with no
/// installed downloads still records the day and makes no network requests.
pub async fn run_auto_update(
    config_dir: &Path,
    today: u64,
    transport: &CommunityTransport,
) -> Result<UpdateSummary, GameTextError> {
    run_auto_update_with(config_dir, today, transport, None).await
}

/// Same as [`run_auto_update`], reporting each installed download's progress.
pub async fn run_auto_update_with(
    config_dir: &Path,
    today: u64,
    transport: &CommunityTransport,
    progress: Option<&ProgressSink>,
) -> Result<UpdateSummary, GameTextError> {
    if read_last_day(config_dir) == Some(today) {
        return Ok(UpdateSummary {
            ran: false,
            checked: 0,
            updated: 0,
            failed: Vec::new(),
        });
    }
    let summary = update_installed(config_dir, transport, progress).await;
    write_last_day(config_dir, today)?;
    Ok(summary)
}

/// Manual check of every installed downloaded copy. It does not change the
/// once-per-day automatic marker and never downloads languages with no
/// installed copy.
pub async fn run_check_updates(
    config_dir: &Path,
    transport: &CommunityTransport,
) -> Result<UpdateSummary, GameTextError> {
    run_check_updates_with(config_dir, transport, None).await
}

/// Same as [`run_check_updates`], reporting each installed download's progress.
pub async fn run_check_updates_with(
    config_dir: &Path,
    transport: &CommunityTransport,
    progress: Option<&ProgressSink>,
) -> Result<UpdateSummary, GameTextError> {
    Ok(update_installed(config_dir, transport, progress).await)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(filename: &str, size: u64) -> ArchiveEntry {
        ArchiveEntry {
            filename: filename.to_owned(),
            offset: 0,
            compressed_size: 10,
            uncompressed_size: size,
        }
    }

    fn temp_config(label: &str) -> std::path::PathBuf {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "tomato-radar-game-text-download-{label}-{}-{stamp}",
            std::process::id()
        ));
        std::fs::create_dir_all(&path).expect("temp config");
        path
    }

    fn simple_mo(metadata: &str, key: &str, value: &str) -> Vec<u8> {
        let entries = [("", metadata), (key, value)];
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

    #[test]
    fn community_routes_match_the_published_live_repositories() {
        let zh =
            ordered_community_routes(GameLanguage::ZhCn, CommunityMirror::Auto).expect("zh routes");
        let mirrors: Vec<&str> = zh.iter().map(|route| route.mirror).collect();
        assert_eq!(mirrors, vec!["github", "gitlab", "gitee"]);
        assert_eq!(
            zh[0].mo_url,
            "https://github.com/LocalizedKorabli/Korabli-LESTA-L10N/raw/main/Localizations/latest/global.mo"
        );
        assert_eq!(
            zh[0].version_url,
            "https://github.com/LocalizedKorabli/Korabli-LESTA-L10N/raw/main/Localizations/latest/version.info"
        );
        assert_eq!(
            zh[1].mo_url,
            "https://gitlab.com/localizedkorabli/korabli-lesta-l10n/-/raw/main/Localizations/latest/global.mo"
        );
        assert_eq!(
            zh[2].mo_url,
            "https://gitee.com/localized-korabli/Korabli-LESTA-L10N/raw/main/Localizations/latest/global.mo"
        );

        for (language, github, gitlab, gitee) in [
            (
                GameLanguage::ZhTw,
                "Korabli-L10n-CHT",
                "korabli-l10n-cht",
                "Korabli-L10n-CHT",
            ),
            (
                GameLanguage::En,
                "Korabli-LESTA-I18N",
                "korabli-lesta-i18n",
                "Korabli-LESTA-I18N",
            ),
            (
                GameLanguage::De,
                "Korabli-I18n-DE",
                "korabli-i18n-de",
                "Korabli-I18n-DE",
            ),
            (
                GameLanguage::Es,
                "Korabli-I18n-ES",
                "korabli-i18n-es",
                "Korabli-I18n-ES",
            ),
            (
                GameLanguage::Ja,
                "Korabli-I18n-JA",
                "korabli-i18n-ja",
                "Korabli-I18n-JA",
            ),
        ] {
            let routes =
                ordered_community_routes(language, CommunityMirror::Auto).expect("language routes");
            assert_eq!(
                routes.iter().map(|route| route.mirror).collect::<Vec<_>>(),
                vec!["github", "gitlab", "gitee"]
            );
            assert_eq!(
                routes[0].mo_url,
                format!(
                    "https://github.com/LocalizedKorabli/{github}/raw/main/Localizations/latest/global.mo"
                )
            );
            assert_eq!(
                routes[1].mo_url,
                format!(
                    "https://gitlab.com/localizedkorabli/{gitlab}/-/raw/main/Localizations/latest/global.mo"
                )
            );
            assert_eq!(
                routes[2].mo_url,
                format!(
                    "https://gitee.com/localized-korabli/{gitee}/raw/main/Localizations/latest/global.mo"
                )
            );
            assert_eq!(
                routes[2].version_url,
                format!(
                    "https://gitee.com/localized-korabli/{gitee}/raw/main/Localizations/latest/version.info"
                )
            );
            assert_eq!(
                ordered_community_routes(language, CommunityMirror::Gitee)
                    .expect("gitee route")
                    .first()
                    .expect("first route")
                    .mirror,
                "gitee"
            );
        }
        assert!(ordered_community_routes(GameLanguage::Ru, CommunityMirror::Auto).is_err());
        assert!(ordered_community_routes(GameLanguage::Ru, CommunityMirror::Gitee).is_err());
        assert_eq!(
            community_mirrors(Client::Wargaming, GameLanguage::ZhCn),
            Vec::<&str>::new()
        );
        assert_eq!(
            community_mirrors(Client::Lesta, GameLanguage::Ru),
            Vec::<&str>::new()
        );
        assert_eq!(
            community_mirrors(Client::Lesta, GameLanguage::ZhCn),
            vec!["github", "gitlab", "gitee"]
        );
        assert_eq!(
            community_mirrors(Client::Lesta, GameLanguage::En),
            vec!["github", "gitlab", "gitee"]
        );
    }

    #[test]
    fn selected_source_is_tried_first_and_falls_back_to_the_rest() {
        let gitlab = ordered_community_routes(GameLanguage::ZhCn, CommunityMirror::Gitlab)
            .expect("gitlab routes");
        assert_eq!(
            gitlab.iter().map(|route| route.mirror).collect::<Vec<_>>(),
            vec!["gitlab", "github", "gitee"]
        );
        let gitee = ordered_community_routes(GameLanguage::ZhCn, CommunityMirror::Gitee)
            .expect("gitee routes");
        assert_eq!(
            gitee.iter().map(|route| route.mirror).collect::<Vec<_>>(),
            vec!["gitee", "github", "gitlab"]
        );
    }

    #[test]
    fn only_the_fixed_community_hosts_are_trusted() {
        assert!(trusted_community_url(
            "https://github.com/LocalizedKorabli/Korabli-LESTA-L10N/raw/main/x"
        ));
        assert!(trusted_community_url(
            "https://raw.githubusercontent.com/LocalizedKorabli/x/main/global.mo"
        ));
        assert!(trusted_community_url(
            "https://gitlab.com/localizedkorabli/x/-/raw/main/global.mo"
        ));
        assert!(trusted_community_url(
            "https://gitee.com/localized-korabli/x/raw/main/global.mo"
        ));
        assert!(!trusted_community_url(
            "http://github.com/LocalizedKorabli/x/raw/main/global.mo"
        ));
        assert!(!trusted_community_url(
            "https://example.com/LocalizedKorabli/x/raw/main/global.mo"
        ));
        assert!(!trusted_community_url(
            "https://github.com.evil.example/x/raw/main/global.mo"
        ));
        assert!(!trusted_community_url(
            "https://user:pass@github.com/x/raw/main/global.mo"
        ));
        assert!(trusted_community_url(
            "https://raw.giteeusercontent.com/localized-korabli/Korabli-LESTA-L10N/raw/main/Localizations/latest/global.mo?sign=abc&t=1"
        ));
        assert!(trusted_community_url(
            "https://raw.giteeusercontent.com/localized-korabli/Korabli-LESTA-L10N/raw/main/Localizations/latest/version.info?sign=abc"
        ));
        for repository in GITEE_REDIRECT_REPOSITORIES {
            for file in ["global.mo", "version.info"] {
                assert!(trusted_community_url(&format!(
                    "https://raw.giteeusercontent.com/localized-korabli/{repository}/raw/main/Localizations/latest/{file}?sign=abc"
                )));
            }
            assert!(!trusted_community_url(&format!(
                "https://raw.giteeusercontent.com/localized-korabli/{repository}/raw/main/Localizations/latest/other.mo?sign=abc"
            )));
            assert!(!trusted_community_url(&format!(
                "https://raw.giteeusercontent.com/localized-korabli/{repository}/raw/main/Localizations/latest/global.mo/extra?sign=abc"
            )));
        }
        assert!(!trusted_community_url(
            "https://raw.giteeusercontent.com/localized-korabli/korabli-lesta-l10n/raw/main/Localizations/latest/global.mo?sign=abc"
        ));
        assert!(!trusted_community_url(
            "https://raw.giteeusercontent.com/localized-korabli/Unknown/raw/main/Localizations/latest/global.mo?sign=abc"
        ));
        assert!(!trusted_community_url(
            "https://gitee.com/localized-korabli/Korabli-LESTA-L10N/raw/main/Localizations/latest/global.mo?sign=abc"
        ));
        assert!(!trusted_community_url(
            "https://raw.giteeusercontent.com/other/Korabli-LESTA-L10N/raw/main/Localizations/latest/global.mo?sign=abc"
        ));
        assert!(!trusted_community_url(
            "https://raw.giteeusercontent.com/localized-korabli/Korabli-LESTA-L10N/raw/main/Localizations/latest/global.mo:8443?sign=abc"
        ));
        assert!(!trusted_community_url(
            "https://raw.giteeusercontent.com:8443/localized-korabli/Korabli-LESTA-L10N/raw/main/Localizations/latest/global.mo?sign=abc"
        ));
        assert!(!trusted_community_url(
            "http://raw.giteeusercontent.com/localized-korabli/Korabli-LESTA-L10N/raw/main/Localizations/latest/global.mo?sign=abc"
        ));
        assert!(!trusted_community_url(
            "https://user:pass@raw.giteeusercontent.com/localized-korabli/Korabli-LESTA-L10N/raw/main/Localizations/latest/global.mo?sign=abc"
        ));
    }

    #[test]
    fn version_information_accepts_two_safe_lines_and_crlf() {
        assert_eq!(
            normalize_version(b"8873943.0\n26.12\n").expect("lf"),
            "8873943.0\n26.12"
        );
        assert_eq!(
            normalize_version(b"8873943.0\r\n26.12\r\n").expect("crlf"),
            "8873943.0\n26.12"
        );
        assert_eq!(normalize_version(b" 26.1 \n").expect("single line"), "26.1");
        assert!(normalize_version(b"a\nb\nc").is_err());
        assert!(normalize_version(b"a\x00b").is_err());
        assert!(normalize_version(b"a\tb").is_err());
        assert!(normalize_version(b"").is_err());
        assert!(normalize_version(&[0xff, 0xfe]).is_err());
    }

    #[tokio::test]
    async fn update_existing_does_not_recreate_a_copy_deleted_before_the_lock() {
        let config = temp_config("deleted-copy");
        let mo = simple_mo("Language: en\n", "IDS_A", "One");
        game_text_store::install_download(
            &config,
            Client::Lesta,
            GameLanguage::En,
            &mo,
            "v1",
            "github",
            None,
            None,
            None,
        )
        .expect("installed download");
        let target = game_text_store::managed_file(
            &config,
            Client::Lesta,
            GameLanguage::En,
            ManagedSource::Download,
        );
        std::fs::remove_file(&target).expect("simulate deletion");
        let result = update_existing_with(
            &config,
            Client::Lesta,
            GameLanguage::En,
            CommunityMirror::Github,
            &CommunityTransport::fixtures(Vec::new()),
        )
        .await
        .expect("missing copy is skipped");
        assert!(result.is_none());
        assert!(
            !target.exists(),
            "the update must not recreate the deleted copy"
        );
        let _ = std::fs::remove_dir_all(&config);
    }

    #[test]
    fn bulk_updates_follow_configured_order_not_last_source_or_legacy_preference() {
        let config = temp_config("preferred-mirror");
        let zh = simple_mo("Language: zh_CN\n", "IDS_A", "一");
        game_text_store::install_download(
            &config,
            Client::Lesta,
            GameLanguage::ZhCn,
            &zh,
            "v1",
            "gitee",
            None,
            None,
            None,
        )
        .expect("gitee download");
        assert_eq!(
            preferred_bulk_mirror(&config, Client::Lesta, GameLanguage::ZhCn),
            CommunityMirror::Auto,
            "the last source no longer overrides the configured order"
        );
        game_text_store::install_download_with_preference(
            &config,
            Client::Lesta,
            GameLanguage::ZhCn,
            &zh,
            "v1",
            "github",
            Some("gitee"),
            None,
            None,
            None,
        )
        .expect("fallback source with retained preference");
        assert_eq!(
            preferred_bulk_mirror(&config, Client::Lesta, GameLanguage::ZhCn),
            CommunityMirror::Auto,
            "automatic updates use the migrated priority configuration"
        );
        crate::game_text_mirrors::set_priority(
            &config,
            Some("zh-CN"),
            Some(vec![
                "gitlab".to_owned(),
                "github".to_owned(),
                "gitee".to_owned(),
            ]),
        )
        .expect("configured priority");
        assert_eq!(
            crate::game_text_mirrors::effective_order(&config, GameLanguage::ZhCn)
                .expect("effective order")
                .iter()
                .map(|mirror| mirror.id())
                .collect::<Vec<_>>(),
            vec!["gitlab", "github", "gitee"]
        );
        assert_eq!(
            preferred_bulk_mirror(&config, Client::Lesta, GameLanguage::ZhCn),
            CommunityMirror::Auto
        );
        assert_eq!(
            preferred_bulk_mirror(&config, Client::Wargaming, GameLanguage::En),
            CommunityMirror::Auto
        );
        let _ = std::fs::remove_dir_all(&config);
    }

    #[test]
    fn official_locale_selection_uses_locale_part_and_exact_mo_path() {
        let entries = vec![
            entry("bin/100/res/texts/en/LC_MESSAGES/global.mo", 100),
            entry("bin/200/res/texts/en/LC_MESSAGES/global.mo", 200),
            entry("bin/200/res/texts/en/LC_MESSAGES/other.mo", 1),
            entry("bin/200/res/texts/de/LC_MESSAGES/global.mo", 5),
            entry("bin/200/res/texts/zh_tw/LC_MESSAGES/global.mo", 7),
        ];
        assert_eq!(
            select_global_entry(&entries, "en")
                .expect("english")
                .filename,
            "bin/200/res/texts/en/LC_MESSAGES/global.mo"
        );
        assert_eq!(
            select_global_entry(&entries, "zh_tw")
                .expect("traditional")
                .uncompressed_size,
            7
        );
        assert!(select_global_entry(&entries, "ru").is_none());
        assert_eq!(
            select_global_entry(&[entry("res/texts/ru/LC_MESSAGES/global.mo", 1)], "ru")
                .expect("plain path")
                .filename,
            "res/texts/ru/LC_MESSAGES/global.mo"
        );
        assert!(select_global_entry(
            &[entry("prefixres/texts/ru/LC_MESSAGES/global.mo", 1)],
            "ru"
        )
        .is_none());
    }

    #[test]
    fn official_locale_parts_are_ordered_with_locale_first() {
        let manifest = Manifest {
            latest_version: Some("1.2.3".to_owned()),
            metadata_version: "1".to_owned(),
            chain_id: "c".to_owned(),
            patches: HashMap::from([
                (
                    "client".to_owned(),
                    PatchPart {
                        part: "client".to_owned(),
                        version_from: "1".to_owned(),
                        version_to: "2".to_owned(),
                        files: vec![FileEntry {
                            name: "client.dspkg".to_owned(),
                            basename: "client.dspkg".to_owned(),
                            size: 1000,
                            unpacked_size: 1000,
                            download_url: Some("https://wargaming.net/client.dspkg".to_owned()),
                        }],
                    },
                ),
                (
                    "locale".to_owned(),
                    PatchPart {
                        part: "locale".to_owned(),
                        version_from: "1".to_owned(),
                        version_to: "2".to_owned(),
                        files: vec![FileEntry {
                            name: "locale.dspkg".to_owned(),
                            basename: "locale.dspkg".to_owned(),
                            size: 10,
                            unpacked_size: 10,
                            download_url: Some("https://wargaming.net/locale.dspkg".to_owned()),
                        }],
                    },
                ),
                (
                    "sdcontent".to_owned(),
                    PatchPart {
                        part: "sdcontent".to_owned(),
                        version_from: "1".to_owned(),
                        version_to: "2".to_owned(),
                        files: vec![FileEntry {
                            name: "sd.dspkg".to_owned(),
                            basename: "sd.dspkg".to_owned(),
                            size: 2,
                            unpacked_size: 2,
                            download_url: Some("https://wargaming.net/sd.dspkg".to_owned()),
                        }],
                    },
                ),
            ]),
        };
        let parts: Vec<&str> = locale_parts(&manifest)
            .iter()
            .map(|part| part.part.as_str())
            .collect();
        assert_eq!(parts.first().copied(), Some("locale"));
        assert_eq!(parts.len(), 3);
    }

    #[test]
    fn official_urls_stay_on_their_fixed_backends() {
        assert!(trusted_official_api_base(
            Backend::Wgc,
            "https://wgc-us.wargaming.net/api/v1"
        ));
        assert!(!trusted_official_api_base(
            Backend::Wgc,
            "http://wgc-us.wargaming.net/api/v1"
        ));
        assert!(!trusted_official_api_base(
            Backend::Wgc,
            "https://example.com/api/v1"
        ));
        assert!(trusted_official_api_base(
            Backend::Lgc,
            "https://lstuscs-ru.lesta.ru/api/v1"
        ));
        assert!(trusted_official_download_url(
            Backend::Wgc,
            "https://cdn.wargaming.net/locale/1.dspkg"
        ));
        assert!(!trusted_official_download_url(
            Backend::Wgc,
            "https://evil.example/1.dspkg"
        ));
        assert!(!trusted_official_download_url(
            Backend::Lgc,
            "https://cdn.wargaming.net/1.dspkg"
        ));
    }
}
