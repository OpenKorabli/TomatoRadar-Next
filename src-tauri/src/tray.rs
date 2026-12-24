//! Native system tray, localized tray labels and shared window close routing.
//!
//! The tray is one persistent native Tauri tray built from the application
//! icon. Its labels are fixed native strings selected from the seven supported
//! locales, never arbitrary interface text. The frontend reports the resolved
//! locale and the actual monitoring state, and the right-click menu reflects
//! both immediately. Left click on the tray icon restores the main window on
//! button release.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use serde::Serialize;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, WebviewWindow};

use crate::preferences::{CloseBehavior, Language};
use crate::AppState;

/// Prefix shared by every tray menu item id.
const MENU_OPEN_APP: &str = "tray-open-app";
const MENU_TOGGLE_MONITOR: &str = "tray-toggle-monitor";
const MENU_OPEN_REPLAY: &str = "tray-open-replay";
const MENU_QUIT: &str = "tray-quit";

/// Native menu order, from top to bottom.
pub const MENU_ORDER: [&str; 4] = [
    MENU_OPEN_APP,
    MENU_TOGGLE_MONITOR,
    MENU_OPEN_REPLAY,
    MENU_QUIT,
];

/// Event names shared with the Svelte interface.
pub const EVENT_CLOSE_REQUESTED: &str = "close-requested";
pub const EVENT_TOGGLE_MONITOR: &str = "tray-toggle-monitor";
pub const EVENT_OPEN_REPLAY: &str = "tray-open-replay";
pub const EVENT_MONITOR_TICK: &str = "monitor-tick";

/// The seven fixed tray locales.
pub const LOCALES: [&str; 7] = ["zh-CN", "zh-TW", "en", "ja", "de", "es", "ru"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TrayLabels {
    pub tooltip: &'static str,
    pub open_app: &'static str,
    pub enable_monitor: &'static str,
    pub disable_monitor: &'static str,
    pub open_replay: &'static str,
    pub quit: &'static str,
}

/// Normalizes any locale-like tag to one of the seven fixed tray locales.
pub fn normalize_locale(locale: Option<&str>) -> &'static str {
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

/// Resolves the tray locale from a persisted interface language.
pub fn resolve_locale(language: Language) -> &'static str {
    match language {
        Language::Auto => system_locale(),
        Language::ZhCn => "zh-CN",
        Language::ZhTw => "zh-TW",
        Language::En => "en",
        Language::Ja => "ja",
        Language::De => "de",
        Language::Es => "es",
        Language::Ru => "ru",
    }
}

#[cfg(windows)]
fn system_locale() -> &'static str {
    // SAFETY: GetUserDefaultUILanguage takes no arguments and returns the
    // current user's Windows UI language id.
    let language_id = unsafe { windows::Win32::Globalization::GetUserDefaultUILanguage() };
    let primary = language_id & 0x03ff;
    let sublanguage = language_id >> 10;
    match primary {
        // Traditional Chinese: Taiwan, Hong Kong and Macao.
        0x04 if matches!(sublanguage, 1 | 3 | 5) => "zh-TW",
        0x04 => "zh-CN",
        0x09 => "en",
        0x11 => "ja",
        0x07 => "de",
        0x0a => "es",
        0x19 => "ru",
        _ => "en",
    }
}

#[cfg(not(windows))]
fn system_locale() -> &'static str {
    for candidate in ["LANG", "LC_ALL", "LC_MESSAGES"] {
        if let Ok(value) = std::env::var(candidate) {
            if let Some(locale) = supported_prefix(&value) {
                return locale;
            }
        }
    }
    "en"
}

#[cfg(not(windows))]
fn supported_prefix(value: &str) -> Option<&'static str> {
    let value = value.to_ascii_lowercase();
    if value.starts_with("zh") {
        if ["hant", "tw", "hk", "mo"]
            .iter()
            .any(|part| value.contains(part))
        {
            return Some("zh-TW");
        }
        return Some("zh-CN");
    }
    for supported in ["en", "ja", "de", "es", "ru"] {
        if value.starts_with(supported) {
            return Some(supported);
        }
    }
    None
}

