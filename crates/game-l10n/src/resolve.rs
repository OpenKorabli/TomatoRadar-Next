//! Ordered text sources with per-key language fallback.
//!
//! The order is manual import, local game files, cached download, bundled
//! exact locale, then language fallback. Only the local and bundled sources
//! exist today; manual import and cached downloads can implement
//! [`TextProvider`] later without changing the resolver or its callers.

use crate::bundled::BundledText;
use crate::language::{GameClient, GameLanguage};

/// Where a resolved game string came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum TextSourceKind {
    /// User-supplied MO or dictionary import (stage 3).
    ManualImport,
    /// Translation files and mods read from the installed game.
    Local,
    /// Previously downloaded compact dictionary (stage 3).
    CachedDownload,
    /// Dictionary compiled into the application.
    Bundled,
}

/// A text provider that can be inserted into a [`TextResolver`].
pub trait TextProvider: Send + Sync {
    /// Priority tier of this provider.
    fn kind(&self) -> TextSourceKind;

    /// Looks up an exact key in one locale. Missing values return `None`.
    fn lookup(&self, client: GameClient, language: GameLanguage, key: &str) -> Option<String>;
}

/// Bundled compact dictionary as a provider.
#[derive(Debug, Clone, Copy, Default)]
pub struct BundledProvider;

impl TextProvider for BundledProvider {
    fn kind(&self) -> TextSourceKind {
        TextSourceKind::Bundled
    }

    fn lookup(&self, client: GameClient, language: GameLanguage, key: &str) -> Option<String> {
        BundledText.lookup(client, language, key).map(str::to_owned)
    }
}

/// Result of a successful lookup, including which fallback was used.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedText {
    /// Display text.
    pub text: String,
    /// Locale the text was actually found in.
    pub language: GameLanguage,
    /// Source tier that supplied it.
    pub source: TextSourceKind,
}

/// Resolves game strings through ordered providers and language fallbacks.
#[derive(Default)]
pub struct TextResolver {
    providers: Vec<Box<dyn TextProvider>>,
}

impl TextResolver {
    /// Creates an empty resolver.
    pub fn new() -> Self {
        Self::default()
    }

    /// Creates a resolver with the bundled dictionary provider.
    pub fn with_bundled() -> Self {
        let mut resolver = Self::new();
        resolver.add(Box::new(BundledProvider));
        resolver
    }

    /// Inserts a provider and keeps providers ordered by source priority.
    ///
    /// Providers of the same tier keep their insertion order. Stage 3 manual
    /// imports and cached downloads use this same entry point.
    pub fn add(&mut self, provider: Box<dyn TextProvider>) {
        self.providers.push(provider);
        self.providers.sort_by_key(|provider| provider.kind());
    }

    /// Number of registered providers.
    pub fn len(&self) -> usize {
        self.providers.len()
    }

    /// Whether no provider is registered.
    pub fn is_empty(&self) -> bool {
        self.providers.is_empty()
    }

    /// Resolves one key.
    ///
    /// The requested locale is tried in every provider first. Only then are
    /// the client's fallback locales tried in order, again across every
    /// provider. A missing key therefore falls back per key.
    pub fn resolve(
        &self,
        client: GameClient,
        language: GameLanguage,
        key: &str,
    ) -> Option<ResolvedText> {
        for locale in
            std::iter::once(language).chain(language.fallback_chain(client).iter().copied())
        {
            for provider in &self.providers {
                if let Some(text) = provider.lookup(client, locale, key) {
                    if !text.trim().is_empty() {
                        return Some(ResolvedText {
                            text,
                            language: locale,
                            source: provider.kind(),
                        });
                    }
                }
            }
        }
        None
    }
}

