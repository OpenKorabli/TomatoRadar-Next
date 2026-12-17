//! Resolves only the game strings a roster needs.
//!
//! The IPC payload carries the roster's map, mode, bot-like player names,
//! requested ship ids and the ship class keys. The response never includes
//! the full game dictionary. Local discovery is cached per client and game
//! root; callers run this on a blocking worker thread.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};
use tomato_game_l10n::{
    bundled_ship_index, class_mo_key, lookup_bundled, map_mo_key, mode_mo_key, resolve_per_locale,
    ship_mo_key, valid_ship_index, GameClient, GameLanguage, LocalText, MoCatalog, TextSourceKind,
};
use tomato_replay::Client;

use crate::game_text_store::{self, ManagedSource, SourceAction, SourceState};
use crate::preferences::Language;

/// One ship in the roster text request.
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct GameTextShip {
    /// Replay ship id. The response is keyed by this id.
    pub id: String,
    /// Internal game index carried by a downloaded catalog, when known.
    #[serde(default)]
    pub index: Option<String>,
}

/// Request for the roster's game text.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GameTextRequest {
    /// Replay client whose local install and dictionary are used.
    pub client: Client,
    /// Resolved game locale tag (never `auto` from the interface).
    pub language: Language,
    /// Selected game root or replay folder, when one is configured.
    #[serde(default)]
    pub game_root: Option<String>,
    /// Original replay map name, for example `spaces/28_naval_mission`.
    #[serde(default)]
    pub map_name: Option<String>,
    /// Original replay match group, for example `cooperative` or `pve`.
    #[serde(default)]
    pub match_group: Option<String>,
    /// Roster player names; only `IDS_` keys with a direct match are returned.
    #[serde(default)]
    pub player_names: Vec<String>,
    /// Roster ships.
    #[serde(default)]
    pub ships: Vec<GameTextShip>,
    /// Whether game MO ship names are requested.
    #[serde(default)]
    pub prefer_ship_names: bool,
    /// Stable ship class keys present on the roster.
    #[serde(default)]
    pub class_keys: Vec<String>,
}

/// Only the text needed for one roster.
#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct GameTextResponse {
    /// Resolved locale tag.
    pub locale: String,
    /// Map title, when a game key matched.
    pub map: Option<String>,
    /// Battle mode label, when a game key matched.
    pub mode: Option<String>,
    /// Localized bot display names keyed by the original `IDS_` name.
    pub players: HashMap<String, String>,
    /// Localized ship names keyed by replay ship id.
    pub ships: HashMap<String, String>,
    /// Localized ship class labels keyed by the stable class key.
    pub classes: HashMap<String, String>,
}

type LocalCache = HashMap<(GameClient, PathBuf), Option<Arc<LocalText>>>;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum ManagedKey {
    Download,
    Import { id: String, legacy: bool },
}

type ManagedCache = HashMap<(GameClient, GameLanguage, ManagedKey), Option<Arc<MoCatalog>>>;
type SourceCacheKey = (GameClient, GameLanguage, Option<PathBuf>);
type SourceCache = HashMap<SourceCacheKey, Arc<SourceState>>;

/// Cached read-only local inventories and managed dictionaries.
#[derive(Clone, Default)]
pub struct GameTextCache {
    local: Arc<Mutex<LocalCache>>,
    managed: Arc<Mutex<ManagedCache>>,
    sources: Arc<Mutex<SourceCache>>,
    config_dir: Option<Arc<PathBuf>>,
}

impl GameTextCache {
    /// Creates an empty cache.
    pub fn new() -> Self {
        Self::default()
    }

    /// Creates a cache that can also serve managed import and download files.
    pub fn for_config_dir(config_dir: PathBuf) -> Self {
        Self {
            config_dir: Some(Arc::new(config_dir)),
            ..Self::default()
        }
    }

    /// Drops every cached local inventory and managed dictionary.
    ///
    /// Managed changes call this after the new file was committed and before
    /// the next roster lookup. The next lookup then reads the changed file
    /// once and parses it again.
    pub fn invalidate(&self) {
        let mut local = self
            .local
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        local.clear();
        let mut managed = self
            .managed
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        managed.clear();
        let mut sources = self
            .sources
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        sources.clear();
    }