/// Returns the fixed tray strings for one locale.
pub fn labels(locale: &str) -> TrayLabels {
    match normalize_locale(Some(locale)) {
        "zh-TW" => TrayLabels {
            tooltip: "番茄雷達 · Tomato Radar",
            open_app: "開啟應用",
            enable_monitor: "開啟自動監控",
            disable_monitor: "關閉自動監控",
            open_replay: "開啟重播",
            quit: "結束應用",
        },
        "en" => TrayLabels {
            tooltip: "Tomato Radar",
            open_app: "Open application",
            enable_monitor: "Enable automatic monitoring",
            disable_monitor: "Disable automatic monitoring",
            open_replay: "Open replay",
            quit: "Exit application",
        },
        "ja" => TrayLabels {
            tooltip: "Tomato Radar",
            open_app: "アプリを開く",
            enable_monitor: "自動監視を有効にする",
            disable_monitor: "自動監視を無効にする",
            open_replay: "リプレイを開く",
            quit: "アプリを終了",
        },
        "de" => TrayLabels {
            tooltip: "Tomato Radar",
            open_app: "Anwendung öffnen",
            enable_monitor: "Automatische Überwachung aktivieren",
            disable_monitor: "Automatische Überwachung deaktivieren",
            open_replay: "Replay öffnen",
            quit: "Anwendung beenden",
        },
        "es" => TrayLabels {
            tooltip: "Tomato Radar",
            open_app: "Abrir aplicación",
            enable_monitor: "Activar monitoreo automático",
            disable_monitor: "Desactivar monitoreo automático",
            open_replay: "Abrir repetición",
            quit: "Salir de la aplicación",
        },
        "ru" => TrayLabels {
            tooltip: "Tomato Radar",
            open_app: "Открыть приложение",
            enable_monitor: "Включить автоматическое отслеживание",
            disable_monitor: "Отключить автоматическое отслеживание",
            open_replay: "Открыть реплей",
            quit: "Выйти из приложения",
        },
        _ => TrayLabels {
            tooltip: "番茄雷达 · Tomato Radar",
            open_app: "打开应用",
            enable_monitor: "开启自动监控",
            disable_monitor: "关闭自动监控",
            open_replay: "打开回放",
            quit: "退出应用",
        },
    }
}

/// Picks the monitoring menu label from the actual running state.
pub fn monitoring_label(locale: &str, running: bool) -> &'static str {
    let labels = labels(locale);
    if running {
        labels.disable_monitor
    } else {
        labels.enable_monitor
    }
}

/// The outcome of one ordinary main-window close request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CloseDecision {
    /// Ask with the localized close choice. The window must stay visible.
    Prompt { tray_available: bool },
    /// Hide to the tray without asking.
    Hide,
    /// Exit directly without asking.
    Exit,
}

/// Routes every ordinary close request through the same decision.
///
/// The interface never chooses the route on its own. A saved `tray` behavior
/// still asks when the native tray is unavailable, so the window can never be
/// hidden without a working tray.
pub fn close_decision(behavior: CloseBehavior, tray_available: bool) -> CloseDecision {
    match behavior {
        CloseBehavior::Ask => CloseDecision::Prompt { tray_available },
        CloseBehavior::Tray if tray_available => CloseDecision::Hide,
        CloseBehavior::Tray => CloseDecision::Prompt {
            tray_available: false,
        },
        CloseBehavior::Exit => CloseDecision::Exit,
    }
}

/// Whether the native ticker should nudge guarded live polling.
pub fn monitor_tick_due(monitoring_active: bool, hidden: bool, minimized: bool) -> bool {
    monitoring_active && (hidden || minimized)
}

struct TrayControls {
    icon: TrayIcon,
    open_app: MenuItem<tauri::Wry>,
    toggle_monitor: MenuItem<tauri::Wry>,
    open_replay: MenuItem<tauri::Wry>,
    quit: MenuItem<tauri::Wry>,
}

/// Native tray availability and the state mirrored by its menu.
#[derive(Default)]
pub struct TrayState {
    available: AtomicBool,
    monitoring_active: AtomicBool,
    locale: Mutex<Option<String>>,
    controls: Mutex<Option<TrayControls>>,
}

