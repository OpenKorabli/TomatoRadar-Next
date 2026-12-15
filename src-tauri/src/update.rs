//! Signed update channel for TomatoRadar.
//!
//! The manifest URL, download path, target and safety switches are fixed here
//! and checked against the compiled Tauri configuration. The public key is
//! supplied by a release configuration override and is empty for normal builds,
//! which keeps the channel disabled without a key.
//!
//! No frontend code may pass a URL, signature, path or installer argument. The
//! commands only expose a status and allow installing the exact version that was
//! previously offered.

use std::sync::{Arc, Mutex, MutexGuard};
#[cfg(windows)]
use std::time::Duration;

use serde::Serialize;
use tauri::ipc::Channel;
use tauri::{AppHandle, State};

use crate::progress::{
    sink_from_channel, ChunkProgress, ProgressScope, ProgressSink, TransferProgress,
};
use crate::AppState;

/// Static update manifest. It is never built from user input.
pub const UPDATE_ENDPOINT: &str =
    "https://ok-meta.vulpestela.dev/openkorabli/tomatoradar/latest.json";
/// The only manifest platform key and updater target this build accepts.
pub const UPDATE_TARGET: &str = "windows-x86_64";

const RELEASE_BASE: &str = "https://dl.vulpestela.dev/openkorabli/tomatoradar/releases/";
const INSTALLER_PREFIX: &str = "TomatoRadar_";
const INSTALLER_SUFFIX: &str = "_x64-setup.exe";

#[cfg(windows)]
const CHECK_TIMEOUT: Duration = Duration::from_secs(20);
#[cfg(windows)]
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(600);
#[cfg(windows)]
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

/// Stable error codes returned to the interface instead of plugin or transport
/// details. The frontend localizes these codes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdateError {
    Unconfigured,
    Busy,
    Stale,
    CheckFailed,
    InstallFailed,
}

impl UpdateError {
    fn code(self) -> &'static str {
        match self {
            Self::Unconfigured => "UPDATE_UNCONFIGURED",
            Self::Busy => "UPDATE_BUSY",
            Self::Stale => "UPDATE_STALE",
            Self::CheckFailed => "UPDATE_CHECK_FAILED",
            Self::InstallFailed => "UPDATE_INSTALL_FAILED",
        }
    }

    fn message(self) -> String {
        self.code().to_owned()
    }
}

/// Result of a check. Only the status, the offered or current version and
/// optional release notes leave the native side.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum UpdateCheckStatus {
    Unconfigured,
    Current,
    Available,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateCheck {
    pub status: UpdateCheckStatus,
    pub version: Option<String>,
    pub notes: Option<String>,
}

impl UpdateCheck {
    fn unconfigured() -> Self {
        Self {
            status: UpdateCheckStatus::Unconfigured,
            version: None,
            notes: None,
        }
    }

    fn current(version: String) -> Self {
        Self {
            status: UpdateCheckStatus::Current,
            version: Some(version),
            notes: None,
        }
    }

    fn available(version: String, notes: Option<String>) -> Self {
        Self {
            status: UpdateCheckStatus::Available,
            version: Some(version),
            notes,
        }
    }
}

/// Update settings read from the actual compiled Tauri configuration.
#[derive(Debug, Clone)]
pub struct UpdateSetup {
    configured: bool,
    pubkey: String,
}

impl UpdateSetup {
    /// Validates `plugins.updater` from the compiled configuration.
    ///
    /// Any unsafe or unexpected setting disables the channel. An empty public
    /// key is the normal state for development builds.
    pub fn from_plugin_config(config: Option<&serde_json::Value>) -> Self {
        let Some(settings) = config.and_then(serde_json::Value::as_object) else {
            return Self::unconfigured();
        };
        let pubkey = settings
            .get("pubkey")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .to_owned();
        let configured = valid_config(settings) && !pubkey.trim().is_empty();
        Self { configured, pubkey }
    }

    fn unconfigured() -> Self {
        Self {
            configured: false,
            pubkey: String::new(),
        }
    }

    pub fn is_configured(&self) -> bool {
        self.configured
    }
}

