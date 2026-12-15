use std::{fs::File, io::Read, path::Path};

use crate::binary::{self, HEADER_MAGIC};
use crate::{arena, wows_arena};
use crate::{Client, Hints, ReplayError, Roster, MAX_BLOCKS, MAX_BLOCK_BYTES};

pub(crate) fn parse(data: &[u8]) -> Result<Roster, ReplayError> {
    if arena::looks_like_json(data) {
        return parse_arena(data, &[]);
    }

    if data.len() < HEADER_MAGIC.len() {
        if !data.is_empty() && HEADER_MAGIC.starts_with(data) {
            return Err(ReplayError::Incomplete(
                "replay header magic is truncated".to_owned(),
            ));
        }
        return Err(ReplayError::Unsupported(
            "not a Wargaming replay: missing replay header".to_owned(),
        ));
    }
    if data[..HEADER_MAGIC.len()] != HEADER_MAGIC {
        return Err(ReplayError::Unsupported(
            "not a Wargaming replay: missing 12 32 34 11 header".to_owned(),
        ));
    }
    if data.len() < 8 {
        return Err(ReplayError::Incomplete(
            "replay header is truncated before the block count".to_owned(),
        ));
    }
    let block_count = binary::read_u32_le(data, 4).expect("8-byte check guarantees a u32");
    if block_count == 0 || block_count > MAX_BLOCKS {
        return Err(ReplayError::Invalid(format!(
            "replay header declares {block_count} blocks (limit {MAX_BLOCKS})"
        )));
    }
    let Some(metadata_len) = binary::read_u32_le(data, 8) else {
        return Err(ReplayError::Incomplete(
            "replay metadata length is truncated".to_owned(),
        ));
    };
    if metadata_len as usize > MAX_BLOCK_BYTES {
        return Err(ReplayError::Invalid(format!(
            "replay metadata block declares {metadata_len} bytes (limit {MAX_BLOCK_BYTES})"
        )));
    }
    let metadata_end = 12usize
        .checked_add(metadata_len as usize)
        .ok_or_else(|| ReplayError::Invalid("replay metadata length overflows".to_owned()))?;
    let metadata = data.get(12..metadata_end).ok_or_else(|| {
        ReplayError::Incomplete(format!(
            "replay metadata block is truncated (declared {metadata_len} bytes, have {})",
            data.len().saturating_sub(12)
        ))
    })?;

    let packets = replay_body(&data[metadata_end..], block_count - 1)
        .map(wows_arena::inflate_prefix)
        .unwrap_or_default();
    parse_arena(metadata, &packets)
}

fn parse_arena(metadata: &[u8], packets: &[u8]) -> Result<Roster, ReplayError> {
    let clans = wows_arena::opening_clans(packets);
    arena::parse_arena_json(
        metadata,
        Client::Wargaming,
        &Hints::default(),
        clans.as_ref(),
    )
}

/// During a live game WoWs can write bare packets to temp.wowsreplay.
/// Either sibling may be the newest file when the monitor polls.
pub(super) fn parse_live(path: &Path, is_json: bool) -> Result<Roster, ReplayError> {
    let replay = if is_json {
        path.with_file_name("temp.wowsreplay")
    } else {
        path.to_owned()
    };
    let mut packets = Vec::new();
    let result = File::open(&replay).and_then(|file| {
        file.take(wows_arena::OUTPUT_LIMIT)
            .read_to_end(&mut packets)
    });
    if !is_json {
        result.map_err(ReplayError::Io)?;
        // The first length in a raw packet can also start with a '{' byte.
        if packets.starts_with(&HEADER_MAGIC)
            || (arena::looks_like_json(&packets) && !packets.contains(&0))
        {
            return parse(&packets);
        }
    }
    let json = if is_json {
        path.to_owned()
    } else {
        path.with_file_name("tempArenaInfo.json")
    };
    let metadata = crate::read_limited(&json, crate::MAX_NEIGHBOR_BYTES)?;
    parse_arena(&metadata, &packets)
}

// The header roster is already usable when the client is still writing
// later blocks. Only attempt enrichment if the full block table is present.
fn replay_body(mut tail: &[u8], remaining: u32) -> Option<&[u8]> {
    for _ in 0..remaining {
        let len = binary::read_u32_le(tail, 0)? as usize;
        if len > MAX_BLOCK_BYTES {
            return None;
        }
        tail = tail.get(4 + len..)?;
    }
    tail.get(8..) // decompressed and compressed lengths, possibly provisional
}