impl TrayState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn available(&self) -> bool {
        self.available.load(Ordering::SeqCst)
    }

    pub fn monitoring_active(&self) -> bool {
        self.monitoring_active.load(Ordering::SeqCst)
    }

    pub fn locale(&self) -> &'static str {
        let locale = self
            .locale
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        match locale.as_deref() {
            Some(value) => normalize_locale(Some(value)),
            None => "zh-CN",
        }
    }

    /// Updates the locale and monitoring state and refreshes every native
    /// label. A failed tray initialization leaves this a no-op for the UI.
    pub fn sync(&self, locale: &str, monitoring_active: bool) {
        let locale = normalize_locale(Some(locale));
        *self
            .locale
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(locale.to_owned());
        self.monitoring_active
            .store(monitoring_active, Ordering::SeqCst);
        let controls = self
            .controls
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let Some(controls) = controls.as_ref() else {
            return;
        };
        let labels = labels(locale);
        let _ = controls.icon.set_tooltip(Some(labels.tooltip));
        let _ = controls.open_app.set_text(labels.open_app);
        let _ = controls
            .toggle_monitor
            .set_text(monitoring_label(locale, monitoring_active));
        let _ = controls.open_replay.set_text(labels.open_replay);
        let _ = controls.quit.set_text(labels.quit);
    }
}

/// Shows, unminimizes and focuses the main window.
pub fn reveal_main(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

/// Explicit application exit that never goes through an ordinary close
/// request. It also works while the window is hidden or a close prompt is up.
pub fn request_exit(app: &AppHandle) {
    if let Some(state) = app.try_state::<AppState>() {
        state.exiting.store(true, Ordering::SeqCst);
        state.lan_share.stop();
    }
    app.exit(0);
}

pub fn hide_main(app: &AppHandle) -> Result<(), String> {
    let state = app.state::<AppState>();
    if !state.tray.available() {
        return Err("tray-unavailable".to_owned());
    }
    let Some(window) = app.get_webview_window("main") else {
        return Err("window-unavailable".to_owned());
    };
    window
        .hide()
        .map_err(|error| format!("window-hide-failed: {error}"))
}

/// Attaches the single native close intercept shared by the custom title bar,
/// Alt+F4 and taskbar or system close requests.
pub fn attach_close_handler(window: &WebviewWindow) {
    let app = window.app_handle().clone();
    window.on_window_event(move |event| {
        let tauri::WindowEvent::CloseRequested { api, .. } = event else {
            return;
        };
        let state = app.state::<AppState>();
        // Explicit exits and the signed updater's own installation lifecycle
        // keep their existing path and never open a close prompt.
        if state.exiting.load(Ordering::SeqCst) || state.updating.load(Ordering::SeqCst) {
            return;
        }
        match close_decision(state.close_behavior(), state.tray.available()) {
            CloseDecision::Prompt { tray_available } => {
                api.prevent_close();
                reveal_main(&app);
                let _ = app.emit(EVENT_CLOSE_REQUESTED, ClosePrompt { tray_available });
            }
            CloseDecision::Hide => {
                api.prevent_close();
                if let Some(window) = app.get_webview_window("main") {
                    let _ = window.hide();
                }
            }
            CloseDecision::Exit => {
                api.prevent_close();
                request_exit(&app);
            }
        }
    });
}

#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
struct ClosePrompt {
    tray_available: bool,
}

/// Builds the one persistent tray and stores its native controls in state.
/// Failure is reported as an unavailable tray, never as a startup failure.
pub fn init(app: &AppHandle, locale: &str, monitoring_active: bool) {
    {
        let state = app.state::<AppState>();
        state
            .tray
            .monitoring_active
            .store(monitoring_active, Ordering::SeqCst);
        *state
            .tray
            .locale
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) =
            Some(normalize_locale(Some(locale)).to_owned());
    }
    match build_tray(app, locale, monitoring_active) {
        Ok(controls) => {
            let state = app.state::<AppState>();
            *state
                .tray
                .controls
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(controls);
            state.tray.available.store(true, Ordering::SeqCst);
        }
        Err(error) => {
            eprintln!("TomatoRadar tray initialization failed: {error}");
            let state = app.state::<AppState>();
            state.tray.available.store(false, Ordering::SeqCst);
        }
    }
}

