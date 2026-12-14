//! Allowlisted external player-profile links.
//!
//! The interface never sends a URL. It sends the loaded replay client, the
//! effective statistics region, one destination from a fixed set, a numeric
//! account id and the nickname. This module validates that input and assembles
//! the only supported `https` links, so no caller-controlled host, scheme or
//! path can reach the operating system.
//!
//! Opening a link is a separate, explicit step in [`open_in_default_browser`].
//! On Windows it uses `ShellExecuteW` with the `open` verb and the default
//! browser handler. The URL is passed as a single file argument and the function
//! passes no parameters and no working directory. Nothing is executed through a
//! shell interpreter and no arbitrary program or URL is accepted. Other
//! platforms return an honest error instead of pretending the page opened.

use serde::Deserialize;
use tomato_replay::Client;
use tomato_stats::Region;

/// One external statistics page that a player row can be opened on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub enum ProfileSite {
    /// The official regional profile.
    #[serde(rename = "official")]
    Official,
    /// WoWs Numbers, available for Wargaming accounts only.
    #[serde(rename = "wowsNumbers")]
    WowsNumbers,
    /// ProShips, available for Lesta accounts only.
    #[serde(rename = "proships")]
    ProShips,
    /// CryShips, available for Lesta accounts only.
    #[serde(rename = "cryships")]
    CryShips,
}

/// Why a profile link was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProfileLinkError {
    /// The destination does not exist for this client or region.
    UnsupportedCombination,
    /// The account id is not a positive bounded decimal number.
    InvalidAccountId,
    /// The nickname cannot be used as one URL path segment.
    InvalidName,
}

impl std::fmt::Display for ProfileLinkError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let message = match self {
            Self::UnsupportedCombination => "当前客户端无法打开该战绩站点。",
            Self::InvalidAccountId => "账号 ID 无效，无法打开战绩页面。",
            Self::InvalidName => "昵称无法用于战绩页面链接。",
        };
        formatter.write_str(message)
    }
}

/// Returns whether the client and region pair is a supported combination.
///
/// Wargaming replays resolve to Asia, Europe or North America. Lesta replays
/// always resolve to the Russian region, matching the statistics lookup.
pub fn client_region_allowed(client: Client, region: Region) -> bool {
    match client {
        Client::Wargaming => matches!(region, Region::Asia | Region::Eu | Region::Na),
        Client::Lesta => region == Region::Ru,
    }
}

/// Returns whether a destination exists for this client and region.
pub fn site_allowed(client: Client, region: Region, site: ProfileSite) -> bool {
    if !client_region_allowed(client, region) {
        return false;
    }
    match site {
        ProfileSite::Official => true,
        ProfileSite::WowsNumbers => client == Client::Wargaming,
        ProfileSite::ProShips | ProfileSite::CryShips => client == Client::Lesta,
    }
}

/// Returns whether a value is a positive, bounded decimal account id.
pub fn valid_account_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 20
        && value.bytes().all(|byte| byte.is_ascii_digit())
        && value.bytes().any(|byte| byte != b'0')
}

/// Returns whether a nickname can be encoded as one path segment.
fn valid_name(name: &str) -> bool {
    !name.trim().is_empty()
        && !name.starts_with(':')
        && !name.chars().any(|character| character.is_control())
}

/// Percent-encodes every byte outside the unreserved URL set.
///
/// Underscores, dots, hyphens and tildes stay visible. Spaces, unicode bytes,
/// `?`, `#`, `/` and `%` all become uppercase percent escapes, so the nickname
/// always stays one path component.
fn encode_name(name: &str) -> String {
    let mut encoded = String::with_capacity(name.len());
    for byte in name.as_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                encoded.push(*byte as char);
            }
            _ => {
                encoded.push('%');
                encoded.push(
                    char::from_digit(u32::from(*byte) >> 4, 16)
                        .unwrap_or('0')
                        .to_ascii_uppercase(),
                );
                encoded.push(
                    char::from_digit(u32::from(*byte) & 0x0f, 16)
                        .unwrap_or('0')
                        .to_ascii_uppercase(),
                );
            }
        }
    }
    encoded
}

