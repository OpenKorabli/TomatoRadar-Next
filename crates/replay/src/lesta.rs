use std::collections::HashMap;

use flate2::{Decompress, FlushDecompress, Status};

use crate::arena::{self, ArenaMeta};
use crate::binary;
use crate::msgpack;
use crate::{
    Clan, Client, Hints, Player, Relation, ReplayError, Roster, MAX_BLOCKS, MAX_BLOCK_BYTES,
    MAX_DECOMPRESSED_BLOCK, MAX_INFLATE_ATTEMPTS, MAX_MAGIC_CANDIDATES, MAX_PLAYERS,
    MAX_TOTAL_DECOMPRESSED,
};

pub(crate) fn parse(data: &[u8], hints: &Hints) -> Result<Roster, ReplayError> {
    if arena::looks_like_json(data) {
        return arena::parse_arena_json(data, Client::Lesta, hints, None);
    }

    match locate_header(data) {
        Ok(Some(located)) => parse_with_header(data, &located, hints),
        Ok(None) => match live_players(data) {
            Some(players) => Ok(arena::assemble_roster(
                Client::Lesta,
                ArenaMeta::default(),
                players,
                hints,
            )),
            None => Err(ReplayError::Unsupported(
                "not a recognized Lesta replay: no embedded replay header or compressed arena roster"
                    .to_owned(),
            )),
        },
        // A live file may still expose its arena payload even when the prefix
        // header is truncated, so try the compressed fallback before failing.
        Err(error) => match live_players(data) {
            Some(players) => Ok(arena::assemble_roster(
                Client::Lesta,
                ArenaMeta::default(),
                players,
                hints,
            )),
            None => Err(error),
        },
    }
}

struct HeaderBlocks<'a> {
    block_count: u32,
    complete: usize,
    block0: Option<&'a [u8]>,
    block1: Option<&'a [u8]>,
}

struct LocatedHeader<'a> {
    blocks: HeaderBlocks<'a>,
    meta: ArenaMeta,
}

fn locate_header(data: &[u8]) -> Result<Option<LocatedHeader<'_>>, ReplayError> {
    let mut position = 0;
    let mut candidates = 0;
    let mut incomplete = None;
    let mut invalid = None;

    while let Some(relative) = binary::find_magic(&data[position..]) {
        let start = position + relative;
        candidates += 1;
        if candidates > MAX_MAGIC_CANDIDATES {
            break;
        }
        let rest = &data[start..];
        if rest.len() < 8 {
            incomplete = Some(ReplayError::Incomplete(format!(
                "replay header at byte {start} is truncated"
            )));
            position = start + 4;
            continue;
        }
        let block_count = binary::read_u32_le(rest, 4).expect("8-byte check guarantees a u32");
        if block_count == 0 || block_count > MAX_BLOCKS {
            invalid = Some(ReplayError::Invalid(format!(
                "replay header at byte {start} declares {block_count} blocks (limit {MAX_BLOCKS})"
            )));
            position = start + 4;
            continue;
        }
        if rest.len() < 12 {
            incomplete = Some(ReplayError::Incomplete(format!(
                "replay metadata length at byte {start} is truncated"
            )));
            position = start + 4;
            continue;
        }
        let first_len = binary::read_u32_le(rest, 8).expect("12-byte check guarantees a u32");
        if first_len as usize > MAX_BLOCK_BYTES {
            invalid = Some(ReplayError::Invalid(format!(
                "replay metadata block at byte {start} declares {first_len} bytes (limit {MAX_BLOCK_BYTES})"
            )));
            position = start + 4;
            continue;
        }
        let first_end = 12usize.checked_add(first_len as usize);
        if first_end.is_none_or(|end| end > rest.len()) {
            incomplete = Some(ReplayError::Incomplete(format!(
                "replay metadata block at byte {start} is truncated (declared {first_len} bytes, have {})",
                rest.len().saturating_sub(12)
            )));
            position = start + 4;
            continue;
        }

        let blocks = match parse_blocks(rest, block_count) {
            Ok(blocks) => blocks,
            Err(error) => {
                invalid = Some(error);
                position = start + 4;
                continue;
            }
        };
        let meta = match blocks.block0 {
            Some(block) if !block.is_empty() => match parse_meta(block) {
                Ok(meta) => meta,
                Err(error) => {
                    invalid = Some(error);
                    position = start + 4;
                    continue;
                }
            },
            _ => ArenaMeta::default(),
        };
        return Ok(Some(LocatedHeader { blocks, meta }));
    }

    if let Some(error) = incomplete {
        Err(error)
    } else if let Some(error) = invalid {
        Err(error)
    } else {
        Ok(None)
    }
}

