//! Fixed feedback destinations for the About page.
//!
//! The interface sends only one fixed enum value. No URL, host, scheme or
//! text is accepted from the webview, so these three links are the only
//! external pages this command can ever hand to the operating system.

use serde::Deserialize;

use crate::profile_links;

/// One fixed feedback destination shown on the About page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub enum FeedbackSite {
    #[serde(rename = "issues")]
    Issues,
    #[serde(rename = "discord")]
    Discord,
    #[serde(rename = "qq")]
    Qq,
}

/// One fixed project/origin link shown on the About page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub enum AboutLink {
    #[serde(rename = "repo")]
    Repo,
    #[serde(rename = "aperadar")]
    ApeRadar,
}

/// GitHub issue tracker for the current project repository.
pub const ISSUES_URL: &str = "https://github.com/OpenKorabli/TomatoRadar-Next/issues";
/// Community Discord invite.
pub const DISCORD_URL: &str = "https://discord.gg/5TudfUyQZV";
/// QQ group invite.
pub const QQ_URL: &str = "https://qm.qq.com/q/c8HD2Aw1Wg";
/// Current project repository on GitHub.
pub const REPO_URL: &str = "https://github.com/OpenKorabli/TomatoRadar-Next";
/// Upstream ApeRadar project page.
pub const APERADAR_URL: &str = "https://lxdev.org/aperadar/";

impl FeedbackSite {
    /// Returns the only URL this fixed destination can open.
    pub fn url(self) -> &'static str {
        match self {
            Self::Issues => ISSUES_URL,
            Self::Discord => DISCORD_URL,
            Self::Qq => QQ_URL,
        }
    }
}

impl AboutLink {
    /// Returns the only URL this fixed About link can open.
    pub fn url(self) -> &'static str {
        match self {
            Self::Repo => REPO_URL,
            Self::ApeRadar => APERADAR_URL,
        }
    }
}

/// Hands one fixed feedback destination to the default browser.
///
/// The caller cannot supply a URL. The existing native helper is reused so
/// no shell interpreter, parameters or arbitrary program are involved.
pub async fn open_feedback(site: FeedbackSite) -> Result<(), String> {
    let url = site.url();
    tauri::async_runtime::spawn_blocking(move || profile_links::open_in_default_browser(url))
        .await
        .map_err(|error| format!("无法打开外部浏览器：{error}"))?
}

/// Hands one fixed About page link to the default browser.
pub async fn open_about_link(link: AboutLink) -> Result<(), String> {
    let url = link.url();
    tauri::async_runtime::spawn_blocking(move || profile_links::open_in_default_browser(url))
        .await
        .map_err(|error| format!("无法打开外部浏览器：{error}"))?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_feedback_destination_has_exactly_its_fixed_url() {
        assert_eq!(
            FeedbackSite::Issues.url(),
            "https://github.com/OpenKorabli/TomatoRadar-Next/issues"
        );
        assert_eq!(FeedbackSite::Discord.url(), "https://discord.gg/5TudfUyQZV");
        assert_eq!(FeedbackSite::Qq.url(), "https://qm.qq.com/q/c8HD2Aw1Wg");
        for site in [
            FeedbackSite::Issues,
            FeedbackSite::Discord,
            FeedbackSite::Qq,
        ] {
            let url = site.url();
            assert!(url.starts_with("https://"), "{url}");
            assert!(!url.contains(' '), "{url}");
            assert!(!url.contains('\\'), "{url}");
        }
    }

    #[test]
    fn only_the_three_fixed_site_names_deserialize() {
        for (encoded, expected) in [
            ("\"issues\"", FeedbackSite::Issues),
            ("\"discord\"", FeedbackSite::Discord),
            ("\"qq\"", FeedbackSite::Qq),
        ] {
            let site: FeedbackSite = serde_json::from_str(encoded).expect("fixed site");
            assert_eq!(site, expected);
        }
        for refused in [
            "\"https://github.com/OpenKorabli/TomatoRadar-Next/issues\"",
            "\"http://example.com\"",
            "\"Issues\"",
            "\"\"",
            "7",
            "null",
        ] {
            assert!(
                serde_json::from_str::<FeedbackSite>(refused).is_err(),
                "{refused}"
            );
        }
    }

    #[test]
    fn every_about_link_has_exactly_its_fixed_url_and_deserializes_only_allowlisted_names() {
        assert_eq!(
            AboutLink::Repo.url(),
            "https://github.com/OpenKorabli/TomatoRadar-Next"
        );
        assert_eq!(AboutLink::ApeRadar.url(), "https://lxdev.org/aperadar/");
        for link in [AboutLink::Repo, AboutLink::ApeRadar] {
            let url = link.url();
            assert!(url.starts_with("https://"), "{url}");
            assert!(!url.contains(' '), "{url}");
            assert!(!url.contains('\\'), "{url}");
        }
        assert_eq!(
            serde_json::from_str::<AboutLink>("\"repo\"").expect("repo"),
            AboutLink::Repo
        );
        assert_eq!(
            serde_json::from_str::<AboutLink>("\"aperadar\"").expect("aperadar"),
            AboutLink::ApeRadar
        );
        for refused in [
            "\"https://github.com/OpenKorabli/TomatoRadar-Next\"",
            "\"https://lxdev.org/aperadar/\"",
            "\"http://example.com\"",
            "\"Repo\"",
            "\"\"",
            "7",
            "null",
        ] {
            assert!(
                serde_json::from_str::<AboutLink>(refused).is_err(),
                "{refused}"
            );
        }
    }
}
