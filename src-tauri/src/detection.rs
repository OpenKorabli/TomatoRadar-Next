//! Read-only detection of the installed game client and the live region.
//!
//! Nothing here executes a game binary or follows an arbitrary path. Install
//! detection only checks fixed executable names in the selected directory and
//! a bounded number of parents, so a replay folder such as
//! `.../replays/versions/15.4` still resolves its game root. Live region
//! detection reads at most the last 256 KiB of the fixed client log.

use std::fs;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use serde::Serialize;
use tomato_replay::Client;
use tomato_stats::Region;

/// How many parents above the selected folder are inspected.
const MAX_ANCESTOR_DEPTH: usize = 4;
/// Upper bound for one directory listing while looking for markers.
const MAX_MARKER_ENTRIES: usize = 5_000;
/// Only the tail of the client log is read.
const REGION_LOG_BYTES: u64 = 256 * 1024;
const PROFILE_DIRECTORY: &str = "profile";
const CLIENT_RUNNER_LOG: &str = "clientrunner.log";
const WOWS_MARKER: &str = "WorldOfWarships.exe";
const MK_MARKER: &str = "Korabli.exe";

pub(crate) fn has_client_executable(root: &Path, client: Client) -> bool {
    root.join(match client {
        Client::Wargaming => WOWS_MARKER,
        Client::Lesta => MK_MARKER,
    })
    .is_file()
}

/// Result of inspecting a user-selected game root or replay folder.
///
/// `None` means the folder did not contain exactly one known client marker,
/// so the saved fallback client is used.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GameDirectoryInspection {
    /// The detected client, or `None` when detection is ambiguous.
    pub client: Option<Client>,
}

/// Inspects a selected game root or replay folder without touching the network
/// or executing anything.
pub fn inspect_game_directory(root: &Path) -> GameDirectoryInspection {
    let mut wargaming = false;
    let mut lesta = false;
    for directory in search_directories(root) {
        scan_markers(&directory, &mut wargaming, &mut lesta);
    }
    let client = match (wargaming, lesta) {
        (true, false) => Some(Client::Wargaming),
        (false, true) => Some(Client::Lesta),
        // Both or neither leave the choice to the saved fallback.
        _ => None,
    };
    GameDirectoryInspection { client }
}

/// Resolves the client used for live monitoring.
///
/// A unique install marker always wins over the saved preference so a stale
/// mismatched preference cannot select the wrong parser. Without a marker the
/// saved preference remains the manual fallback.
pub fn monitoring_client(detected: Option<Client>, saved: Client) -> Client {
    detected.unwrap_or(saved)
}

/// Returns the live statistics region for one client.
///
/// Lesta always uses `ru` and never reads a log. Wargaming reads
/// `<game-root>/profile/clientrunner.log` only while automatic detection is
/// enabled. Historical replay files never reach this path.
pub fn live_region_for(client: Client, root: &Path, auto: bool) -> Option<Region> {
    match client {
        Client::Lesta => Some(Region::Ru),
        Client::Wargaming if auto => detect_live_region(root),
        Client::Wargaming => None,
    }
}

/// Reads the last supported `Selected realm` line from the client log.
///
/// A missing, unreadable or unrecognized last line returns `None`. An earlier
/// recognized line is never reused, because the last session is the only one
/// that describes the current connection.
pub fn detect_live_region(root: &Path) -> Option<Region> {
    for directory in search_directories(root) {
        let path = directory.join(PROFILE_DIRECTORY).join(CLIENT_RUNNER_LOG);
        if path.is_file() {
            return parse_realm_log(&path);
        }
    }
    None
}

/// Selected directory followed by a bounded chain of parents.
fn search_directories(root: &Path) -> Vec<PathBuf> {
    let mut directories = Vec::with_capacity(MAX_ANCESTOR_DEPTH + 1);
    let mut current = Some(root.to_path_buf());
    while let Some(directory) = current {
        if directories.len() > MAX_ANCESTOR_DEPTH {
            break;
        }
        directories.push(directory.clone());
        current = directory.parent().map(Path::to_path_buf);
    }
    directories
}

fn scan_markers(directory: &Path, wargaming: &mut bool, lesta: &mut bool) {
    let Ok(entries) = fs::read_dir(directory) else {
        return;
    };
    for entry in entries.flatten().take(MAX_MARKER_ENTRIES) {
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if !file_type.is_file() {
            continue;
        }
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        if name.eq_ignore_ascii_case(WOWS_MARKER) {
            *wargaming = true;
        } else if name.eq_ignore_ascii_case(MK_MARKER) {
            *lesta = true;
        }
    }
}

