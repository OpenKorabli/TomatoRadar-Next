//! Installed production clients and user-saved monitoring folders.
use std::collections::HashSet;
use std::path::Path;

use gamecenter_locate::{GameCenterBrand, GameInstance, InstallSource};
use serde::Serialize;
use tomato_replay::Client;

use crate::detection::{has_client_executable, inspect_game_directory};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
enum Source {
    Wgc,
    Lgc,
    Steam,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Directory {
    path: String,
    client: Option<Client>,
    source: Option<Source>,
    available: bool,
}

#[derive(Default, Debug, Serialize)]
pub struct DirectoryList {
    directories: Vec<Directory>,
    partial: bool,
}

// Preserve the path users chose, including a specific replay subdirectory.
fn path_key(path: &str) -> String {
    path.replace('/', "\\")
        .trim_end_matches('\\')
        .to_lowercase()
}

pub fn normalize_saved(paths: &mut Vec<String>, active: Option<&str>) {
    let mut seen = HashSet::new();
    paths.retain_mut(|path| {
        if path.trim().is_empty() || !seen.insert(path_key(path)) {
            return false;
        }
        if let Some(active) = active.filter(|active| path_key(active) == path_key(path)) {
            *path = active.to_owned();
        }
        true
    });
    if let Some(active) = active.filter(|s| !s.trim().is_empty() && !seen.contains(&path_key(s))) {
        paths.insert(0, active.to_owned());
    }
}

fn production(game: &GameInstance) -> Option<(Client, Source)> {
    use GameCenterBrand::{Lgc, Wgc};
    use InstallSource::{GameCenter, Steam};
    if game.is_test {
        return None;
    }
    match (
        game.source,
        game.app_id.to_ascii_uppercase().as_str(),
        game.steam_app_id,
    ) {
        (GameCenter(Wgc), "WOWS.WW.PRODUCTION", None) => Some((Client::Wargaming, Source::Wgc)),
        (GameCenter(Lgc), "MK.RU.PRODUCTION", None) => Some((Client::Lesta, Source::Lgc)),
        (Steam, "WOWS.WW.PRODUCTION", Some(552990)) => Some((Client::Wargaming, Source::Steam)),
        (Steam, "MK.RU.PRODUCTION", Some(3114940)) => Some((Client::Lesta, Source::Steam)),
        _ => None,
    }
}

impl DirectoryList {
    fn add_games(&mut self, games: gamecenter_locate::Result<Vec<GameInstance>>) {
        let Ok(games) = games else {
            self.partial = true;
            return;
        };
        for game in games {
            let Some((client, source)) = production(&game) else {
                continue;
            };
            let Some(path) = game.install_dir.to_str() else {
                continue;
            };
            if !game.install_dir.is_absolute() || !has_client_executable(&game.install_dir, client)
            {
                continue;
            }
            let key = path_key(path);
            if let Some(existing) = self
                .directories
                .iter_mut()
                .find(|item| path_key(&item.path) == key)
            {
                // A Steam installation may also be registered with a launcher.
                if existing.source.is_none() || source == Source::Steam {
                    existing.source = Some(source);
                    existing.client = Some(client);
                }
            } else {
                self.directories.push(Directory {
                    path: path.to_owned(),
                    client: Some(client),
                    source: Some(source),
                    available: true,
                });
            }
        }
    }
}

/// Run each launcher independently so a malformed preferences file cannot hide Steam.
pub fn discover(mut saved: Vec<String>) -> DirectoryList {
    normalize_saved(&mut saved, None);
    let mut list = DirectoryList::default();
    for path in saved {
        let root = Path::new(&path);
        let available = root.is_dir();
        let client = if available {
            inspect_game_directory(root).client
        } else {
            None
        };
        list.directories.push(Directory {
            path,
            client,
            source: None,
            available,
        });
    }
    match gamecenter_locate::locate_game_centers() {
        Ok(centers) => {
            for center in centers {
                if matches!(center.brand, GameCenterBrand::Wgc | GameCenterBrand::Lgc) {
                    list.add_games(gamecenter_locate::locate_game_center_games(&center));
                }
            }
        }
        Err(_) => list.partial = true,
    }
    list.add_games(gamecenter_locate::locate_steam_games());
    list
}

#[cfg(test)]
mod tests {
    use super::*;
    use gamecenter_locate::{AppIdInfo, GameCenterBrand::*, InstallSource::*};
    use std::path::PathBuf;

