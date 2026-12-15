use std::collections::hash_map::DefaultHasher;
use std::fs;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, SystemTime};

use serde::Serialize;
use tomato_replay::{Client, ReplayError, Roster};
use tomato_stats::Region;

const MAX_DEPTH: usize = 16;
const MAX_ENTRIES: usize = 100_000;
const PARSE_ATTEMPTS: usize = 5;
const RETRY_DELAY: Duration = Duration::from_millis(100);

/// A newly detected live match.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveMatch {
    /// Stable identity of this roster, used to suppress duplicates.
    pub signature: String,
    /// Parsed participants.
    pub roster: Roster,
    /// Effective live region, when the current poll could determine one.
    pub region: Option<Region>,
}

/// Scans a directory for the newest live roster source.
///
/// For Lesta, only `temp.korablireplay` is a live roster source; an adjacent
/// `tempArenaInfo.json` is metadata for the replay and may be newer than it.
/// For Wargaming, both `temp.wowsreplay` and `tempArenaInfo.json` are sources.
///
/// Returns `None` when no source exists, when the newest source is still
/// incomplete, or when its roster matches `previous`. A zero-length or partial
/// file is normal while a battle is starting, so it is not reported as an
/// error; the next poll retries it.
pub fn poll_live_once(
    directory: &Path,
    client: Client,
    previous: Option<&str>,
    auto_region: bool,
) -> Result<Option<LiveMatch>, String> {
    if !directory.is_dir() {
        return Err(format!("监控目录不存在或不可访问：{}", directory.display()));
    }
    let Some(path) = latest_candidate(directory, client) else {
        return Ok(None);
    };
    if fs::metadata(&path)
        .map(|metadata| metadata.len() == 0)
        .unwrap_or(false)
    {
        return Ok(None);
    }
    let roster = match parse_with_retry(&path, client) {
        Ok(roster) => roster,
        // A file that is still being written, was replaced between directory
        // enumeration and parsing, or uses a layout that is not a roster is
        // simply not ready yet. Reporting it every two seconds would be noisy
        // and must not clear the roster already on screen.
        Err(ReplayError::Incomplete(_) | ReplayError::Unsupported(_) | ReplayError::Invalid(_)) => {
            return Ok(None)
        }
        Err(ReplayError::Io(source)) if source.kind() == std::io::ErrorKind::NotFound => {
            return Ok(None)
        }
        Err(ReplayError::Io(_)) => return Ok(None),
    };
    let region = crate::detection::live_region_for(client, directory, auto_region);
    let signature = roster_signature(&roster);
    let dedup = dedup_signature(&signature, region);
    if previous == Some(dedup.as_str()) || previous == Some(signature.as_str()) {
        return Ok(None);
    }
    Ok(Some(LiveMatch {
        signature,
        roster,
        region,
    }))
}

/// Dedup key that also changes when the detected region changes.
///
/// The public `signature` stays roster-only so existing callers keep their
/// stable identity; the interface compares this key when it passes `previous`.
pub fn dedup_signature(signature: &str, region: Option<Region>) -> String {
    format!(
        "{signature}:{}",
        region.map(Region::code).unwrap_or_default()
    )
}

/// Returns a stable hash that changes when the roster or battle changes.
pub fn roster_signature(roster: &Roster) -> String {
    let mut hasher = DefaultHasher::new();
    (roster.client as u8).hash(&mut hasher);
    roster.player_name.hash(&mut hasher);
    roster.match_group.hash(&mut hasher);
    roster.date_time.hash(&mut hasher);
    roster.map_name.hash(&mut hasher);
    roster.players.len().hash(&mut hasher);
    for player in &roster.players {
        player.name.hash(&mut hasher);
        player.clan.hash(&mut hasher);
        player.ship_id.hash(&mut hasher);
        player.account_id.hash(&mut hasher);
        player.team_id.hash(&mut hasher);
        (player.relation as u8).hash(&mut hasher);
    }
    format!("{:016x}", hasher.finish())
}

/// Polls while re-checking the install marker on the native side.
///
/// The saved client is only a fallback. A unique marker in the monitored
/// folder tree always drives the parser, even if an older interface call still
/// passes a mismatched saved preference.
pub fn poll_live_once_detected(
    directory: &Path,
    saved_client: Client,
    previous: Option<&str>,
    auto_region: bool,
) -> Result<Option<LiveMatch>, String> {
    let detected = crate::detection::inspect_game_directory(directory).client;
    let client = crate::detection::monitoring_client(detected, saved_client);
    poll_live_once(directory, client, previous, auto_region)
}