fn parse_realm_log(path: &Path) -> Option<Region> {
    let mut file = fs::File::open(path).ok()?;
    let length = file.metadata().ok()?.len();
    let start = length.saturating_sub(REGION_LOG_BYTES);
    file.seek(SeekFrom::Start(start)).ok()?;
    let mut bytes = Vec::with_capacity(REGION_LOG_BYTES as usize);
    file.take(REGION_LOG_BYTES).read_to_end(&mut bytes).ok()?;
    // Invalid UTF-8 elsewhere in the log must not hide the realm line.
    let text = String::from_utf8_lossy(&bytes);
    let mut detected = None;
    for line in text.split('\n') {
        let line = line.trim();
        let lower = line.to_ascii_lowercase();
        let Some(position) = lower.rfind("selected realm:") else {
            continue;
        };
        let value = &line[position + "selected realm:".len()..];
        // The last occurrence always wins, including an unsupported value.
        detected = Some(region_from_code(value.trim()));
    }
    detected.flatten()
}

/// Maps a realm code to a supported Wargaming region.
///
/// `ru` and `cn` are never accepted here, because this path only describes a
/// World of Warships connection.
fn region_from_code(code: &str) -> Option<Region> {
    match code.to_ascii_lowercase().as_str() {
        "asia" => Some(Region::Asia),
        "eu" => Some(Region::Eu),
        "na" => Some(Region::Na),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(label: &str) -> PathBuf {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system clock")
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "tomato-radar-detection-{label}-{}-{stamp}",
            std::process::id()
        ));
        fs::create_dir_all(&path).expect("create temp directory");
        path
    }

    fn marker(directory: &Path, name: &str) {
        fs::write(directory.join(name), b"not executed").expect("write marker");
    }

    #[test]
    fn selected_game_root_resolves_each_client() {
        let wargaming = temp_dir("wows-root");
        marker(&wargaming, "WorldOfWarships.exe");
        assert_eq!(
            inspect_game_directory(&wargaming).client,
            Some(Client::Wargaming)
        );

        let lesta = temp_dir("mk-root");
        marker(&lesta, "Korabli.exe");
        assert_eq!(inspect_game_directory(&lesta).client, Some(Client::Lesta));

        let _ = fs::remove_dir_all(&wargaming);
        let _ = fs::remove_dir_all(&lesta);
    }

    #[test]
    fn replay_folder_ancestors_resolve_the_game_root() {
        let root = temp_dir("nested");
        marker(&root, "WorldOfWarships.exe");
        let replays = root.join("replays");
        let version = replays.join("versions").join("15.4");
        fs::create_dir_all(&version).expect("create replay folders");

        assert_eq!(
            inspect_game_directory(&replays).client,
            Some(Client::Wargaming)
        );
        assert_eq!(
            inspect_game_directory(&version).client,
            Some(Client::Wargaming)
        );

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn both_or_neither_marker_uses_the_manual_fallback() {
        let both = temp_dir("both");
        marker(&both, "WorldOfWarships.exe");
        marker(&both, "Korabli.exe");
        assert_eq!(inspect_game_directory(&both).client, None);

        let neither = temp_dir("neither");
        fs::write(neither.join("readme.txt"), b"nothing").expect("write unrelated file");
        assert_eq!(inspect_game_directory(&neither).client, None);

        let _ = fs::remove_dir_all(&both);
        let _ = fs::remove_dir_all(&neither);
    }

    #[test]
    fn ancestor_both_markers_also_stay_ambiguous() {
        let root = temp_dir("ancestor-both");
        marker(&root, "WorldOfWarships.exe");
        marker(&root, "Korabli.exe");
        let replay = root.join("replays");
        fs::create_dir_all(&replay).expect("create replay folder");
        assert_eq!(inspect_game_directory(&replay).client, None);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn detection_never_executes_or_modifies_the_selected_folder() {
        let root = temp_dir("no-execution");
        marker(&root, "WorldOfWarships.exe");
        // A directory with an executable name is not a marker.
        fs::create_dir_all(root.join("Korabli.exe")).expect("create decoy folder");
        let before: Vec<_> = fs::read_dir(&root)
            .expect("read root")
            .flatten()
            .map(|entry| entry.file_name())
            .collect();
        let inspection = inspect_game_directory(&root);
        let after: Vec<_> = fs::read_dir(&root)
            .expect("read root")
            .flatten()
            .map(|entry| entry.file_name())
            .collect();
        assert_eq!(inspection.client, Some(Client::Wargaming));
        assert_eq!(before, after);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_unique_marker_overrides_a_mismatched_saved_client() {
        assert_eq!(
            monitoring_client(Some(Client::Wargaming), Client::Lesta),
            Client::Wargaming
        );
        assert_eq!(
            monitoring_client(Some(Client::Lesta), Client::Wargaming),
            Client::Lesta
        );
        assert_eq!(monitoring_client(None, Client::Lesta), Client::Lesta);
    }

    fn write_log(root: &Path, body: &str) {
        let profile = root.join(PROFILE_DIRECTORY);
        fs::create_dir_all(&profile).expect("create profile folder");
        fs::write(profile.join(CLIENT_RUNNER_LOG), body.as_bytes()).expect("write log");
    }

    #[test]
    fn last_realm_line_wins_and_crlf_is_trimmed() {
        let root = temp_dir("realm-last");
        write_log(
            &root,
            "11:00:00 Selected realm: eu\r\n\
             11:01:00 Selected realm: NA\r\n\
             11:02:00 Selected realm: asia \r\n",
        );
        assert_eq!(detect_live_region(&root), Some(Region::Asia));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn unrecognized_last_realm_never_falls_back_to_an_earlier_one() {
        let root = temp_dir("realm-unknown");
        write_log(
            &root,
            "11:00:00 Selected realm: eu\n\
             11:01:00 Selected realm: cn\n",
        );
        assert_eq!(detect_live_region(&root), None);

        write_log(&root, "11:00:00 Selected realm: ru\n");
        assert_eq!(detect_live_region(&root), None);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn missing_log_and_unsupported_labels_return_none() {
        let root = temp_dir("realm-missing");
        assert_eq!(detect_live_region(&root), None);
        write_log(
            &root,
            "11:00:00 selected REALM: asia\n\
             11:01:00 another line\n",
        );
        assert_eq!(detect_live_region(&root), Some(Region::Asia));
        write_log(&root, "11:00:00 Selected region: eu\n");
        assert_eq!(detect_live_region(&root), None);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn invalid_utf8_elsewhere_keeps_the_realm_readable() {
        let root = temp_dir("realm-utf8");
        let profile = root.join(PROFILE_DIRECTORY);
        fs::create_dir_all(&profile).expect("create profile folder");
        let mut body = b"11:00:00 Selected realm: eu\n".to_vec();
        // A lone continuation byte before the next realm line.
        body.extend_from_slice(&[0x80, 0xff, b'\n']);
        body.extend_from_slice(b"11:01:00 Selected realm: na\n");
        fs::write(profile.join(CLIENT_RUNNER_LOG), body).expect("write binary log");
        assert_eq!(detect_live_region(&root), Some(Region::Na));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn only_the_tail_is_read() {
        let root = temp_dir("realm-tail");
        let profile = root.join(PROFILE_DIRECTORY);
        fs::create_dir_all(&profile).expect("create profile folder");
        let mut body = b"11:00:00 Selected realm: eu\n".to_vec();
        body.resize(REGION_LOG_BYTES as usize + 4096, b'x');
        body.extend_from_slice(b"\n11:01:00 Selected realm: na\n");
        fs::write(profile.join(CLIENT_RUNNER_LOG), body).expect("write long log");
        assert_eq!(detect_live_region(&root), Some(Region::Na));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn replay_folder_finds_the_profile_log_in_an_ancestor() {
        let root = temp_dir("realm-nested");
        write_log(&root, "11:00:00 Selected realm: eu\n");
        let replay = root.join("replays").join("versions").join("15.4");
        fs::create_dir_all(&replay).expect("create replay folder");
        assert_eq!(detect_live_region(&replay), Some(Region::Eu));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn region_detection_is_disabled_for_wargaming_and_fixed_for_lesta() {
        let root = temp_dir("realm-client");
        write_log(&root, "11:00:00 Selected realm: eu\n");
        assert_eq!(
            live_region_for(Client::Lesta, &root, true),
            Some(Region::Ru)
        );
        assert_eq!(
            live_region_for(Client::Wargaming, &root, true),
            Some(Region::Eu)
        );
        assert_eq!(live_region_for(Client::Wargaming, &root, false), None);
        assert_eq!(
            live_region_for(Client::Lesta, &root, false),
            Some(Region::Ru)
        );
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn inspect_result_serializes_to_the_ipc_shape() {
        let root = temp_dir("ipc-shape");
        marker(&root, "Korabli.exe");
        let value = serde_json::to_value(inspect_game_directory(&root)).expect("serialize");
        assert_eq!(value, json!({ "client": "lesta" }));
        let empty = serde_json::to_value(GameDirectoryInspection { client: None })
            .expect("serialize empty");
        assert_eq!(empty, json!({ "client": null }));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_new_directory_never_reuses_another_folders_region() {
        let previous = temp_dir("realm-previous");
        write_log(&previous, "11:00:00 Selected realm: eu\n");
        assert_eq!(
            live_region_for(Client::Wargaming, &previous, true),
            Some(Region::Eu)
        );

        let next = temp_dir("realm-next");
        marker(&next, "WorldOfWarships.exe");
        assert_eq!(
            live_region_for(Client::Wargaming, &next, true),
            None,
            "only the selected folder tree may supply a live region"
        );
        assert_eq!(
            live_region_for(Client::Wargaming, &next, false),
            None,
            "manual region mode never reads the log"
        );
        let _ = fs::remove_dir_all(&previous);
        let _ = fs::remove_dir_all(&next);
    }
}