fn parse_blocks(data: &[u8], block_count: u32) -> Result<HeaderBlocks<'_>, ReplayError> {
    let mut offset = 8usize;
    let mut complete = 0usize;
    let mut block0 = None;
    let mut block1 = None;

    for index in 0..block_count as usize {
        let Some(length_end) = offset.checked_add(4) else {
            break;
        };
        if length_end > data.len() {
            break;
        }
        let length = binary::read_u32_le(data, offset).expect("length header is in range");
        offset = length_end;
        if length as usize > MAX_BLOCK_BYTES {
            if index == 0 {
                return Err(ReplayError::Invalid(format!(
                    "replay metadata block declares {length} bytes (limit {MAX_BLOCK_BYTES})"
                )));
            }
            break;
        }
        let Some(block_end) = offset.checked_add(length as usize) else {
            break;
        };
        if block_end > data.len() {
            break;
        }
        let block = &data[offset..block_end];
        match index {
            0 => block0 = Some(block),
            1 => block1 = Some(block),
            _ => {}
        }
        offset = block_end;
        complete += 1;
    }

    Ok(HeaderBlocks {
        block_count,
        complete,
        block0,
        block1,
    })
}

fn parse_with_header(
    data: &[u8],
    located: &LocatedHeader<'_>,
    hints: &Hints,
) -> Result<Roster, ReplayError> {
    let blocks = &located.blocks;
    let mut block1_error = None;
    let mut block1_empty = false;
    let mut block1_empty_roster = false;

    if let Some(block1) = blocks.block1 {
        if block1.iter().all(|byte| byte.is_ascii_whitespace()) {
            block1_empty = true;
        } else {
            match parse_public_info(block1) {
                Ok(players) if !players.is_empty() => {
                    return Ok(arena::assemble_roster(
                        Client::Lesta,
                        located.meta.clone(),
                        players,
                        hints,
                    ));
                }
                Ok(_) => block1_empty_roster = true,
                Err(error) => block1_error = Some(error),
            }
        }
    }

    if let Some(players) = live_players(data) {
        return Ok(arena::assemble_roster(
            Client::Lesta,
            located.meta.clone(),
            players,
            hints,
        ));
    }

    if blocks.complete == 0 {
        return Err(ReplayError::Incomplete(
            "replay metadata block is not complete".to_owned(),
        ));
    }
    if blocks.block_count > 1 && blocks.complete < 2 {
        return Err(ReplayError::Incomplete(format!(
            "playersPublicInfo block is incomplete ({} of {} blocks complete)",
            blocks.complete, blocks.block_count
        )));
    }
    if block1_empty || block1_empty_roster {
        return Err(ReplayError::Unsupported(
            "Lesta replay has an empty playersPublicInfo block and no compressed arena roster; the settlement roster may still be written, retry after the file is rewritten"
                .to_owned(),
        ));
    }
    if let Some(error) = block1_error {
        return Err(error);
    }
    Err(ReplayError::Unsupported(
        "Lesta replay contains no decodable player roster".to_owned(),
    ))
}

fn parse_meta(block: &[u8]) -> Result<ArenaMeta, ReplayError> {
    let value = arena::parse_json(block)?;
    if !value.is_object() {
        return Err(ReplayError::Invalid(
            "replay metadata must be a JSON object".to_owned(),
        ));
    }
    Ok(ArenaMeta::from_json(&value))
}

