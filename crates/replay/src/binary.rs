/// Replay container magic shared by Wargaming and legacy Lesta files.
pub(crate) const HEADER_MAGIC: [u8; 4] = [0x12, 0x32, 0x34, 0x11];

/// Finds the first occurrence of [`HEADER_MAGIC`] in `data`.
pub(crate) fn find_magic(data: &[u8]) -> Option<usize> {
    data.windows(HEADER_MAGIC.len())
        .position(|window| window == HEADER_MAGIC.as_slice())
}

/// Reads a little-endian `u32` at `offset`, returning `None` when out of range.
pub(crate) fn read_u32_le(data: &[u8], offset: usize) -> Option<u32> {
    let end = offset.checked_add(4)?;
    let bytes = data.get(offset..end)?;
    Some(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
}