    /// Returns the local inventory for one client and root, reading at most
    /// once during the current selection.
    pub fn local_for(&self, client: GameClient, root: &Path) -> Option<Arc<LocalText>> {
        let mut guard = self
            .local
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        // Root inventories are lazy and cheap, but keep the cache small so a
        // long session that browses many folders cannot retain every loaded
        // active-locale MO indefinitely.
        if guard.len() >= 8 {
            guard.clear();
        }
        guard
            .entry((client, root.to_path_buf()))
            .or_insert_with(|| LocalText::discover(client, root).map(Arc::new))
            .clone()
    }

    fn source_state_for(
        &self,
        client: Client,
        game_client: GameClient,
        language: GameLanguage,
        root: Option<&Path>,
        local: Option<&Arc<LocalText>>,
    ) -> Arc<SourceState> {
        let key = (game_client, language, root.map(Path::to_path_buf));
        {
            let guard = self
                .sources
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if let Some(state) = guard.get(&key) {
                return Arc::clone(state);
            }
        }
        let layers: Vec<tomato_game_l10n::LocalLayerInfo> = local
            .map(|local| local.layer_infos(language))
            .unwrap_or_default();
        let state = match self.config_dir.as_deref() {
            Some(config_dir) => Arc::new(game_text_store::source_state(
                config_dir, client, language, &layers,
            )),
            None => Arc::new(game_text_store::local_source_state(&layers)),
        };
        let mut guard = self
            .sources
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if guard.len() >= 64 {
            guard.clear();
        }
        Arc::clone(guard.entry(key).or_insert(state))
    }

    fn managed_catalog(
        &self,
        game_client: GameClient,
        language: GameLanguage,
        key: ManagedKey,
    ) -> Option<Arc<MoCatalog>> {
        let config_dir = self.config_dir.as_ref()?;
        let cache_key = (game_client, language, key.clone());
        let mut guard = self
            .managed
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if guard.len() >= 128 {
            guard.clear();
        }
        guard
            .entry(cache_key)
            .or_insert_with(|| {
                let loaded = match &key {
                    ManagedKey::Download => game_text_store::load_managed_catalog(
                        config_dir.as_path(),
                        game_client,
                        language,
                        ManagedSource::Download,
                    ),
                    ManagedKey::Import { id, legacy } => game_text_store::load_import_catalog(
                        config_dir.as_path(),
                        game_client,
                        language,
                        id,
                        *legacy,
                    ),
                };
                loaded.map(Arc::new)
            })
            .clone()
    }

    fn lookup_in_state(
        &self,
        game_client: GameClient,
        language: GameLanguage,
        key: &str,
        state: &SourceState,
        local: Option<&Arc<LocalText>>,
        include_bundled: bool,
    ) -> Option<(String, TextSourceKind)> {
        for action in &state.plan {
            match action {
                SourceAction::Import { id, legacy } => {
                    if let Some(catalog) = self.managed_catalog(
                        game_client,
                        language,
                        ManagedKey::Import {
                            id: id.clone(),
                            legacy: *legacy,
                        },
                    ) {
                        if let Some(text) =
                            catalog.lookup(key).filter(|value| !value.trim().is_empty())
                        {
                            return Some((text.to_owned(), TextSourceKind::ManualImport));
                        }
                    }
                }
                SourceAction::Local { layers } => {
                    if let Some(local) = local {
                        if let Some(text) = local.lookup_selected(language, key, layers) {
                            return Some((text.to_owned(), TextSourceKind::Local));
                        }
                    }
                }
                SourceAction::Download => {
                    if let Some(catalog) =
                        self.managed_catalog(game_client, language, ManagedKey::Download)
                    {
                        if let Some(text) =
                            catalog.lookup(key).filter(|value| !value.trim().is_empty())
                        {
                            return Some((text.to_owned(), TextSourceKind::CachedDownload));
                        }
                    }
                }
                SourceAction::Bundled => {
                    if !include_bundled {
                        continue;
                    }
                    if let Some(text) = lookup_bundled(game_client, language, key) {
                        if !text.trim().is_empty() {
                            return Some((text.to_owned(), TextSourceKind::Bundled));
                        }
                    }
                }
            }
        }
        None
    }

