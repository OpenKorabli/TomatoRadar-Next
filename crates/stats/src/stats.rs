use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Outcome of a statistics lookup.
///
/// A hidden profile and a profile without usable PvP data are distinct from a
/// transport or API failure, which is returned as [`StatsError`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ProfileStatus {
    /// Account statistics were read normally.
    #[default]
    Ok,
    /// The player hides their profile.
    Hidden,
    /// The profile exists but exposes no usable PvP statistics.
    Unavailable,
}

/// PvP statistics for one player and, optionally, one ship.
///
/// `battles` is never negative. Rates are percentages in `0.0..=100.0` and are
/// `None` when the denominator is zero. Ship fields are `None` when no ship id
/// was queried, when the ship has no PvP battles, or when the profile is not
/// readable.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Stats {
    /// Total PvP battles on the account.
    pub battles: u64,
    /// Account PvP win rate in percent.
    pub win_rate: Option<f64>,
    /// Account average damage per battle.
    pub avg_damage: Option<f64>,
    /// PvP battles in the queried ship.
    pub ship_battles: Option<u64>,
    /// Win rate in the queried ship, in percent.
    pub ship_win_rate: Option<f64>,
    /// Average damage per battle in the queried ship.
    pub ship_avg_damage: Option<f64>,
    /// Numeric account id this lookup resolved to, when one is known.
    ///
    /// The id stays a string so a long decimal id keeps every digit instead of
    /// passing through a floating-point number. It is also set for hidden and
    /// unavailable profiles, where the account itself was found but its
    /// statistics could not be read.
    pub account_id: Option<String>,
    /// Whether the lookup was readable or limited.
    pub status: ProfileStatus,
}

impl Stats {
    /// Returns a result that carries no statistics and the given status.
    pub(crate) fn empty(status: ProfileStatus, account_id: String) -> Self {
        Self {
            battles: 0,
            win_rate: None,
            avg_damage: None,
            ship_battles: None,
            ship_win_rate: None,
            ship_avg_damage: None,
            account_id: Some(account_id),
            status,
        }
    }
}

/// Failure while looking up public statistics.
#[derive(Debug, Error)]
pub enum StatsError {
    /// An account id was supplied but is not a decimal number.
    #[error("账号 ID 必须是数字")]
    InvalidAccountId,
    /// A ship id was supplied but is not a decimal number.
    #[error("舰艇 ID 必须是数字")]
    InvalidShipId,
    /// An exact nickname search returned no matching account.
    #[error("未找到昵称为“{0}”的玩家")]
    PlayerNotFound(String),
    /// The request could not be completed.
    #[error("无法连接战绩服务：{0}")]
    Network(String),
    /// The request exceeded the configured timeout.
    #[error("战绩服务请求超时")]
    Timeout,
    /// The API answered with an error status or message.
    #[error("战绩服务返回错误：{0}")]
    Api(String),
    /// The response was not the expected JSON document.
    #[error("无法解析战绩数据：{0}")]
    Decode(String),
}

/// Converts a win count and battle count into a percentage.
pub(crate) fn win_rate_percent(wins: u64, battles: u64) -> Option<f64> {
    if battles == 0 {
        None
    } else {
        Some(wins as f64 / battles as f64 * 100.0)
    }
}

/// Converts a total damage value and battle count into an average.
pub(crate) fn average_damage(total_damage: f64, battles: u64) -> Option<f64> {
    if battles == 0 || !total_damage.is_finite() {
        None
    } else {
        Some(total_damage / battles as f64)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zero_denominators_produce_none() {
        assert_eq!(win_rate_percent(10, 0), None);
        assert_eq!(average_damage(1000.0, 0), None);
        assert_eq!(win_rate_percent(10, 20), Some(50.0));
        assert_eq!(average_damage(1000.0, 4), Some(250.0));
    }

    #[test]
    fn account_id_is_a_string_that_keeps_every_digit() {
        let stats = Stats {
            battles: 1,
            win_rate: None,
            avg_damage: None,
            ship_battles: None,
            ship_win_rate: None,
            ship_avg_damage: None,
            account_id: Some("1234567890123456789".to_owned()),
            status: ProfileStatus::Ok,
        };
        let json = serde_json::to_value(&stats).expect("stats serialize");
        assert_eq!(
            json.get("accountId").and_then(serde_json::Value::as_str),
            Some("1234567890123456789")
        );
        assert_eq!(
            json.get("status").and_then(serde_json::Value::as_str),
            Some("ok")
        );

        let empty = Stats::empty(ProfileStatus::Hidden, "42".to_owned());
        let json = serde_json::to_value(&empty).expect("hidden stats serialize");
        assert_eq!(
            json.get("accountId").and_then(serde_json::Value::as_str),
            Some("42")
        );
        assert_eq!(
            json.get("status").and_then(serde_json::Value::as_str),
            Some("hidden")
        );
    }
}
