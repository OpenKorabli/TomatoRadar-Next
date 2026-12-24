pub mod catalog;
mod commands;
pub mod detection;
pub mod directories;
pub mod feedback;
pub mod game_text;
pub mod game_text_download;
pub mod game_text_mirrors;
pub mod game_text_store;
pub mod lan_share;
pub mod monitor;
pub mod preferences;
pub mod profile_links;
pub mod progress;
pub mod replay;
pub mod ships;
pub mod tray;
#[cfg(all(feature = "direct-updater", not(feature = "msix")))]
pub mod update;
#[cfg(windows)]
pub mod window_shape;

use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::Mutex;

use tauri::Manager;
use tomato_stats::StatsService;

/// Shared application state.
pub struct AppState {
    /// Whether the user allowed network requests for player statistics.
    pub network_enabled: AtomicBool,
    /// Shared statistics client with its own concurrency limit and cache.
    pub stats: StatsService,
    /// Directory that stores `preferences.json`.
    pub config_dir: PathBuf,
    /// Native signed-update channel state.
    #[cfg(all(feature = "direct-updater", not(feature = "msix")))]
    pub updates: update::UpdateManager,
    /// Cached read-only game text inventories.
    pub game_text: game_text::GameTextCache,
    /// Shared routing state for every ordinary main-window close request.
    pub close_behavior: Mutex<preferences::CloseBehavior>,
    /// Set only by an explicit application exit.
    pub exiting: AtomicBool,
    /// Set while the signed updater owns the shutdown path.
    pub updating: AtomicBool,
    /// Native tray availability and the labels mirrored by its menu.
    pub tray: tray::TrayState,
    /// Optional read-only LAN companion web server.
    pub lan_share: lan_share::LanShareManager,
}

impl AppState {
    /// Reads the saved close route for a native close request.
    pub fn close_behavior(&self) -> preferences::CloseBehavior {
        *self
            .close_behavior
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Applies a successfully saved close route immediately.
    pub fn set_close_behavior(&self, behavior: preferences::CloseBehavior) {
        *self
            .close_behavior
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = behavior;
    }
}

/// Starts the desktop application.
pub fn run() {
    let builder = tauri::Builder::default();
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    let builder = builder.plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
        tray::reveal_main(app);
    }));
    let builder = builder.plugin(tauri_plugin_dialog::init());
    #[cfg(all(windows, feature = "direct-updater", not(feature = "msix")))]
    let builder = builder.plugin(tauri_plugin_updater::Builder::new().build());
    builder
        .setup(|app| {
            let config_dir = app.path().app_config_dir()?;
            let preferences = preferences::load(&config_dir);
            #[cfg(all(feature = "direct-updater", not(feature = "msix")))]
            let updater_config = app.config().plugins.0.get("updater").cloned();
            let game_text = game_text::GameTextCache::for_config_dir(config_dir.clone());
            let tray_locale = tray::resolve_locale(preferences.language);
            let tray_monitoring = preferences.monitor_enabled && preferences.game_root.is_some();
            let lan_share = lan_share::LanShareManager::new();
            if preferences.lan_share_enabled {
                if let Ok(status) = lan_share.configure(
                    true,
                    preferences.lan_share_port,
                    preferences.lan_share_token.clone(),
                ) {
                    if preferences.lan_share_token.is_none() {
                        if let Some(token) = status.token {
                            let mut updated = preferences.clone();
                            updated.lan_share_token = Some(token);
                            let _ = preferences::save(&config_dir, &updated);
                        }
                    }
                }
            } else if let Some(ref token) = preferences.lan_share_token {
                let _ = lan_share.configure(false, preferences.lan_share_port, Some(token.clone()));
            }
            app.manage(AppState {
                network_enabled: AtomicBool::new(preferences.network_enabled),
                stats: StatsService::new()?,
                config_dir,
                #[cfg(all(feature = "direct-updater", not(feature = "msix")))]
                updates: update::UpdateManager::new(update::UpdateSetup::from_plugin_config(
                    updater_config.as_ref(),
                )),
                game_text,
                close_behavior: Mutex::new(preferences.close_behavior),
                exiting: AtomicBool::new(false),
                updating: AtomicBool::new(false),
                tray: tray::TrayState::new(),
                lan_share,
            });
            tray::init(app.handle(), tray_locale, tray_monitoring);
            if let Some(window) = app.get_webview_window("main") {
                tray::attach_close_handler(&window);
            }
            #[cfg(windows)]
            if let Some(window) = app.get_webview_window("main") {
                let _ = window_shape::apply_metro_corners_to_main(&window);
            }
            tray::spawn_monitor_ticker(app.handle().clone());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::open_replay,
            commands::poll_live,
            commands::inspect_game_directory,
            commands::list_game_directories,
            commands::player_stats,
            commands::pick_replay_file,
            commands::pick_directory,
            commands::load_preferences,
            commands::save_preferences,
            commands::ship_catalog,
            commands::game_text,
            commands::game_text_status,
            commands::set_game_text_sources,
            commands::get_game_text_mirror_priorities,
            commands::set_game_text_mirror_priority,
            commands::download_game_text,
            commands::download_game_text_batch,
            commands::import_game_text,
            commands::import_game_text_files,
            commands::delete_game_text,
            commands::check_game_text_updates,
            commands::auto_update_game_text,
            commands::catalog_info,
            commands::refresh_catalog,
            commands::open_player_profile,
            commands::show_main_window,
            commands::hide_main_window,
            commands::quit_app,
            commands::sync_tray,
            commands::open_feedback_link,
            commands::open_about_link,
            commands::store_managed_updates,
            commands::lan_share_status,
            commands::lan_share_configure,
            commands::lan_share_rotate_token,
            commands::lan_share_update_snapshot,
            #[cfg(all(feature = "direct-updater", not(feature = "msix")))]
            update::check_update,
            #[cfg(all(feature = "direct-updater", not(feature = "msix")))]
            update::install_update
        ])
        .run(tauri::generate_context!())
        .expect("error while running TomatoRadar");
}