    /// Resolves one request. IO and parse failures produce empty fields, never
    /// an error, so a missing or corrupt game file cannot break the interface.
    pub fn resolve(&self, request: &GameTextRequest) -> GameTextResponse {
        let client = game_client(request.client);
        let language = game_language(request.language);
        let root = request
            .game_root
            .as_deref()
            .map(Path::new)
            .filter(|root| !root.as_os_str().is_empty())
            .map(Path::to_path_buf);
        let local = root
            .as_deref()
            .and_then(|root| self.local_for(client, root));
        let mut states: HashMap<GameLanguage, Arc<SourceState>> = HashMap::new();
        let mut lookup = |target: GameLanguage,
                          key: &str,
                          include_bundled: bool|
         -> Option<(String, TextSourceKind)> {
            let state = states
                .entry(target)
                .or_insert_with(|| {
                    self.source_state_for(
                        request.client,
                        client,
                        target,
                        root.as_deref(),
                        local.as_ref(),
                    )
                })
                .clone();
            self.lookup_in_state(client, target, key, &state, local.as_ref(), include_bundled)
        };
        let mut resolve_key =
            |target: GameLanguage, key: &str, include_bundled: bool| -> Option<String> {
                resolve_per_locale(client, target, key, |locale, key| {
                    lookup(locale, key, include_bundled)
                })
                .map(|resolved| resolved.text)
            };

        let map = request
            .map_name
            .as_deref()
            .and_then(map_mo_key)
            .and_then(|key| resolve_key(language, &key, true));
        let mode = request
            .match_group
            .as_deref()
            .and_then(mode_mo_key)
            .and_then(|key| resolve_key(language, key, true));

        let mut players = HashMap::new();
        for name in &request.player_names {
            if name.len() > 128 || !name.starts_with("IDS_") {
                continue;
            }
            if let Some(text) = resolve_key(language, name, true) {
                players.insert(name.clone(), text);
            }
        }

        let mut ships = HashMap::new();
        if request.prefer_ship_names {
            // Spanish ship names are always English, even when the Spanish
            // game text itself is available. Ship lookups never fall back to
            // the bundled dictionary so real MO sources are not shadowed or
            // stale bundled names preferred over an updated ship catalog.
            let ship_language = language.ship_language();
            for ship in &request.ships {
                let index = ship
                    .index
                    .as_deref()
                    .map(str::trim)
                    .filter(|index| valid_ship_index(index))
                    .map(str::to_owned)
                    .or_else(|| bundled_ship_index(client, &ship.id).map(str::to_owned));
                let Some(key) = index.as_deref().and_then(ship_mo_key) else {
                    continue;
                };
                if let Some(text) = resolve_key(ship_language, &key, false) {
                    ships.insert(ship.id.clone(), text);
                }
            }
        }

        let mut classes = HashMap::new();
        for class_key in &request.class_keys {
            let Some(key) = class_mo_key(class_key) else {
                continue;
            };
            if let Some(text) = resolve_key(language, key, true) {
                classes.insert(class_key.clone(), text);
            }
        }

        GameTextResponse {
            locale: language.tag().to_owned(),
            map,
            mode,
            players,
            ships,
            classes,
        }
    }
}

pub(crate) fn game_client(client: Client) -> GameClient {
    match client {
        Client::Wargaming => GameClient::Wargaming,
        Client::Lesta => GameClient::Lesta,
    }
}