fn flags_are_off(settings: &serde_json::Map<String, serde_json::Value>, keys: &[&str]) -> bool {
    keys.iter()
        .filter_map(|key| settings.get(*key))
        .all(|value| value.as_bool() == Some(false))
}

fn required_flag_is_on(
    settings: &serde_json::Map<String, serde_json::Value>,
    keys: &[&str],
) -> bool {
    let mut seen = false;
    for key in keys {
        if let Some(value) = settings.get(*key) {
            seen = true;
            if value.as_bool() != Some(true) {
                return false;
            }
        }
    }
    seen
}

fn valid_config(settings: &serde_json::Map<String, serde_json::Value>) -> bool {
    let endpoints_ok = settings
        .get("endpoints")
        .and_then(serde_json::Value::as_array)
        .is_some_and(|endpoints| {
            endpoints.len() == 1 && endpoints[0].as_str() == Some(UPDATE_ENDPOINT)
        });
    let signed_version_ok = required_flag_is_on(
        settings,
        &["requireSignedVersion", "require-signed-version"],
    );
    let downgrades_off = flags_are_off(settings, &["allowDowngrades", "allow-downgrades"]);
    let insecure_transport_off = flags_are_off(
        settings,
        &[
            "dangerousInsecureTransportProtocol",
            "dangerous-insecure-transport-protocol",
        ],
    );
    let invalid_certs_off = flags_are_off(
        settings,
        &[
            "dangerousAcceptInvalidCerts",
            "dangerous-accept-invalid-certs",
        ],
    );
    let invalid_hostnames_off = flags_are_off(
        settings,
        &[
            "dangerousAcceptInvalidHostnames",
            "dangerous-accept-invalid-hostnames",
        ],
    );
    let windows_ok = match settings.get("windows") {
        None => true,
        Some(serde_json::Value::Object(windows)) => {
            let install_mode_ok = ["installMode", "install-mode"]
                .iter()
                .filter_map(|key| windows.get(*key))
                .all(|value| value.as_str() == Some("passive"));
            let installer_args_ok = ["installerArgs", "installer-args"]
                .iter()
                .filter_map(|key| windows.get(*key))
                .all(|value| value.as_array().is_some_and(Vec::is_empty));
            install_mode_ok && installer_args_ok
        }
        Some(_) => false,
    };
    endpoints_ok
        && signed_version_ok
        && downgrades_off
        && insecure_transport_off
        && invalid_certs_off
        && invalid_hostnames_off
        && windows_ok
}

fn platform_supported() -> bool {
    cfg!(all(target_os = "windows", target_arch = "x86_64"))
}

/// Parses a release version and rejects non-canonical forms such as a leading
/// `v`, padding or missing components.
fn canonical_semver(value: &str) -> Option<semver::Version> {
    let version = semver::Version::parse(value).ok()?;
    (version.to_string() == value).then_some(version)
}

fn expected_download_url(version: &str) -> Option<String> {
    let version = canonical_semver(version)?;
    let version = version.to_string();
    Some(format!(
        "{RELEASE_BASE}{version}/{INSTALLER_PREFIX}{version}{INSTALLER_SUFFIX}"
    ))
}

/// Checks the manifest entry before it can be offered or installed.
///
/// The version must be newer than the running build, the signature must be
/// present, and both the parsed and raw download URLs must be exactly the
/// signed NSIS installer path for that version.
fn validate_offer(
    current_version: &str,
    version: &str,
    signature: &str,
    download_url: &str,
    raw_download_url: Option<&str>,
) -> Result<(), UpdateError> {
    let current = canonical_semver(current_version).ok_or(UpdateError::CheckFailed)?;
    let offered = canonical_semver(version).ok_or(UpdateError::CheckFailed)?;
    if offered <= current {
        return Err(UpdateError::CheckFailed);
    }
    if signature.trim().is_empty() {
        return Err(UpdateError::CheckFailed);
    }
    let expected = expected_download_url(version).ok_or(UpdateError::CheckFailed)?;
    if download_url != expected {
        return Err(UpdateError::CheckFailed);
    }
    if raw_download_url != Some(expected.as_str()) {
        return Err(UpdateError::CheckFailed);
    }
    Ok(())
}

