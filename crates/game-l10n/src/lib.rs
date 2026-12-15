//! Offline game text lookup for World of Warships and Мир кораблей.
//!
//! The crate has no dependency on the replay parser, the statistics client or
//! the desktop shell. It reads the game's GNU MO files from bytes, ships a
//! small set of prebuilt compact dictionaries for fallback, and discovers the
//! installed client's own text files when a game root is available.

pub mod bundled;
pub mod keys;
pub mod language;
pub mod local;
pub mod mo;
pub mod resolve;

pub use bundled::{bundled_ship_index, bundled_text, BundledText};
pub use keys::{class_mo_key, map_mo_key, mode_mo_key, ship_mo_key, valid_ship_index};
pub use language::{GameClient, GameLanguage};
pub use local::{detect_language, is_local_layer_id, LocalLayerInfo, LocalText};
pub use mo::{MoCatalog, MoError, MoMetadata};
pub use resolve::{
    resolve_per_locale, BundledProvider, ResolvedText, TextProvider, TextResolver, TextSourceKind,
};

/// Looks up one key in the compact bundled dictionaries.
pub fn lookup_bundled(
    client: GameClient,
    language: GameLanguage,
    key: &str,
) -> Option<&'static str> {
    bundled::BundledText.lookup(client, language, key)
}
