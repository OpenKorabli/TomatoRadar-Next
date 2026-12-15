//! Bounded GNU MO reader.
//!
//! World of Warships ships MO files whose metadata block is a concatenation
//! of many PO headers without clean line breaks. The parser validates every
//! offset and length before reading, decodes strings as UTF-8 and never
//! panics on malformed input. Both little- and big-endian files are accepted.

use std::collections::HashMap;
use std::fmt;

/// Hard upper bound for a single MO file parsed from memory.
pub const MAX_MO_BYTES: usize = 64 * 1024 * 1024;
/// Upper bound for the sum of all decoded key and value bytes in one MO.
///
/// Entry tables can point many entries at the same bytes. Without this bound a
/// small file could request repeated multi-megabyte allocations.
pub const MAX_DECODED_TEXT_BYTES: usize = 32 * 1024 * 1024;
const MAX_ENTRIES: usize = 500_000;
const MAX_STRING_BYTES: usize = 16 * 1024 * 1024;
const HEADER_BYTES: usize = 28;
const MAGIC_LITTLE: u32 = 0x9504_12de;
const MAGIC_BIG: u32 = 0xde12_0495;

const FIELD_MARKERS: [&str; 12] = [
    "Report-Msgid-Bugs-To:",
    "POT-Creation-Date:",
    "PO-Revision-Date:",
    "Last-Translator:",
    "Language-Team:",
    "MIME-Version:",
    "Content-Type:",
    "Content-Transfer-Encoding:",
    "Plural-Forms:",
    "Language:",
    "X-Generator:",
    "#-#-#-#",
];

/// Why a byte sequence is not a usable MO catalog.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MoError {
    /// The input ended before the header, table or a string was complete.
    Truncated,
    /// The first four bytes are not a GNU MO magic number.
    BadMagic,
    /// The file declares more entries than the hard limit allows.
    TooManyEntries,
    /// A string table or string length is outside the file.
    OutOfBounds,
    /// A key or value is not valid UTF-8.
    InvalidUtf8,
    /// The declared string is larger than the hard limit.
    StringTooLarge,
    /// The input as a whole is larger than [`MAX_MO_BYTES`].
    TooLarge,
    /// The cumulative decoded key and value bytes exceed the hard limit.
    DecodedTooLarge,
}

impl fmt::Display for MoError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Truncated => "MO file is truncated",
            Self::BadMagic => "MO file has an unknown magic number",
            Self::TooManyEntries => "MO file declares too many entries",
            Self::OutOfBounds => "MO file contains an out-of-bounds offset",
            Self::InvalidUtf8 => "MO file contains invalid UTF-8",
            Self::StringTooLarge => "MO file contains an oversized string",
            Self::TooLarge => "MO file is larger than the supported limit",
            Self::DecodedTooLarge => "MO file decodes to more text than the supported limit",
        })
    }
}

impl std::error::Error for MoError {}

#[derive(Debug, Clone, Copy)]
enum Endian {
    Little,
    Big,
}

/// Language-related fields found in the MO metadata block.
///
/// Values are raw: for example `Language` can be `zh` while
/// `Project-Id-Version` says the file is the Traditional Chinese community
/// translation. [`crate::detect_language`] combines both.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MoMetadata {
    /// The first non-empty `Language:` value.
    pub language: Option<String>,
    /// The first non-empty `Project-Id-Version:` value.
    pub project_id_version: Option<String>,
    /// The first non-empty `Content-Type:` value.
    pub content_type: Option<String>,
}

/// A parsed GNU MO catalog.
#[derive(Debug)]
pub struct MoCatalog {
    entries: HashMap<String, String>,
    metadata: MoMetadata,
    count: usize,
}

