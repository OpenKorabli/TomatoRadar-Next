pub mod catalog;
mod commands;
pub mod detection;
pub mod monitor;
pub mod preferences;
pub mod profile_links;
pub mod replay;
pub mod ships;
pub mod update;
#[cfg(windows)]
pub mod window_shape;

use std::path::PathBuf;
use std::sync::atomic::AtomicBool;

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
    pub updates: update::UpdateManager,
}

/// Starts the desktop application.
pub fn run() {
    let builder = tauri::Builder::default().plugin(tauri_plugin_dialog::init());
    #[cfg(windows)]
    let builder = builder.plugin(tauri_plugin_updater::Builder::new().build());
    builder
        .setup(|app| {
            let config_dir = app.path().app_config_dir()?;
            let preferences = preferences::load(&config_dir);
            let updater_config = app.config().plugins.0.get("updater").cloned();
            app.manage(AppState {
                network_enabled: AtomicBool::new(preferences.network_enabled),
                stats: StatsService::new()?,
                config_dir,
                updates: update::UpdateManager::new(update::UpdateSetup::from_plugin_config(
                    updater_config.as_ref(),
                )),
            });
            #[cfg(windows)]
            if let Some(window) = app.get_webview_window("main") {
                let _ = window_shape::apply_metro_corners_to_main(&window);
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::open_replay,
            commands::poll_live,
            commands::inspect_game_directory,
            commands::player_stats,
            commands::pick_replay_file,
            commands::pick_directory,
            commands::load_preferences,
            commands::save_preferences,
            commands::ship_catalog,
            commands::catalog_info,
            commands::refresh_catalog,
            commands::open_player_profile,
            update::check_update,
            update::install_update
        ])
        .run(tauri::generate_context!())
        .expect("error while running TomatoRadar");
}