/// Builds the one allowlisted link for a destination.
///
/// # Errors
///
/// Returns [`ProfileLinkError`] for an unsupported client, region or
/// destination combination, for an account id that is not a positive decimal
/// number of at most 20 digits, and for a blank, control-containing or AI
/// colon-prefixed nickname.
pub fn profile_url(
    client: Client,
    region: Region,
    site: ProfileSite,
    account_id: &str,
    name: &str,
) -> Result<String, ProfileLinkError> {
    if !site_allowed(client, region, site) {
        return Err(ProfileLinkError::UnsupportedCombination);
    }
    if !valid_account_id(account_id) {
        return Err(ProfileLinkError::InvalidAccountId);
    }
    if !valid_name(name) {
        return Err(ProfileLinkError::InvalidName);
    }
    let encoded = encode_name(name);
    let url = match site {
        ProfileSite::Official => match (client, region) {
            (Client::Lesta, Region::Ru) => {
                format!("https://profile.korabli.su/statistics/{account_id}/")
            }
            (Client::Wargaming, Region::Asia) => {
                format!("https://profile.worldofwarships.asia/statistics/{account_id}/")
            }
            (Client::Wargaming, Region::Eu) => {
                format!("https://profile.worldofwarships.eu/statistics/{account_id}/")
            }
            (Client::Wargaming, Region::Na) => {
                format!("https://profile.worldofwarships.com/statistics/{account_id}/")
            }
            _ => return Err(ProfileLinkError::UnsupportedCombination),
        },
        ProfileSite::WowsNumbers => {
            let prefix = match region {
                Region::Asia => "asia.",
                Region::Eu => "",
                Region::Na => "na.",
                Region::Ru => return Err(ProfileLinkError::UnsupportedCombination),
            };
            format!("https://{prefix}wows-numbers.com/player/{account_id}%2C{encoded}/")
        }
        ProfileSite::ProShips => format!("https://proships.su/stat/ru/p/{account_id}"),
        ProfileSite::CryShips => format!("https://cryships.ru/player/{account_id}"),
    };
    Ok(url)
}

