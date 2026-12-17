//! Compact dictionaries compiled into the application.
//!
//! The files under `data/` are generated from real game installations. They
//! contain map titles, battle modes, ship classes, nations, and short AI names
//! only — never whole MO files, descriptions, mission dialogue, or ship names
//! (ship names come from real MO sources or the ship catalog).

use std::collections::HashMap;
use std::sync::OnceLock;

use serde::Deserialize;

use crate::language::{GameClient, GameLanguage};

const DICTIONARIES: [&str; 14] = [
    include_str!("../data/wg/zh-CN.json"),
    include_str!("../data/wg/zh-TW.json"),
    include_str!("../data/wg/en.json"),
    include_str!("../data/wg/ru.json"),
    include_str!("../data/wg/de.json"),
    include_str!("../data/wg/ja.json"),
    include_str!("../data/wg/es.json"),
    include_str!("../data/lesta/zh-CN.json"),
    include_str!("../data/lesta/zh-TW.json"),
    include_str!("../data/lesta/en.json"),
    include_str!("../data/lesta/ru.json"),
    include_str!("../data/lesta/de.json"),
    include_str!("../data/lesta/ja.json"),
    include_str!("../data/lesta/es.json"),
];

const SHIP_INDEX_DATA: [&str; 2] = [
    include_str!("../data/ship_indices_wg.json"),
    include_str!("../data/ship_indices_lesta.json"),
];

#[derive(Deserialize)]
struct RawDictionary {
    language: String,
    entries: HashMap<String, String>,
}

struct Dictionary {
    entries: HashMap<String, String>,
}

static BUNDLED: OnceLock<Vec<Dictionary>> = OnceLock::new();
static SHIP_INDEXES: OnceLock<[HashMap<String, String>; 2]> = OnceLock::new();

fn dictionaries() -> &'static Vec<Dictionary> {
    BUNDLED.get_or_init(|| {
        DICTIONARIES
            .iter()
            .enumerate()
            .map(|(index, raw)| {
                let expected_language = GameLanguage::ALL[index % GameLanguage::ALL.len()].tag();
                let parsed: RawDictionary =
                    serde_json::from_str(raw).expect("bundled game text dictionary is valid JSON");
                debug_assert_eq!(parsed.language, expected_language);
                Dictionary {
                    entries: parsed.entries,
                }
            })
            .collect()
    })
}

fn dictionary(client: GameClient, language: GameLanguage) -> &'static Dictionary {
    let client_index = match client {
        GameClient::Wargaming => 0,
        GameClient::Lesta => 1,
    };
    &dictionaries()[client_index * GameLanguage::ALL.len() + language.index()]
}

fn ship_indexes() -> &'static [HashMap<String, String>; 2] {
    SHIP_INDEXES.get_or_init(|| {
        SHIP_INDEX_DATA
            .map(|raw| serde_json::from_str(raw).expect("bundled ship index map is valid JSON"))
    })
}

/// Lookup table for the compact bundled dictionaries.
#[derive(Debug, Clone, Copy, Default)]
pub struct BundledText;

impl BundledText {
    /// Returns the bundled value for an exact game string key.
    pub fn lookup(
        &self,
        client: GameClient,
        language: GameLanguage,
        key: &str,
    ) -> Option<&'static str> {
        dictionary(client, language)
            .entries
            .get(key)
            .map(String::as_str)
    }

    /// Number of bundled entries for one client and locale.
    pub fn len(&self, client: GameClient, language: GameLanguage) -> usize {
        dictionary(client, language).entries.len()
    }

    /// Whether one client/locale dictionary is empty.
    pub fn is_empty(&self, client: GameClient, language: GameLanguage) -> bool {
        self.len(client, language) == 0
    }
}

/// Convenience wrapper around [`BundledText::lookup`].
pub fn bundled_text(client: GameClient, language: GameLanguage, key: &str) -> Option<&'static str> {
    BundledText.lookup(client, language, key)
}

