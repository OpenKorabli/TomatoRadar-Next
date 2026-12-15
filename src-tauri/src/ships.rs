use std::collections::HashMap;
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use tomato_replay::Client;

/// Date of the ship catalogs bundled with this build, in `YYYYMMDD` form.
///
/// The bundled files only carry a version, so the release date is recorded
/// here and used when comparing a cached catalog against bundled data.
pub const BUNDLED_DATE: &str = "20260528";

/// Localized display information for one ship.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShipInfo {
    /// Default ship name, kept as the Simplified Chinese name when the source
    /// provides one.
    pub name: String,
    /// Simplified Chinese ship class.
    pub class: String,
    /// Ship tier, or zero when the source has none.
    pub tier: u8,
    /// Additional names keyed by resolved interface locale code.
    ///
    /// Old caches and catalogs without translations load with an empty map.
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    pub names: HashMap<String, String>,
    /// Internal game ship index used for `IDS_<index>` text lookups.
    ///
    /// Downloaded catalogs provide it as the raw `name` field. Bundled
    /// entries receive it from the generated ship index map.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub index: Option<String>,
}

/// Metadata and entries of one bundled ship catalog.
#[derive(Debug)]
pub struct BundledCatalog {
    /// Catalog version, for example `15.4`.
    pub version: String,
    /// Catalog date in `YYYYMMDD` form.
    pub date: String,
    /// Ship entries keyed by decimal ship id.
    pub ships: HashMap<String, ShipInfo>,
}

#[derive(Deserialize)]
struct RawCatalog {
    version: String,
    ships: HashMap<String, Vec<Value>>,
}

static WG_CATALOG: OnceLock<BundledCatalog> = OnceLock::new();
static LESTA_CATALOG: OnceLock<BundledCatalog> = OnceLock::new();

fn parse(raw: &str) -> BundledCatalog {
    let catalog: RawCatalog =
        serde_json::from_str(raw).expect("bundled ship catalog is valid JSON");
    let ships = catalog
        .ships
        .into_iter()
        .map(|(id, values)| (id, parse_ship(&values)))
        .collect();
    BundledCatalog {
        version: catalog.version,
        date: BUNDLED_DATE.to_owned(),
        ships,
    }
}

/// Parses one compact bundled entry.
///
/// The first three slots are the legacy name, class and tier. The remaining
/// optional slots hold the Traditional Chinese, English, Japanese, German and
/// Spanish names in that order. A missing or empty slot is stored as absent so
/// presentation code can apply its locale fallback chain.
fn parse_ship(values: &[Value]) -> ShipInfo {
    let raw_text = |index: usize| values.get(index).and_then(Value::as_str).map(str::to_owned);
    let text = |index: usize| {
        raw_text(index)
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty())
    };
    // A few legacy entries carry a blank name. Keep the existing value so an
    // unchanged bundle stays byte-compatible; presentation code then falls
    // back to the ship id instead of inventing a name.
    let name = raw_text(0).unwrap_or_default();
    let class = text(1).expect("bundled ship class");
    let tier = values
        .get(2)
        .and_then(Value::as_u64)
        .and_then(|tier| u8::try_from(tier).ok())
        .expect("bundled ship tier");
    let mut names = HashMap::new();
    if !name.trim().is_empty() {
        names.insert("zh-CN".to_owned(), name.trim().to_owned());
    }
    for (offset, locale) in ["zh-TW", "en", "ja", "de", "es"].iter().enumerate() {
        if let Some(value) = text(offset + 3) {
            names.insert((*locale).to_owned(), value);
        }
    }
    ShipInfo {
        name,
        class,
        tier,
        names,
        index: None,
    }
}

/// Returns the bundled ship catalog metadata for a client.
pub fn bundled(client: Client) -> &'static BundledCatalog {
    match client {
        Client::Wargaming => {
            WG_CATALOG.get_or_init(|| parse(include_str!("../data/ships_wg.json")))
        }
        Client::Lesta => {
            LESTA_CATALOG.get_or_init(|| parse(include_str!("../data/ships_lesta.json")))
        }
    }
}

/// Returns the bundled ship catalog for a client.
pub fn catalog(client: Client) -> &'static HashMap<String, ShipInfo> {
    &bundled(client).ships
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalogs_contain_localized_ships_and_tiers() {
        let wg = catalog(Client::Wargaming);
        let entry = wg
            .values()
            .find(|ship| ship.tier == 10)
            .expect("tier 10 ship");
        assert!(!entry.name.is_empty());
        assert!(!entry.class.is_empty());

        let lesta = catalog(Client::Lesta);
        assert!(lesta.len() > 500);
        assert!(!lesta.contains_key("0"));
    }

    #[test]
    fn bundled_ships_keep_chinese_defaults_and_localized_names() {
        for client in [Client::Wargaming, Client::Lesta] {
            let entries = catalog(client);
            for (id, ship) in entries {
                if !ship.name.trim().is_empty() {
                    assert_eq!(
                        ship.names.get("zh-CN").map(String::as_str),
                        Some(ship.name.trim()),
                        "{client:?} {id} keeps its Chinese default"
                    );
                } else {
                    assert!(
                        !ship.names.contains_key("zh-CN"),
                        "{client:?} {id} has no invented Chinese name"
                    );
                }
                for value in ship.names.values() {
                    assert!(!value.trim().is_empty(), "{client:?} {id} empty name");
                }
            }
            let localized = entries
                .values()
                .find(|ship| ship.names.contains_key("de"))
                .expect("German names are bundled");
            assert!(localized.names.contains_key("en"));
            assert!(localized.names.contains_key("ja"));
            assert!(localized.names.contains_key("zh-TW"));
        }
    }

    #[test]
    fn bundled_catalogs_record_release_metadata() {
        for client in [Client::Wargaming, Client::Lesta] {
            let bundled = bundled(client);
            assert_eq!(bundled.date, BUNDLED_DATE);
            assert!(!bundled.version.is_empty());
            assert!(!bundled.ships.is_empty());
        }
    }
}