fn build_tray(
    app: &AppHandle,
    locale: &str,
    monitoring_active: bool,
) -> Result<TrayControls, String> {
    let labels = labels(locale);
    let open_app = MenuItem::with_id(app, MENU_OPEN_APP, labels.open_app, true, None::<&str>)
        .map_err(|error| error.to_string())?;
    let toggle_monitor = MenuItem::with_id(
        app,
        MENU_TOGGLE_MONITOR,
        monitoring_label(locale, monitoring_active),
        true,
        None::<&str>,
    )
    .map_err(|error| error.to_string())?;
    let open_replay = MenuItem::with_id(
        app,
        MENU_OPEN_REPLAY,
        labels.open_replay,
        true,
        None::<&str>,
    )
    .map_err(|error| error.to_string())?;
    let quit = MenuItem::with_id(app, MENU_QUIT, labels.quit, true, None::<&str>)
        .map_err(|error| error.to_string())?;
    let menu = Menu::with_items(app, &[&open_app, &toggle_monitor, &open_replay, &quit])
        .map_err(|error| error.to_string())?;
    let icon = app
        .default_window_icon()
        .cloned()
        .ok_or_else(|| "missing application icon".to_owned())?;
    let tray = TrayIconBuilder::with_id("tomato-radar-tray")
        .icon(icon)
        .tooltip(labels.tooltip)
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            MENU_OPEN_APP => reveal_main(app),
            MENU_TOGGLE_MONITOR => {
                let _ = app.emit(EVENT_TOGGLE_MONITOR, ());
            }
            MENU_OPEN_REPLAY => {
                reveal_main(app);
                let _ = app.emit(EVENT_OPEN_REPLAY, ());
            }
            MENU_QUIT => request_exit(app),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                reveal_main(tray.app_handle());
            }
        })
        .build(app)
        .map_err(|error| error.to_string())?;
    Ok(TrayControls {
        icon: tray,
        open_app,
        toggle_monitor,
        open_replay,
        quit,
    })
}