impl MoCatalog {
    /// Parses a GNU MO file from bytes.
    ///
    /// # Errors
    ///
    /// Returns an error for bad magic, truncated input, out-of-bounds table or
    /// string offsets, invalid UTF-8, oversized files or excessive entry
    /// counts. String offsets are checked with checked arithmetic so malformed
    /// input cannot trigger a panic.
    pub fn parse(bytes: &[u8]) -> Result<Self, MoError> {
        let (endian, count, origins, translations) = header(bytes)?;

        let mut entries = HashMap::with_capacity(count);
        let mut metadata = MoMetadata::default();
        let mut decoded_bytes = 0usize;
        for index in 0..count {
            let origin_entry = index.checked_mul(8).ok_or(MoError::OutOfBounds)?;
            let translation_entry = origin_entry;
            let origin_len = u32_at(bytes, origins + origin_entry, endian)? as usize;
            let origin_offset = u32_at(bytes, origins + origin_entry + 4, endian)? as usize;
            let translation_len = u32_at(bytes, translations + translation_entry, endian)? as usize;
            let translation_offset =
                u32_at(bytes, translations + translation_entry + 4, endian)? as usize;
            check_string(bytes, origin_offset, origin_len)?;
            check_string(bytes, translation_offset, translation_len)?;
            decoded_bytes = decoded_bytes
                .checked_add(origin_len)
                .and_then(|total| total.checked_add(translation_len))
                .ok_or(MoError::DecodedTooLarge)?;
            if decoded_bytes > MAX_DECODED_TEXT_BYTES {
                return Err(MoError::DecodedTooLarge);
            }
            let origin = std::str::from_utf8(
                bytes
                    .get(origin_offset..origin_offset + origin_len)
                    .ok_or(MoError::OutOfBounds)?,
            )
            .map_err(|_| MoError::InvalidUtf8)?;
            let translation = std::str::from_utf8(
                bytes
                    .get(translation_offset..translation_offset + translation_len)
                    .ok_or(MoError::OutOfBounds)?,
            )
            .map_err(|_| MoError::InvalidUtf8)?;
            if origin.is_empty() {
                metadata = parse_metadata(translation);
            } else {
                entries.insert(origin.to_owned(), translation.to_owned());
            }
        }
        Ok(Self {
            entries,
            metadata,
            count,
        })
    }

    /// Reads only the metadata entry without decoding all translations.
    ///
    /// Local discovery uses this to identify a mod's actual language before
    /// deciding whether its whole MO should ever be loaded. Every table and
    /// string offset is still bounds-checked.
    ///
    /// # Errors
    ///
    /// Returns the same structural errors as [`MoCatalog::parse`] for the
    /// header, tables, bounds and the metadata entry itself.
    pub fn read_metadata(bytes: &[u8]) -> Result<MoMetadata, MoError> {
        let (endian, count, origins, translations) = header(bytes)?;
        for index in 0..count {
            let origin_entry = index.checked_mul(8).ok_or(MoError::OutOfBounds)?;
            let origin_len = u32_at(bytes, origins + origin_entry, endian)? as usize;
            let origin_offset = u32_at(bytes, origins + origin_entry + 4, endian)? as usize;
            let translation_len = u32_at(bytes, translations + origin_entry, endian)? as usize;
            let translation_offset =
                u32_at(bytes, translations + origin_entry + 4, endian)? as usize;
            check_string(bytes, origin_offset, origin_len)?;
            check_string(bytes, translation_offset, translation_len)?;
            if origin_len == 0 {
                let translation = std::str::from_utf8(
                    bytes
                        .get(translation_offset..translation_offset + translation_len)
                        .ok_or(MoError::OutOfBounds)?,
                )
                .map_err(|_| MoError::InvalidUtf8)?;
                return Ok(parse_metadata(translation));
            }
        }
        Ok(MoMetadata::default())
    }

    /// Exact lookup for a game string key such as `IDS_SPACES/28_NAVAL_MISSION`.
    pub fn lookup(&self, key: &str) -> Option<&str> {
        self.entries.get(key).map(String::as_str)
    }

