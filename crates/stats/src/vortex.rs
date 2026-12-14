use percent_encoding::{utf8_percent_encode, AsciiSet, CONTROLS};

use crate::{Region, StatsError};

const PATH_SEGMENT: &AsciiSet = &CONTROLS
    .add(b' ')
    .add(b'"')
    .add(b'#')
    .add(b'%')
    .add(b'&')
    .add(b'+')
    .add(b'/')
    .add(b':')
    .add(b';')
    .add(b'<')
    .add(b'=')
    .add(b'>')
    .add(b'?')
    .add(b'@')
    .add(b'[')
    .add(b'\\')
    .add(b']')
    .add(b'^')
    .add(b'`')
    .add(b'{')
    .add(b'|')
    .add(b'}');

/// Percent-encodes a nickname for use as a single URL path segment.
pub fn encode_name(name: &str) -> String {
    utf8_percent_encode(name, PATH_SEGMENT).to_string()
}

/// URL that searches accounts by exact nickname.
pub fn search_url(region: Region, name: &str) -> String {
    format!(
        "{}/api/accounts/search/{}",
        region.vortex_base(),
        encode_name(name)
    )
}

/// URL that reads one account profile.
pub fn account_url(region: Region, account_id: &str) -> String {
    format!("{}/api/accounts/{account_id}/", region.vortex_base())
}

/// URL that reads one account's PvP statistics for one ship.
pub fn ship_url(region: Region, account_id: &str, ship_id: &str) -> String {
    format!(
        "{}/api/accounts/{account_id}/ships/{ship_id}/pvp/",
        region.vortex_base()
    )
}

/// Returns whether a value is safe to interpolate as a numeric API path.
pub fn valid_numeric_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 20
        && value.bytes().all(|byte| byte.is_ascii_digit())
        && value.bytes().any(|byte| byte != b'0')
}

/// Account statistics decoded from one account response.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AccountRecord {
    /// Whether the profile is hidden.
    pub hidden: bool,
    /// Whether PvP statistics were present.
    pub has_pvp: bool,
    /// PvP battle count.
    pub battles: Option<u64>,
    /// PvP win count.
    pub wins: Option<u64>,
    /// Total PvP damage, when reported.
    pub damage: Option<f64>,
}

/// Ship statistics decoded from one ship response.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ShipRecord {
    /// PvP battle count in this ship.
    pub battles: Option<u64>,
    /// PvP win count in this ship.
    pub wins: Option<u64>,
    /// Total PvP damage in this ship, when reported.
    pub damage: Option<f64>,
}

/// Finds an exact nickname in a search response and returns its numeric id.
pub fn exact_account_id(
    document: &serde_json::Value,
    nickname: &str,
) -> Result<Option<String>, StatsError> {
    ensure_ok(document)?;
    let Some(entries) = document.get("data").and_then(serde_json::Value::as_array) else {
        return Ok(None);
    };
    for entry in entries {
        if entry.get("name").and_then(serde_json::Value::as_str) != Some(nickname) {
            continue;
        }
        let id = entry
            .get("spa_id")
            .or_else(|| entry.get("account_id"))
            .and_then(id_value);
        return Ok(id);
    }
    Ok(None)
}

/// Decodes one account profile entry.
pub fn parse_account(
    document: &serde_json::Value,
    account_id: &str,
) -> Result<AccountRecord, StatsError> {
    ensure_ok(document)?;
    let entry = document
        .get("data")
        .and_then(|data| data.get(account_id))
        .filter(|entry| entry.is_object());
    let Some(entry) = entry else {
        return Ok(AccountRecord {
            hidden: false,
            has_pvp: false,
            battles: None,
            wins: None,
            damage: None,
        });
    };
    if is_hidden(entry) {
        return Ok(AccountRecord {
            hidden: true,
            has_pvp: false,
            battles: None,
            wins: None,
            damage: None,
        });
    }
    let pvp = entry
        .get("statistics")
        .and_then(|statistics| statistics.get("pvp"));
    let Some(pvp) = pvp.filter(|pvp| pvp.is_object()) else {
        return Ok(AccountRecord {
            hidden: false,
            has_pvp: false,
            battles: None,
            wins: None,
            damage: None,
        });
    };
    Ok(AccountRecord {
        hidden: false,
        has_pvp: true,
        battles: pvp
            .get("battles_count")
            .or_else(|| pvp.get("battles"))
            .and_then(number_u64),
        wins: pvp.get("wins").and_then(number_u64),
        damage: pvp.get("damage_dealt").and_then(number_f64),
    })
}

