use crate::arena;
use crate::binary::{self, HEADER_MAGIC};
use crate::{Client, Hints, ReplayError, Roster, MAX_BLOCKS, MAX_BLOCK_BYTES};

pub(crate) fn parse(data: &[u8]) -> Result<Roster, ReplayError> {
    if arena::looks_like_json(data) {
        return arena::parse_arena_json(data, Client::Wargaming, &Hints::default());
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

    arena::parse_arena_json(metadata, Client::Wargaming, &Hints::default())
}