    fn game(source: InstallSource, id: &str, steam_app_id: Option<u32>) -> GameInstance {
        let parsed = AppIdInfo::parse(id);
        GameInstance {
            title: parsed.title,
            source,
            install_dir: PathBuf::new(),
            app_id: parsed.raw,
            branch: parsed.branch,
            is_test: parsed.is_test,
            version: None,
            steam_app_id,
        }
    }

    #[test]
    fn only_supported_production_installs() {
        let wg = "WOWS.WW.PRODUCTION";
        let mk = "MK.RU.PRODUCTION";
        for (instance, client, source) in [
            (
                game(GameCenter(Wgc), wg, None),
                Client::Wargaming,
                Source::Wgc,
            ),
            (game(GameCenter(Lgc), mk, None), Client::Lesta, Source::Lgc),
            (
                game(Steam, wg, Some(552990)),
                Client::Wargaming,
                Source::Steam,
            ),
            (game(Steam, mk, Some(3114940)), Client::Lesta, Source::Steam),
        ] {
            assert_eq!(production(&instance), Some((client, source)));
        }
        for other in [
            game(GameCenter(Wgc), "WOWS.PT.PRODUCTION", None),
            game(GameCenter(Lgc), "MK.RU.TEST", None),
            game(GameCenter(Cn360), "WOWS.CN.PRODUCTION", None),
            game(GameCenter(Wgc), "WOT.WW.PRODUCTION", None),
            game(Steam, wg, Some(1407200)),
            game(Steam, mk, Some(552990)),
        ] {
            assert_eq!(production(&other), None);
        }
    }

    #[test]
    fn keeps_distinct_subfolders_and_restores_the_active_path() {
        let mut saved = vec![
            r"C:\Games\WoWs".into(),
            "c:/games/wows/".into(),
            String::new(),
            r"C:\Games\WoWs\replays".into(),
        ];
        normalize_saved(&mut saved, Some(r"D:\MK"));
        assert_eq!(
            saved,
            [r"D:\MK", r"C:\Games\WoWs", r"C:\Games\WoWs\replays"]
        );
        normalize_saved(&mut saved, Some(r"d:\Mk"));
        assert_eq!(saved[0], r"d:\Mk");
    }

    #[test]
    fn merges_steam_with_launcher_and_skips_stale_installations_after_a_failed_source() {
        let path = std::env::temp_dir().join(format!("radar-dirs-{}", std::process::id()));
        std::fs::create_dir_all(&path).unwrap();
        let mut list = DirectoryList::default();
        list.add_games(Err(gamecenter_locate::LocateError::Io {
            path: path.clone(),
            source: std::io::ErrorKind::NotFound.into(),
        }));
        let mut gc = game(GameCenter(Lgc), "MK.RU.PRODUCTION", None);
        gc.install_dir = path.clone();
        list.add_games(Ok(vec![gc.clone()]));
        assert!(list.directories.is_empty());
        std::fs::write(path.join("Korabli.exe"), b"").unwrap();
        let mut steam = game(Steam, "MK.RU.PRODUCTION", Some(3114940));
        steam.install_dir = path.clone();
        list.add_games(Ok(vec![gc, steam]));
        assert!(list.partial);
        assert_eq!(list.directories.len(), 1);
        assert_eq!(list.directories[0].source, Some(Source::Steam));
        std::fs::remove_file(path.join("Korabli.exe")).unwrap();
        std::fs::remove_dir(path).unwrap();
    }

    #[test]
    #[ignore = "reads locally installed game launchers"]
    fn local_discovery() {
        println!("{:#?}", discover(Vec::new()));
    }
}