/// Resolves one key through a caller-supplied per-locale lookup.
///
/// For every locale, `lookup` must exhaust all of that locale's configured
/// sources (including the bundled dictionary) before returning `None`. The
/// requested locale is tried first, then the client's fallback chain. Every
/// locale uses its own source settings because the callback receives the
/// locale it is resolving.
pub fn resolve_per_locale<F>(
    client: GameClient,
    language: GameLanguage,
    key: &str,
    mut lookup: F,
) -> Option<ResolvedText>
where
    F: FnMut(GameLanguage, &str) -> Option<(String, TextSourceKind)>,
{
    for locale in std::iter::once(language).chain(language.fallback_chain(client).iter().copied()) {
        if let Some((text, source)) = lookup(locale, key) {
            if !text.trim().is_empty() {
                return Some(ResolvedText {
                    text,
                    language: locale,
                    source,
                });
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    struct MemorySource {
        kind: TextSourceKind,
        values: Vec<(GameClient, GameLanguage, &'static str, &'static str)>,
    }

    impl TextProvider for MemorySource {
        fn kind(&self) -> TextSourceKind {
            self.kind
        }

        fn lookup(&self, client: GameClient, language: GameLanguage, key: &str) -> Option<String> {
            self.values
                .iter()
                .find(|(entry_client, entry_language, entry_key, _)| {
                    *entry_client == client && *entry_language == language && *entry_key == key
                })
                .map(|(_, _, _, value)| (*value).to_owned())
        }
    }

    #[test]
    fn priority_is_manual_local_cached_bundled_exact_then_fallback() {
        let mut resolver = TextResolver::new();
        resolver.add(Box::new(MemorySource {
            kind: TextSourceKind::Bundled,
            values: vec![
                (GameClient::Wargaming, GameLanguage::En, "K", "bundled-en"),
                (GameClient::Wargaming, GameLanguage::ZhCn, "K", "bundled-zh"),
            ],
        }));
        resolver.add(Box::new(MemorySource {
            kind: TextSourceKind::Local,
            values: vec![(GameClient::Wargaming, GameLanguage::ZhCn, "K", "local-zh")],
        }));

        let exact_bundled = resolver
            .resolve(GameClient::Wargaming, GameLanguage::En, "K")
            .expect("bundled exact");
        assert_eq!(exact_bundled.text, "bundled-en");
        assert_eq!(exact_bundled.source, TextSourceKind::Bundled);

        let fallback_local = resolver
            .resolve(GameClient::Wargaming, GameLanguage::Es, "K")
            .expect("fallback");
        assert_eq!(fallback_local.text, "bundled-en");
        assert_eq!(fallback_local.language, GameLanguage::En);

        let mut resolver = TextResolver::new();
        resolver.add(Box::new(MemorySource {
            kind: TextSourceKind::Local,
            values: vec![(GameClient::Wargaming, GameLanguage::ZhCn, "K", "local-zh")],
        }));
        resolver.add(Box::new(MemorySource {
            kind: TextSourceKind::Bundled,
            values: vec![(GameClient::Wargaming, GameLanguage::ZhCn, "K", "bundled-zh")],
        }));
        assert_eq!(
            resolver
                .resolve(GameClient::Wargaming, GameLanguage::ZhCn, "K")
                .expect("local exact")
                .text,
            "local-zh"
        );

        let mut resolver = TextResolver::new();
        resolver.add(Box::new(MemorySource {
            kind: TextSourceKind::ManualImport,
            values: vec![(GameClient::Wargaming, GameLanguage::En, "K", "manual-en")],
        }));
        resolver.add(Box::new(MemorySource {
            kind: TextSourceKind::Local,
            values: vec![(GameClient::Wargaming, GameLanguage::En, "K", "local-en")],
        }));
        assert_eq!(
            resolver
                .resolve(GameClient::Wargaming, GameLanguage::En, "K")
                .expect("manual exact")
                .text,
            "manual-en"
        );
    }

    #[test]
    fn missing_keys_fall_back_per_key_and_client_chain() {
        let mut resolver = TextResolver::new();
        resolver.add(Box::new(MemorySource {
            kind: TextSourceKind::Bundled,
            values: vec![
                (GameClient::Lesta, GameLanguage::En, "KEY", "en"),
                (GameClient::Lesta, GameLanguage::Ru, "KEY", "ru"),
                (GameClient::Lesta, GameLanguage::En, "OTHER", "other-en"),
            ],
        }));
        let answer = resolver
            .resolve(GameClient::Lesta, GameLanguage::ZhTw, "KEY")
            .expect("fallback to Russian after English? No: English exists first");
        assert_eq!(answer.text, "en");
        assert_eq!(answer.language, GameLanguage::En);
        let other = resolver
            .resolve(GameClient::Lesta, GameLanguage::ZhTw, "OTHER")
            .expect("other key");
        assert_eq!(other.text, "other-en");

        let mut resolver = TextResolver::new();
        resolver.add(Box::new(MemorySource {
            kind: TextSourceKind::Bundled,
            values: vec![(GameClient::Lesta, GameLanguage::Ru, "ONLY_RU", "ru")],
        }));
        let fallback = resolver
            .resolve(GameClient::Lesta, GameLanguage::De, "ONLY_RU")
            .expect("Lesta ends at Russian");
        assert_eq!(fallback.language, GameLanguage::Ru);
        assert_eq!(fallback.source, TextSourceKind::Bundled);
    }

    #[test]
    fn per_locale_resolution_uses_each_locale_settings_before_fallback() {
        let mut seen = Vec::new();
        let resolved = resolve_per_locale(
            GameClient::Wargaming,
            GameLanguage::ZhTw,
            "KEY",
            |locale, _key| {
                seen.push(locale);
                match locale {
                    // The requested locale has every source disabled and no
                    // bundled value, so the next locale is consulted.
                    GameLanguage::ZhTw => None,
                    GameLanguage::ZhCn => Some(("zh".to_owned(), TextSourceKind::Local)),
                    _ => Some(("en".to_owned(), TextSourceKind::Bundled)),
                }
            },
        )
        .expect("per-locale resolution");
        assert_eq!(
            seen,
            vec![GameLanguage::ZhTw, GameLanguage::ZhCn],
            "each locale is exhausted before the next one is tried"
        );
        assert_eq!(resolved.text, "zh");
        assert_eq!(resolved.language, GameLanguage::ZhCn);
        assert_eq!(resolved.source, TextSourceKind::Local);

        let empty = resolve_per_locale(
            GameClient::Wargaming,
            GameLanguage::En,
            "KEY",
            |_locale, _key| Some(("   ".to_owned(), TextSourceKind::Bundled)),
        );
        assert!(empty.is_none(), "blank values are not resolved");
    }
}