fn parse_public_info(block: &[u8]) -> Result<Vec<Player>, ReplayError> {
    let value = arena::parse_json(block)?;
    let object = value.as_object().ok_or_else(|| {
        ReplayError::Invalid("playersPublicInfo block must be a JSON object".to_owned())
    })?;
    let public = object
        .get("playersPublicInfo")
        .ok_or_else(|| {
            ReplayError::Invalid(
                "playersPublicInfo block has no playersPublicInfo object".to_owned(),
            )
        })?
        .as_object()
        .ok_or_else(|| {
            ReplayError::Invalid("playersPublicInfo field is not a JSON object".to_owned())
        })?;
    if public.len() > MAX_PLAYERS {
        return Err(ReplayError::Invalid(format!(
            "playersPublicInfo contains {} entries (limit {MAX_PLAYERS})",
            public.len()
        )));
    }

    let mut players = Vec::with_capacity(public.len());
    for (key, entry) in public {
        let Some(values) = entry.as_array() else {
            continue;
        };
        if values.len() < 8 {
            continue;
        }
        let Some(name) = values
            .get(1)
            .and_then(serde_json::Value::as_str)
            .filter(|name| !name.is_empty())
        else {
            continue;
        };
        let team_id = values
            .get(6)
            .and_then(arena::json_i64_value)
            .filter(|team| *team >= 0);
        let ship_id = values.get(7).and_then(arena::json_id_value);
        let account_id = if arena::is_signed_id(key) {
            Some(key.clone())
        } else {
            values.first().and_then(arena::json_signed_id_value)
        };
        players.push(Player {
            clan: values[3].as_str().and_then(|tag| {
                Clan::from_fields(
                    tag,
                    arena::json_i64_value(&values[2]),
                    arena::json_i64_value(&values[4]),
                )
            }),
            name: name.to_owned(),
            ship_id,
            account_id,
            team_id,
            relation: Relation::Unknown,
        });
    }
    Ok(players)
}

/// One decoded MessagePack record before the live stream schema is known.
///
/// The newest MK layout and the legacy layout use different integer keys for
/// names, ships, and teams. A record can also be sparse and carry only the
/// fields that changed. Keeping every recognized candidate field and resolving
/// the schema after all streams have been merged avoids guessing from a
/// neighboring key or from an adjacent record.
#[derive(Debug, Default)]
struct RawRecord {
    id: Option<i64>,
    clan_tag: Option<String>,
    clan_id: Option<i64>,
    clan_color: Option<i64>,
    human_name: Option<String>,
    bot_name: Option<String>,
    legacy_name: Option<String>,
    ship40: Option<i64>,
    ship30: Option<i64>,
    ship38: Option<i64>,
    team42: Option<i64>,
    team32: Option<i64>,
    observed32: Option<i64>,
    observed30: Option<i64>,
    recognized: bool,
}

impl RawRecord {
    fn from_pairs(pairs: &[msgpack::Value]) -> Self {
        let mut record = Self::default();
        for pair in pairs {
            let msgpack::Value::Array(fields) = pair else {
                continue;
            };
            if fields.len() < 2 {
                continue;
            }
            let Some(key) = value_i64(&fields[0]) else {
                continue;
            };
            let value = &fields[1];
            match key {
                0 => record.id = value_i64(value),
                6 => record.clan_color = value_i64(value),
                7 => record.clan_id = value_i64(value),
                8 => record.clan_tag = text_value(value),
                25 => {
                    if let Some(name) = text_value(value) {
                        record.bot_name = Some(name);
                        record.recognized = true;
                    }
                }
                29 => {
                    if let Some(name) = text_value(value) {
                        record.legacy_name = Some(name);
                        record.recognized = true;
                    }
                }
                30 => {
                    if let Some(team) = observed_team(value) {
                        record.observed30 = Some(team);
                        record.recognized = true;
                    } else if let Some(ship) = value_i64(value) {
                        record.ship30 = Some(ship);
                        record.recognized = true;
                    }
                }
                31 => {
                    if let Some(name) = text_value(value) {
                        record.human_name = Some(name);
                        record.recognized = true;
                    }
                }
                32 => {
                    if let Some(team) = observed_team(value) {
                        record.observed32 = Some(team);
                        record.recognized = true;
                    } else if let Some(team) = value_i64(value) {
                        record.team32 = Some(team);
                        record.recognized = true;
                    }
                }
                38 => {
                    if let Some(ship) = value_i64(value) {
                        record.ship38 = Some(ship);
                        record.recognized = true;
                    }
                }
                40 => {
                    if let Some(ship) = value_i64(value) {
                        record.ship40 = Some(ship);
                        record.recognized = true;
                    }
                }
                42 => {
                    if let Some(team) = value_i64(value) {
                        record.team42 = Some(team);
                        record.recognized = true;
                    }
                }
                _ => {}
            }
        }
        record.recognized |=
            record.clan_tag.is_some() || record.clan_id.is_some() || record.clan_color.is_some();
        record
    }
}