/// Maps a decimal replay ship id to the game's internal ship index.
///
/// The index is generated from the public ship catalogue and used to build
/// the `IDS_<index>` key for game MO ship names.
pub fn bundled_ship_index(client: GameClient, ship_id: &str) -> Option<&'static str> {
    let client_index = match client {
        GameClient::Wargaming => 0,
        GameClient::Lesta => 1,
    };
    ship_indexes()[client_index]
        .get(ship_id)
        .map(String::as_str)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_client_and_locale_has_a_compact_dictionary() {
        for client in [GameClient::Wargaming, GameClient::Lesta] {
            for language in GameLanguage::ALL {
                assert!(
                    BundledText.len(client, language) > 100,
                    "{client:?} {language:?}"
                );
            }
        }
    }

    #[test]
    fn sample_game_strings_are_present() {
        assert_eq!(
            bundled_text(
                GameClient::Wargaming,
                GameLanguage::ZhCn,
                "IDS_SPACES/28_NAVAL_MISSION"
            ),
            Some("荒漠之泪")
        );
        assert_eq!(
            bundled_text(
                GameClient::Wargaming,
                GameLanguage::En,
                "IDS_SPACES/28_NAVAL_MISSION"
            ),
            Some("Tears of the Desert")
        );
        assert_eq!(
            bundled_text(
                GameClient::Lesta,
                GameLanguage::ZhCn,
                "IDS_SPACES/40_OKINAWA"
            ),
            Some("冲绳岛")
        );
        assert_eq!(
            bundled_text(GameClient::Lesta, GameLanguage::Ru, "IDS_SPACES/40_OKINAWA"),
            Some("Окинава")
        );
        assert_eq!(
            bundled_text(
                GameClient::Lesta,
                GameLanguage::ZhCn,
                "IDS_OP_01_04_ATAKER_C1"
            ),
            Some("Dami")
        );
        assert_eq!(
            bundled_text(
                GameClient::Wargaming,
                GameLanguage::ZhCn,
                "IDS_COOPERATIVEBATTLE"
            ),
            Some("联合作战")
        );
        assert_eq!(
            bundled_text(GameClient::Wargaming, GameLanguage::ZhCn, "IDS_PVEBATTLE"),
            Some("行动")
        );
    }

    #[test]
    fn ship_index_map_contains_known_and_unknown_ships() {
        assert_eq!(
            bundled_ship_index(GameClient::Wargaming, "3540956368"),
            Some("PZSC719")
        );
        assert_eq!(bundled_ship_index(GameClient::Wargaming, "0"), None);
        assert_eq!(
            bundled_ship_index(GameClient::Lesta, "4292851696"),
            Some("PASA002")
        );
    }

    #[test]
    fn dictionaries_do_not_embed_descriptions_or_mission_dialogue() {
        for client in [GameClient::Wargaming, GameClient::Lesta] {
            for language in GameLanguage::ALL {
                let dict = dictionary(client, language);
                for key in dict.entries.keys() {
                    assert!(!key.ends_with("_DESCR"), "{client:?} {language:?} {key}");
                    assert!(!key.contains("BRIEFING"), "{client:?} {language:?} {key}");
                    assert!(!key.contains("MAIN_TASK"), "{client:?} {language:?} {key}");
                }
                for value in dict.entries.values() {
                    assert!(!value.trim().is_empty(), "{client:?} {language:?}");
                }
            }
        }
    }

    #[test]
    fn dictionaries_do_not_embed_ship_names() {
        for (client_index, client) in [GameClient::Wargaming, GameClient::Lesta]
            .into_iter()
            .enumerate()
        {
            let ship_indices = &ship_indexes()[client_index];
            for language in GameLanguage::ALL {
                let dict = dictionary(client, language);
                for index in ship_indices.values() {
                    let key = format!("IDS_{index}");
                    assert!(
                        !dict.entries.contains_key(&key),
                        "{client:?} {language:?} unexpectedly embeds ship key {key}"
                    );
                }
            }
        }
    }
}
