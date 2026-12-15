//! Client and game-locale identifiers.

/// Replay/game client a text lookup belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum GameClient {
    Wargaming,
    Lesta,
}

impl GameClient {
    /// Stable short name used for bundled data files and diagnostics.
    pub fn key(self) -> &'static str {
        match self {
            Self::Wargaming => "wg",
            Self::Lesta => "lesta",
        }
    }
}

/// The seven game text locales the application offers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum GameLanguage {
    ZhCn,
    ZhTw,
    En,
    Ru,
    De,
    Ja,
    Es,
}

impl GameLanguage {
    /// All supported locales in stable UI order.
    pub const ALL: [Self; 7] = [
        Self::ZhCn,
        Self::ZhTw,
        Self::En,
        Self::Ru,
        Self::De,
        Self::Ja,
        Self::Es,
    ];

    /// Locale tag stored in preferences and sent over IPC.
    pub fn tag(self) -> &'static str {
        match self {
            Self::ZhCn => "zh-CN",
            Self::ZhTw => "zh-TW",
            Self::En => "en",
            Self::Ru => "ru",
            Self::De => "de",
            Self::Ja => "ja",
            Self::Es => "es",
        }
    }

    /// Parses a BCP 47-like tag, a MO `Language` value or a game locale code.
    ///
    /// A bare `zh` is ambiguous between Simplified and Traditional Chinese and
    /// returns `None`; callers resolve it from the PO project metadata or the
    /// installation's `lang_code`.
    pub fn from_tag(raw: &str) -> Option<Self> {
        let tag = raw.trim().replace('_', "-").to_ascii_lowercase();
        let mut parts = tag.split('-');
        let language = parts.next()?;
        let rest: Vec<&str> = parts.collect();
        match language {
            "zh" => {
                if rest.is_empty() {
                    None
                } else if rest
                    .iter()
                    .any(|part| ["hant", "tw", "hk", "mo"].contains(part))
                {
                    Some(Self::ZhTw)
                } else if rest.iter().any(|part| ["hans", "cn", "sg"].contains(part)) {
                    Some(Self::ZhCn)
                } else {
                    None
                }
            }
            "en" => Some(Self::En),
            "ru" => Some(Self::Ru),
            "de" => Some(Self::De),
            "ja" => Some(Self::Ja),
            "es" => Some(Self::Es),
            _ => None,
        }
    }

    /// Languages tried after the requested locale, in order.
    ///
    /// Traditional Chinese prefers Simplified Chinese. The chain ends with
    /// English for World of Warships and Russian for Мир кораблей.
    pub fn fallback_chain(self, client: GameClient) -> &'static [Self] {
        use GameLanguage::{De, En, Es, Ja, Ru, ZhCn, ZhTw};
        match (client, self) {
            (_, En) => match client {
                GameClient::Wargaming => &[],
                GameClient::Lesta => &[Ru],
            },
            (_, ZhTw) => match client {
                GameClient::Wargaming => &[ZhCn, En],
                GameClient::Lesta => &[ZhCn, En, Ru],
            },
            (_, ZhCn) => match client {
                GameClient::Wargaming => &[En],
                GameClient::Lesta => &[En, Ru],
            },
            (_, Ru) => match client {
                GameClient::Wargaming => &[En],
                GameClient::Lesta => &[],
            },
            (_, De) | (_, Ja) | (_, Es) => match client {
                GameClient::Wargaming => &[En],
                GameClient::Lesta => &[En, Ru],
            },
        }
    }

    /// Spanish game clients always show English ship names.
    pub fn ship_language(self) -> Self {
        match self {
            Self::Es => Self::En,
            other => other,
        }
    }

    /// Index into the bundled dictionary table.
    pub(crate) fn index(self) -> usize {
        match self {
            Self::ZhCn => 0,
            Self::ZhTw => 1,
            Self::En => 2,
            Self::Ru => 3,
            Self::De => 4,
            Self::Ja => 5,
            Self::Es => 6,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tags_parse_for_every_locale() {
        for language in GameLanguage::ALL {
            assert_eq!(GameLanguage::from_tag(language.tag()), Some(language));
        }
        assert_eq!(GameLanguage::from_tag("zh_CN"), Some(GameLanguage::ZhCn));
        assert_eq!(
            GameLanguage::from_tag("zh-Hant-HK"),
            Some(GameLanguage::ZhTw)
        );
        assert_eq!(GameLanguage::from_tag("en-US"), Some(GameLanguage::En));
        assert_eq!(GameLanguage::from_tag("zh"), None);
        assert_eq!(GameLanguage::from_tag("fr"), None);
    }

    #[test]
    fn fallback_chains_match_the_documented_order() {
        use GameLanguage::{De, En, Es, Ja, Ru, ZhCn, ZhTw};
        assert_eq!(ZhTw.fallback_chain(GameClient::Wargaming), &[ZhCn, En]);
        assert_eq!(ZhTw.fallback_chain(GameClient::Lesta), &[ZhCn, En, Ru]);
        assert_eq!(De.fallback_chain(GameClient::Wargaming), &[En]);
        assert_eq!(De.fallback_chain(GameClient::Lesta), &[En, Ru]);
        assert_eq!(Ja.fallback_chain(GameClient::Lesta), &[En, Ru]);
        assert_eq!(Es.fallback_chain(GameClient::Lesta), &[En, Ru]);
        assert_eq!(Ru.fallback_chain(GameClient::Wargaming), &[En]);
        assert_eq!(Ru.fallback_chain(GameClient::Lesta), &[]);
        assert_eq!(En.fallback_chain(GameClient::Wargaming), &[]);
        assert_eq!(En.fallback_chain(GameClient::Lesta), &[Ru]);
        assert_eq!(ZhCn.fallback_chain(GameClient::Wargaming), &[En]);
    }

    #[test]
    fn spanish_ships_use_english() {
        assert_eq!(GameLanguage::Es.ship_language(), GameLanguage::En);
        for language in GameLanguage::ALL {
            if language != GameLanguage::Es {
                assert_eq!(language.ship_language(), language);
            }
        }
    }
}