    /// Whether at least one translated key starts with the given prefix.
    ///
    /// Managed import and download validation uses this to reject a valid MO
    /// that contains no game text at all, for example an unrelated program
    /// catalog.
    pub fn has_key_prefix(&self, prefix: &str) -> bool {
        self.entries.keys().any(|key| key.starts_with(prefix))
    }

    /// Language information extracted from the metadata block.
    pub fn metadata(&self) -> &MoMetadata {
        &self.metadata
    }

    /// Raw `Language:` metadata value, when one was present.
    pub fn language(&self) -> Option<&str> {
        self.metadata.language.as_deref()
    }

    /// Raw `Project-Id-Version:` metadata value, when one was present.
    pub fn project_id_version(&self) -> Option<&str> {
        self.metadata.project_id_version.as_deref()
    }

    /// Number of key/value entries, excluding the metadata entry.
    pub fn len(&self) -> usize {
        self.count.saturating_sub(1)
    }

    /// Whether the catalog has no key/value entries.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

fn header(bytes: &[u8]) -> Result<(Endian, usize, usize, usize), MoError> {
    if bytes.len() > MAX_MO_BYTES {
        return Err(MoError::TooLarge);
    }
    if bytes.len() < HEADER_BYTES {
        return Err(MoError::Truncated);
    }
    let endian = match u32_at(bytes, 0, Endian::Little).map_err(|_| MoError::Truncated)? {
        MAGIC_LITTLE => Endian::Little,
        MAGIC_BIG => Endian::Big,
        _ => return Err(MoError::BadMagic),
    };
    let count = u32_at(bytes, 8, endian)? as usize;
    if count > MAX_ENTRIES {
        return Err(MoError::TooManyEntries);
    }
    let origins = u32_at(bytes, 12, endian)? as usize;
    let translations = u32_at(bytes, 16, endian)? as usize;
    let table_bytes = count.checked_mul(8).ok_or(MoError::OutOfBounds)?;
    check_range(bytes, origins, table_bytes)?;
    check_range(bytes, translations, table_bytes)?;
    Ok((endian, count, origins, translations))
}

fn u32_at(bytes: &[u8], offset: usize, endian: Endian) -> Result<u32, MoError> {
    let end = offset.checked_add(4).ok_or(MoError::OutOfBounds)?;
    let slice = bytes.get(offset..end).ok_or(MoError::Truncated)?;
    let array = [slice[0], slice[1], slice[2], slice[3]];
    Ok(match endian {
        Endian::Little => u32::from_le_bytes(array),
        Endian::Big => u32::from_be_bytes(array),
    })
}

fn check_range(bytes: &[u8], offset: usize, length: usize) -> Result<(), MoError> {
    if offset > bytes.len() {
        return Err(MoError::OutOfBounds);
    }
    let end = offset.checked_add(length).ok_or(MoError::OutOfBounds)?;
    if end > bytes.len() {
        return Err(MoError::Truncated);
    }
    Ok(())
}

fn check_string(bytes: &[u8], offset: usize, length: usize) -> Result<(), MoError> {
    if length > MAX_STRING_BYTES {
        return Err(MoError::StringTooLarge);
    }
    check_range(bytes, offset, length)
}

/// Extracts tolerant metadata fields from a MO metadata block.
///
/// Real WoWs files concatenate many PO headers inside one metadata value,
/// sometimes without the newline between fields. The first non-empty value
/// for each field is returned, stopped at the next known PO header marker.
pub fn parse_metadata(raw: &str) -> MoMetadata {
    MoMetadata {
        language: first_field(raw, "Language:"),
        project_id_version: first_field(raw, "Project-Id-Version:"),
        content_type: first_field(raw, "Content-Type:"),
    }
}

fn first_field(raw: &str, label: &str) -> Option<String> {
    let mut search = 0usize;
    while let Some(relative) = raw.get(search..)?.find(label) {
        let start = search.checked_add(relative)?;
        let value_start = start.checked_add(label.len())?;
        let tail = raw.get(value_start..)?;
        let line = tail.split('\n').next().unwrap_or(tail);
        let mut value = line;
        for marker in FIELD_MARKERS {
            if marker == label {
                continue;
            }
            if let Some(position) = value.find(marker) {
                value = value.get(..position).unwrap_or("");
            }
        }
        let value = value.trim().trim_end_matches([')', ']', ',', ';']).trim();
        if !value.is_empty() {
            return Some(value.to_owned());
        }
        search = value_start;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build_mo(entries: &[(&str, &str)], big_endian: bool) -> Vec<u8> {
        let mut keys = Vec::new();
        let mut values = Vec::new();
        for (key, value) in entries {
            keys.extend_from_slice(key.as_bytes());
            keys.push(0);
            values.extend_from_slice(value.as_bytes());
            values.push(0);
        }
        let mut key_offsets = Vec::new();
        let mut value_offsets = Vec::new();
        let mut cursor = 28 + entries.len() * 16;
        for (key, _) in entries {
            key_offsets.push((cursor, key.len()));
            cursor += key.len() + 1;
        }
        for (_, value) in entries {
            value_offsets.push((cursor, value.len()));
            cursor += value.len() + 1;
        }
        let mut out = Vec::with_capacity(cursor);
        let mut push = |value: u32| {
            if big_endian {
                out.extend_from_slice(&value.to_be_bytes());
            } else {
                out.extend_from_slice(&value.to_le_bytes());
            }
        };
        push(0x9504_12de);
        push(0);
        push(entries.len() as u32);
        push(28);
        push((28 + entries.len() * 8) as u32);
        push(0);
        push(0);
        for (offset, length) in &key_offsets {
            push(*length as u32);
            push(*offset as u32);
        }
        for (offset, length) in &value_offsets {
            push(*length as u32);
            push(*offset as u32);
        }
        out.extend_from_slice(&keys);
        out.extend_from_slice(&values);
        out
    }

    #[test]
    fn parses_both_endiannesses_and_looks_up_utf8() {
        let raw = build_mo(
            &[
                ("", "Language: zh_CN\nProject-Id-Version: Test\n"),
                ("IDS_A", "café"),
            ],
            false,
        );
        let little = MoCatalog::parse(&raw).expect("little-endian MO");
        assert_eq!(little.lookup("IDS_A"), Some("café"));
        assert_eq!(little.language(), Some("zh_CN"));
        assert_eq!(little.project_id_version(), Some("Test"));
        assert_eq!(little.len(), 1);

        let raw = build_mo(&[("", "Language: en\n"), ("IDS_A", "hello")], true);
        let big = MoCatalog::parse(&raw).expect("big-endian MO");
        assert_eq!(big.lookup("IDS_A"), Some("hello"));
        assert_eq!(big.language(), Some("en"));
    }

    #[test]
    fn rejects_bad_magic_truncation_and_out_of_bounds() {
        assert_eq!(MoCatalog::parse(b"").unwrap_err(), MoError::Truncated);
        assert_eq!(MoCatalog::parse(&[0; 28]).unwrap_err(), MoError::BadMagic);
        let raw = build_mo(&[("", ""), ("IDS_A", "value")], false);
        assert!(MoCatalog::parse(&raw[..raw.len() / 2]).is_err());
        let mut broken = raw.clone();
        // First key table entry's offset points past the end.
        broken[32..36].copy_from_slice(&u32::MAX.to_le_bytes());
        assert_eq!(MoCatalog::parse(&broken).unwrap_err(), MoError::OutOfBounds);
        let mut broken = raw.clone();
        broken[8..12].copy_from_slice(&u32::MAX.to_le_bytes());
        assert_eq!(
            MoCatalog::parse(&broken).unwrap_err(),
            MoError::TooManyEntries
        );
    }

    #[test]
    fn rejects_invalid_utf8() {
        let raw = build_mo(&[("", ""), ("IDS_A", "ok")], false);
        let mut broken = raw.clone();
        let position = broken
            .windows(2)
            .position(|window| window == b"ok")
            .expect("value bytes");
        broken[position] = 0xff;
        assert_eq!(MoCatalog::parse(&broken).unwrap_err(), MoError::InvalidUtf8);
    }

    #[test]
    fn tolerates_concatenated_metadata_without_line_breaks() {
        let raw = build_mo(
            &[(
                "",
                "#-#-#-# ACCOUNT.po (World Of WarshipsReport-Msgid-Bugs-To: MIME-Version: 1.0Content-Type: text/plain; charset=utf-8) #-#-#-#\nProject-Id-Version: World Of WarshipsReport-Msgid-Bugs-To: MIME-Version: 1.0Content-Type: text/plain; charset=utf-8\nLanguage: zh_CN\n",
            ), ("IDS_A", "值")],
            false,
        );
        let catalog = MoCatalog::parse(&raw).expect("real-shape metadata");
        assert_eq!(catalog.language(), Some("zh_CN"));
        assert_eq!(catalog.project_id_version(), Some("World Of Warships"));
        assert_eq!(
            catalog.metadata().content_type.as_deref(),
            Some("text/plain; charset=utf-8")
        );
    }

    #[test]
    fn metadata_uses_language_and_project_fields() {
        let metadata = parse_metadata(
            "Project-Id-Version: Mir Korabley Localization CHT by 澪刻\nLanguage: zh\nMIME-Version: 1.0\n",
        );
        assert_eq!(metadata.language.as_deref(), Some("zh"));
        assert_eq!(
            metadata.project_id_version.as_deref(),
            Some("Mir Korabley Localization CHT by 澪刻")
        );
    }

    #[test]
    fn repeated_offsets_cannot_exceed_the_decoded_text_budget() {
        let count = 3usize;
        let origins = 28usize;
        let translations = origins + count * 8;
        let data = translations + count * 8;
        let key = b"IDS_A";
        let key_offset = data;
        let value_offset = data + key.len() + 1;
        let value_len = MAX_DECODED_TEXT_BYTES / 2;
        let mut raw = Vec::with_capacity(value_offset + value_len + 1);
        let mut push = |value: u32| raw.extend_from_slice(&value.to_le_bytes());
        push(0x9504_12de);
        push(0);
        push(count as u32);
        push(origins as u32);
        push(translations as u32);
        push(0);
        push(0);
        for _ in 0..count {
            push(key.len() as u32);
            push(key_offset as u32);
        }
        for _ in 0..count {
            push(value_len as u32);
            push(value_offset as u32);
        }
        raw.extend_from_slice(key);
        raw.push(0);
        raw.resize(raw.len() + value_len, b'x');
        raw.push(0);
        assert_eq!(
            MoCatalog::parse(&raw).unwrap_err(),
            MoError::DecodedTooLarge
        );
    }

    #[test]
    fn metadata_can_be_read_without_decoding_every_translation() {
        let raw = build_mo(
            &[
                ("", "Project-Id-Version: Test\nLanguage: en\n"),
                ("IDS_A", "value"),
            ],
            false,
        );
        let metadata = MoCatalog::read_metadata(&raw).expect("metadata");
        assert_eq!(metadata.language.as_deref(), Some("en"));
        assert_eq!(metadata.project_id_version.as_deref(), Some("Test"));
        assert_eq!(
            MoCatalog::parse(&raw).expect("catalog").lookup("IDS_A"),
            Some("value")
        );
    }

    #[test]
    fn game_key_prefix_detection_distinguishes_unrelated_catalogs() {
        let game = MoCatalog::parse(&build_mo(
            &[("", "Language: en\n"), ("IDS_A", "value")],
            false,
        ))
        .expect("game MO");
        assert!(game.has_key_prefix("IDS_"));
        assert!(!game.has_key_prefix("IDS_X"));

        let unrelated =
            MoCatalog::parse(&build_mo(&[("HELLO", "world")], false)).expect("unrelated MO");
        assert!(!unrelated.has_key_prefix("IDS_"));
    }
}
