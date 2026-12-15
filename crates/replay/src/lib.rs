//! Standalone parser for World of Warships and Lesta replay metadata.
//!
//! The crate reads replay containers and arena metadata, including optional
//! clan fields in the opening WoWs arena packet. It never imports game code
//! or constructs Python objects. Reads and decompression are bounded.
//!
//! Supported inputs:
//!
//! - Wargaming `tempArenaInfo.json` files and `.wowsreplay` containers whose
//!   first length-prefixed block contains arena JSON.
//! - Lesta `temp.korablireplay` / final `.korablireplay` files with the embedded
//!   `[12 32 34 11]` header and `playersPublicInfo` block.
//! - Lesta live and legacy files whose roster only exists in zlib-compressed
//!   MessagePack arena records.
//!
//! The live MK layout uses keyed MessagePack records. Records are merged by
//! signed identifier, so a roster can grow and reveal ships over several
//! writes without losing fields or creating duplicates. Legacy key layouts are
//! still accepted as a narrow fallback. Unrecognized layouts are reported as
//! [`ReplayError::Unsupported`].
//!
//! ```no_run
//! use std::path::Path;
//! use tomato_replay::{parse_file, Client};
//!
//! let roster = parse_file(Path::new("battle.wowsreplay"), Client::Wargaming)?;
//! println!("{} players", roster.players.len());
//! # Ok::<(), tomato_replay::ReplayError>(())
//! ```

#![forbid(unsafe_code)]

mod arena;
mod binary;
mod lesta;
mod msgpack;
mod wargaming;
mod wows_arena;

use std::fmt;
use std::fs::File;
use std::io::Read;
use std::path::Path;

use serde::{Deserialize, Serialize};

/// Maximum number of bytes read from a replay file.
pub(crate) const MAX_INPUT_BYTES: usize = 512 * 1024 * 1024;
/// Maximum size of one replay block.
pub(crate) const MAX_BLOCK_BYTES: usize = 64 * 1024 * 1024;
/// Maximum number of blocks declared by a replay header.
pub(crate) const MAX_BLOCKS: u32 = 64;
/// Maximum decompressed size of a single compressed arena payload.
pub(crate) const MAX_DECOMPRESSED_BLOCK: usize = 32 * 1024 * 1024;
/// Maximum total decompressed output inspected per replay.
pub(crate) const MAX_TOTAL_DECOMPRESSED: usize = 256 * 1024 * 1024;
/// Maximum number of inflate attempts while scanning for compressed payloads.
pub(crate) const MAX_INFLATE_ATTEMPTS: usize = 16_384;
/// Maximum number of embedded replay headers inspected.
pub(crate) const MAX_MAGIC_CANDIDATES: usize = 32;
/// Maximum size of a neighboring `tempArenaInfo.json` used as a self hint.
pub(crate) const MAX_NEIGHBOR_BYTES: usize = 8 * 1024 * 1024;
/// Maximum number of participants accepted from one replay.
pub(crate) const MAX_PLAYERS: usize = 10_000;

/// Replay producer whose metadata format is being read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Client {
    /// Wargaming (World of Warships).
    #[serde(alias = "Wargaming")]
    Wargaming,
    /// Lesta (Мир кораблей).
    #[serde(alias = "Lesta")]
    Lesta,
}

/// Relationship of a roster entry to the recording player.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Relation {
    /// The recording player.
    #[serde(alias = "SelfPlayer")]
    SelfPlayer,
    /// A player on the recording player's team.
    #[serde(alias = "Ally")]
    Ally,
    /// A player on the opposing team.
    #[serde(alias = "Enemy")]
    Enemy,
    /// The relationship could not be determined.
    #[serde(alias = "Unknown")]
    Unknown,
}

/// Clan membership at the time of the match.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Clan {
    /// Short tag without brackets.
    pub tag: String,
    /// Clan identifier, when available.
    pub id: Option<String>,
    /// Packed RGB color used by the client.
    pub color: Option<u32>,
}

impl Clan {
    fn from_fields(tag: &str, id: Option<i64>, color: Option<i64>) -> Option<Self> {
        let tag = tag.trim();
        if !(2..=5).contains(&tag.len())
            || !tag
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
        {
            return None;
        }
        Some(Self {
            tag: tag.to_owned(),
            id: id.filter(|n| *n > 0).map(|n| n.to_string()),
            color: color
                .filter(|n| (1..=0xffffff).contains(n))
                .map(|n| n as u32),
        })
    }
}

/// One participant in a replay roster.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Player {
    /// Player or bot name exactly as stored in the replay.
    pub name: String,
    /// Recorded clan, independent of account and nickname lookups.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clan: Option<Clan>,
    /// Ship identifier as a decimal string, when the source provides one.
    #[serde(default)]
    pub ship_id: Option<String>,
    /// Account identifier as a decimal string, when the source provides one.
    ///
    /// Wargaming arena metadata contains vehicle ids but no account ids; the
    /// vehicle id is deliberately not reused here.
    #[serde(default)]
    pub account_id: Option<String>,
    /// Team identifier from the source, when one is available.
    #[serde(default)]
    pub team_id: Option<i64>,
    /// Relationship to the recording player.
    pub relation: Relation,
}