#[derive(Debug)]
struct Candidate {
    id: i64,
    clan_tag: Option<String>,
    clan_id: Option<i64>,
    clan_color: Option<i64>,
    human_name: Option<String>,
    bot_name: Option<String>,
    legacy_name: Option<String>,
    ship40: Option<i64>,
    ship30: Option<i64>,
    ship38: Option<i64>,
    team42: Option<i64>,
    team32: Option<i64>,
    observed32: Option<i64>,
    observed30: Option<i64>,
}

impl Candidate {
    fn new(id: i64) -> Self {
        Self {
            id,
            clan_tag: None,
            clan_id: None,
            clan_color: None,
            human_name: None,
            bot_name: None,
            legacy_name: None,
            ship40: None,
            ship30: None,
            ship38: None,
            team42: None,
            team32: None,
            observed32: None,
            observed30: None,
        }
    }

    fn merge(&mut self, raw: RawRecord) {
        if raw.clan_tag.is_some() {
            self.clan_tag = raw.clan_tag;
        }
        self.clan_id = raw.clan_id.or(self.clan_id);
        self.clan_color = raw.clan_color.or(self.clan_color);
        if let Some(name) = raw.human_name {
            self.human_name = Some(name);
        }
        if let Some(name) = raw.bot_name {
            self.bot_name = Some(name);
        }
        if let Some(name) = raw.legacy_name {
            self.legacy_name = Some(name);
        }
        if raw.ship40.is_some() {
            self.ship40 = raw.ship40;
        }
        if raw.ship30.is_some() {
            self.ship30 = raw.ship30;
        }
        if raw.ship38.is_some() {
            self.ship38 = raw.ship38;
        }
        if raw.team42.is_some() {
            self.team42 = raw.team42;
        }
        if raw.team32.is_some() {
            self.team32 = raw.team32;
        }
        if raw.observed32.is_some() {
            self.observed32 = raw.observed32;
        }
        if raw.observed30.is_some() {
            self.observed30 = raw.observed30;
        }
    }

    fn into_player(self) -> Option<Player> {
        // Key 8 has a different meaning for bots and older record layouts.
        let clan = self
            .clan_tag
            .as_deref()
            .filter(|_| self.id > 0 && self.human_name.is_some())
            .and_then(|tag| Clan::from_fields(tag, self.clan_id, self.clan_color));
        // The same identifier can appear in several progressive updates. The
        // schema is selected from the name key that the record actually used,
        // never from a numeric field that happens to be nearby.
        let (name, ship, team) = if let Some(name) = self.human_name {
            (name, self.ship40, self.team42.or(self.observed32))
        } else if let Some(name) = self.bot_name {
            (name, self.ship30, self.team32.or(self.observed32))
        } else {
            let name = self.legacy_name?;
            (
                name,
                self.ship38,
                self.observed30.or(self.ship40).or(self.team42),
            )
        };
        if self.id == 0 || name.is_empty() {
            return None;
        }
        Some(Player {
            name,
            clan,
            ship_id: ship.filter(|ship| *ship > 0).map(|ship| ship.to_string()),
            account_id: Some(self.id.to_string()),
            team_id: team.filter(|team| *team >= 0),
            relation: Relation::Unknown,
        })
    }
}

#[derive(Default)]
struct Accumulator {
    candidates: Vec<Candidate>,
    index: HashMap<i64, usize>,
}

impl Accumulator {
    fn absorb(&mut self, root: &msgpack::Value) {
        let msgpack::Value::Array(records) = root else {
            return;
        };
        if records.len() > MAX_PLAYERS.saturating_mul(4) {
            return;
        }
        for record in records {
            let msgpack::Value::Array(pairs) = record else {
                continue;
            };
            if pairs.len() > 256 {
                continue;
            }
            let raw = RawRecord::from_pairs(pairs);
            let (Some(id), true) = (raw.id, raw.recognized) else {
                continue;
            };
            if let Some(position) = self.index.get(&id).copied() {
                self.candidates[position].merge(raw);
            } else if self.candidates.len() < MAX_PLAYERS {
                self.index.insert(id, self.candidates.len());
                let mut candidate = Candidate::new(id);
                candidate.merge(raw);
                self.candidates.push(candidate);
            }
        }
    }