fn clean_notes(body: Option<&str>) -> Option<String> {
    let body = body?;
    let filtered: String = body
        .chars()
        .filter(|character| {
            *character == '\n'
                || *character == '\r'
                || *character == '\t'
                || !character.is_control()
        })
        .collect();
    let trimmed = filtered.trim();
    if trimmed.is_empty() {
        return None;
    }
    Some(trimmed.chars().take(2000).collect())
}

/// In-memory offer and install guard shared by the two commands.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct UpdateSession {
    offer: Option<String>,
    installing: Option<String>,
    checking: bool,
}

impl UpdateSession {
    fn begin_check(&mut self) -> Result<(), UpdateError> {
        if self.checking || self.installing.is_some() {
            return Err(UpdateError::Busy);
        }
        self.checking = true;
        Ok(())
    }

    fn finish_check(&mut self) {
        self.checking = false;
    }

    fn clear_offer(&mut self) {
        self.offer = None;
    }

    /// Records a validated offer. A newer existing offer is never replaced by
    /// an older one from a delayed or rolled-back check.
    fn set_offer(&mut self, version: &str) -> bool {
        let Some(candidate) = canonical_semver(version) else {
            return false;
        };
        if let Some(existing) = self.offer.as_deref().and_then(canonical_semver) {
            if candidate < existing {
                return false;
            }
        }
        self.offer = Some(version.to_owned());
        true
    }

    fn begin_install(&mut self, version: &str) -> Result<(), UpdateError> {
        if self.installing.is_some() || self.checking {
            return Err(UpdateError::Busy);
        }
        if self.offer.as_deref() != Some(version) {
            return Err(UpdateError::Stale);
        }
        self.installing = Some(version.to_owned());
        Ok(())
    }

    fn finish_install(&mut self) {
        self.installing = None;
        self.offer = None;
    }

    fn fail_install(&mut self) {
        self.installing = None;
    }

    #[cfg(test)]
    fn offer(&self) -> Option<&str> {
        self.offer.as_deref()
    }

    #[cfg(test)]
    fn installing(&self) -> Option<&str> {
        self.installing.as_deref()
    }
}

#[cfg(windows)]
struct OfferData {
    version: String,
    notes: Option<String>,
    update: tauri_plugin_updater::Update,
}

struct Inner {
    session: UpdateSession,
    #[cfg(windows)]
    offer: Option<OfferData>,
}

/// Native update channel state, owned by [`AppState`].
pub struct UpdateManager {
    setup: UpdateSetup,
    inner: Mutex<Inner>,
}