/// Starts the native hidden-window ticker. It emits a tick only while live
/// monitoring is active and the main window is hidden or minimized, so the
/// guarded frontend poll runs even when WebView2 throttles its own timers.
pub fn spawn_monitor_ticker(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_secs(2)).await;
            let state = app.state::<AppState>();
            if !state.tray.monitoring_active() {
                continue;
            }
            let Some(window) = app.get_webview_window("main") else {
                continue;
            };
            let hidden = matches!(window.is_visible(), Ok(false));
            let minimized = matches!(window.is_minimized(), Ok(true));
            if monitor_tick_due(true, hidden, minimized) {
                let _ = app.emit(EVENT_MONITOR_TICK, ());
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_locale_has_complete_distinct_tray_copy() {
        for locale in LOCALES {
            let copy = labels(locale);
            assert!(!copy.tooltip.trim().is_empty(), "{locale} tooltip");
            assert!(!copy.open_app.trim().is_empty(), "{locale} open");
            assert!(!copy.enable_monitor.trim().is_empty(), "{locale} enable");
            assert!(!copy.disable_monitor.trim().is_empty(), "{locale} disable");
            assert!(!copy.open_replay.trim().is_empty(), "{locale} replay");
            assert!(!copy.quit.trim().is_empty(), "{locale} quit");
            assert_ne!(copy.enable_monitor, copy.disable_monitor, "{locale}");
            assert_ne!(
                monitoring_label(locale, true),
                monitoring_label(locale, false),
                "{locale} toggle"
            );
        }
        assert_eq!(labels("zh-CN").open_app, "打开应用");
        assert_eq!(labels("zh-TW").open_replay, "開啟重播");
        assert_eq!(labels("en").quit, "Exit application");
        assert_eq!(labels("ja").open_app, "アプリを開く");
        assert_eq!(labels("de").open_replay, "Replay öffnen");
        assert_eq!(labels("es").open_app, "Abrir aplicación");
        assert_eq!(labels("ru").quit, "Выйти из приложения");
        assert_eq!(labels("zh-CN").tooltip, "番茄雷达 · Tomato Radar");
        assert_eq!(labels("zh-TW").tooltip, "番茄雷達 · Tomato Radar");
        assert_eq!(labels("en").tooltip, "Tomato Radar");
    }

    #[test]
    fn locale_normalization_handles_system_tags_and_unknown_values() {
        assert_eq!(normalize_locale(None), "zh-CN");
        assert_eq!(normalize_locale(Some("zh-CN")), "zh-CN");
        assert_eq!(normalize_locale(Some("zh-Hant-HK")), "zh-TW");
        assert_eq!(normalize_locale(Some("zh-TW")), "zh-TW");
        assert_eq!(normalize_locale(Some("en-US")), "en");
        assert_eq!(normalize_locale(Some("ja-JP")), "ja");
        assert_eq!(normalize_locale(Some("de-AT")), "de");
        assert_eq!(normalize_locale(Some("es-MX")), "es");
        assert_eq!(normalize_locale(Some("ru-RU")), "ru");
        assert_eq!(normalize_locale(Some("fr-FR")), "zh-CN");
        assert_eq!(normalize_locale(Some("")), "zh-CN");
    }

    #[test]
    fn saved_language_selects_a_fixed_tray_locale() {
        assert_eq!(resolve_locale(Language::ZhCn), "zh-CN");
        assert_eq!(resolve_locale(Language::ZhTw), "zh-TW");
        assert_eq!(resolve_locale(Language::En), "en");
        assert_eq!(resolve_locale(Language::Ja), "ja");
        assert_eq!(resolve_locale(Language::De), "de");
        assert_eq!(resolve_locale(Language::Es), "es");
        assert_eq!(resolve_locale(Language::Ru), "ru");
        assert!(LOCALES.contains(&resolve_locale(Language::Auto)));
    }

    #[test]
    fn menu_order_is_fixed() {
        assert_eq!(
            MENU_ORDER,
            [
                "tray-open-app",
                "tray-toggle-monitor",
                "tray-open-replay",
                "tray-quit"
            ]
        );
    }

    #[test]
    fn close_routing_never_hides_without_a_working_tray() {
        assert_eq!(
            close_decision(CloseBehavior::Ask, true),
            CloseDecision::Prompt {
                tray_available: true
            }
        );
        assert_eq!(
            close_decision(CloseBehavior::Ask, false),
            CloseDecision::Prompt {
                tray_available: false
            }
        );
        assert_eq!(
            close_decision(CloseBehavior::Tray, true),
            CloseDecision::Hide
        );
        assert_eq!(
            close_decision(CloseBehavior::Tray, false),
            CloseDecision::Prompt {
                tray_available: false
            }
        );
        assert_eq!(
            close_decision(CloseBehavior::Exit, true),
            CloseDecision::Exit
        );
        assert_eq!(
            close_decision(CloseBehavior::Exit, false),
            CloseDecision::Exit
        );
    }

    #[test]
    fn ticker_only_nudges_active_hidden_or_minimized_monitoring() {
        assert!(monitor_tick_due(true, true, false));
        assert!(monitor_tick_due(true, false, true));
        assert!(!monitor_tick_due(true, false, false));
        assert!(!monitor_tick_due(false, true, true));
    }

    #[test]
    fn tray_state_syncs_locale_and_running_state_without_native_controls() {
        let state = TrayState::new();
        assert!(!state.available());
        assert!(!state.monitoring_active());
        state.sync("de-AT", true);
        assert_eq!(state.locale(), "de");
        assert!(state.monitoring_active());
        state.sync("zh-Hant-HK", false);
        assert_eq!(state.locale(), "zh-TW");
        assert!(!state.monitoring_active());
        state.sync("unknown", true);
        assert_eq!(state.locale(), "zh-CN");
        assert!(state.monitoring_active());
    }
}