/// Opens a validated profile link in the user's default browser.
///
/// # Errors
///
/// Returns a diagnostic when the process cannot hand the link to the default
/// browser. The caller renders a localized message.
#[cfg(windows)]
pub fn open_in_default_browser(url: &str) -> Result<(), String> {
    use windows::core::PCWSTR;
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    fn wide(value: &str) -> Vec<u16> {
        value.encode_utf16().chain(std::iter::once(0)).collect()
    }

    let operation = wide("open");
    let target = wide(url);
    // SAFETY: both wide buffers are null-terminated and outlive the call. The
    // URL is produced only by `profile_url`, so its scheme and host come from
    // this module's fixed allowlist. The call uses the default "open" verb
    // without parameters, a working directory or a shell interpreter.
    let result = unsafe {
        ShellExecuteW(
            None,
            PCWSTR(operation.as_ptr()),
            PCWSTR(target.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    let code = result.0 as isize;
    if code <= 32 {
        return Err(format!("无法打开默认浏览器（错误代码 {code}）。"));
    }
    Ok(())
}

/// Explains that external links cannot be opened on this platform.
///
/// # Errors
///
/// Always returns a diagnostic on non-Windows targets.
#[cfg(not(windows))]
pub fn open_in_default_browser(_url: &str) -> Result<(), String> {
    Err("当前系统不支持打开外部浏览器。".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn url(client: Client, region: Region, site: ProfileSite, name: &str) -> String {
        profile_url(client, region, site, "3542328112", name).expect("link is valid")
    }

    #[test]
    fn official_links_use_each_exact_regional_host() {
        assert_eq!(
            url(
                Client::Wargaming,
                Region::Asia,
                ProfileSite::Official,
                "玩家"
            ),
            "https://profile.worldofwarships.asia/statistics/3542328112/"
        );
        assert_eq!(
            url(Client::Wargaming, Region::Eu, ProfileSite::Official, "玩家"),
            "https://profile.worldofwarships.eu/statistics/3542328112/"
        );
        assert_eq!(
            url(Client::Wargaming, Region::Na, ProfileSite::Official, "玩家"),
            "https://profile.worldofwarships.com/statistics/3542328112/"
        );
        assert_eq!(
            url(Client::Lesta, Region::Ru, ProfileSite::Official, "Игрок"),
            "https://profile.korabli.su/statistics/3542328112/"
        );
    }

    #[test]
    fn wows_numbers_links_match_the_exact_hosts_and_separator() {
        assert_eq!(
            url(
                Client::Wargaming,
                Region::Asia,
                ProfileSite::WowsNumbers,
                "a b"
            ),
            "https://asia.wows-numbers.com/player/3542328112%2Ca%20b/"
        );
        assert_eq!(
            url(
                Client::Wargaming,
                Region::Eu,
                ProfileSite::WowsNumbers,
                "a_b"
            ),
            "https://wows-numbers.com/player/3542328112%2Ca_b/"
        );
        assert_eq!(
            url(
                Client::Wargaming,
                Region::Na,
                ProfileSite::WowsNumbers,
                "玩家"
            ),
            "https://na.wows-numbers.com/player/3542328112%2C%E7%8E%A9%E5%AE%B6/"
        );
    }

    #[test]
    fn lesta_only_sites_use_their_exact_routes() {
        assert_eq!(
            url(Client::Lesta, Region::Ru, ProfileSite::ProShips, "Игрок"),
            "https://proships.su/stat/ru/p/3542328112"
        );
        assert_eq!(
            url(Client::Lesta, Region::Ru, ProfileSite::CryShips, "Игрок"),
            "https://cryships.ru/player/3542328112"
        );
    }

    #[test]
    fn unsupported_client_region_and_site_combinations_are_refused() {
        let cases = [
            (Client::Lesta, Region::Ru, ProfileSite::WowsNumbers),
            (Client::Lesta, Region::Asia, ProfileSite::Official),
            (Client::Lesta, Region::Eu, ProfileSite::ProShips),
            (Client::Lesta, Region::Na, ProfileSite::CryShips),
            (Client::Wargaming, Region::Ru, ProfileSite::Official),
            (Client::Wargaming, Region::Ru, ProfileSite::ProShips),
            (Client::Wargaming, Region::Asia, ProfileSite::ProShips),
            (Client::Wargaming, Region::Eu, ProfileSite::CryShips),
        ];
        for (client, region, site) in cases {
            assert_eq!(
                profile_url(client, region, site, "3542328112", "玩家"),
                Err(ProfileLinkError::UnsupportedCombination),
                "{client:?} {region:?} {site:?}"
            );
        }
        assert!(!site_allowed(
            Client::Lesta,
            Region::Ru,
            ProfileSite::WowsNumbers
        ));
        assert!(!site_allowed(
            Client::Wargaming,
            Region::Asia,
            ProfileSite::CryShips
        ));
        assert!(site_allowed(
            Client::Wargaming,
            Region::Na,
            ProfileSite::WowsNumbers
        ));
        assert!(site_allowed(
            Client::Lesta,
            Region::Ru,
            ProfileSite::CryShips
        ));
    }

    #[test]
    fn malformed_account_ids_are_refused() {
        let too_long = "1".repeat(21);
        for id in [
            "",
            "0",
            "000",
            "-1",
            "+1",
            "12a",
            " 12",
            "12 ",
            "1.5",
            "1e3",
            "١٢٣",
            "3542328112\n",
            too_long.as_str(),
        ] {
            assert_eq!(
                profile_url(
                    Client::Wargaming,
                    Region::Asia,
                    ProfileSite::Official,
                    id,
                    "玩家"
                ),
                Err(ProfileLinkError::InvalidAccountId),
                "id {id:?}"
            );
        }
        assert!(valid_account_id("1"));
        assert!(valid_account_id("0000000001"));
        assert!(valid_account_id("1234567890123456789"));
        assert!(valid_account_id("12345678901234567890"));
        assert!(!valid_account_id("123456789012345678901"));
    }

    #[test]
    fn unsafe_nicknames_are_refused() {
        for name in ["", "   ", ":Bot 01", ":Bot", "a\nb", "a\tb", "a\u{0}b"] {
            assert_eq!(
                profile_url(
                    Client::Wargaming,
                    Region::Asia,
                    ProfileSite::WowsNumbers,
                    "3542328112",
                    name
                ),
                Err(ProfileLinkError::InvalidName),
                "name {name:?}"
            );
        }
    }

    #[test]
    fn special_names_stay_one_path_component() {
        assert_eq!(encode_name("a b/c?d#e%f,g"), "a%20b%2Fc%3Fd%23e%25f%2Cg");
        assert_eq!(encode_name("Игрок"), "%D0%98%D0%B3%D1%80%D0%BE%D0%BA");
        assert_eq!(encode_name("a_b-c.d~e"), "a_b-c.d~e");
        let link = url(
            Client::Wargaming,
            Region::Asia,
            ProfileSite::WowsNumbers,
            "a/b?c#d%e",
        );
        assert_eq!(
            link,
            "https://asia.wows-numbers.com/player/3542328112%2Ca%2Fb%3Fc%23d%25e/"
        );
        assert_eq!(link.matches("?").count(), 0);
        assert_eq!(link.matches('#').count(), 0);
        assert_eq!(link.matches(' ').count(), 0);
    }

    #[test]
    fn every_generated_link_is_https_on_an_allowlisted_host() {
        let hosts = [
            "profile.worldofwarships.asia",
            "profile.worldofwarships.eu",
            "profile.worldofwarships.com",
            "profile.korabli.su",
            "asia.wows-numbers.com",
            "wows-numbers.com",
            "na.wows-numbers.com",
            "proships.su",
            "cryships.ru",
        ];
        let combinations = [
            (Client::Wargaming, Region::Asia, ProfileSite::Official),
            (Client::Wargaming, Region::Eu, ProfileSite::Official),
            (Client::Wargaming, Region::Na, ProfileSite::Official),
            (Client::Lesta, Region::Ru, ProfileSite::Official),
            (Client::Wargaming, Region::Asia, ProfileSite::WowsNumbers),
            (Client::Wargaming, Region::Eu, ProfileSite::WowsNumbers),
            (Client::Wargaming, Region::Na, ProfileSite::WowsNumbers),
            (Client::Lesta, Region::Ru, ProfileSite::ProShips),
            (Client::Lesta, Region::Ru, ProfileSite::CryShips),
        ];
        for (client, region, site) in combinations {
            let link = url(client, region, site, "玩家");
            assert!(link.starts_with("https://"), "{link}");
            let host = link
                .trim_start_matches("https://")
                .split('/')
                .next()
                .expect("host");
            assert!(hosts.contains(&host), "unexpected host in {link}");
            assert!(!link.contains(' '), "{link}");
        }
    }
}