pub(crate) fn game_language(language: Language) -> GameLanguage {
    match language {
        // The interface resolves `auto` before calling and sends an explicit
        // locale. Keeping a deterministic fallback here makes direct IPC use
        // safe even when a caller skips that step.
        Language::Auto | Language::En => GameLanguage::En,
        Language::ZhCn => GameLanguage::ZhCn,
        Language::ZhTw => GameLanguage::ZhTw,
        Language::Ru => GameLanguage::Ru,
        Language::De => GameLanguage::De,
        Language::Ja => GameLanguage::Ja,
        Language::Es => GameLanguage::Es,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(client: Client, language: Language) -> GameTextRequest {
        GameTextRequest {
            client,
            language,
            game_root: None,
            map_name: Some("spaces/28_naval_mission".to_owned()),
            match_group: Some("cooperative".to_owned()),
            player_names: vec![
                "IDS_OP_01_04_ATAKER_C1".to_owned(),
                ":Buchan:".to_owned(),
                "RealPlayer".to_owned(),
            ],
            ships: vec![GameTextShip {
                id: "3540956368".to_owned(),
                index: None,
            }],
            prefer_ship_names: false,
            class_keys: vec!["destroyer".to_owned(), "battleship".to_owned()],
        }
    }

    #[test]
    fn bundled_roster_text_uses_exact_map_mode_bot_and_class_keys() {
        let cache = GameTextCache::new();
        let response = cache.resolve(&request(Client::Wargaming, Language::ZhCn));
        assert_eq!(response.locale, "zh-CN");
        assert_eq!(response.map.as_deref(), Some("荒漠之泪"));
        assert_eq!(response.mode.as_deref(), Some("联合作战"));
        assert_eq!(
            response
                .players
                .get("IDS_OP_01_04_ATAKER_C1")
                .map(String::as_str),
            Some("Dami")
        );
        assert!(!response.players.contains_key(":Buchan:"));
        assert!(!response.players.contains_key("RealPlayer"));
        assert!(response.ships.is_empty());
        assert_eq!(
            response.classes.get("destroyer").map(String::as_str),
            Some("驱逐舰")
        );
        assert_eq!(
            response.classes.get("battleship").map(String::as_str),
            Some("战列舰")
        );
    }

    #[test]
    fn cooperative_and_pve_are_distinguished() {
        let cache = GameTextCache::new();
        let mut cooperative = request(Client::Wargaming, Language::En);
        cooperative.match_group = Some("cooperative".to_owned());
        let mut pve = request(Client::Wargaming, Language::En);
        pve.match_group = Some("pve".to_owned());
        assert_eq!(
            cache.resolve(&cooperative).mode.as_deref(),
            Some("Co-op Battle")
        );
        assert_eq!(cache.resolve(&pve).mode.as_deref(), Some("Operations"));
    }

    fn mo_bytes(entries: &[(&str, &str)]) -> Vec<u8> {
        let count = entries.len();
        let mut keys = Vec::new();
        let mut values = Vec::new();
        for (key, value) in entries {
            keys.extend_from_slice(key.as_bytes());
            keys.push(0);
            values.extend_from_slice(value.as_bytes());
            values.push(0);
        }
        let mut key_offsets = Vec::new();
        let mut value_offsets = Vec::new();
        let mut cursor = 28 + count * 16;
        for (key, _) in entries {
            key_offsets.push((cursor, key.len()));
            cursor += key.len() + 1;
        }
        for (_, value) in entries {
            value_offsets.push((cursor, value.len()));
            cursor += value.len() + 1;
        }
        let mut out = Vec::with_capacity(cursor);
        let mut push = |value: u32| out.extend_from_slice(&value.to_le_bytes());
        push(0x9504_12de);
        push(0);
        push(count as u32);
        push(28);
        push((28 + count * 8) as u32);
        push(0);
        push(0);
        for (offset, length) in &key_offsets {
            push(*length as u32);
            push(*offset as u32);
        }
        for (offset, length) in &value_offsets {
            push(*length as u32);
            push(*offset as u32);
        }
        out.extend_from_slice(&keys);
        out.extend_from_slice(&values);
        out
    }

    fn temp_dir(label: &str) -> PathBuf {
        let timestamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("system clock")
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "tomato-radar-game-text-unit-{label}-{}-{timestamp}",
            std::process::id()
        ));
        std::fs::create_dir_all(&path).expect("create temp directory");
        path
    }

    #[test]
    fn prefer_ship_names_uses_real_mo_sources_and_skips_bundled_fallback() {
        let cache = GameTextCache::new();
        let mut without_mo = request(Client::Wargaming, Language::ZhCn);
        without_mo.prefer_ship_names = true;
        assert!(
            cache.resolve(&without_mo).ships.is_empty(),
            "ship names never fall back to bundled dictionaries"
        );

        let root = temp_dir("ship-mo");
        let zh_sg = root
            .join("bin")
            .join("77")
            .join("res")
            .join("texts")
            .join("zh_sg")
            .join("LC_MESSAGES")
            .join("global.mo");
        std::fs::create_dir_all(zh_sg.parent().expect("mo parent")).expect("create mo dir");
        std::fs::write(&zh_sg, mo_bytes(&[("IDS_PZSC719", "MO 天津")])).expect("write global.mo");

        let mut preferred = request(Client::Wargaming, Language::ZhCn);
        preferred.game_root = Some(root.to_string_lossy().into_owned());
        preferred.prefer_ship_names = true;
        let response = cache.resolve(&preferred);
        assert_eq!(
            response.ships.get("3540956368").map(String::as_str),
            Some("MO 天津"),
            "bundled ship index map resolves IDS_PZSC719 against local global.mo"
        );

        let mut indexed = request(Client::Wargaming, Language::ZhCn);
        indexed.game_root = Some(root.to_string_lossy().into_owned());
        indexed.prefer_ship_names = true;
        indexed.ships = vec![GameTextShip {
            id: "9999999999".to_owned(),
            index: Some("PZSC719".to_owned()),
        }];
        let response = cache.resolve(&indexed);
        assert_eq!(
            response.ships.get("9999999999").map(String::as_str),
            Some("MO 天津"),
            "a downloaded catalog's index works for new ships"
        );

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn spanish_ship_names_use_english_while_other_text_stays_spanish() {
        let cache = GameTextCache::new();
        let root = temp_dir("spanish-ship-mo");
        let en_mo = root
            .join("bin")
            .join("77")
            .join("res")
            .join("texts")
            .join("en")
            .join("LC_MESSAGES")
            .join("global.mo");
        std::fs::create_dir_all(en_mo.parent().expect("mo parent")).expect("create mo dir");
        std::fs::write(&en_mo, mo_bytes(&[("IDS_PZSC719", "Tianjin")]))
            .expect("write en global.mo");

        let mut request = request(Client::Wargaming, Language::Es);
        request.game_root = Some(root.to_string_lossy().into_owned());
        request.map_name = Some("spaces/28_naval_mission".to_owned());
        request.prefer_ship_names = true;
        let spanish = cache.resolve(&request);
        assert_eq!(spanish.map.as_deref(), Some("Lágrimas del desierto"));
        assert_eq!(
            spanish.ships.get("3540956368").map(String::as_str),
            Some("Tianjin"),
            "the English MO ship name is used for Spanish rosters"
        );

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn missing_or_corrupt_game_root_still_returns_bundled_text() {
        let cache = GameTextCache::new();
        let mut request = request(Client::Wargaming, Language::En);
        request.game_root = Some("Z:\\definitely-missing-game-root".to_owned());
        let response = cache.resolve(&request);
        assert_eq!(response.map.as_deref(), Some("Tears of the Desert"));
        assert_eq!(response.mode.as_deref(), Some("Co-op Battle"));

        let missing = std::env::temp_dir().join("tomato-radar-not-a-game");
        request.game_root = Some(missing.to_string_lossy().into_owned());
        let response = cache.resolve(&request);
        assert_eq!(response.mode.as_deref(), Some("Co-op Battle"));
    }

    #[test]
    fn unknown_language_and_player_names_are_left_alone() {
        let cache = GameTextCache::new();
        let mut request = request(Client::Wargaming, Language::ZhCn);
        request.player_names = vec![
            "IDS_NOT_A_BOT_KEY".to_owned(),
            "IDS_OP_01_04_ATAKER_C1".to_owned(),
            "IDS_OP_01_04_ATAKER_C1".to_owned(),
        ];
        let response = cache.resolve(&request);
        assert!(!response.players.contains_key("IDS_NOT_A_BOT_KEY"));
        assert!(response.players.contains_key("IDS_OP_01_04_ATAKER_C1"));
    }
}