/// Decodes one ship profile entry. Hidden or missing ship data yields `None`.
pub fn parse_ship(
    document: &serde_json::Value,
    account_id: &str,
    ship_id: &str,
) -> Result<Option<ShipRecord>, StatsError> {
    ensure_ok(document)?;
    let Some(entry) = document
        .get("data")
        .and_then(|data| data.get(account_id))
        .filter(|entry| entry.is_object())
    else {
        return Ok(None);
    };
    if is_hidden(entry) {
        return Ok(None);
    }
    let Some(pvp) = entry
        .get("statistics")
        .and_then(|statistics| statistics.get(ship_id))
        .and_then(|ship| ship.get("pvp"))
        .filter(|pvp| pvp.is_object())
    else {
        return Ok(None);
    };
    Ok(Some(ShipRecord {
        battles: pvp
            .get("battles_count")
            .or_else(|| pvp.get("battles"))
            .and_then(number_u64),
        wins: pvp.get("wins").and_then(number_u64),
        damage: pvp.get("damage_dealt").and_then(number_f64),
    }))
}

fn ensure_ok(document: &serde_json::Value) -> Result<(), StatsError> {
    match document.get("status").and_then(serde_json::Value::as_str) {
        Some("ok") => Ok(()),
        Some("error") => {
            let message = document
                .get("error")
                .and_then(|error| error.get("message"))
                .and_then(serde_json::Value::as_str)
                .unwrap_or("未知错误")
                .to_owned();
            Err(StatsError::Api(message))
        }
        Some(other) => Err(StatsError::Api(format!("状态为 {other}"))),
        None => Err(StatsError::Decode("响应缺少 status 字段".to_owned())),
    }
}

fn is_hidden(entry: &serde_json::Value) -> bool {
    match entry.get("hidden_profile") {
        Some(serde_json::Value::Bool(hidden)) => *hidden,
        Some(serde_json::Value::String(value)) => value.eq_ignore_ascii_case("true"),
        _ => false,
    }
}

fn id_value(value: &serde_json::Value) -> Option<String> {
    match value {
        serde_json::Value::String(text) if valid_numeric_id(text) => Some(text.clone()),
        serde_json::Value::Number(number) => number.as_u64().map(|id| id.to_string()),
        _ => None,
    }
}

fn number_u64(value: &serde_json::Value) -> Option<u64> {
    value
        .as_u64()
        .or_else(|| value.as_f64().filter(|n| *n >= 0.0).map(|n| n as u64))
}

fn number_f64(value: &serde_json::Value) -> Option<f64> {
    value.as_f64().filter(|n| n.is_finite() && *n >= 0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_percent_encoded_as_one_path_segment() {
        assert_eq!(encode_name("a b"), "a%20b");
        assert_eq!(encode_name("a/b?c"), "a%2Fb%3Fc");
        assert_eq!(encode_name("Игрок"), "%D0%98%D0%B3%D1%80%D0%BE%D0%BA");
    }

    #[test]
    fn urls_use_the_fixed_region_hosts() {
        assert_eq!(
            search_url(Region::Asia, "a b"),
            "https://vortex.worldofwarships.asia/api/accounts/search/a%20b"
        );
        assert_eq!(
            account_url(Region::Ru, "1001"),
            "https://vortex.korabli.su/api/accounts/1001/"
        );
        assert_eq!(
            ship_url(Region::Eu, "1001", "3542328112"),
            "https://vortex.worldofwarships.eu/api/accounts/1001/ships/3542328112/pvp/"
        );
    }

    #[test]
    fn numeric_ids_are_validated() {
        assert!(valid_numeric_id("3542328112"));
        assert!(!valid_numeric_id(""));
        assert!(!valid_numeric_id("12a"));
        assert!(!valid_numeric_id("-1"));
        assert!(!valid_numeric_id("000"));
        assert!(!valid_numeric_id(&"1".repeat(21)));
    }
}