impl UpdateManager {
    pub fn new(setup: UpdateSetup) -> Self {
        Self {
            setup,
            inner: Mutex::new(Inner {
                session: UpdateSession::default(),
                #[cfg(windows)]
                offer: None,
            }),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    pub async fn check(&self, app: &AppHandle) -> Result<UpdateCheck, UpdateError> {
        if !self.setup.is_configured() || !platform_supported() {
            return Ok(UpdateCheck::unconfigured());
        }
        #[cfg(windows)]
        {
            self.check_windows(app).await
        }
        #[cfg(not(windows))]
        {
            let _ = app;
            Ok(UpdateCheck::unconfigured())
        }
    }

    pub async fn install(
        &self,
        version: &str,
        progress: Option<ProgressSink>,
    ) -> Result<(), UpdateError> {
        if !self.setup.is_configured() || !platform_supported() {
            return Err(UpdateError::Unconfigured);
        }
        #[cfg(windows)]
        {
            self.install_windows(version, progress).await
        }
        #[cfg(not(windows))]
        {
            let _ = version;
            let _ = progress;
            Err(UpdateError::Unconfigured)
        }
    }
}

#[cfg(windows)]
impl UpdateManager {
    async fn check_windows(&self, app: &AppHandle) -> Result<UpdateCheck, UpdateError> {
        {
            let mut inner = self.lock();
            inner.session.begin_check()?;
        }

        let checked = self.plugin_check(app).await;
        match checked {
            Ok(Some(mut update)) => {
                let raw_url = update
                    .raw_json
                    .pointer("/platforms/windows-x86_64/url")
                    .and_then(serde_json::Value::as_str);
                let valid = update.target == UPDATE_TARGET
                    && validate_offer(
                        &update.current_version,
                        &update.version,
                        &update.signature,
                        update.download_url.as_str(),
                        raw_url,
                    )
                    .is_ok();

                let mut inner = self.lock();
                inner.session.finish_check();
                if !valid {
                    return Err(UpdateError::CheckFailed);
                }

                update.timeout = Some(DOWNLOAD_TIMEOUT);
                let version = update.version.clone();
                let notes = clean_notes(update.body.as_deref());
                if inner.session.set_offer(&version) {
                    inner.offer = Some(OfferData {
                        version,
                        notes,
                        update,
                    });
                }
                let Some(offer) = inner.offer.as_ref() else {
                    return Err(UpdateError::CheckFailed);
                };
                Ok(UpdateCheck::available(
                    offer.version.clone(),
                    offer.notes.clone(),
                ))
            }
            Ok(None) => {
                let mut inner = self.lock();
                inner.session.finish_check();
                inner.session.clear_offer();
                inner.offer = None;
                Ok(UpdateCheck::current(app.package_info().version.to_string()))
            }
            Err(error) => {
                let mut inner = self.lock();
                inner.session.finish_check();
                Err(error)
            }
        }
    }

    async fn install_windows(
        &self,
        version: &str,
        progress: Option<ProgressSink>,
    ) -> Result<(), UpdateError> {
        let update = {
            let mut inner = self.lock();
            inner.session.begin_install(version)?;
            let Some(offer) = inner.offer.as_ref() else {
                inner.session.fail_install();
                return Err(UpdateError::Stale);
            };
            if offer.version != version {
                inner.session.fail_install();
                return Err(UpdateError::Stale);
            }
            offer.update.clone()
        };

        let slot =
            Arc::new(Mutex::new(progress.map(|sink| {
                ChunkProgress::new(ProgressScope::app_update(), sink)
            })));
        let callback_slot = Arc::clone(&slot);
        let result = update
            .download_and_install(
                move |chunk, total| {
                    let mut slot = callback_slot
                        .lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner());
                    if let Some(progress) = slot.as_mut() {
                        progress.chunk(std::time::Instant::now(), chunk, total);
                    }
                },
                || {},
            )
            .await;
        {
            let mut slot = slot.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
            if let Some(progress) = slot.as_mut() {
                let now = std::time::Instant::now();
                if result.is_ok() {
                    progress.finish(now);
                } else {
                    progress.fail(now);
                }
            }
        }
        let mut inner = self.lock();
        match result {
            Ok(()) => {
                inner.session.finish_install();
                inner.offer = None;
                Ok(())
            }
            Err(_) => {
                inner.session.fail_install();
                Err(UpdateError::InstallFailed)
            }
        }
    }

    async fn plugin_check(
        &self,
        app: &AppHandle,
    ) -> Result<Option<tauri_plugin_updater::Update>, UpdateError> {
        let updater = self.build_updater(app)?;
        updater.check().await.map_err(|_| UpdateError::CheckFailed)
    }

    fn build_updater(&self, app: &AppHandle) -> Result<tauri_plugin_updater::Updater, UpdateError> {
        use tauri_plugin_updater::UpdaterExt;

        let endpoint = tauri::Url::parse(UPDATE_ENDPOINT).map_err(|_| UpdateError::Unconfigured)?;
        let builder = app
            .updater_builder()
            .target(UPDATE_TARGET)
            .endpoints(vec![endpoint])
            .map_err(|_| UpdateError::Unconfigured)?
            .pubkey(self.setup.pubkey.clone())
            .timeout(CHECK_TIMEOUT)
            .configure_client(|client| {
                client
                    .redirect(update_reqwest::redirect::Policy::none())
                    .https_only(true)
                    .connect_timeout(CONNECT_TIMEOUT)
            });
        builder.build().map_err(|_| UpdateError::CheckFailed)
    }
}

/// Checks the configured update manifest without downloading an installer.
#[tauri::command(rename_all = "camelCase")]
pub async fn check_update(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<UpdateCheck, String> {
    state
        .updates
        .check(&app)
        .await
        .map_err(UpdateError::message)
}

/// Downloads, verifies and installs the exact offered version.
#[tauri::command(rename_all = "camelCase")]
pub async fn install_update(
    state: State<'_, AppState>,
    version: String,
    channel: Channel<TransferProgress>,
) -> Result<(), String> {
    let progress = Some(sink_from_channel(channel));
    // The signed updater owns the shutdown and restart path while an install
    // runs. Ordinary close interception must stay out of its way.
    state
        .updating
        .store(true, std::sync::atomic::Ordering::SeqCst);
    let result = state.updates.install(&version, progress).await;
    if result.is_err() {
        state
            .updating
            .store(false, std::sync::atomic::Ordering::SeqCst);
    }
    result.map_err(UpdateError::message)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn config_value() -> serde_json::Value {
        let config: serde_json::Value =
            serde_json::from_str(include_str!("../tauri.conf.json")).expect("parse tauri config");
        config
            .get("plugins")
            .and_then(|plugins| plugins.get("updater"))
            .cloned()
            .expect("updater plugin config")
    }

    fn with_pubkey(pubkey: &str) -> serde_json::Value {
        let mut value = config_value();
        value["pubkey"] = json!(pubkey);
        value
    }

    #[test]
    fn application_versions_follow_the_same_year_based_release() {
        let version = env!("CARGO_PKG_VERSION");
        assert_eq!(version.split('.').next().unwrap().len(), 2);
        for source in [
            include_str!("../tauri.conf.json"),
            include_str!("../../package.json"),
        ] {
            let manifest: serde_json::Value = serde_json::from_str(source).unwrap();
            assert_eq!(manifest["version"], version);
        }
        for (from, to) in [
            ("26.0.0", "26.0.1"),
            ("26.9.0", "26.10.0"),
            ("26.11.3", "27.0.0"),
        ] {
            let url = expected_download_url(to).unwrap();
            assert!(validate_offer(from, to, "signed", &url, Some(&url)).is_ok());
            let previous = expected_download_url(from).unwrap();
            assert!(validate_offer(to, from, "signed", &previous, Some(&previous)).is_err());
        }
    }

    #[test]
    fn release_versions_stay_canonical() {
        assert!(canonical_semver("0.2.0").is_some());
        assert!(canonical_semver("1.2.3-rc.1").is_some());
        assert!(canonical_semver("1.2.3+build.7").is_some());
        for invalid in [
            "", "v0.2.0", "0.2", "0.2.0.0", "01.2.0", " 0.2.0", "0.2.0/..",
        ] {
            assert!(canonical_semver(invalid).is_none(), "{invalid}");
        }
    }

    #[test]
    fn download_url_is_the_exact_release_installer() {
        let version = "1.2.3";
        let expected =
            "https://dl.vulpestela.dev/openkorabli/tomatoradar/releases/1.2.3/TomatoRadar_1.2.3_x64-setup.exe";
        assert_eq!(expected_download_url(version).as_deref(), Some(expected));

        let signature = "signed";
        assert!(validate_offer("1.2.2", version, signature, expected, Some(expected)).is_ok());
        assert!(validate_offer("1.2.3", version, signature, expected, Some(expected)).is_err());
        assert!(validate_offer("1.2.4", version, signature, expected, Some(expected)).is_err());
        assert!(validate_offer("1.2.2", "v1.2.3", signature, expected, Some(expected)).is_err());
        assert!(validate_offer("1.2.2", version, "   ", expected, Some(expected)).is_err());

        let wrong = [
            "http://dl.vulpestela.dev/openkorabli/tomatoradar/releases/1.2.3/TomatoRadar_1.2.3_x64-setup.exe",
            "https://dl.vulpestela.dev/tomatoradar/releases/1.2.3/TomatoRadar_1.2.3_x64-setup.exe",
            "https://evil.example/openkorabli/tomatoradar/releases/1.2.3/TomatoRadar_1.2.3_x64-setup.exe",
            "https://dl.vulpestela.dev/openkorabli/tomatoradar/releases/1.2.3/TomatoRadar_1.2.3_x64-setup.exe?next=evil",
            "https://dl.vulpestela.dev/openkorabli/tomatoradar/releases/1.2.3/TomatoRadar_1.2.3_x64-setup.exe#fragment",
            "https://dl.vulpestela.dev/openkorabli/tomatoradar/other/releases/1.2.3/TomatoRadar_1.2.3_x64-setup.exe",
            "https://dl.vulpestela.dev/openkorabli/tomatoradar/releases/1.2.4/TomatoRadar_1.2.3_x64-setup.exe",
            "https://dl.vulpestela.dev/openkorabli/tomatoradar/releases/../releases/1.2.3/TomatoRadar_1.2.3_x64-setup.exe",
            "https://dl.vulpestela.dev/openkorabli/tomatoradar/releases/1.2.3/TomatoRadar_1.2.3_x64-setup.exe/extra",
        ];
        for url in wrong {
            assert!(
                validate_offer("1.2.2", version, signature, url, Some(url)).is_err(),
                "{url}"
            );
        }
        let with_query = format!("{expected}?x=1");
        assert!(validate_offer(
            "1.2.2",
            version,
            signature,
            expected,
            Some(with_query.as_str())
        )
        .is_err());
        assert!(validate_offer("1.2.2", version, signature, expected, None).is_err());
    }

    #[test]
    fn compiled_config_starts_without_a_key_and_safe_settings() {
        let config: serde_json::Value =
            serde_json::from_str(include_str!("../tauri.conf.json")).expect("parse tauri config");
        let updater = config
            .get("plugins")
            .and_then(|plugins| plugins.get("updater"))
            .expect("updater config");
        assert_eq!(updater["pubkey"], json!(""));
        assert_eq!(updater["endpoints"], json!([UPDATE_ENDPOINT]));
        assert_eq!(updater["requireSignedVersion"], json!(true));
        assert_eq!(updater["allowDowngrades"], json!(false));
        assert_eq!(updater["dangerousInsecureTransportProtocol"], json!(false));
        assert_eq!(updater["dangerousAcceptInvalidCerts"], json!(false));
        assert_eq!(updater["dangerousAcceptInvalidHostnames"], json!(false));
        assert_eq!(updater["windows"]["installMode"], json!("passive"));
        assert_eq!(config["bundle"]["createUpdaterArtifacts"], json!(false));

        let setup = UpdateSetup::from_plugin_config(config.pointer("/plugins/updater"));
        assert!(!setup.is_configured(), "an empty key keeps the channel off");
        assert!(setup.pubkey.is_empty());
        assert!(!UpdateSetup::from_plugin_config(None).is_configured());
    }

    #[test]
    fn update_setup_requires_every_safety_switch() {
        let configured = UpdateSetup::from_plugin_config(Some(&with_pubkey("test-only-key")));
        assert!(configured.is_configured());

        let mut cases = Vec::new();

        let mut value = with_pubkey("test-only-key");
        value["requireSignedVersion"] = json!(false);
        cases.push(value);

        let mut value = with_pubkey("test-only-key");
        value["allowDowngrades"] = json!(true);
        cases.push(value);

        let mut value = with_pubkey("test-only-key");
        value["dangerousInsecureTransportProtocol"] = json!(true);
        cases.push(value);

        let mut value = with_pubkey("test-only-key");
        value["dangerousAcceptInvalidCerts"] = json!(true);
        cases.push(value);

        let mut value = with_pubkey("test-only-key");
        value["dangerousAcceptInvalidHostnames"] = json!(true);
        cases.push(value);

        let mut value = with_pubkey("test-only-key");
        value["endpoints"] =
            json!(["http://ok-meta.vulpestela.dev/openkorabli/tomatoradar/latest.json"]);
        cases.push(value);

        let mut value = with_pubkey("test-only-key");
        value["endpoints"] = json!([format!("{UPDATE_ENDPOINT}?next=evil")]);
        cases.push(value);

        let mut value = with_pubkey("test-only-key");
        value["endpoints"] = json!([UPDATE_ENDPOINT, "https://evil.example/latest.json"]);
        cases.push(value);

        let mut value = with_pubkey("test-only-key");
        value["windows"]["installMode"] = json!("quiet");
        cases.push(value);

        let mut value = with_pubkey("test-only-key");
        value["windows"]["installerArgs"] = json!(["/S"]);
        cases.push(value);

        let mut value = with_pubkey("test-only-key");
        value["windows"]["installer-args"] = json!(["/S"]);
        cases.push(value);

        let mut value = with_pubkey("test-only-key");
        value["windows"]["install-mode"] = json!("quiet");
        cases.push(value);

        let mut value = with_pubkey("test-only-key");
        value["require-signed-version"] = json!(false);
        cases.push(value);

        let mut value = with_pubkey("test-only-key");
        value["allow-downgrades"] = json!(true);
        cases.push(value);

        let mut value = with_pubkey("test-only-key");
        value["dangerous-insecure-transport-protocol"] = json!(true);
        cases.push(value);

        for case in cases {
            assert!(
                !UpdateSetup::from_plugin_config(Some(&case)).is_configured(),
                "unsafe config accepted: {case}"
            );
        }

        let mut value = with_pubkey("test-only-key");
        value.as_object_mut().expect("object").remove("pubkey");
        assert!(!UpdateSetup::from_plugin_config(Some(&value)).is_configured());

        let mut value = with_pubkey("test-only-key");
        value["windows"]
            .as_object_mut()
            .expect("windows")
            .remove("installMode");
        assert!(
            UpdateSetup::from_plugin_config(Some(&value)).is_configured(),
            "passive is also the plugin default"
        );
    }

    #[test]
    fn install_guard_rejects_stale_double_and_concurrent_work() {
        let mut session = UpdateSession::default();
        assert_eq!(session.begin_install("1.2.0"), Err(UpdateError::Stale));

        session.begin_check().expect("start check");
        assert_eq!(session.begin_check(), Err(UpdateError::Busy));
        assert_eq!(session.begin_install("1.2.0"), Err(UpdateError::Busy));
        session.finish_check();
        assert!(session.set_offer("1.2.0"));

        assert!(session.begin_install("1.2.0").is_ok());
        assert_eq!(session.installing(), Some("1.2.0"));
        assert_eq!(session.begin_install("1.2.0"), Err(UpdateError::Busy));
        assert_eq!(session.begin_check(), Err(UpdateError::Busy));

        session.fail_install();
        assert!(session.installing().is_none());
        assert_eq!(session.offer(), Some("1.2.0"));
        assert_eq!(session.begin_install("1.2.1"), Err(UpdateError::Stale));

        assert!(session.begin_install("1.2.0").is_ok());
        session.finish_install();
        assert!(session.installing().is_none());
        assert!(session.offer().is_none());
        assert_eq!(session.begin_install("1.2.0"), Err(UpdateError::Stale));
        assert_eq!(session.begin_install("1.2.0"), Err(UpdateError::Stale));
    }

    #[test]
    fn delayed_older_offers_do_not_replace_newer_offers() {
        let mut session = UpdateSession::default();
        assert!(session.set_offer("1.3.0"));
        assert!(!session.set_offer("1.2.0"));
        assert_eq!(session.offer(), Some("1.3.0"));
        assert!(session.set_offer("1.3.0"));
        assert!(session.set_offer("1.4.0"));
        assert_eq!(session.offer(), Some("1.4.0"));
        assert!(!session.set_offer("v1.5.0"));
        assert_eq!(session.offer(), Some("1.4.0"));
    }

    #[test]
    fn notes_are_trimmed_and_stay_plain_text() {
        assert_eq!(clean_notes(None), None);
        assert_eq!(clean_notes(Some("  \n ")), None);
        assert_eq!(
            clean_notes(Some("line <b>one</b>\u{0007}\nline two")),
            Some("line <b>one</b>\nline two".to_owned())
        );
        let long = "x".repeat(2500);
        assert_eq!(
            clean_notes(Some(&long)).map(|notes| notes.len()),
            Some(2000)
        );
    }
}
