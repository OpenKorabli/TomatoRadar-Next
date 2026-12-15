//! Conversion from replay metadata to game MO string keys.

/// Builds the map title key from the replay's original map name.
///
/// `spaces/28_naval_mission` and `28_NAVAL_MISSION` both become
/// `IDS_SPACES/28_NAVAL_MISSION`. The original `spaces/` prefix is consumed
/// here before any human-facing fallback title is chosen.
pub fn map_mo_key(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let normalized = trimmed.replace('\\', "/");
    let normalized = normalized.trim_matches('/');
    let mut candidate = normalized;
    if normalized
        .as_bytes()
        .get(..7)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case(b"spaces/"))
    {
        candidate = &normalized[7..];
    } else if let Some(position) = normalized.rfind('/') {
        candidate = &normalized[position + 1..];
    }
    let mut suffix = String::with_capacity(candidate.len());
    for character in candidate.chars() {
        if character.is_ascii_alphanumeric() {
            suffix.push(character.to_ascii_uppercase());
        } else if matches!(character, '_' | '-' | ' ') {
            suffix.push('_');
        } else {
            return None;
        }
    }
    let suffix = suffix.trim_matches('_');
    if suffix.is_empty() {
        return None;
    }
    Some(format!("IDS_SPACES/{suffix}"))
}

/// Maps replay match groups to the matching game battle-mode keys.
///
/// Cooperative battles and Operations are deliberately separate:
/// `cooperative`/`coop` use `IDS_COOPERATIVEBATTLE`, while `pve` and
/// `operations` use `IDS_PVEBATTLE`.
pub fn mode_mo_key(raw: &str) -> Option<&'static str> {
    let normalized: String = raw
        .chars()
        .filter(|character| character.is_ascii_alphanumeric())
        .map(|character| character.to_ascii_lowercase())
        .collect();
    match normalized.as_str() {
        "cooperative" | "coop" | "coopbattle" => Some("IDS_COOPERATIVEBATTLE"),
        "pve" | "operation" | "operations" | "scenario" | "scenariooperations" => {
            Some("IDS_PVEBATTLE")
        }
        "random" | "randombattle" | "pvp" | "battle" | "standard" | "classic" => {
            Some("IDS_RANDOMBATTLE")
        }
        "ranked" | "rankedbattle" => Some("IDS_RANKEDBATTLE"),
        "clan" | "clanbattle" => Some("IDS_CLANBATTLE"),
        "brawl" | "brawlbattle" => Some("IDS_BRAWLBATTLE"),
        "event" | "eventbattle" | "temporary" | "temporarybattletype" => Some("IDS_EVENTBATTLE"),
        "training" | "trainingbattle" => Some("IDS_TRAININGBATTLE"),
        _ => None,
    }
}

/// Maps a stable ship-class identifier to a game MO class key.
pub fn class_mo_key(key: &str) -> Option<&'static str> {
    match key.trim().to_ascii_lowercase().as_str() {
        "destroyer" => Some("IDS_DESTROYER"),
        "cruiser" => Some("IDS_CRUISER"),
        "battleship" => Some("IDS_BATTLESHIP"),
        "carrier" | "aircarrier" | "air_carrier" | "aircraftcarrier" => Some("IDS_AIRCARRIER"),
        "submarine" => Some("IDS_SUBMARINE"),
        "auxiliary" => Some("IDS_AUXILIARY"),
        _ => None,
    }
}

/// Validates a game ship index such as `PZSC719`.
pub fn valid_ship_index(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 32
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
}

/// Builds the ship name key `IDS_<index>`.
pub fn ship_mo_key(index: &str) -> Option<String> {
    let index = index.trim();
    if !valid_ship_index(index) {
        return None;
    }
    Some(format!("IDS_{index}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn original_map_names_become_space_keys() {
        assert_eq!(
            map_mo_key("spaces/28_naval_mission").as_deref(),
            Some("IDS_SPACES/28_NAVAL_MISSION")
        );
        assert_eq!(
            map_mo_key("28_NAVAL_MISSION").as_deref(),
            Some("IDS_SPACES/28_NAVAL_MISSION")
        );
        assert_eq!(
            map_mo_key("spaces\\s02_Naval_Defense").as_deref(),
            Some("IDS_SPACES/S02_NAVAL_DEFENSE")
        );
        assert_eq!(
            map_mo_key("spaces/40_okinawa").as_deref(),
            Some("IDS_SPACES/40_OKINAWA")
        );
        assert_eq!(map_mo_key("  "), None);
        assert_eq!(map_mo_key("spaces/../evil"), None);
    }

    #[test]
    fn cooperative_and_operations_use_different_keys() {
        assert_eq!(mode_mo_key("cooperative"), Some("IDS_COOPERATIVEBATTLE"));
        assert_eq!(mode_mo_key("coop"), Some("IDS_COOPERATIVEBATTLE"));
        assert_eq!(mode_mo_key("pve"), Some("IDS_PVEBATTLE"));
        assert_eq!(mode_mo_key("operations"), Some("IDS_PVEBATTLE"));
        assert_eq!(mode_mo_key("battle"), Some("IDS_RANDOMBATTLE"));
        assert_eq!(mode_mo_key("unknown-mode"), None);
    }

    #[test]
    fn classes_and_ship_indexes_map_to_exact_keys() {
        assert_eq!(class_mo_key("carrier"), Some("IDS_AIRCARRIER"));
        assert_eq!(class_mo_key("battleship"), Some("IDS_BATTLESHIP"));
        assert_eq!(class_mo_key("auxiliary"), Some("IDS_AUXILIARY"));
        assert_eq!(class_mo_key("unknown"), None);
        assert_eq!(ship_mo_key("PZSC719").as_deref(), Some("IDS_PZSC719"));
        assert_eq!(ship_mo_key("bad index"), None);
        assert_eq!(ship_mo_key(""), None);
    }
}
