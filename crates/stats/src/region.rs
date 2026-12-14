use serde::{Deserialize, Serialize};

/// Supported game regions.
///
/// The set is a fixed allowlist: no caller-provided host name is ever used.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Region {
    /// Asia (`worldofwarships.asia`).
    Asia,
    /// Europe (`worldofwarships.eu`).
    Eu,
    /// North America (`worldofwarships.com`).
    Na,
    /// Russia / Lesta (`korabli.su`).
    Ru,
}

impl Region {
    /// Every supported region, in display order.
    pub const ALL: [Self; 4] = [Self::Asia, Self::Eu, Self::Na, Self::Ru];

    /// Stable lower-case region code used by the interface.
    pub const fn code(self) -> &'static str {
        match self {
            Self::Asia => "asia",
            Self::Eu => "eu",
            Self::Na => "na",
            Self::Ru => "ru",
        }
    }

    /// Host name of the region's public API family.
    pub const fn host(self) -> &'static str {
        match self {
            Self::Asia => "worldofwarships.asia",
            Self::Eu => "worldofwarships.eu",
            Self::Na => "worldofwarships.com",
            Self::Ru => "korabli.su",
        }
    }

    /// Base URL of the region's Vortex API.
    pub fn vortex_base(self) -> String {
        format!("https://vortex.{}", self.host())
    }

    /// Returns the region for a lower-case code, if it is supported.
    pub fn from_code(code: &str) -> Option<Self> {
        match code.to_ascii_lowercase().as_str() {
            "asia" => Some(Self::Asia),
            "eu" => Some(Self::Eu),
            "na" => Some(Self::Na),
            "ru" => Some(Self::Ru),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn region_codes_are_a_fixed_allowlist() {
        assert_eq!(Region::from_code("ASIA"), Some(Region::Asia));
        assert_eq!(Region::from_code("ru"), Some(Region::Ru));
        assert_eq!(Region::from_code("cn"), None);
        assert_eq!(Region::from_code(""), None);
        assert_eq!(Region::Ru.vortex_base(), "https://vortex.korabli.su");
        assert_eq!(
            Region::Na.vortex_base(),
            "https://vortex.worldofwarships.com"
        );
    }
}