fn parse_with_retry(path: &Path, client: Client) -> Result<Roster, ReplayError> {
    let mut last_error = None;
    for attempt in 0..PARSE_ATTEMPTS {
        if attempt > 0 {
            thread::sleep(RETRY_DELAY);
        }
        match tomato_replay::parse_file(path, client) {
            Ok(roster) => return Ok(roster),
            Err(error) => {
                let retry = retryable(&error);
                last_error = Some(error);
                if !retry {
                    break;
                }
            }
        }
    }
    Err(last_error.expect("at least one parse attempt runs"))
}

fn retryable(error: &ReplayError) -> bool {
    !matches!(error, ReplayError::Unsupported(_))
}

fn latest_candidate(directory: &Path, client: Client) -> Option<PathBuf> {
    // Installed games can have hundreds of thousands of files outside replays.
    // Keep the original root for log and localization lookup.
    let replays = directory.join("replays");
    let directory =
        if crate::detection::has_client_executable(directory, client) && replays.is_dir() {
            replays.as_path()
        } else {
            directory
        };
    let mut best: Option<(SystemTime, PathBuf)> = None;
    let mut stack = vec![(directory.to_path_buf(), 0usize)];
    let mut visited = 0usize;

    while let Some((current, depth)) = stack.pop() {
        if depth > MAX_DEPTH {
            continue;
        }
        let Ok(entries) = fs::read_dir(&current) else {
            continue;
        };
        for entry in entries.flatten() {
            visited += 1;
            if visited > MAX_ENTRIES {
                return best.map(|(_, path)| path);
            }
            let Ok(file_type) = entry.file_type() else {
                continue;
            };
            if file_type.is_symlink() {
                continue;
            }
            let path = entry.path();
            if file_type.is_dir() {
                stack.push((path, depth + 1));
                continue;
            }
            if !file_type.is_file() || !is_candidate(&path, client) {
                continue;
            }
            let Ok(modified) = entry.metadata().and_then(|meta| meta.modified()) else {
                continue;
            };
            if best.as_ref().is_none_or(|(time, _)| modified > *time) {
                best = Some((modified, path));
            }
        }
    }
    best.map(|(_, path)| path)
}

fn is_candidate(path: &Path, client: Client) -> bool {
    let Some(name) = path.file_name().and_then(|value| value.to_str()) else {
        return false;
    };
    match client {
        Client::Wargaming => {
            name.eq_ignore_ascii_case("temp.wowsreplay")
                || name.eq_ignore_ascii_case("tempArenaInfo.json")
        }
        Client::Lesta => name.eq_ignore_ascii_case("temp.korablireplay"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tomato_replay::{Player, Relation};

    fn roster(date: &str) -> Roster {
        Roster {
            client: Client::Wargaming,
            player_name: Some("自己".to_owned()),
            match_group: Some("battle".to_owned()),
            date_time: Some(date.to_owned()),
            map_name: Some("spaces/1".to_owned()),
            players: vec![Player {
                name: "自己".to_owned(),
                clan: None,
                ship_id: Some("3542328112".to_owned()),
                account_id: None,
                team_id: Some(0),
                relation: Relation::SelfPlayer,
            }],
        }
    }

    #[test]
    fn signature_changes_when_only_clan_data_arrives() {
        let mut live = roster("14.12.2026 08:00:00");
        let initial = roster_signature(&live);
        live.players[0].clan = Some(tomato_replay::Clan {
            tag: "ABC".to_owned(),
            id: None,
            color: None,
        });
        assert_ne!(initial, roster_signature(&live));
    }

    #[test]
    fn signatures_change_with_the_battle() {
        let first = roster_signature(&roster("14.12.2026 08:00:00"));
        let same = roster_signature(&roster("14.12.2026 08:00:00"));
        let next = roster_signature(&roster("14.12.2026 08:20:00"));
        assert_eq!(first, same);
        assert_ne!(first, next);
    }

    #[test]
    fn live_match_serializes_its_additive_region_field() {
        let value = serde_json::to_value(LiveMatch {
            signature: "abc".to_owned(),
            roster: roster("14.12.2026 08:00:00"),
            region: Some(Region::Eu),
        })
        .expect("serialize live match");
        assert_eq!(value["region"], "eu");
        let unknown = serde_json::to_value(LiveMatch {
            signature: "abc".to_owned(),
            roster: roster("14.12.2026 08:00:00"),
            region: None,
        })
        .expect("serialize live match");
        assert_eq!(unknown["region"], serde_json::Value::Null);
    }
}