    fn finish(self) -> Option<Vec<Player>> {
        let players: Vec<Player> = self
            .candidates
            .into_iter()
            .filter_map(Candidate::into_player)
            .collect();
        if players.is_empty() {
            None
        } else {
            Some(players)
        }
    }
}

/// Decodes every complete zlib (or, for old samples, deflate) arena block in a
/// live MK stream and merges the records by signed identifier.
///
/// The live file can contain many unrelated compressed values and late updates
/// far into a multi-megabyte file. Complete streams are skipped by their
/// compressed size, failed candidates advance one byte, and both the number of
/// attempts and the total decompressed output are bounded.
fn live_players(data: &[u8]) -> Option<Vec<Player>> {
    let mut accumulator = Accumulator::default();
    let mut position = 0usize;
    let mut attempts = 0usize;
    let mut total_decompressed = 0usize;

    while position + 1 < data.len() {
        let Some(relative) = find_zlib(&data[position..]) else {
            break;
        };
        position = position.saturating_add(relative);
        if attempts >= MAX_INFLATE_ATTEMPTS {
            break;
        }
        attempts += 1;

        if let Some((block, consumed)) = try_inflate(data, position) {
            total_decompressed = total_decompressed.saturating_add(block.len());
            if total_decompressed > MAX_TOTAL_DECOMPRESSED {
                break;
            }
            if let Ok(root) = msgpack::decode(&block) {
                accumulator.absorb(&root);
            }
            position = position.saturating_add(consumed.max(1));
        } else {
            position += 1;
        }
    }

    accumulator.finish()
}

fn find_zlib(data: &[u8]) -> Option<usize> {
    data.windows(2)
        .position(|window| window[0] == 0x78 && matches!(window[1], 0x01 | 0x5e | 0x9c | 0xda))
}

fn try_inflate(data: &[u8], offset: usize) -> Option<(Vec<u8>, usize)> {
    inflate(data, offset, true).or_else(|| inflate(data, offset, false))
}

fn inflate(data: &[u8], offset: usize, zlib_header: bool) -> Option<(Vec<u8>, usize)> {
    let input = data.get(offset..)?;
    let mut decompress = Decompress::new(zlib_header);
    let mut output = Vec::new();
    let mut buffer = [0u8; 64 * 1024];

    loop {
        let before_in = decompress.total_in() as usize;
        let before_out = decompress.total_out() as usize;
        let status =
            match decompress.decompress(&input[before_in..], &mut buffer, FlushDecompress::None) {
                Ok(status) => status,
                Err(_) => return None,
            };

        let produced = decompress.total_out() as usize - before_out;
        if output.len().saturating_add(produced) > MAX_DECOMPRESSED_BLOCK {
            return None;
        }
        output.extend_from_slice(&buffer[..produced]);
        if matches!(status, Status::StreamEnd) {
            return Some((output, decompress.total_in() as usize));
        }
        let after_in = decompress.total_in() as usize;
        if after_in >= input.len() {
            // The stream never reached its end marker; a partial tail is
            // normal while a live file is being written.
            return None;
        }
        if after_in == before_in && produced == 0 {
            return None;
        }
    }
}

fn text_value(value: &msgpack::Value) -> Option<String> {
    match value {
        msgpack::Value::Str(text) if !text.is_empty() => Some(text.clone()),
        msgpack::Value::Bin(bytes) => std::str::from_utf8(bytes)
            .ok()
            .filter(|text| !text.is_empty())
            .map(str::to_owned),
        _ => None,
    }
}

fn observed_team(value: &msgpack::Value) -> Option<i64> {
    let msgpack::Value::Map(entries) = value else {
        return None;
    };
    entries.iter().find_map(|(key, value)| {
        let is_observed = match key {
            msgpack::Value::Str(key) => key == "observedTeamId",
            msgpack::Value::Bin(bytes) => {
                std::str::from_utf8(bytes).is_ok_and(|key| key == "observedTeamId")
            }
            _ => false,
        };
        if is_observed {
            value_i64(value)
        } else {
            None
        }
    })
}

fn value_i64(value: &msgpack::Value) -> Option<i64> {
    match value {
        msgpack::Value::Int(value) => Some(*value),
        msgpack::Value::UInt(value) => i64::try_from(*value).ok(),
        _ => None,
    }
}