/// Metadata and participant roster decoded from a replay.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Roster {
    /// Replay producer whose format was parsed.
    pub client: Client,
    /// Recording player's name, when the source provides one.
    #[serde(default)]
    pub player_name: Option<String>,
    /// Match group, such as `battle`, when the source provides one.
    #[serde(default)]
    pub match_group: Option<String>,
    /// Match timestamp exactly as stored in the source.
    #[serde(default)]
    pub date_time: Option<String>,
    /// Map name, when the source provides one.
    #[serde(default)]
    pub map_name: Option<String>,
    /// Participants in source order.
    pub players: Vec<Player>,
}

/// Failure while opening, reading, or decoding replay metadata.
#[derive(Debug)]
pub enum ReplayError {
    /// The replay was recognized but a required block is not complete.
    ///
    /// This is expected for a live battle file that is still being written.
    Incomplete(String),
    /// The replay layout or client variant is not supported.
    Unsupported(String),
    /// The replay is structurally invalid or contains malformed metadata.
    Invalid(String),
    /// The replay file could not be opened or read.
    Io(std::io::Error),
}

impl fmt::Display for ReplayError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Incomplete(message) => write!(formatter, "incomplete replay: {message}"),
            Self::Unsupported(message) => write!(formatter, "unsupported replay: {message}"),
            Self::Invalid(message) => write!(formatter, "invalid replay: {message}"),
            Self::Io(error) => write!(formatter, "failed to read replay: {error}"),
        }
    }
}

impl std::error::Error for ReplayError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            _ => None,
        }
    }
}

/// Parses replay bytes into a roster.
///
/// `client` selects the producer-specific layout. The function never reads
/// neighboring files. Use [`parse_file`] to pair WoWs live files or identify
/// the recording player using the adjacent Lesta arena metadata.
///
/// # Errors
///
/// Returns [`ReplayError::Incomplete`] when a recognized replay is truncated,
/// [`ReplayError::Unsupported`] when the layout is unknown or contains no
/// usable roster, [`ReplayError::Invalid`] when the data is malformed, and
/// [`ReplayError::Io`] only for file operations (never from this function).
pub fn parse_bytes(data: &[u8], client: Client) -> Result<Roster, ReplayError> {
    parse_bytes_with_hints(data, client, &Hints::default())
}

/// Reads and parses a replay file into a roster.
///
/// For WoWs live files, pair `tempArenaInfo.json` with the opening packets in
/// `temp.wowsreplay` when available. A bare stream requires the JSON roster.
/// For Lesta replays, a sibling `tempArenaInfo.json` is read when present and
/// used only to identify the recording player. The roster itself always comes
/// from the replay file.
///
/// # Errors
///
/// Returns the same errors as [`parse_bytes`], plus [`ReplayError::Io`] when the
/// requested file or a required live roster cannot be opened or read.
pub fn parse_file(path: &Path, client: Client) -> Result<Roster, ReplayError> {
    if client == Client::Wargaming {
        if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
            let is_json = name.eq_ignore_ascii_case("tempArenaInfo.json");
            if is_json || name.eq_ignore_ascii_case("temp.wowsreplay") {
                return wargaming::parse_live(path, is_json);
            }
        }
    }
    let data = read_limited(path, MAX_INPUT_BYTES)?;
    let hints = neighbor_hints(path, client);
    parse_bytes_with_hints(&data, client, &hints)
}

/// Self hints that may come from an adjacent live `tempArenaInfo.json`.
#[derive(Debug, Default, Clone)]
pub(crate) struct Hints {
    pub(crate) player_names: Vec<String>,
    pub(crate) account_ids: Vec<String>,
    pub(crate) player_name: Option<String>,
    pub(crate) match_group: Option<String>,
    pub(crate) date_time: Option<String>,
    pub(crate) map_name: Option<String>,
}

fn parse_bytes_with_hints(
    data: &[u8],
    client: Client,
    hints: &Hints,
) -> Result<Roster, ReplayError> {
    if data.len() > MAX_INPUT_BYTES {
        return Err(ReplayError::Invalid(format!(
            "replay data is too large: {} bytes (limit {MAX_INPUT_BYTES} bytes)",
            data.len()
        )));
    }
    let roster = match client {
        Client::Wargaming => wargaming::parse(data)?,
        Client::Lesta => lesta::parse(data, hints)?,
    };
    if roster.players.is_empty() {
        return Err(ReplayError::Unsupported(
            "replay contains no player roster".to_owned(),
        ));
    }
    Ok(roster)
}

fn read_limited(path: &Path, limit: usize) -> Result<Vec<u8>, ReplayError> {
    let file = File::open(path).map_err(ReplayError::Io)?;
    let metadata = file.metadata().map_err(ReplayError::Io)?;
    if metadata.len() > limit as u64 {
        return Err(ReplayError::Invalid(format!(
            "replay file is too large: {} bytes (limit {limit} bytes)",
            metadata.len()
        )));
    }
    let capacity = usize::try_from(metadata.len()).unwrap_or(limit);
    let mut data = Vec::with_capacity(capacity.min(limit));
    file.take(limit as u64 + 1)
        .read_to_end(&mut data)
        .map_err(ReplayError::Io)?;
    if data.len() > limit {
        return Err(ReplayError::Invalid(format!(
            "replay file grew beyond the {limit}-byte read limit"
        )));
    }
    Ok(data)
}

fn neighbor_hints(path: &Path, client: Client) -> Hints {
    if client != Client::Lesta {
        return Hints::default();
    }
    let Some(parent) = path.parent() else {
        return Hints::default();
    };
    let Ok(data) = read_limited(&parent.join("tempArenaInfo.json"), MAX_NEIGHBOR_BYTES) else {
        return Hints::default();
    };
    arena::hints_from_json(&data).unwrap_or_default()
}
