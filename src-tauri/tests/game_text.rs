use std::collections::{HashMap, VecDeque};
use std::fs;
use std::future::Future;
use std::io::{Cursor, Write};
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use gc_download::types::{Backend, FileEntry, Manifest, PatchPart};
use tomato_game_l10n::{
    class_mo_key, lookup_bundled, map_mo_key, mode_mo_key, GameClient, GameLanguage,
};
use tomato_radar_lib::game_text::{GameTextCache, GameTextRequest, GameTextShip};
use tomato_radar_lib::game_text_download::{
    self, CommunityMirror, CommunityTransport, FetchedGameText, FixtureResponse,
    OfficialArchiveControl, OfficialArchiveEvent, OfficialArchiveResult, OfficialArchiveSession,
    OfficialEndpoint, OfficialTransport,
};
use tomato_radar_lib::game_text_mirrors::{self, Mirror};
use tomato_radar_lib::game_text_store::{
    self, GameTextError, GameTextErrorCode, GameTextLanguageStatus, GameTextOverview,
    ManagedSource, SourceKind, SourceLayerOrder, SourceOrder,
};
use tomato_radar_lib::progress::{ProgressKind, ProgressSink, ProgressState, TransferProgress};
use tomato_replay::Client;

static COUNTER: AtomicU64 = AtomicU64::new(0);

struct TempDirectory {
    path: PathBuf,
}

impl TempDirectory {
    fn new(label: &str) -> Self {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "tomato-radar-game-text-{label}-{}-{stamp}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&path).expect("temp directory");
        Self { path }
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempDirectory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn mo_bytes(metadata: &str, entries: &[(&str, &str)]) -> Vec<u8> {
    let mut all: Vec<(&str, &str)> = Vec::new();
    if !metadata.is_empty() {
        all.push(("", metadata));
    }
    all.extend_from_slice(entries);
    let count = all.len();
    let mut keys = Vec::new();
    let mut values = Vec::new();
    for (key, value) in &all {
        keys.extend_from_slice(key.as_bytes());
        keys.push(0);
        values.extend_from_slice(value.as_bytes());
        values.push(0);
    }
    let mut key_offsets = Vec::new();
    let mut value_offsets = Vec::new();
    let mut cursor = 28 + count * 16;
    for (key, _) in &all {
        key_offsets.push((cursor, key.len()));
        cursor += key.len() + 1;
    }
    for (_, value) in &all {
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

fn write(path: &Path, bytes: &[u8]) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("create parent");
    }
    fs::write(path, bytes).expect("write fixture");
}

fn corrupt_same_length(path: &Path, from: &[u8], to: &[u8]) {
    assert_eq!(from.len(), to.len());
    let mut bytes = fs::read(path).expect("read managed file");
    let position = bytes
        .windows(from.len())
        .position(|window| window == from)
        .expect("managed value marker");
    bytes[position..position + from.len()].copy_from_slice(to);
    fs::write(path, bytes).expect("write corrupted managed file");
}

fn request(client: Client, language: tomato_radar_lib::preferences::Language) -> GameTextRequest {
    GameTextRequest {
        client,
        language,
        game_root: None,
        map_name: Some("spaces/28_naval_mission".to_owned()),
        match_group: Some("cooperative".to_owned()),
        player_names: vec![
            "IDS_PLAYER_IMPORT".to_owned(),
            "IDS_PLAYER_LOCAL".to_owned(),
            "IDS_PLAYER_DOWNLOAD".to_owned(),
            "IDS_OP_01_04_ATAKER_C1".to_owned(),
        ],
        ships: Vec::<GameTextShip>::new(),
        prefer_ship_names: false,
        class_keys: vec![
            "destroyer".to_owned(),
            "carrier".to_owned(),
            "battleship".to_owned(),
        ],
    }
}

fn en_game_root(root: &Path, entries: &[(&str, &str)]) {
    let path = root
        .join("bin")
        .join("77")
        .join("res")
        .join("texts")
        .join("en")
        .join("LC_MESSAGES")
        .join("global.mo");
    write(&path, &mo_bytes("", entries));
}

fn write_mkmod_entries(path: &Path, entries: &[(&str, &[u8])]) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("create archive parent");
    }
    let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (member, bytes) in entries {
        writer
            .start_file(*member, zip::write::SimpleFileOptions::default())
            .expect("start member");
        writer.write_all(bytes).expect("write member");
    }
    let archive = writer.finish().expect("finish archive");
    fs::write(path, archive.into_inner()).expect("write archive");
}

fn mk_game_root(root: &Path, build: &str, builtin_entries: &[(&str, &str)]) -> PathBuf {
    let build_dir = root.join("bin").join(build);
    write(
        &build_dir
            .join("res")
            .join("texts")
            .join("ru")
            .join("LC_MESSAGES")
            .join("global.mo"),
        &mo_bytes("Project-Id-Version: Mir Korabley\n", builtin_entries),
    );
    build_dir
}

fn mk_mod(path: &Path, metadata: &str, entries: &[(&str, &str)]) {
    let bytes = mo_bytes(metadata, entries);
    write_mkmod_entries(
        path,
        &[("texts/ru/LC_MESSAGES/global.mo", bytes.as_slice())],
    );
}

fn language_status<'a>(
    overview: &'a GameTextOverview,
    client: Client,
    language: &str,
) -> &'a GameTextLanguageStatus {
    overview
        .clients
        .iter()
        .find(|status| status.client == client)
        .expect("client status")
        .languages
        .iter()
        .find(|status| status.language == language)
        .expect("language status")
}

fn source_ids(status: &GameTextLanguageStatus) -> Vec<(String, SourceKind, bool)> {
    status
        .sources
        .iter()
        .map(|source| (source.id.clone(), source.kind, source.enabled))
        .collect()
}

fn directory_bytes(path: &Path) -> u64 {
    let Ok(entries) = fs::read_dir(path) else {
        return 0;
    };
    let mut total = 0u64;
    for entry in entries.flatten() {
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if file_type.is_dir() {
            total = total.saturating_add(directory_bytes(&entry.path()));
        } else if let Ok(metadata) = entry.metadata() {
            total = total.saturating_add(metadata.len());
        }
    }
    total
}

#[test]
fn managed_sources_follow_import_local_download_bundled_priority_and_delete() {
    let directory = TempDirectory::new("priority");
    let config = directory.path().join("config");
    let root = directory.path().join("game");
    fs::create_dir_all(&config).expect("config");

    let map_key = map_mo_key("spaces/28_naval_mission").expect("map key");
    let mode_key = mode_mo_key("cooperative").expect("mode key");
    let destroyer_key = class_mo_key("destroyer").expect("destroyer key");
    let carrier_key = class_mo_key("carrier").expect("carrier key");
    let battleship_key = class_mo_key("battleship").expect("battleship key");

    let import_path = directory.path().join("original-import.mo");
    let import_bytes = mo_bytes(
        "Language: en\n",
        &[
            (map_key.as_str(), "Import Map"),
            ("IDS_PLAYER_IMPORT", "Import Bot"),
        ],
    );
    write(&import_path, &import_bytes);
    game_text_store::import_file(&config, Client::Wargaming, GameLanguage::En, &import_path)
        .expect("import");
    assert_eq!(
        fs::read(&import_path).expect("original import"),
        import_bytes,
        "the original import is only read"
    );

    en_game_root(
        &root,
        &[
            (map_key.as_str(), "Local Map"),
            (mode_key, "Local Mode"),
            (destroyer_key, "Local Destroyer"),
            ("IDS_PLAYER_LOCAL", "Local Bot"),
        ],
    );

    let download_bytes = mo_bytes(
        "Language: en\n",
        &[
            (map_key.as_str(), "Download Map"),
            (mode_key, "Download Mode"),
            (destroyer_key, "Download Destroyer"),
            (carrier_key, "Download Carrier"),
            ("IDS_PLAYER_DOWNLOAD", "Download Bot"),
        ],
    );
    game_text_store::install_download(
        &config,
        Client::Wargaming,
        GameLanguage::En,
        &download_bytes,
        "v1",
        "wgc",
        None,
        Some("locale".to_owned()),
        Some("locale.dspkg".to_owned()),
    )
    .expect("download");

    let cache = GameTextCache::for_config_dir(config.clone());
    let mut check = request(
        Client::Wargaming,
        tomato_radar_lib::preferences::Language::En,
    );
    check.game_root = Some(root.to_string_lossy().into_owned());
    let response = cache.resolve(&check);
    assert_eq!(response.map.as_deref(), Some("Import Map"));
    assert_eq!(response.mode.as_deref(), Some("Local Mode"));
    assert_eq!(
        response
            .players
            .get("IDS_PLAYER_IMPORT")
            .map(String::as_str),
        Some("Import Bot")
    );
    assert_eq!(
        response.players.get("IDS_PLAYER_LOCAL").map(String::as_str),
        Some("Local Bot")
    );
    assert_eq!(
        response
            .players
            .get("IDS_PLAYER_DOWNLOAD")
            .map(String::as_str),
        Some("Download Bot")
    );
    assert_eq!(
        response
            .players
            .get("IDS_OP_01_04_ATAKER_C1")
            .map(String::as_str),
        lookup_bundled(
            GameClient::Wargaming,
            GameLanguage::En,
            "IDS_OP_01_04_ATAKER_C1"
        )
    );
    assert_eq!(
        response.classes.get("destroyer").map(String::as_str),
        Some("Local Destroyer")
    );
    assert_eq!(
        response.classes.get("carrier").map(String::as_str),
        Some("Download Carrier")
    );
    assert_eq!(
        response.classes.get("battleship").map(String::as_str),
        lookup_bundled(GameClient::Wargaming, GameLanguage::En, battleship_key)
    );
    assert_eq!(response.locale, "en");

    // Deleting the import exposes local and then download text per key.
    game_text_store::delete_managed(
        &config,
        Client::Wargaming,
        GameLanguage::En,
        ManagedSource::Import,
    )
    .expect("delete import");
    cache.invalidate();
    let response = cache.resolve(&check);
    assert_eq!(response.map.as_deref(), Some("Local Map"));
    assert!(!response.players.contains_key("IDS_PLAYER_IMPORT"));
    assert_eq!(
        response.players.get("IDS_PLAYER_LOCAL").map(String::as_str),
        Some("Local Bot")
    );
    assert_eq!(
        response.classes.get("carrier").map(String::as_str),
        Some("Download Carrier")
    );
    assert_eq!(
        fs::read(&import_path).expect("original still present"),
        import_bytes
    );

    // Deleting the download falls back per key to local and bundled text and
    // leaves the game folder untouched.
    game_text_store::delete_managed(
        &config,
        Client::Wargaming,
        GameLanguage::En,
        ManagedSource::Download,
    )
    .expect("delete download");
    cache.invalidate();
    let response = cache.resolve(&check);
    assert_eq!(response.map.as_deref(), Some("Local Map"));
    assert_eq!(
        response.classes.get("destroyer").map(String::as_str),
        Some("Local Destroyer")
    );
    assert_eq!(
        response.classes.get("carrier").map(String::as_str),
        lookup_bundled(GameClient::Wargaming, GameLanguage::En, carrier_key)
    );
    assert!(!response.players.contains_key("IDS_PLAYER_DOWNLOAD"));

    let mut no_root = check;
    no_root.game_root = None;
    cache.invalidate();
    let response = cache.resolve(&no_root);
    assert_eq!(
        response.map.as_deref(),
        lookup_bundled(GameClient::Wargaming, GameLanguage::En, map_key.as_str())
    );

    // The status reflects the effective source and never reports an import as
    // a download or the other way around.
    let overview = game_text_store::overview(&config);
    let wargaming = overview
        .clients
        .iter()
        .find(|status| status.client == Client::Wargaming)
        .expect("wargaming status");
    let english = wargaming
        .languages
        .iter()
        .find(|status| status.language == "en")
        .expect("en status");
    assert_eq!(english.effective, game_text_store::GameTextOrigin::Bundled);
    assert!(!english.local);
    assert!(english.import.is_none());
    assert!(english.download.is_none());
    assert!(english.bundled);
}

fn zh_cn_mo(value: &str) -> Vec<u8> {
    mo_bytes(
        "Project-Id-Version: Mir Korabley Localization CHS by test\nLanguage: zh_CN\n",
        &[("IDS_SPACES/28_NAVAL_MISSION", value)],
    )
}

fn community_fixtures(
    language: GameLanguage,
    mirror: CommunityMirror,
    version: &str,
    mo: &[u8],
) -> CommunityTransport {
    let routes = game_text_download::ordered_community_routes(language, mirror).expect("routes");
    let mut entries = Vec::new();
    for route in routes {
        entries.push((
            route.version_url.clone(),
            FixtureResponse::ok(version.as_bytes().to_vec()),
        ));
        entries.push((
            route.mo_url.clone(),
            FixtureResponse::ok(mo.to_vec()).with_etag("etag-1"),
        ));
    }
    CommunityTransport::fixtures(entries)
}

fn mirror_strings(order: &[Mirror]) -> Vec<String> {
    order.iter().map(|mirror| mirror.id().to_owned()).collect()
}

fn en_component_mo(value: &str) -> Vec<u8> {
    mo_bytes(
        "Project-Id-Version: Mir Korabley Localization EN by test\nLanguage: en\n",
        &[("IDS_SPACES/28_NAVAL_MISSION", value)],
    )
}

fn de_component_mo(value: &str) -> Vec<u8> {
    mo_bytes(
        "Project-Id-Version: Mir Korabley Localization DE by test\nLanguage: de\n",
        &[("IDS_SPACES/28_NAVAL_MISSION", value)],
    )
}

#[tokio::test]
async fn mocked_community_transport_uses_the_selected_language_and_mirror() {
    let directory = TempDirectory::new("community");
    let config = directory.path().join("config");
    fs::create_dir_all(&config).expect("config");
    let mo = zh_cn_mo("Downloaded Map");
    let transport = community_fixtures(GameLanguage::ZhCn, CommunityMirror::Github, "v1", &mo);
    let outcome = game_text_download::download_with(
        &config,
        Client::Lesta,
        GameLanguage::ZhCn,
        CommunityMirror::Github,
        &transport,
    )
    .await
    .expect("download");
    assert!(outcome.updated);
    assert_eq!(outcome.version, "v1");
    assert_eq!(outcome.source, "github");
    assert_eq!(outcome.size, mo.len() as u64);
    let stored = fs::read(game_text_store::managed_file(
        &config,
        Client::Lesta,
        GameLanguage::ZhCn,
        ManagedSource::Download,
    ))
    .expect("stored download");
    assert_eq!(stored, mo);

    // A matching version returns unchanged without needing the MO fixture at
    // all. This proves the installed version is not re-downloaded in full.
    let routes =
        game_text_download::ordered_community_routes(GameLanguage::ZhCn, CommunityMirror::Github)
            .expect("routes");
    let only_version = CommunityTransport::fixtures(vec![(
        routes[0].version_url.clone(),
        FixtureResponse::ok("v1".as_bytes().to_vec()),
    )]);
    let unchanged = game_text_download::download_with(
        &config,
        Client::Lesta,
        GameLanguage::ZhCn,
        CommunityMirror::Github,
        &only_version,
    )
    .await
    .expect("unchanged");
    assert!(!unchanged.updated);
    assert_eq!(unchanged.version, "v1");
    assert_eq!(unchanged.source, "github");
    assert_eq!(unchanged.size, mo.len() as u64);
    assert_eq!(
        fs::read(game_text_store::managed_file(
            &config,
            Client::Lesta,
            GameLanguage::ZhCn,
            ManagedSource::Download,
        ))
        .expect("stored still there"),
        mo
    );

    // Every non-Russian Lesta language offers Gitee. Russian still uses only
    // the official source and never accepts a community mirror.
    assert_eq!(
        game_text_download::ordered_community_routes(GameLanguage::En, CommunityMirror::Gitee)
            .expect("Gitee is offered for English")
            .first()
            .expect("selected route")
            .mirror,
        "gitee"
    );
    let error = game_text_download::download_with(
        &config,
        Client::Lesta,
        GameLanguage::Ru,
        CommunityMirror::Gitee,
        &CommunityTransport::fixtures(Vec::new()),
    )
    .await
    .unwrap_err();
    assert_eq!(error.code(), "game-text-unsupported");

    // World of Warships never accepts a community mirror.
    let error = game_text_download::download_with(
        &config,
        Client::Wargaming,
        GameLanguage::En,
        CommunityMirror::Github,
        &CommunityTransport::fixtures(Vec::new()),
    )
    .await
    .unwrap_err();
    assert_eq!(error.code(), "game-text-unsupported");
}

#[tokio::test]
async fn selected_mirror_that_is_down_falls_back_to_the_next_real_route() {
    let directory = TempDirectory::new("fallback");
    let config = directory.path().join("config");
    fs::create_dir_all(&config).expect("config");
    let language = GameLanguage::En;
    let routes = game_text_download::ordered_community_routes(language, CommunityMirror::Gitlab)
        .expect("routes");
    assert_eq!(routes[0].mirror, "gitlab");
    assert_eq!(routes[1].mirror, "github");
    let mo = mo_bytes(
        "Project-Id-Version: Mir Korabley Localization EN by test\nLanguage: en\n",
        &[("IDS_SPACES/28_NAVAL_MISSION", "English Download")],
    );
    let transport = CommunityTransport::fixtures(vec![
        (routes[0].version_url.clone(), FixtureResponse::status(503)),
        (
            routes[1].version_url.clone(),
            FixtureResponse::ok("v7".as_bytes().to_vec()),
        ),
        (
            routes[1].mo_url.clone(),
            FixtureResponse::ok(mo.clone()).with_etag("etag-en"),
        ),
    ]);
    let outcome = game_text_download::download_with(
        &config,
        Client::Lesta,
        language,
        CommunityMirror::Gitlab,
        &transport,
    )
    .await
    .expect("fallback download");
    assert!(outcome.updated);
    assert_eq!(outcome.source, "github");
    assert_eq!(outcome.version, "v7");
}

#[tokio::test]
async fn configured_priority_falls_back_then_starts_from_the_first_node_again() {
    let directory = TempDirectory::new("configured-priority");
    let config = directory.path().join("config");
    fs::create_dir_all(&config).expect("config");
    let language = GameLanguage::En;
    let order = [Mirror::Gitee, Mirror::Gitlab, Mirror::Github];
    game_text_mirrors::set_priority(&config, Some(language.tag()), Some(mirror_strings(&order)))
        .expect("configured priority");
    let routes = game_text_download::ordered_community_routes_for_priority(language, &order)
        .expect("routes");
    assert_eq!(
        routes.iter().map(|route| route.mirror).collect::<Vec<_>>(),
        vec!["gitee", "gitlab", "github"]
    );

    let first_mo = en_component_mo("Fallback GitLab");
    let fallback_transport = CommunityTransport::fixtures(vec![
        (routes[0].version_url.clone(), FixtureResponse::status(503)),
        (
            routes[1].version_url.clone(),
            FixtureResponse::ok(b"v1".to_vec()),
        ),
        (
            routes[1].mo_url.clone(),
            FixtureResponse::ok(first_mo.clone()).with_etag("etag-gitlab"),
        ),
    ]);
    let fallback = game_text_download::download_with(
        &config,
        Client::Lesta,
        language,
        CommunityMirror::Auto,
        &fallback_transport,
    )
    .await
    .expect("configured fallback");
    assert!(fallback.updated);
    assert_eq!(fallback.source, "gitlab");
    assert_eq!(fallback.version, "v1");

    // The next request starts from the configured first node again, so a
    // working Gitee wins even though GitLab answered the previous request.
    let second_mo = en_component_mo("First Gitee");
    let first_transport = CommunityTransport::fixtures(vec![
        (
            routes[0].version_url.clone(),
            FixtureResponse::ok(b"v2".to_vec()),
        ),
        (
            routes[0].mo_url.clone(),
            FixtureResponse::ok(second_mo.clone()).with_etag("etag-gitee"),
        ),
    ]);
    let first = game_text_download::download_with(
        &config,
        Client::Lesta,
        language,
        CommunityMirror::Auto,
        &first_transport,
    )
    .await
    .expect("first node wins again");
    assert!(first.updated);
    assert_eq!(first.source, "gitee");
    assert_eq!(first.version, "v2");

    let unchanged_transport = CommunityTransport::fixtures(vec![(
        routes[0].version_url.clone(),
        FixtureResponse::ok(b"v2".to_vec()),
    )]);
    let unchanged = game_text_download::download_with(
        &config,
        Client::Lesta,
        language,
        CommunityMirror::Auto,
        &unchanged_transport,
    )
    .await
    .expect("same version from first node");
    assert!(!unchanged.updated);
    assert_eq!(unchanged.source, "gitee");
    assert_eq!(unchanged.version, "v2");
}

#[tokio::test]
async fn configured_priority_applies_to_batches_checks_and_automatic_updates() {
    let directory = TempDirectory::new("priority-updates");
    let config = directory.path().join("config");
    fs::create_dir_all(&config).expect("config");
    let order = [Mirror::Gitee, Mirror::Gitlab, Mirror::Github];
    game_text_mirrors::set_priority(&config, None, Some(mirror_strings(&order)))
        .expect("configured global priority");
    let en_routes =
        game_text_download::ordered_community_routes_for_priority(GameLanguage::En, &order)
            .expect("en routes");
    let de_routes =
        game_text_download::ordered_community_routes_for_priority(GameLanguage::De, &order)
            .expect("de routes");
    let en_mo = en_component_mo("Batch English");
    let de_mo = de_component_mo("Batch German");
    let mut fixtures = Vec::new();
    for (routes, mo) in [(&en_routes, &en_mo), (&de_routes, &de_mo)] {
        fixtures.push((routes[0].version_url.clone(), FixtureResponse::status(503)));
        fixtures.push((
            routes[1].version_url.clone(),
            FixtureResponse::ok(b"v1".to_vec()),
        ));
        fixtures.push((
            routes[1].mo_url.clone(),
            FixtureResponse::ok(mo.clone()).with_etag("etag-gitlab"),
        ));
    }
    let transport = CommunityTransport::fixtures(fixtures);
    let official = FakeOfficial::new();
    let items = [
        (GameLanguage::En, CommunityMirror::Auto),
        (GameLanguage::De, CommunityMirror::Auto),
    ];
    let results = game_text_download::download_batch_with_transport(
        &config,
        Client::Lesta,
        &items,
        &transport,
        &official,
        None,
    )
    .await;
    assert_eq!(results.len(), 2);
    for result in &results {
        let outcome = result.outcome.as_ref().expect("batch outcome");
        assert!(outcome.updated);
        assert_eq!(outcome.source, "gitlab");
        assert_eq!(outcome.version, "v1");
        assert_eq!(result.error, None);
    }

    // Automatic updates follow the same complete order and use the first
    // configured node when it is available.
    let en_new = en_component_mo("Auto English");
    let de_new = de_component_mo("Auto German");
    let mut auto_fixtures = Vec::new();
    for (routes, mo) in [(&en_routes, &en_new), (&de_routes, &de_new)] {
        auto_fixtures.push((
            routes[0].version_url.clone(),
            FixtureResponse::ok(b"v2".to_vec()),
        ));
        auto_fixtures.push((routes[0].mo_url.clone(), FixtureResponse::ok(mo.clone())));
    }
    let auto_transport = CommunityTransport::fixtures(auto_fixtures);
    let summary = game_text_download::run_auto_update(&config, 40, &auto_transport)
        .await
        .expect("automatic update");
    assert!(summary.ran);
    assert_eq!(summary.checked, 2);
    assert_eq!(summary.updated, 2);
    assert!(summary.failed.is_empty());
    for language in [GameLanguage::En, GameLanguage::De] {
        let record = game_text_store::read_valid_download_record(&config, Client::Lesta, language)
            .expect("updated record");
        assert_eq!(record.source, "gitee");
        assert_eq!(record.version, "v2");
    }

    // Manual checks also fall back to the second configured node and do not
    // change the saved priority order.
    let en_check = en_component_mo("Check English");
    let de_check = de_component_mo("Check German");
    let mut check_fixtures = Vec::new();
    for (routes, mo) in [(&en_routes, &en_check), (&de_routes, &de_check)] {
        check_fixtures.push((routes[0].version_url.clone(), FixtureResponse::status(503)));
        check_fixtures.push((
            routes[1].version_url.clone(),
            FixtureResponse::ok(b"v3".to_vec()),
        ));
        check_fixtures.push((
            routes[1].mo_url.clone(),
            FixtureResponse::ok(mo.clone()).with_etag("etag-gitlab-v3"),
        ));
    }
    let check_transport = CommunityTransport::fixtures(check_fixtures);
    let checked = game_text_download::run_check_updates(&config, &check_transport)
        .await
        .expect("manual check");
    assert_eq!(checked.checked, 2);
    assert_eq!(checked.updated, 2);
    assert!(checked.failed.is_empty());
    for language in [GameLanguage::En, GameLanguage::De] {
        let record = game_text_store::read_valid_download_record(&config, Client::Lesta, language)
            .expect("checked record");
        assert_eq!(record.source, "gitlab");
        assert_eq!(record.version, "v3");
    }
    assert_eq!(
        game_text_mirrors::effective_order(&config, GameLanguage::En).expect("order kept"),
        order
    );
}

#[tokio::test]
async fn mirror_priority_does_not_affect_official_wows_or_russian_downloads() {
    let directory = TempDirectory::new("priority-official");
    let config = directory.path().join("config");
    fs::create_dir_all(&config).expect("config");
    let order = [Mirror::Gitee, Mirror::Gitlab, Mirror::Github];
    game_text_mirrors::set_priority(&config, None, Some(mirror_strings(&order)))
        .expect("configured global priority");

    let wows_official = FakeOfficial::new();
    wows_official.push_resolve(Ok(wargaming_endpoint()));
    wows_official.push_manifest(Ok(official_manifest(
        "https://cdn.wargaming.net/locale.dspkg",
        "v1",
    )));
    wows_official.push_archive_entries(|code| {
        Ok(Some((
            official_mo_for_code(code),
            format!("res/texts/{code}/LC_MESSAGES/global.mo"),
        )))
    });
    let wows_items = [(GameLanguage::En, CommunityMirror::Auto)];
    let wows_results = game_text_download::download_batch_with_transport(
        &config,
        Client::Wargaming,
        &wows_items,
        &CommunityTransport::fixtures(Vec::new()),
        &wows_official,
        None,
    )
    .await;
    assert_eq!(wows_results.len(), 1);
    let wows = wows_results[0]
        .outcome
        .as_ref()
        .expect("WoWs official outcome");
    assert!(wows.updated);
    assert_eq!(wows.source, "wgc");
    assert_eq!(wows.version, "v1");
    assert_eq!(wows_results[0].error, None);

    let lesta_official = FakeOfficial::new();
    lesta_official.push_manifest(Ok(official_manifest(
        "https://cdn.lesta.ru/locale.dspkg",
        "v1",
    )));
    lesta_official.push_archive_entries(|code| {
        Ok(Some((
            official_mo_for_code(code),
            format!("res/texts/{code}/LC_MESSAGES/global.mo"),
        )))
    });
    let ru_items = [(GameLanguage::Ru, CommunityMirror::Auto)];
    let ru_results = game_text_download::download_batch_with_transport(
        &config,
        Client::Lesta,
        &ru_items,
        &CommunityTransport::fixtures(Vec::new()),
        &lesta_official,
        None,
    )
    .await;
    assert_eq!(ru_results.len(), 1);
    let ru = ru_results[0]
        .outcome
        .as_ref()
        .expect("Russian official outcome");
    assert!(ru.updated);
    assert_eq!(ru.source, "lgc");
    assert_eq!(ru.version, "v1");
    assert_eq!(ru_results[0].error, None);

    let error = game_text_download::download_with(
        &config,
        Client::Wargaming,
        GameLanguage::En,
        CommunityMirror::Gitee,
        &CommunityTransport::fixtures(Vec::new()),
    )
    .await
    .unwrap_err();
    assert_eq!(error.code(), "game-text-unsupported");
    let error = game_text_download::download_with(
        &config,
        Client::Lesta,
        GameLanguage::Ru,
        CommunityMirror::Gitee,
        &CommunityTransport::fixtures(Vec::new()),
    )
    .await
    .unwrap_err();
    assert_eq!(error.code(), "game-text-unsupported");
}

#[tokio::test]
async fn failed_transfer_preserves_previous_download_and_import() {
    let directory = TempDirectory::new("failure");
    let config = directory.path().join("config");
    fs::create_dir_all(&config).expect("config");
    let import_path = directory.path().join("import.mo");
    let import_bytes = zh_cn_mo("Import Map");
    write(&import_path, &import_bytes);
    game_text_store::import_file(&config, Client::Lesta, GameLanguage::ZhCn, &import_path)
        .expect("import");
    let previous = zh_cn_mo("Previous Download");
    game_text_store::install_download(
        &config,
        Client::Lesta,
        GameLanguage::ZhCn,
        &previous,
        "v1",
        "github",
        Some("etag-old".to_owned()),
        None,
        None,
    )
    .expect("previous download");
    let download_path = game_text_store::managed_file(
        &config,
        Client::Lesta,
        GameLanguage::ZhCn,
        ManagedSource::Download,
    );

    // Invalid content from every mirror must fail and keep the old download.
    let invalid = community_fixtures(
        GameLanguage::ZhCn,
        CommunityMirror::Github,
        "v2",
        b"not an mo file",
    );
    let error = game_text_download::download_with(
        &config,
        Client::Lesta,
        GameLanguage::ZhCn,
        CommunityMirror::Github,
        &invalid,
    )
    .await
    .unwrap_err();
    assert_eq!(error.code(), "game-text-invalid");
    assert_eq!(fs::read(&download_path).expect("old download"), previous);
    let record =
        game_text_store::read_valid_download_record(&config, Client::Lesta, GameLanguage::ZhCn)
            .expect("valid previous record");
    assert_eq!(record.version, "v1");
    assert_eq!(record.sha256.len(), 64);
    assert_eq!(
        fs::read(&import_path).expect("import original"),
        import_bytes
    );
    assert_eq!(
        fs::read(game_text_store::managed_file(
            &config,
            Client::Lesta,
            GameLanguage::ZhCn,
            ManagedSource::Import,
        ))
        .expect("managed import"),
        import_bytes
    );

    // Wrong-language content fails safely too.
    let wrong_language = mo_bytes(
        "Project-Id-Version: Mir Korabley Localization EN by test\nLanguage: en\n",
        &[("IDS_SPACES/28_NAVAL_MISSION", "Wrong language")],
    );
    let wrong = community_fixtures(
        GameLanguage::ZhCn,
        CommunityMirror::Github,
        "v3",
        &wrong_language,
    );
    let error = game_text_download::download_with(
        &config,
        Client::Lesta,
        GameLanguage::ZhCn,
        CommunityMirror::Github,
        &wrong,
    )
    .await
    .unwrap_err();
    assert_eq!(error.code(), "game-text-language");
    assert_eq!(fs::read(&download_path).expect("old download"), previous);

    // The import still wins the lookup and is not replaced by the failure.
    let cache = GameTextCache::for_config_dir(config.clone());
    let check = request(Client::Lesta, tomato_radar_lib::preferences::Language::ZhCn);
    let response = cache.resolve(&check);
    assert_eq!(response.map.as_deref(), Some("Import Map"));
}

#[tokio::test]
async fn automatic_update_runs_once_per_day_for_installed_downloads_only() {
    let directory = TempDirectory::new("auto");
    let config = directory.path().join("config");
    fs::create_dir_all(&config).expect("config");
    game_text_mirrors::set_priority(
        &config,
        None,
        Some(vec![
            "github".to_owned(),
            "gitlab".to_owned(),
            "gitee".to_owned(),
        ]),
    )
    .expect("configured priority");
    let old = zh_cn_mo("Old Download");
    game_text_store::install_download(
        &config,
        Client::Lesta,
        GameLanguage::ZhCn,
        &old,
        "v1",
        "github",
        Some("etag-old".to_owned()),
        None,
        None,
    )
    .expect("installed download");
    let new = zh_cn_mo("New Download");
    let transport = community_fixtures(GameLanguage::ZhCn, CommunityMirror::Auto, "v2", &new);
    let first = game_text_download::run_auto_update(&config, 500, &transport)
        .await
        .expect("first auto update");
    assert!(first.ran);
    assert_eq!(first.checked, 1, "only the installed language is checked");
    assert_eq!(first.updated, 1);
    assert!(first.failed.is_empty());
    assert_eq!(
        fs::read(game_text_store::managed_file(
            &config,
            Client::Lesta,
            GameLanguage::ZhCn,
            ManagedSource::Download,
        ))
        .expect("updated"),
        new
    );

    // Same persisted day makes no requests at all.
    let second = game_text_download::run_auto_update(
        &config,
        500,
        &CommunityTransport::fixtures(Vec::new()),
    )
    .await
    .expect("second auto update");
    assert!(!second.ran);
    assert_eq!(second.checked, 0);
    assert_eq!(second.updated, 0);

    // A new day checks the installed copy again. The same version is current
    // and returns without needing the MO fixture.
    let routes =
        game_text_download::ordered_community_routes(GameLanguage::ZhCn, CommunityMirror::Auto)
            .expect("routes");
    let version_only = CommunityTransport::fixtures(vec![(
        routes[0].version_url.clone(),
        FixtureResponse::ok("v2".as_bytes().to_vec()),
    )]);
    let third = game_text_download::run_auto_update(&config, 501, &version_only)
        .await
        .expect("third auto update");
    assert!(third.ran);
    assert_eq!(third.checked, 1);
    assert_eq!(third.updated, 0);
    assert!(third.failed.is_empty());

    // Imports are never auto-updated and never cause an absent language to be
    // downloaded.
    let import_config = directory.path().join("import-only");
    fs::create_dir_all(&import_config).expect("import-only config");
    let import_path = directory.path().join("only-import.mo");
    let import_bytes = zh_cn_mo("Only Import");
    write(&import_path, &import_bytes);
    game_text_store::import_file(
        &import_config,
        Client::Lesta,
        GameLanguage::ZhCn,
        &import_path,
    )
    .expect("import");
    let no_downloads = game_text_download::run_auto_update(
        &import_config,
        700,
        &CommunityTransport::fixtures(Vec::new()),
    )
    .await
    .expect("no downloads");
    assert!(no_downloads.ran);
    assert_eq!(no_downloads.checked, 0);
    assert_eq!(no_downloads.updated, 0);
    assert!(no_downloads.failed.is_empty());
    assert_eq!(
        fs::read(game_text_store::managed_file(
            &import_config,
            Client::Lesta,
            GameLanguage::ZhCn,
            ManagedSource::Import,
        ))
        .expect("import stays"),
        import_bytes
    );
    assert!(!game_text_store::download_file_exists(
        &import_config,
        Client::Lesta,
        GameLanguage::ZhCn
    ));
}

#[tokio::test]
async fn corrupted_same_size_copies_fail_hash_checks_and_download_again() {
    let directory = TempDirectory::new("corrupt-hash");
    let config = directory.path().join("config");
    fs::create_dir_all(&config).expect("config");
    let import_path = directory.path().join("import.mo");
    let import_bytes = zh_cn_mo("Import Map");
    write(&import_path, &import_bytes);
    game_text_store::import_file(&config, Client::Lesta, GameLanguage::ZhCn, &import_path)
        .expect("import");
    let download_bytes = zh_cn_mo("Download One");
    game_text_store::install_download(
        &config,
        Client::Lesta,
        GameLanguage::ZhCn,
        &download_bytes,
        "v1",
        "github",
        Some("etag-1".to_owned()),
        None,
        None,
    )
    .expect("download");

    let download_path = game_text_store::managed_file(
        &config,
        Client::Lesta,
        GameLanguage::ZhCn,
        ManagedSource::Download,
    );
    corrupt_same_length(&download_path, b"Download One", b"Xownload One");
    assert!(
        game_text_store::load_managed_catalog(
            &config,
            GameClient::Lesta,
            GameLanguage::ZhCn,
            ManagedSource::Download
        )
        .is_none(),
        "same-size corruption is rejected by the recorded hash"
    );
    assert!(game_text_store::read_valid_download_record(
        &config,
        Client::Lesta,
        GameLanguage::ZhCn
    )
    .is_none());
    let overview = game_text_store::overview(&config);
    let zh = overview
        .clients
        .iter()
        .find(|status| status.client == Client::Lesta)
        .expect("Lesta status")
        .languages
        .iter()
        .find(|status| status.language == "zh-CN")
        .expect("zh-CN status");
    assert!(zh.download.is_none());
    assert_eq!(zh.effective, game_text_store::GameTextOrigin::Import);

    let import_path_managed = game_text_store::managed_file(
        &config,
        Client::Lesta,
        GameLanguage::ZhCn,
        ManagedSource::Import,
    );
    corrupt_same_length(&import_path_managed, b"Import Map", b"Xmport Map");
    assert!(game_text_store::load_managed_catalog(
        &config,
        GameClient::Lesta,
        GameLanguage::ZhCn,
        ManagedSource::Import
    )
    .is_none());
    let overview = game_text_store::overview(&config);
    let zh = overview
        .clients
        .iter()
        .find(|status| status.client == Client::Lesta)
        .expect("Lesta status")
        .languages
        .iter()
        .find(|status| status.language == "zh-CN")
        .expect("zh-CN status");
    assert!(zh.import.is_none());
    assert!(zh.download.is_none());
    assert_eq!(zh.effective, game_text_store::GameTextOrigin::Bundled);

    let cache = GameTextCache::for_config_dir(config.clone());
    let check = request(Client::Lesta, tomato_radar_lib::preferences::Language::ZhCn);
    let map_key = map_mo_key("spaces/28_naval_mission").expect("map key");
    let bundled = lookup_bundled(GameClient::Lesta, GameLanguage::ZhCn, map_key.as_str());
    let response = cache.resolve(&check);
    assert_eq!(
        response.map.as_deref(),
        bundled,
        "corrupted managed copies cannot replace the valid bundled fallback"
    );

    // The same version and mirror must still download again because the
    // corrupted copy is not a valid previous copy to skip against.
    let replacement = zh_cn_mo("Download Two");
    let transport = community_fixtures(
        GameLanguage::ZhCn,
        CommunityMirror::Github,
        "v1",
        &replacement,
    );
    let outcome = game_text_download::download_with(
        &config,
        Client::Lesta,
        GameLanguage::ZhCn,
        CommunityMirror::Github,
        &transport,
    )
    .await
    .expect("redownload after corruption");
    assert!(outcome.updated);
    assert_eq!(outcome.version, "v1");
    let overview = game_text_store::overview(&config);
    let zh = overview
        .clients
        .iter()
        .find(|status| status.client == Client::Lesta)
        .expect("Lesta status")
        .languages
        .iter()
        .find(|status| status.language == "zh-CN")
        .expect("zh-CN status");
    assert!(zh.import.is_none(), "the corrupted import stays invalid");
    assert_eq!(
        zh.download.as_ref().map(|file| file.version.as_deref()),
        Some(Some("v1"))
    );
    assert_eq!(zh.effective, game_text_store::GameTextOrigin::Download);
    cache.invalidate();
    let response = cache.resolve(&check);
    assert_eq!(response.map.as_deref(), Some("Download Two"));
}

#[tokio::test]
async fn community_download_normalizes_two_line_crlf_version_information() {
    let directory = TempDirectory::new("two-line-version");
    let config = directory.path().join("config");
    fs::create_dir_all(&config).expect("config");
    let mo = zh_cn_mo("Versioned Map");
    let transport = community_fixtures(
        GameLanguage::ZhCn,
        CommunityMirror::Gitee,
        "8873943.0\r\n26.12\r\n",
        &mo,
    );
    let outcome = game_text_download::download_with(
        &config,
        Client::Lesta,
        GameLanguage::ZhCn,
        CommunityMirror::Gitee,
        &transport,
    )
    .await
    .expect("gitee-style version");
    assert_eq!(outcome.source, "gitee");
    assert_eq!(outcome.version, "8873943.0\n26.12");
    let record =
        game_text_store::read_valid_download_record(&config, Client::Lesta, GameLanguage::ZhCn)
            .expect("stored record");
    assert_eq!(record.version, "8873943.0\n26.12");
    assert_eq!(record.source, "gitee");
}

#[tokio::test]
async fn community_download_reports_scoped_known_progress_and_cleans_up() {
    let directory = TempDirectory::new("community-progress");
    let config = directory.path().join("config");
    fs::create_dir_all(&config).expect("config");
    let language = GameLanguage::En;
    let routes = game_text_download::ordered_community_routes(language, CommunityMirror::Gitee)
        .expect("routes");
    let mo = mo_bytes(
        "Project-Id-Version: Mir Korabley Localization EN by test\nLanguage: en\n",
        &[("IDS_SPACES/28_NAVAL_MISSION", "Progress Map")],
    );
    let transport = CommunityTransport::fixtures(vec![
        (
            routes[0].version_url.clone(),
            FixtureResponse::ok("8873943.0\r\n26.12\r\n".as_bytes().to_vec()),
        ),
        (routes[0].mo_url.clone(), FixtureResponse::ok(mo.clone())),
    ]);
    let events = Arc::new(Mutex::new(Vec::<TransferProgress>::new()));
    let sink_events = Arc::clone(&events);
    let sink = ProgressSink::new(move |event| {
        sink_events.lock().expect("events").push(event);
    });
    let outcome = game_text_download::download_with_progress(
        &config,
        Client::Lesta,
        language,
        CommunityMirror::Gitee,
        &transport,
        Some(&sink),
    )
    .await
    .expect("progress download");
    assert!(outcome.updated);
    assert_eq!(outcome.source, "gitee");
    assert_eq!(outcome.version, "8873943.0\n26.12");
    let events = events.lock().expect("events").clone();
    assert!(!events.is_empty());
    assert!(events.iter().all(|event| {
        event.scope == "game-text:lesta:en"
            && event.kind == ProgressKind::GameText
            && event.client.as_deref() == Some("lesta")
            && event.language.as_deref() == Some("en")
            && event.total == Some(mo.len() as u64)
    }));
    assert_eq!(events.first().expect("start").received, 0);
    assert!(events
        .iter()
        .any(|event| event.state == ProgressState::Running && event.received == mo.len() as u64));
    let last = events.last().expect("completion");
    assert_eq!(last.state, ProgressState::Completed);
    assert_eq!(last.received, mo.len() as u64);
}

#[test]
fn import_rejects_wrong_language_and_damaged_mo_without_touching_the_original() {
    let directory = TempDirectory::new("import-validation");
    let config = directory.path().join("config");
    fs::create_dir_all(&config).expect("config");
    let wrong_path = directory.path().join("wrong.mo");
    let wrong = mo_bytes("Language: en\n", &[("IDS_A", "English")]);
    write(&wrong_path, &wrong);
    let error =
        game_text_store::import_file(&config, Client::Wargaming, GameLanguage::ZhCn, &wrong_path)
            .unwrap_err();
    assert_eq!(error.code(), "game-text-language");
    assert_eq!(fs::read(&wrong_path).expect("original"), wrong);
    assert!(!game_text_store::managed_file(
        &config,
        Client::Wargaming,
        GameLanguage::ZhCn,
        ManagedSource::Import,
    )
    .exists());

    let broken_path = directory.path().join("broken.mo");
    write(&broken_path, b"not an mo");
    let error =
        game_text_store::import_file(&config, Client::Wargaming, GameLanguage::ZhCn, &broken_path)
            .unwrap_err();
    assert_eq!(error.code(), "game-text-invalid");
    assert_eq!(fs::read(&broken_path).expect("original"), b"not an mo");

    // Ambiguous headers use the explicitly selected row language.
    let ambiguous_path = directory.path().join("wows-zh.mo");
    let ambiguous = mo_bytes(
        "Project-Id-Version: World Of Warships\n",
        &[("IDS_SPACES/28_NAVAL_MISSION", "荒漠之泪")],
    );
    write(&ambiguous_path, &ambiguous);
    game_text_store::import_file(
        &config,
        Client::Wargaming,
        GameLanguage::ZhCn,
        &ambiguous_path,
    )
    .expect("explicit language resolves ambiguity");
    assert_eq!(
        game_text_store::overview(&config)
            .clients
            .iter()
            .find(|status| status.client == Client::Wargaming)
            .expect("wargaming")
            .languages
            .iter()
            .find(|status| status.language == "zh-CN")
            .expect("zh-CN")
            .effective,
        game_text_store::GameTextOrigin::Import
    );
}

#[test]
fn overview_reports_the_installed_game_build_even_when_an_import_is_effective() {
    let directory = TempDirectory::new("local-version");
    let config = directory.path().join("config");
    let root = directory.path().join("game");
    fs::create_dir_all(&config).expect("config");
    en_game_root(&root, &[("IDS_SPACES/28_NAVAL_MISSION", "Local Map")]);
    let import_path = directory.path().join("import.mo");
    write(
        &import_path,
        &mo_bytes(
            "Language: en\n",
            &[("IDS_SPACES/28_NAVAL_MISSION", "Import Map")],
        ),
    );
    game_text_store::import_file(&config, Client::Wargaming, GameLanguage::En, &import_path)
        .expect("import");
    let mut preferences = tomato_radar_lib::preferences::load(&config);
    preferences.game_root = Some(root.to_string_lossy().into_owned());
    tomato_radar_lib::preferences::save(&config, &preferences).expect("save preferences");
    let overview = game_text_store::overview(&config);
    let english = overview
        .clients
        .iter()
        .find(|status| status.client == Client::Wargaming)
        .expect("wargaming status")
        .languages
        .iter()
        .find(|status| status.language == "en")
        .expect("English status");
    assert_eq!(english.effective, game_text_store::GameTextOrigin::Import);
    assert!(english.local);
    assert_eq!(english.local_version.as_deref(), Some("77"));
}

type FakeFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

enum FakeArchiveResponse {
    Entries(Box<dyn Fn(&str) -> OfficialArchiveResult + Send + Sync>),
    SlowEntry {
        slow_code: String,
        delay: Duration,
        factory: Box<dyn Fn(&str) -> OfficialArchiveResult + Send + Sync>,
    },
    Error(GameTextError),
}

struct FakeOfficial {
    resolve_calls: Mutex<Vec<String>>,
    manifest_calls: Mutex<Vec<(String, String)>>,
    archive_calls: Mutex<Vec<(String, Vec<String>)>>,
    extracted_codes: Arc<Mutex<Vec<String>>>,
    resolve_responses: Mutex<VecDeque<Result<OfficialEndpoint, GameTextError>>>,
    manifest_responses: Mutex<VecDeque<Result<Manifest, GameTextError>>>,
    archive_responses: Mutex<VecDeque<FakeArchiveResponse>>,
    open_timeout: Duration,
    member_timeout: Duration,
    retry_delay: Duration,
}

impl FakeOfficial {
    fn new() -> Self {
        Self {
            resolve_calls: Mutex::new(Vec::new()),
            manifest_calls: Mutex::new(Vec::new()),
            archive_calls: Mutex::new(Vec::new()),
            extracted_codes: Arc::new(Mutex::new(Vec::new())),
            resolve_responses: Mutex::new(VecDeque::new()),
            manifest_responses: Mutex::new(VecDeque::new()),
            archive_responses: Mutex::new(VecDeque::new()),
            open_timeout: Duration::from_secs(60),
            member_timeout: Duration::from_secs(90),
            retry_delay: Duration::from_millis(200),
        }
    }

    fn push_resolve(&self, result: Result<OfficialEndpoint, GameTextError>) {
        self.resolve_responses
            .lock()
            .expect("resolve responses")
            .push_back(result);
    }

    fn push_manifest(&self, result: Result<Manifest, GameTextError>) {
        self.manifest_responses
            .lock()
            .expect("manifest responses")
            .push_back(result);
    }

    fn push_archive_entries<F>(&self, factory: F)
    where
        F: Fn(&str) -> OfficialArchiveResult + Send + Sync + 'static,
    {
        self.archive_responses
            .lock()
            .expect("archive responses")
            .push_back(FakeArchiveResponse::Entries(Box::new(factory)));
    }

    fn push_archive_error(&self, error: GameTextError) {
        self.archive_responses
            .lock()
            .expect("archive responses")
            .push_back(FakeArchiveResponse::Error(error));
    }

    fn push_archive_slow<F>(&self, slow_code: &str, delay: Duration, factory: F)
    where
        F: Fn(&str) -> OfficialArchiveResult + Send + Sync + 'static,
    {
        self.archive_responses
            .lock()
            .expect("archive responses")
            .push_back(FakeArchiveResponse::SlowEntry {
                slow_code: slow_code.to_owned(),
                delay,
                factory: Box::new(factory),
            });
    }

    fn extracted_codes(&self) -> Vec<String> {
        self.extracted_codes
            .lock()
            .expect("extracted codes")
            .clone()
    }
}

async fn run_fake_archive_worker(
    response: FakeArchiveResponse,
    codes: Vec<String>,
    extracted: Arc<Mutex<Vec<String>>>,
    events: tokio::sync::mpsc::UnboundedSender<OfficialArchiveEvent>,
    mut control: tokio::sync::mpsc::UnboundedReceiver<OfficialArchiveControl>,
) {
    let (factory, slow) = match response {
        FakeArchiveResponse::Error(error) => {
            let _ = events.send(OfficialArchiveEvent::Failed(error));
            return;
        }
        FakeArchiveResponse::Entries(factory) => (factory, None),
        FakeArchiveResponse::SlowEntry {
            slow_code,
            delay,
            factory,
        } => (factory, Some((slow_code, delay))),
    };
    if events.send(OfficialArchiveEvent::Opened).is_err() {
        return;
    }
    for code in codes {
        if !matches!(control.recv().await, Some(OfficialArchiveControl::Continue)) {
            return;
        }
        extracted
            .lock()
            .expect("extracted codes")
            .push(code.clone());
        if events
            .send(OfficialArchiveEvent::Started {
                language_code: code.clone(),
            })
            .is_err()
        {
            return;
        }
        if let Some((slow_code, delay)) = &slow {
            if *slow_code == code {
                tokio::time::sleep(*delay).await;
            }
        }
        let result = factory(&code);
        if events
            .send(OfficialArchiveEvent::Finished {
                language_code: code,
                result,
            })
            .is_err()
        {
            return;
        }
    }
}

impl OfficialTransport for FakeOfficial {
    fn resolve_game<'a>(
        &'a self,
        _backend: Backend,
        app_id: &'a str,
    ) -> FakeFuture<'a, Result<OfficialEndpoint, GameTextError>> {
        self.resolve_calls
            .lock()
            .expect("resolve calls")
            .push(app_id.to_owned());
        let response = self
            .resolve_responses
            .lock()
            .expect("resolve responses")
            .pop_front()
            .unwrap_or_else(|| Err(fake_network_error("missing resolve response")));
        Box::pin(async move { response })
    }

    fn manifest<'a>(
        &'a self,
        _backend: Backend,
        api_base: &'a str,
        app_id: &'a str,
    ) -> FakeFuture<'a, Result<Manifest, GameTextError>> {
        self.manifest_calls
            .lock()
            .expect("manifest calls")
            .push((api_base.to_owned(), app_id.to_owned()));
        let response = self
            .manifest_responses
            .lock()
            .expect("manifest responses")
            .pop_front()
            .unwrap_or_else(|| Err(fake_network_error("missing manifest response")));
        Box::pin(async move { response })
    }

    fn extract_archive<'a>(
        &'a self,
        url: &'a str,
        language_codes: &'a [String],
    ) -> FakeFuture<'a, Result<OfficialArchiveSession, GameTextError>> {
        self.archive_calls
            .lock()
            .expect("archive calls")
            .push((url.to_owned(), language_codes.to_vec()));
        let response = self
            .archive_responses
            .lock()
            .expect("archive responses")
            .pop_front()
            .unwrap_or_else(|| {
                FakeArchiveResponse::Error(fake_network_error("missing archive response"))
            });
        let codes = language_codes.to_vec();
        let extracted = Arc::clone(&self.extracted_codes);
        let (event_tx, event_rx) = tokio::sync::mpsc::unbounded_channel();
        let (control_tx, control_rx) = tokio::sync::mpsc::unbounded_channel();
        tokio::spawn(run_fake_archive_worker(
            response, codes, extracted, event_tx, control_rx,
        ));
        Box::pin(async move { Ok(OfficialArchiveSession::new(event_rx, control_tx)) })
    }

    fn archive_open_timeout(&self) -> Duration {
        self.open_timeout
    }

    fn archive_member_timeout(&self) -> Duration {
        self.member_timeout
    }

    fn retry_delay(&self) -> Duration {
        self.retry_delay
    }
}

fn fake_network_error(detail: &str) -> GameTextError {
    GameTextError::new(GameTextErrorCode::Network, detail.to_owned())
}

fn official_manifest_with_files(
    files: &[(&str, &str)],
    archive_bytes: u64,
    version: &str,
) -> Manifest {
    let mut patches = HashMap::new();
    patches.insert(
        "locale".to_owned(),
        PatchPart {
            part: "locale".to_owned(),
            version_from: "1".to_owned(),
            version_to: version.to_owned(),
            files: files
                .iter()
                .map(|(url, basename)| FileEntry {
                    name: (*basename).to_owned(),
                    basename: (*basename).to_owned(),
                    size: archive_bytes,
                    unpacked_size: archive_bytes,
                    download_url: Some((*url).to_owned()),
                })
                .collect(),
        },
    );
    Manifest {
        latest_version: Some(version.to_owned()),
        metadata_version: "1".to_owned(),
        chain_id: "chain".to_owned(),
        patches,
    }
}

fn official_manifest(file_url: &str, version: &str) -> Manifest {
    official_manifest_with_files(&[(file_url, "locale.dspkg")], 4_096, version)
}

fn official_language_for_code(code: &str) -> GameLanguage {
    match code {
        "zh_sg" => GameLanguage::ZhCn,
        "zh_tw" => GameLanguage::ZhTw,
        "en" => GameLanguage::En,
        "ru" => GameLanguage::Ru,
        "de" => GameLanguage::De,
        "ja" => GameLanguage::Ja,
        "es" => GameLanguage::Es,
        _ => GameLanguage::En,
    }
}

fn official_mo_for_code(code: &str) -> Vec<u8> {
    let language = official_language_for_code(code);
    mo_bytes(
        &format!("Language: {}\n", language.tag()),
        &[("IDS_OFFICIAL", "Official")],
    )
}

fn official_entry_for_code(code: &str) -> OfficialArchiveResult {
    Ok(Some((
        official_mo_for_code(code),
        format!("res/texts/{code}/LC_MESSAGES/global.mo"),
    )))
}

fn wargaming_endpoint() -> OfficialEndpoint {
    OfficialEndpoint {
        api_base: "https://wgc-us.wargaming.net/api/v1".to_owned(),
        app_id: "WOWS.WW.PRODUCTION".to_owned(),
    }
}

#[tokio::test]
async fn official_batch_shares_one_manifest_and_archive_index_across_languages() {
    let fake = FakeOfficial::new();
    fake.push_resolve(Ok(wargaming_endpoint()));
    fake.push_manifest(Ok(official_manifest(
        "https://cdn.wargaming.net/locale.dspkg",
        "v1",
    )));
    fake.push_archive_entries(|code| {
        Ok(Some((
            official_mo_for_code(code),
            format!("res/texts/{code}/LC_MESSAGES/global.mo"),
        )))
    });

    let previous = vec![None; GameLanguage::ALL.len()];
    let events = Arc::new(Mutex::new(Vec::<TransferProgress>::new()));
    let sink_events = Arc::clone(&events);
    let sink = ProgressSink::new(move |event| {
        sink_events.lock().expect("events").push(event);
    });
    let results = game_text_download::fetch_official_many(
        Client::Wargaming,
        &GameLanguage::ALL,
        &previous,
        &fake,
        Some(&sink),
    )
    .await;
    assert_eq!(results.len(), 7);
    assert!(results
        .iter()
        .all(|result| matches!(result, Ok(FetchedGameText::Updated(_)))));
    assert_eq!(
        fake.resolve_calls.lock().expect("resolve calls").len(),
        1,
        "the client is resolved once for the batch"
    );
    assert_eq!(
        fake.manifest_calls.lock().expect("manifest calls").len(),
        1,
        "the manifest is read once for the batch"
    );
    let archive_calls = fake.archive_calls.lock().expect("archive calls");
    assert_eq!(archive_calls.len(), 1, "the shared archive is indexed once");
    assert_eq!(
        archive_calls[0].0, "https://cdn.wargaming.net/locale.dspkg",
        "all languages use the same locale archive"
    );
    assert_eq!(
        archive_calls[0].1.len(),
        7,
        "all seven locale codes are extracted from the one archive"
    );
    let events = events.lock().expect("events").clone();
    for language in GameLanguage::ALL {
        let scope = format!("game-text:wargaming:{}", language.tag());
        assert!(
            events
                .iter()
                .any(|event| event.scope == scope && event.state == ProgressState::Running),
            "the shared batch reports running progress for {scope}"
        );
        assert!(
            events
                .iter()
                .any(|event| event.scope == scope && event.state == ProgressState::Completed),
            "the shared batch completes progress for {scope}"
        );
    }
    let trace: Vec<(String, ProgressState)> = events
        .iter()
        .filter_map(|event| {
            event
                .language
                .clone()
                .map(|language| (language, event.state))
        })
        .collect();
    let expected: Vec<(String, ProgressState)> = GameLanguage::ALL
        .iter()
        .flat_map(|language| {
            let tag = language.tag().to_owned();
            [
                (tag.clone(), ProgressState::Running),
                (tag, ProgressState::Completed),
            ]
        })
        .collect();
    assert_eq!(
        trace, expected,
        "each language starts and completes in turn instead of all starting up front"
    );
}

#[tokio::test]
async fn official_batch_reports_per_language_outcomes_failures_and_continues() {
    let directory = TempDirectory::new("official-batch-outcomes");
    let config = directory.path().join("config");
    fs::create_dir_all(&config).expect("config");
    let old_zh = official_mo_for_code("zh_sg");
    game_text_store::install_download(
        &config,
        Client::Wargaming,
        GameLanguage::ZhCn,
        &old_zh,
        "v1",
        "wgc",
        None,
        Some("locale".to_owned()),
        Some("locale.dspkg".to_owned()),
    )
    .expect("installed unchanged candidate");
    let de_mo = official_mo_for_code("de");
    let de_mo_for_archive = de_mo.clone();

    let fake = FakeOfficial::new();
    fake.push_resolve(Ok(wargaming_endpoint()));
    fake.push_manifest(Ok(official_manifest(
        "https://cdn.wargaming.net/locale.dspkg",
        "v1",
    )));
    fake.push_archive_entries(move |code| match code {
        "zh_tw" => Ok(Some((
            official_mo_for_code("en"),
            "res/texts/zh_tw/LC_MESSAGES/global.mo".to_owned(),
        ))),
        "en" => Ok(None),
        "de" => Ok(Some((
            de_mo_for_archive.clone(),
            "res/texts/de/LC_MESSAGES/global.mo".to_owned(),
        ))),
        _ => Ok(Some((
            official_mo_for_code(code),
            format!("res/texts/{code}/LC_MESSAGES/global.mo"),
        ))),
    });
    let items = [
        (GameLanguage::ZhCn, CommunityMirror::Auto),
        (GameLanguage::ZhTw, CommunityMirror::Auto),
        (GameLanguage::En, CommunityMirror::Auto),
        (GameLanguage::De, CommunityMirror::Auto),
    ];
    let results = game_text_download::download_batch_with_transport(
        &config,
        Client::Wargaming,
        &items,
        &CommunityTransport::fixtures(Vec::new()),
        &fake,
        None,
    )
    .await;
    assert_eq!(results.len(), 4);
    assert_eq!(
        results
            .iter()
            .map(|result| result.language.as_str())
            .collect::<Vec<_>>(),
        vec!["zh-CN", "zh-TW", "en", "de"]
    );
    let zh = results[0]
        .outcome
        .as_ref()
        .expect("unchanged language has an outcome");
    assert!(!zh.updated);
    assert_eq!(zh.version, "v1");
    assert_eq!(results[0].error, None);
    assert_eq!(results[1].error.as_deref(), Some("game-text-language"));
    assert!(results[1].outcome.is_none());
    assert_eq!(results[2].error.as_deref(), Some("game-text-not-found"));
    assert!(results[2].outcome.is_none());
    let de = results[3]
        .outcome
        .as_ref()
        .expect("later language still downloads");
    assert!(de.updated);
    assert_eq!(de.version, "v1");
    assert_eq!(results[3].error, None);
    assert_eq!(
        fs::read(game_text_store::managed_file(
            &config,
            Client::Wargaming,
            GameLanguage::De,
            ManagedSource::Download,
        ))
        .expect("stored German text"),
        de_mo
    );
    let archive_calls = fake.archive_calls.lock().expect("archive calls");
    assert_eq!(archive_calls.len(), 1);
    assert_eq!(
        archive_calls[0].1,
        vec!["zh_tw".to_owned(), "en".to_owned(), "de".to_owned()],
        "the unchanged language skips extraction while failures stay grouped"
    );
}

#[tokio::test]
async fn official_batch_update_only_rechecks_the_install_after_the_lock() {
    let directory = TempDirectory::new("official-batch-update");
    let config = directory.path().join("config");
    fs::create_dir_all(&config).expect("config");
    let zh = official_mo_for_code("zh_sg");
    game_text_store::install_download(
        &config,
        Client::Wargaming,
        GameLanguage::ZhCn,
        &zh,
        "v1",
        "wgc",
        None,
        Some("locale".to_owned()),
        Some("locale.dspkg".to_owned()),
    )
    .expect("installed zh-CN");
    let zh_tw = official_mo_for_code("zh_tw");
    game_text_store::install_download(
        &config,
        Client::Wargaming,
        GameLanguage::ZhTw,
        &zh_tw,
        "v2",
        "wgc",
        None,
        Some("locale".to_owned()),
        Some("locale.dspkg".to_owned()),
    )
    .expect("installed current zh-TW");
    let en = official_mo_for_code("en");
    game_text_store::install_download(
        &config,
        Client::Wargaming,
        GameLanguage::En,
        &en,
        "v1",
        "wgc",
        None,
        Some("locale".to_owned()),
        Some("locale.dspkg".to_owned()),
    )
    .expect("installed en");
    let zh_path = game_text_store::managed_file(
        &config,
        Client::Wargaming,
        GameLanguage::ZhCn,
        ManagedSource::Download,
    );
    fs::remove_file(&zh_path).expect("simulate deletion before the batch");

    let fake = FakeOfficial::new();
    fake.push_resolve(Ok(wargaming_endpoint()));
    fake.push_manifest(Ok(official_manifest(
        "https://cdn.wargaming.net/locale.dspkg",
        "v2",
    )));
    fake.push_archive_entries(|code| {
        Ok(Some((
            official_mo_for_code(code),
            format!("res/texts/{code}/LC_MESSAGES/global.mo"),
        )))
    });
    let items = [
        (GameLanguage::ZhCn, CommunityMirror::Auto),
        (GameLanguage::ZhTw, CommunityMirror::Auto),
        (GameLanguage::En, CommunityMirror::Auto),
    ];
    let results = game_text_download::update_batch_with_transport(
        &config,
        Client::Wargaming,
        &items,
        &CommunityTransport::fixtures(Vec::new()),
        &fake,
        None,
    )
    .await;
    assert_eq!(results.len(), 3);
    assert!(
        results[0].outcome.is_none() && results[0].error.is_none(),
        "a copy deleted before its lock is skipped instead of recreated"
    );
    assert!(!zh_path.exists());
    let current = results[1]
        .outcome
        .as_ref()
        .expect("current language has an unchanged outcome");
    assert!(!current.updated);
    assert_eq!(current.version, "v2");
    let updated = results[2]
        .outcome
        .as_ref()
        .expect("outdated installed language is updated");
    assert!(updated.updated);
    assert_eq!(updated.version, "v2");
    assert_eq!(
        fake.archive_calls.lock().expect("archive calls")[0].1,
        vec!["zh_sg".to_owned(), "en".to_owned()],
        "the current language skips extraction while the deleted and outdated rows stay in the shared archive"
    );
}

#[tokio::test]
async fn official_mk_uses_the_fixed_base_before_resolving_the_dynamic_endpoint() {
    let fake = FakeOfficial::new();
    fake.push_manifest(Ok(official_manifest(
        "https://dl-korabli-s3.lesta.ru/locale.dspkg",
        "v1",
    )));
    fake.push_archive_entries(|code| {
        Ok(Some((
            official_mo_for_code(code),
            format!("res/texts/{code}/LC_MESSAGES/global.mo"),
        )))
    });
    let results = game_text_download::fetch_official_many(
        Client::Lesta,
        &[GameLanguage::Ru],
        &[None],
        &fake,
        None,
    )
    .await;
    assert!(matches!(results[0], Ok(FetchedGameText::Updated(_))));
    assert!(
        fake.resolve_calls.lock().expect("resolve calls").is_empty(),
        "the known fixed MK base is used without resolving a game"
    );
    let manifest_calls = fake.manifest_calls.lock().expect("manifest calls");
    assert_eq!(manifest_calls.len(), 1);
    assert_eq!(manifest_calls[0].0, "https://lstus-ru.lesta.ru/api/v1");
    assert_eq!(manifest_calls[0].1, "MK.RU.PRODUCTION");
}

#[tokio::test]
async fn official_mk_falls_back_to_the_validated_dynamic_base_after_fixed_failures() {
    let fake = FakeOfficial::new();
    for _ in 0..3 {
        fake.push_manifest(Err(fake_network_error("fixed showroom EOF")));
    }
    fake.push_resolve(Ok(OfficialEndpoint {
        api_base: "https://lstuscs-ru.lesta.ru/api/v1".to_owned(),
        app_id: "MK.RU.PRODUCTION".to_owned(),
    }));
    fake.push_manifest(Ok(official_manifest(
        "https://dl-korabli-s3.lesta.ru/locale.dspkg",
        "v1",
    )));
    fake.push_archive_entries(|code| {
        Ok(Some((
            official_mo_for_code(code),
            format!("res/texts/{code}/LC_MESSAGES/global.mo"),
        )))
    });
    let results = game_text_download::fetch_official_many(
        Client::Lesta,
        &[GameLanguage::Ru],
        &[None],
        &fake,
        None,
    )
    .await;
    assert!(
        matches!(results[0], Ok(FetchedGameText::Updated(_))),
        "the validated dynamic base recovers the download"
    );
    assert_eq!(fake.manifest_calls.lock().expect("manifest calls").len(), 4);
    let last_call = &fake.manifest_calls.lock().expect("manifest calls")[3];
    assert_eq!(last_call.0, "https://lstuscs-ru.lesta.ru/api/v1");
    assert_eq!(fake.resolve_calls.lock().expect("resolve calls").len(), 1);
}

#[tokio::test]
async fn official_dynamic_endpoint_outside_the_lgc_hosts_is_rejected() {
    let fake = FakeOfficial::new();
    for _ in 0..3 {
        fake.push_manifest(Err(fake_network_error("fixed showroom EOF")));
    }
    fake.push_resolve(Ok(OfficialEndpoint {
        api_base: "https://evil.example/api/v1".to_owned(),
        app_id: "MK.RU.PRODUCTION".to_owned(),
    }));
    let results = game_text_download::fetch_official_many(
        Client::Lesta,
        &[GameLanguage::Ru],
        &[None],
        &fake,
        None,
    )
    .await;
    let error = results[0].as_ref().expect_err("untrusted base is rejected");
    assert_eq!(error.code(), "game-text-untrusted");
    assert!(error.detail().contains("固定官方地址"));
    assert!(error.detail().contains("动态官方地址"));
    assert_eq!(
        fake.manifest_calls.lock().expect("manifest calls").len(),
        3,
        "no manifest request is made to the untrusted dynamic base"
    );
    assert!(
        fake.archive_calls.lock().expect("archive calls").is_empty(),
        "no archive is touched"
    );
}

#[tokio::test]
async fn official_manifest_and_archive_transient_failures_are_retried() {
    let fake = FakeOfficial::new();
    fake.push_resolve(Ok(wargaming_endpoint()));
    fake.push_manifest(Err(fake_network_error("manifest timeout")));
    fake.push_manifest(Err(fake_network_error("manifest EOF")));
    fake.push_manifest(Ok(official_manifest(
        "https://cdn.wargaming.net/locale.dspkg",
        "v1",
    )));
    fake.push_archive_error(fake_network_error("archive index EOF"));
    fake.push_archive_entries(|code| {
        Ok(Some((
            official_mo_for_code(code),
            format!("res/texts/{code}/LC_MESSAGES/global.mo"),
        )))
    });
    let results = game_text_download::fetch_official_many(
        Client::Wargaming,
        &[GameLanguage::En],
        &[None],
        &fake,
        None,
    )
    .await;
    assert!(matches!(results[0], Ok(FetchedGameText::Updated(_))));
    assert_eq!(fake.manifest_calls.lock().expect("manifest calls").len(), 3);
    assert_eq!(fake.archive_calls.lock().expect("archive calls").len(), 2);
}

#[tokio::test]
async fn official_archive_entry_transient_failure_is_retried() {
    let fake = FakeOfficial::new();
    fake.push_resolve(Ok(wargaming_endpoint()));
    fake.push_manifest(Ok(official_manifest(
        "https://cdn.wargaming.net/locale.dspkg",
        "v1",
    )));
    fake.push_archive_entries(|_| Err(fake_network_error("entry stream EOF")));
    fake.push_archive_entries(|code| {
        Ok(Some((
            official_mo_for_code(code),
            format!("res/texts/{code}/LC_MESSAGES/global.mo"),
        )))
    });
    let results = game_text_download::fetch_official_many(
        Client::Wargaming,
        &[GameLanguage::En],
        &[None],
        &fake,
        None,
    )
    .await;
    assert!(matches!(results[0], Ok(FetchedGameText::Updated(_))));
    assert_eq!(fake.archive_calls.lock().expect("archive calls").len(), 2);
}

#[tokio::test]
async fn official_locale_validation_error_is_not_masked_by_a_later_untrusted_file() {
    let fake = FakeOfficial::new();
    fake.push_resolve(Ok(wargaming_endpoint()));
    fake.push_manifest(Ok(official_manifest_with_files(
        &[
            ("https://cdn.wargaming.net/locale.dspkg", "locale.dspkg"),
            ("https://evil.example/bad.dspkg", "bad.dspkg"),
        ],
        4_096,
        "v1",
    )));
    fake.push_archive_entries(|_| {
        Ok(Some((
            official_mo_for_code("de"),
            "res/texts/en/LC_MESSAGES/global.mo".to_owned(),
        )))
    });
    let results = game_text_download::fetch_official_many(
        Client::Wargaming,
        &[GameLanguage::En],
        &[None],
        &fake,
        None,
    )
    .await;
    let error = results[0].as_ref().expect_err("wrong language is rejected");
    assert_eq!(error.code(), "game-text-language");
}

#[tokio::test]
async fn official_shared_archive_streams_progress_and_isolates_a_slow_member() {
    let mut fake = FakeOfficial::new();
    fake.member_timeout = Duration::from_millis(25);
    fake.retry_delay = Duration::from_millis(1);
    fake.push_resolve(Ok(wargaming_endpoint()));
    fake.push_manifest(Ok(official_manifest(
        "https://cdn.wargaming.net/locale.dspkg",
        "v1",
    )));
    fake.push_archive_slow("en", Duration::from_millis(120), official_entry_for_code);
    fake.push_archive_entries(official_entry_for_code);
    let languages = [GameLanguage::ZhCn, GameLanguage::En, GameLanguage::De];
    let previous = vec![None; languages.len()];
    let events = Arc::new(Mutex::new(Vec::<TransferProgress>::new()));
    let sink_events = Arc::clone(&events);
    let sink = ProgressSink::new(move |event| {
        sink_events.lock().expect("events").push(event);
    });
    let results = game_text_download::fetch_official_many(
        Client::Wargaming,
        &languages,
        &previous,
        &fake,
        Some(&sink),
    )
    .await;
    assert_eq!(results.len(), 3);
    assert!(results
        .iter()
        .all(|result| matches!(result, Ok(FetchedGameText::Updated(_)))));
    let archive_calls = fake.archive_calls.lock().expect("archive calls").clone();
    assert_eq!(archive_calls.len(), 2);
    assert_eq!(
        archive_calls[0].1,
        vec!["zh_sg", "en", "de"],
        "the shared session starts with every unresolved language"
    );
    assert_eq!(
        archive_calls[1].1,
        vec!["en", "de"],
        "only the unresolved languages are retried"
    );
    assert_eq!(
        fake.extracted_codes(),
        vec!["zh_sg", "en", "en", "de"],
        "the completed language is not read again and the abandoned worker stops"
    );
    let events = events.lock().expect("events").clone();
    let states = |tag: &str| {
        events
            .iter()
            .filter(|event| event.language.as_deref() == Some(tag))
            .map(|event| event.state)
            .collect::<Vec<_>>()
    };
    assert_eq!(
        states("zh-CN"),
        vec![ProgressState::Running, ProgressState::Completed]
    );
    assert_eq!(
        states("en"),
        vec![
            ProgressState::Running,
            ProgressState::Failed,
            ProgressState::Running,
            ProgressState::Completed
        ]
    );
    assert_eq!(
        states("de"),
        vec![ProgressState::Running, ProgressState::Completed]
    );
    let trace: Vec<(Option<String>, ProgressState)> = events
        .iter()
        .map(|event| (event.language.clone(), event.state))
        .collect();
    assert_eq!(
        trace,
        vec![
            (Some("zh-CN".to_owned()), ProgressState::Running),
            (Some("zh-CN".to_owned()), ProgressState::Completed),
            (Some("en".to_owned()), ProgressState::Running),
            (Some("en".to_owned()), ProgressState::Failed),
            (Some("en".to_owned()), ProgressState::Running),
            (Some("en".to_owned()), ProgressState::Completed),
            (Some("de".to_owned()), ProgressState::Running),
            (Some("de".to_owned()), ProgressState::Completed),
        ],
        "progress follows the actual active language and retry instead of starting all languages up front"
    );
}

#[tokio::test]
async fn official_shared_archive_failure_is_isolated_to_the_slow_language() {
    let mut fake = FakeOfficial::new();
    fake.member_timeout = Duration::from_millis(20);
    fake.retry_delay = Duration::from_millis(1);
    fake.push_resolve(Ok(wargaming_endpoint()));
    fake.push_manifest(Ok(official_manifest(
        "https://cdn.wargaming.net/locale.dspkg",
        "v1",
    )));
    for _ in 0..3 {
        fake.push_archive_slow("en", Duration::from_millis(100), official_entry_for_code);
    }
    fake.push_archive_entries(official_entry_for_code);
    let languages = [GameLanguage::ZhCn, GameLanguage::En, GameLanguage::De];
    let previous = vec![None; languages.len()];
    let results = game_text_download::fetch_official_many(
        Client::Wargaming,
        &languages,
        &previous,
        &fake,
        None,
    )
    .await;
    assert!(matches!(results[0], Ok(FetchedGameText::Updated(_))));
    let error = results[1]
        .as_ref()
        .expect_err("the slow language fails after its bounded attempts");
    assert_eq!(error.code(), "game-text-network");
    assert!(error.detail().contains("超时"));
    assert!(matches!(results[2], Ok(FetchedGameText::Updated(_))));
    let archive_calls = fake.archive_calls.lock().expect("archive calls").clone();
    assert_eq!(archive_calls.len(), 4);
    assert_eq!(
        archive_calls
            .iter()
            .map(|call| call.1.clone())
            .collect::<Vec<_>>(),
        vec![
            vec!["zh_sg", "en", "de"],
            vec!["en", "de"],
            vec!["en", "de"],
            vec!["de"]
        ],
        "a failing language is retried alone with the remaining unresolved languages"
    );
    assert_eq!(
        fake.extracted_codes(),
        vec!["zh_sg", "en", "en", "en", "de"],
        "later languages are read once and the abandoned worker never continues the queue"
    );
}

#[test]
fn batch_import_reports_per_file_results_without_stopping() {
    let directory = TempDirectory::new("batch-import");
    let config = directory.path().join("config");
    fs::create_dir_all(&config).expect("config");
    let map_key = map_mo_key("spaces/28_naval_mission").expect("map key");
    let first_path = directory.path().join("first.mo");
    let second_path = directory.path().join("second.mo");
    let broken_path = directory.path().join("broken.mo");
    let wrong_path = directory.path().join("wrong.mo");
    let first = mo_bytes("Language: en\n", &[(map_key.as_str(), "First Map")]);
    let second = mo_bytes("Language: en\n", &[(map_key.as_str(), "Second Map")]);
    let broken = b"not an mo".to_vec();
    let wrong = mo_bytes("Language: ru\n", &[(map_key.as_str(), "Russian Map")]);
    write(&first_path, &first);
    write(&second_path, &second);
    write(&broken_path, &broken);
    write(&wrong_path, &wrong);

    assert!(
        game_text_store::import_files(&config, Client::Wargaming, GameLanguage::En, &[]).is_empty(),
        "cancelling yields no per-file results"
    );
    let results = game_text_store::import_files(
        &config,
        Client::Wargaming,
        GameLanguage::En,
        &[
            first_path.clone(),
            broken_path.clone(),
            wrong_path.clone(),
            second_path.clone(),
        ],
    );
    assert_eq!(results.len(), 4);
    assert_eq!(results[0].name, "first.mo");
    assert_eq!(results[0].error, None);
    assert_eq!(results[1].name, "broken.mo");
    assert_eq!(results[1].error.as_deref(), Some("game-text-invalid"));
    assert_eq!(results[2].name, "wrong.mo");
    assert_eq!(results[2].error.as_deref(), Some("game-text-language"));
    assert_eq!(results[3].name, "second.mo");
    assert_eq!(results[3].error, None);
    let first_result = serde_json::to_value(&results[0]).expect("serialize result");
    assert_eq!(first_result["name"], "first.mo");
    assert!(
        first_result.get("error").is_none(),
        "successful results omit the optional error"
    );
    let failed_result = serde_json::to_value(&results[1]).expect("serialize failure");
    assert_eq!(failed_result["error"], "game-text-invalid");

    assert_eq!(fs::read(&first_path).expect("first original"), first);
    assert_eq!(fs::read(&second_path).expect("second original"), second);
    assert_eq!(fs::read(&broken_path).expect("broken original"), broken);
    assert_eq!(fs::read(&wrong_path).expect("wrong original"), wrong);
    let overview = game_text_store::overview(&config);
    let english = language_status(&overview, Client::Wargaming, "en");
    assert_eq!(
        english
            .sources
            .iter()
            .filter(|source| source.kind == SourceKind::Import)
            .count(),
        2,
        "the failed files do not stop the valid ones"
    );
    assert_eq!(english.effective, game_text_store::GameTextOrigin::Import);
}

#[test]
fn additional_imports_keep_legacy_dedupe_and_delete_per_id() {
    let directory = TempDirectory::new("multi-import");
    let config = directory.path().join("config");
    fs::create_dir_all(&config).expect("config");
    let map_key = map_mo_key("spaces/28_naval_mission").expect("map key");

    let legacy_path = directory.path().join("legacy.mo");
    let legacy_bytes = mo_bytes("Language: en\n", &[(map_key.as_str(), "Legacy Map")]);
    write(&legacy_path, &legacy_bytes);
    game_text_store::import_file(&config, Client::Wargaming, GameLanguage::En, &legacy_path)
        .expect("legacy import");

    let pack_one_path = directory.path().join("one").join("pack.mo");
    let pack_two_path = directory.path().join("two").join("pack.mo");
    let pack_one = mo_bytes("Language: en\n", &[(map_key.as_str(), "Pack One")]);
    let pack_two = mo_bytes("Language: en\n", &[(map_key.as_str(), "Pack Two")]);
    write(&pack_one_path, &pack_one);
    write(&pack_two_path, &pack_two);
    game_text_store::import_new_file(&config, Client::Wargaming, GameLanguage::En, &pack_one_path)
        .expect("first additional import");
    game_text_store::import_new_file(&config, Client::Wargaming, GameLanguage::En, &pack_two_path)
        .expect("second additional import");

    let overview = game_text_store::overview(&config);
    let status = language_status(&overview, Client::Wargaming, "en");
    let imports: Vec<_> = status
        .sources
        .iter()
        .filter(|source| source.kind == SourceKind::Import)
        .collect();
    assert_eq!(imports.len(), 3, "legacy plus two additional imports");
    assert_eq!(imports[0].name.as_deref(), Some("pack.mo"));
    assert_eq!(imports[1].name.as_deref(), Some("pack.mo"));
    assert_eq!(imports[2].name.as_deref(), Some("legacy.mo"));
    assert!(imports.iter().all(|source| source.enabled));
    assert_ne!(imports[0].id, imports[1].id);
    for source in &imports {
        assert!(source.id.starts_with("imp-"));
        assert!(!source.id.contains('/') && !source.id.contains('\\'));
        assert!(!source.id.contains(".."));
    }

    let check = request(
        Client::Wargaming,
        tomato_radar_lib::preferences::Language::En,
    );
    let cache = GameTextCache::for_config_dir(config.clone());
    assert_eq!(
        cache.resolve(&check).map.as_deref(),
        Some("Pack Two"),
        "imports are newest first by default"
    );

    // Identical content deduplicates even under a different file name.
    let duplicate_path = directory.path().join("copy.mo");
    write(&duplicate_path, &pack_one);
    game_text_store::import_new_file(
        &config,
        Client::Wargaming,
        GameLanguage::En,
        &duplicate_path,
    )
    .expect("deduplicate");
    let overview = game_text_store::overview(&config);
    let status = language_status(&overview, Client::Wargaming, "en");
    assert_eq!(
        status
            .sources
            .iter()
            .filter(|source| source.kind == SourceKind::Import)
            .count(),
        3
    );

    let newest_id = imports[0].id.clone();
    let middle_id = imports[1].id.clone();
    let legacy_id = imports[2].id.clone();
    let imports_dir =
        game_text_store::locale_dir(&config, Client::Wargaming, GameLanguage::En).join("imports");
    game_text_store::delete_import(&config, Client::Wargaming, GameLanguage::En, &newest_id)
        .expect("delete newest import");
    assert_eq!(fs::read(&pack_two_path).expect("original two"), pack_two);
    assert_eq!(
        fs::read(&legacy_path).expect("legacy original"),
        legacy_bytes
    );
    assert!(imports_dir.join(format!("{middle_id}.mo")).exists());
    assert!(!imports_dir.join(format!("{newest_id}.mo")).exists());
    cache.invalidate();
    assert_eq!(cache.resolve(&check).map.as_deref(), Some("Pack One"));

    game_text_store::delete_import(&config, Client::Wargaming, GameLanguage::En, &legacy_id)
        .expect("delete legacy import");
    assert_eq!(
        fs::read(&legacy_path).expect("legacy original after delete"),
        legacy_bytes
    );
    assert!(!game_text_store::managed_file(
        &config,
        Client::Wargaming,
        GameLanguage::En,
        ManagedSource::Import
    )
    .exists());
    assert!(imports_dir.join(format!("{middle_id}.mo")).exists());
    assert_eq!(fs::read(&pack_one_path).expect("original one"), pack_one);

    game_text_store::delete_import(&config, Client::Wargaming, GameLanguage::En, &middle_id)
        .expect("delete middle import");
    assert_eq!(fs::read(&pack_one_path).expect("original one"), pack_one);
    let overview = game_text_store::overview(&config);
    let status = language_status(&overview, Client::Wargaming, "en");
    assert!(status
        .sources
        .iter()
        .all(|source| source.kind != SourceKind::Import));
    assert_eq!(status.effective, game_text_store::GameTextOrigin::Bundled);

    // Invalid and unknown identifiers are rejected without touching data.
    assert!(game_text_store::delete_import(
        &config,
        Client::Wargaming,
        GameLanguage::En,
        "../import"
    )
    .is_err());
    assert_eq!(
        game_text_store::delete_import(
            &config,
            Client::Wargaming,
            GameLanguage::En,
            "imp-000000000000000000000000"
        )
        .unwrap_err()
        .code(),
        "game-text-not-found"
    );
}

#[test]
fn source_order_toggle_reset_is_durable_and_isolated() {
    let directory = TempDirectory::new("source-order");
    let config = directory.path().join("config");
    let root = directory.path().join("game");
    fs::create_dir_all(&config).expect("config");
    let map_key = map_mo_key("spaces/28_naval_mission").expect("map key");
    en_game_root(&root, &[(map_key.as_str(), "Local Map")]);

    let import_path = directory.path().join("import.mo");
    write(
        &import_path,
        &mo_bytes("Language: en\n", &[(map_key.as_str(), "Import Map")]),
    );
    game_text_store::import_new_file(&config, Client::Wargaming, GameLanguage::En, &import_path)
        .expect("English import");
    let download_bytes = mo_bytes("Language: en\n", &[(map_key.as_str(), "Download Map")]);
    game_text_store::install_download(
        &config,
        Client::Wargaming,
        GameLanguage::En,
        &download_bytes,
        "v1",
        "wgc",
        None,
        None,
        None,
    )
    .expect("English download");

    // A second locale and the other client have their own data.
    let zh_import_path = directory.path().join("zh-import.mo");
    let zh_import = zh_cn_mo("Zh Import");
    write(&zh_import_path, &zh_import);
    game_text_store::import_new_file(
        &config,
        Client::Wargaming,
        GameLanguage::ZhCn,
        &zh_import_path,
    )
    .expect("Chinese import");
    game_text_store::install_download(
        &config,
        Client::Wargaming,
        GameLanguage::ZhCn,
        &zh_cn_mo("Zh Download"),
        "z1",
        "wgc",
        None,
        None,
        None,
    )
    .expect("Chinese download");
    let lesta_import_path = directory.path().join("lesta-import.mo");
    write(
        &lesta_import_path,
        &mo_bytes("Language: en\n", &[(map_key.as_str(), "Lesta Import")]),
    );
    game_text_store::import_new_file(&config, Client::Lesta, GameLanguage::En, &lesta_import_path)
        .expect("Lesta import");

    let mut preferences = tomato_radar_lib::preferences::load(&config);
    preferences.game_root = Some(root.to_string_lossy().into_owned());
    tomato_radar_lib::preferences::save(&config, &preferences).expect("save preferences");

    let overview = game_text_store::overview(&config);
    let english = language_status(&overview, Client::Wargaming, "en");
    assert_eq!(
        english
            .sources
            .iter()
            .map(|source| source.kind)
            .collect::<Vec<_>>(),
        vec![
            SourceKind::Import,
            SourceKind::Local,
            SourceKind::Download,
            SourceKind::Bundled
        ]
    );
    let import_id = english.sources[0].id.clone();
    let download_id = english.sources[2].id.clone();
    let layers = english.sources[1].layers.clone().expect("local layers");
    assert_eq!(english.effective, game_text_store::GameTextOrigin::Import);
    assert_eq!(english.size, english.sources[0].size);

    let mut check = request(
        Client::Wargaming,
        tomato_radar_lib::preferences::Language::En,
    );
    check.game_root = Some(root.to_string_lossy().into_owned());
    let cache = GameTextCache::for_config_dir(config.clone());
    assert_eq!(cache.resolve(&check).map.as_deref(), Some("Import Map"));

    let layer_order = |enabled: bool| -> Option<Vec<SourceLayerOrder>> {
        Some(
            layers
                .iter()
                .map(|layer| SourceLayerOrder {
                    id: layer.id.clone(),
                    enabled,
                })
                .collect(),
        )
    };

    // Download first, import disabled.
    let order = vec![
        SourceOrder {
            id: download_id.clone(),
            enabled: true,
            layers: None,
        },
        SourceOrder {
            id: "local".to_owned(),
            enabled: true,
            layers: layer_order(true),
        },
        SourceOrder {
            id: import_id.clone(),
            enabled: false,
            layers: None,
        },
    ];
    game_text_store::set_sources(&config, Client::Wargaming, GameLanguage::En, Some(order))
        .expect("set custom order");
    cache.invalidate();
    let overview = game_text_store::overview(&config);
    let english = language_status(&overview, Client::Wargaming, "en");
    assert_eq!(
        english
            .sources
            .iter()
            .map(|source| source.id.clone())
            .collect::<Vec<_>>(),
        vec![
            download_id.clone(),
            "local".to_owned(),
            import_id.clone(),
            "bundled".to_owned()
        ]
    );
    assert!(english.sources[0].enabled);
    assert!(!english.sources[2].enabled);
    assert_eq!(english.effective, game_text_store::GameTextOrigin::Download);
    assert_eq!(english.size, Some(download_bytes.len() as u64));
    assert!(
        english.import.is_some(),
        "the compatible import field still describes the available copy"
    );
    assert_eq!(cache.resolve(&check).map.as_deref(), Some("Download Map"));

    // Disabling download keeps its data and its position; local is effective.
    let order = vec![
        SourceOrder {
            id: download_id.clone(),
            enabled: false,
            layers: None,
        },
        SourceOrder {
            id: "local".to_owned(),
            enabled: true,
            layers: None,
        },
        SourceOrder {
            id: import_id.clone(),
            enabled: false,
            layers: None,
        },
    ];
    game_text_store::set_sources(&config, Client::Wargaming, GameLanguage::En, Some(order))
        .expect("disable download");
    cache.invalidate();
    let overview = game_text_store::overview(&config);
    let english = language_status(&overview, Client::Wargaming, "en");
    assert_eq!(english.sources[0].id, download_id);
    assert!(!english.sources[0].enabled);
    assert_eq!(english.effective, game_text_store::GameTextOrigin::Local);
    assert_eq!(cache.resolve(&check).map.as_deref(), Some("Local Map"));
    assert!(game_text_store::download_file_exists(
        &config,
        Client::Wargaming,
        GameLanguage::En
    ));

    // Other locale and other client keep their default priority.
    let chinese = language_status(&overview, Client::Wargaming, "zh-CN");
    assert_eq!(
        chinese
            .sources
            .iter()
            .map(|source| source.kind)
            .collect::<Vec<_>>(),
        vec![
            SourceKind::Import,
            SourceKind::Download,
            SourceKind::Bundled
        ]
    );
    assert!(chinese.sources.iter().all(|source| source.enabled));
    let lesta = language_status(&overview, Client::Lesta, "en");
    assert_eq!(
        lesta
            .sources
            .iter()
            .map(|source| source.kind)
            .collect::<Vec<_>>(),
        vec![SourceKind::Import, SourceKind::Bundled]
    );
    assert!(lesta.sources.iter().all(|source| source.enabled));
    let mut zh_check = request(
        Client::Wargaming,
        tomato_radar_lib::preferences::Language::ZhCn,
    );
    zh_check.game_root = Some(root.to_string_lossy().into_owned());
    assert_eq!(cache.resolve(&zh_check).map.as_deref(), Some("Zh Import"));

    // Reset restores defaults and enables everything without deleting data.
    game_text_store::set_sources(&config, Client::Wargaming, GameLanguage::En, None)
        .expect("reset");
    cache.invalidate();
    let overview = game_text_store::overview(&config);
    let english = language_status(&overview, Client::Wargaming, "en");
    assert_eq!(
        english
            .sources
            .iter()
            .map(|source| source.kind)
            .collect::<Vec<_>>(),
        vec![
            SourceKind::Import,
            SourceKind::Local,
            SourceKind::Download,
            SourceKind::Bundled
        ]
    );
    assert!(english.sources.iter().all(|source| source.enabled));
    assert_eq!(english.effective, game_text_store::GameTextOrigin::Import);
    assert_eq!(cache.resolve(&check).map.as_deref(), Some("Import Map"));
    assert!(english.import.is_some());
    assert!(game_text_store::download_file_exists(
        &config,
        Client::Wargaming,
        GameLanguage::En
    ));
    // Durability across fresh caches.
    let fresh = GameTextCache::for_config_dir(config.clone());
    assert_eq!(fresh.resolve(&check).map.as_deref(), Some("Import Map"));
}

#[test]
fn source_order_validation_rejects_tampering_and_invalid_policy_safely() {
    let directory = TempDirectory::new("source-validation");
    let config = directory.path().join("config");
    let root = directory.path().join("game");
    fs::create_dir_all(&config).expect("config");
    let map_key = map_mo_key("spaces/28_naval_mission").expect("map key");
    en_game_root(&root, &[(map_key.as_str(), "Local Map")]);
    let import_path = directory.path().join("import.mo");
    write(
        &import_path,
        &mo_bytes("Language: en\n", &[(map_key.as_str(), "Import Map")]),
    );
    game_text_store::import_new_file(&config, Client::Wargaming, GameLanguage::En, &import_path)
        .expect("import");
    game_text_store::install_download(
        &config,
        Client::Wargaming,
        GameLanguage::En,
        &mo_bytes("Language: en\n", &[(map_key.as_str(), "Download Map")]),
        "v1",
        "wgc",
        None,
        None,
        None,
    )
    .expect("download");
    let mut preferences = tomato_radar_lib::preferences::load(&config);
    preferences.game_root = Some(root.to_string_lossy().into_owned());
    tomato_radar_lib::preferences::save(&config, &preferences).expect("save preferences");

    let overview = game_text_store::overview(&config);
    let english = language_status(&overview, Client::Wargaming, "en");
    let import_id = english.sources[0].id.clone();
    let layer_id = english.sources[1].layers.as_ref().expect("layers")[0]
        .id
        .clone();
    let download_id = english.sources[2].id.clone();

    let baseline = vec![
        SourceOrder {
            id: download_id.clone(),
            enabled: true,
            layers: None,
        },
        SourceOrder {
            id: import_id.clone(),
            enabled: false,
            layers: None,
        },
        SourceOrder {
            id: "local".to_owned(),
            enabled: true,
            layers: Some(vec![SourceLayerOrder {
                id: layer_id.clone(),
                enabled: true,
            }]),
        },
    ];
    game_text_store::set_sources(&config, Client::Wargaming, GameLanguage::En, Some(baseline))
        .expect("baseline order");
    let baseline_status =
        language_status(&game_text_store::overview(&config), Client::Wargaming, "en").clone();

    let invalid_orders = vec![
        vec![SourceOrder {
            id: "bundled".to_owned(),
            enabled: false,
            layers: None,
        }],
        vec![SourceOrder {
            id: "imp-000000000000000000000000".to_owned(),
            enabled: true,
            layers: None,
        }],
        vec![
            SourceOrder {
                id: download_id.clone(),
                enabled: true,
                layers: None,
            },
            SourceOrder {
                id: download_id.clone(),
                enabled: false,
                layers: None,
            },
        ],
        vec![SourceOrder {
            id: layer_id.clone(),
            enabled: true,
            layers: None,
        }],
        vec![SourceOrder {
            id: "../escape".to_owned(),
            enabled: true,
            layers: None,
        }],
        vec![SourceOrder {
            id: " local".to_owned(),
            enabled: true,
            layers: None,
        }],
        vec![SourceOrder {
            id: import_id.clone(),
            enabled: true,
            layers: Some(Vec::new()),
        }],
        vec![SourceOrder {
            id: download_id.clone(),
            enabled: true,
            layers: Some(Vec::new()),
        }],
        vec![SourceOrder {
            id: "local".to_owned(),
            enabled: true,
            layers: Some(vec![SourceLayerOrder {
                id: download_id.clone(),
                enabled: true,
            }]),
        }],
        vec![SourceOrder {
            id: "local".to_owned(),
            enabled: true,
            layers: Some(vec![
                SourceLayerOrder {
                    id: layer_id.clone(),
                    enabled: true,
                },
                SourceLayerOrder {
                    id: layer_id.clone(),
                    enabled: false,
                },
            ]),
        }],
    ];
    for order in invalid_orders {
        let error =
            game_text_store::set_sources(&config, Client::Wargaming, GameLanguage::En, Some(order))
                .expect_err("tampered order must be rejected");
        assert_eq!(error.code(), "game-text-source");
    }
    let after_invalid_overview = game_text_store::overview(&config);
    let after_invalid = language_status(&after_invalid_overview, Client::Wargaming, "en");
    assert_eq!(
        source_ids(after_invalid),
        source_ids(&baseline_status),
        "rejected orders leave the stored preference untouched"
    );
    assert_eq!(after_invalid.effective, baseline_status.effective);

    // A damaged policy file must not damage data or expose paths.
    let sources_file = game_text_store::locale_dir(&config, Client::Wargaming, GameLanguage::En)
        .join("sources.json");
    write(&sources_file, b"{ not json");
    let overview = game_text_store::overview(&config);
    let english = language_status(&overview, Client::Wargaming, "en");
    assert_eq!(
        english
            .sources
            .iter()
            .map(|source| source.kind)
            .collect::<Vec<_>>(),
        vec![
            SourceKind::Import,
            SourceKind::Local,
            SourceKind::Download,
            SourceKind::Bundled
        ]
    );
    assert!(english.sources.iter().all(|source| source.enabled));
    assert_eq!(english.effective, game_text_store::GameTextOrigin::Import);

    let tampered = serde_json::json!({
        "version": 1,
        "order": [
            {"id": "bundled", "enabled": false},
            {"id": "../evil", "enabled": true},
            {"id": import_id, "enabled": false},
            {"id": import_id, "enabled": true},
            {"id": "local", "enabled": true, "layers": [
                {"id": "../../evil", "enabled": false},
                {"id": layer_id, "enabled": false}
            ]},
            {"id": "download", "enabled": true}
        ]
    });
    write(&sources_file, &serde_json::to_vec(&tampered).expect("json"));
    let overview = game_text_store::overview(&config);
    let english = language_status(&overview, Client::Wargaming, "en");
    assert_eq!(
        english
            .sources
            .iter()
            .map(|source| source.kind)
            .collect::<Vec<_>>(),
        vec![
            SourceKind::Import,
            SourceKind::Local,
            SourceKind::Download,
            SourceKind::Bundled
        ]
    );
    assert!(!english.sources[0].enabled, "duplicate keeps first entry");
    let tampered_layers = english.sources[1].layers.as_ref().expect("layers");
    assert_eq!(tampered_layers.len(), 1);
    assert_eq!(tampered_layers[0].id, layer_id);
    assert!(!tampered_layers[0].enabled);
    assert!(english.sources[2].enabled);
    assert_eq!(english.effective, game_text_store::GameTextOrigin::Download);
    let cache = GameTextCache::for_config_dir(config.clone());
    let mut check = request(
        Client::Wargaming,
        tomato_radar_lib::preferences::Language::En,
    );
    check.game_root = Some(root.to_string_lossy().into_owned());
    assert_eq!(cache.resolve(&check).map.as_deref(), Some("Download Map"));
    assert!(english.import.is_some());
    assert_eq!(
        fs::read(&import_path).expect("original"),
        mo_bytes("Language: en\n", &[(map_key.as_str(), "Import Map")])
    );

    // Reset enables everything and keeps the data.
    game_text_store::set_sources(&config, Client::Wargaming, GameLanguage::En, None)
        .expect("reset");
    cache.invalidate();
    let reset_overview = game_text_store::overview(&config);
    let english = language_status(&reset_overview, Client::Wargaming, "en");
    assert!(english.sources.iter().all(|source| source.enabled));
    assert_eq!(english.effective, game_text_store::GameTextOrigin::Import);
}

#[test]
fn local_layers_reorder_toggle_and_language_fallback_use_each_locale_settings() {
    let directory = TempDirectory::new("mk-layers");
    let config = directory.path().join("config");
    let root = directory.path().join("game");
    fs::create_dir_all(&config).expect("config");
    let map_key = map_mo_key("spaces/28_naval_mission").expect("map key");
    let build_dir = mk_game_root(&root, "900", &[(map_key.as_str(), "Russian Map")]);
    let zh_metadata =
        "Project-Id-Version: Mir Korabley Localization CHS by test\nLanguage: zh_CN\n";
    let en_metadata = "Project-Id-Version: Mir Korabley Localization EN by test\nLanguage: en\n";
    mk_mod(
        &build_dir.join("lk_mods").join("aa.mkmod"),
        zh_metadata,
        &[(map_key.as_str(), "Local Alpha")],
    );
    mk_mod(
        &build_dir.join("lk_mods").join("bb.mkmod"),
        zh_metadata,
        &[(map_key.as_str(), "Local Beta")],
    );
    mk_mod(
        &build_dir.join("lk_mods").join("cc.mkmod"),
        en_metadata,
        &[
            (map_key.as_str(), "Local English"),
            ("IDS_FALLBACK_EN", "English Only"),
        ],
    );
    let mut preferences = tomato_radar_lib::preferences::load(&config);
    preferences.game_root = Some(root.to_string_lossy().into_owned());
    tomato_radar_lib::preferences::save(&config, &preferences).expect("save preferences");

    let overview = game_text_store::overview(&config);
    let chinese = language_status(&overview, Client::Lesta, "zh-CN");
    assert!(chinese.local);
    assert_eq!(chinese.local_version.as_deref(), Some("900"));
    assert_eq!(
        chinese
            .sources
            .iter()
            .map(|source| source.kind)
            .collect::<Vec<_>>(),
        vec![SourceKind::Local, SourceKind::Bundled]
    );
    let local_source = &chinese.sources[0];
    assert_eq!(local_source.name.as_deref(), Some("游戏文件"));
    let layers = local_source.layers.as_ref().expect("layers");
    assert_eq!(layers.len(), 2);
    for layer in layers {
        assert!(layer.name.starts_with("lk_mods/"));
        assert!(layer.name.contains("aa.mkmod") || layer.name.contains("bb.mkmod"));
        assert!(!layer.name.contains(&root.to_string_lossy().into_owned()));
        assert!(layer.enabled);
    }
    let alpha_layer = layers[0].id.clone();
    let beta_layer = layers[1].id.clone();

    let english = language_status(&overview, Client::Lesta, "en");
    let english_layer = english.sources[0].layers.as_ref().expect("English layers")[0]
        .id
        .clone();

    let mut check = request(Client::Lesta, tomato_radar_lib::preferences::Language::ZhCn);
    check.game_root = Some(root.to_string_lossy().into_owned());
    let cache = GameTextCache::for_config_dir(config.clone());
    assert_eq!(
        cache.resolve(&check).map.as_deref(),
        Some("Local Alpha"),
        "discovery order remains the default"
    );

    let set_chinese = |layers: Vec<SourceLayerOrder>, enabled: bool| {
        game_text_store::set_sources(
            &config,
            Client::Lesta,
            GameLanguage::ZhCn,
            Some(vec![SourceOrder {
                id: "local".to_owned(),
                enabled,
                layers: Some(layers),
            }]),
        )
        .expect("set Chinese local order")
    };
    set_chinese(
        vec![
            SourceLayerOrder {
                id: beta_layer.clone(),
                enabled: true,
            },
            SourceLayerOrder {
                id: alpha_layer.clone(),
                enabled: true,
            },
        ],
        true,
    );
    cache.invalidate();
    assert_eq!(cache.resolve(&check).map.as_deref(), Some("Local Beta"));
    let overview = game_text_store::overview(&config);
    let chinese = language_status(&overview, Client::Lesta, "zh-CN");
    let order: Vec<_> = chinese.sources[0]
        .layers
        .as_ref()
        .expect("layers")
        .iter()
        .map(|layer| layer.id.clone())
        .collect();
    assert_eq!(order, vec![beta_layer.clone(), alpha_layer.clone()]);

    set_chinese(
        vec![
            SourceLayerOrder {
                id: beta_layer.clone(),
                enabled: false,
            },
            SourceLayerOrder {
                id: alpha_layer.clone(),
                enabled: true,
            },
        ],
        true,
    );
    cache.invalidate();
    assert_eq!(
        cache.resolve(&check).map.as_deref(),
        Some("Local Alpha"),
        "the disabled layer keeps its preference but is skipped"
    );
    let overview = game_text_store::overview(&config);
    let chinese = language_status(&overview, Client::Lesta, "zh-CN");
    let layers = chinese.sources[0].layers.as_ref().expect("layers");
    assert!(!layers[0].enabled, "disabled layer stays in position");
    assert_eq!(chinese.size, Some(layers[1].size.unwrap()));

    // Enable English local so the per-key fallback can use English settings.
    game_text_store::set_sources(
        &config,
        Client::Lesta,
        GameLanguage::En,
        Some(vec![SourceOrder {
            id: "local".to_owned(),
            enabled: true,
            layers: Some(vec![SourceLayerOrder {
                id: english_layer.clone(),
                enabled: true,
            }]),
        }]),
    )
    .expect("enable English local");
    cache.invalidate();
    let mut mixed = request(Client::Lesta, tomato_radar_lib::preferences::Language::ZhCn);
    mixed.game_root = Some(root.to_string_lossy().into_owned());
    mixed.player_names = vec!["IDS_FALLBACK_EN".to_owned()];
    let response = cache.resolve(&mixed);
    assert_eq!(
        response.map.as_deref(),
        Some("Local Alpha"),
        "the requested locale keeps its own enabled layers"
    );
    assert_eq!(
        response.players.get("IDS_FALLBACK_EN").map(String::as_str),
        Some("English Only"),
        "a missing key falls back per key to the next locale's own settings"
    );

    // Disable all Chinese layers; the next locale still uses its own settings.
    set_chinese(
        vec![
            SourceLayerOrder {
                id: beta_layer.clone(),
                enabled: false,
            },
            SourceLayerOrder {
                id: alpha_layer.clone(),
                enabled: false,
            },
        ],
        true,
    );
    cache.invalidate();
    let bundled = lookup_bundled(GameClient::Lesta, GameLanguage::ZhCn, map_key.as_str());
    let response = cache.resolve(&mixed);
    assert_eq!(
        response.map.as_deref(),
        bundled,
        "no enabled Chinese layer returns to bundled before English"
    );
    assert_eq!(
        response.players.get("IDS_FALLBACK_EN").map(String::as_str),
        Some("English Only"),
        "language fallback still uses the English locale's enabled layer"
    );

    let mut traditional = request(Client::Lesta, tomato_radar_lib::preferences::Language::ZhTw);
    traditional.game_root = Some(root.to_string_lossy().into_owned());
    traditional.player_names = vec!["IDS_FALLBACK_EN".to_owned()];
    let response = cache.resolve(&traditional);
    assert_eq!(
        response.players.get("IDS_FALLBACK_EN").map(String::as_str),
        Some("English Only"),
        "Zh-TW skips disabled Chinese layers and resolves English local text"
    );

    // Disabling the local group hides all layers while keeping their flags.
    set_chinese(
        vec![
            SourceLayerOrder {
                id: beta_layer.clone(),
                enabled: true,
            },
            SourceLayerOrder {
                id: alpha_layer,
                enabled: true,
            },
        ],
        false,
    );
    cache.invalidate();
    let overview = game_text_store::overview(&config);
    let chinese = language_status(&overview, Client::Lesta, "zh-CN");
    assert!(!chinese.sources[0].enabled);
    let layers = chinese.sources[0].layers.as_ref().expect("layers");
    assert!(layers.iter().all(|layer| layer.enabled));
    assert_eq!(
        cache.resolve(&check).map.as_deref(),
        bundled,
        "a disabled local group is skipped even when its layers are enabled"
    );
}

#[test]
fn status_effective_first_enabled_source_and_json_contract() {
    let directory = TempDirectory::new("json-contract");
    let config = directory.path().join("config");
    let root = directory.path().join("game");
    fs::create_dir_all(&config).expect("config");
    let map_key = map_mo_key("spaces/28_naval_mission").expect("map key");
    en_game_root(&root, &[(map_key.as_str(), "Local Map")]);
    let import_path = directory.path().join("import.mo");
    write(
        &import_path,
        &mo_bytes("Language: en\n", &[(map_key.as_str(), "Import Map")]),
    );
    game_text_store::import_new_file(&config, Client::Wargaming, GameLanguage::En, &import_path)
        .expect("import");
    let download_bytes = mo_bytes("Language: en\n", &[(map_key.as_str(), "Download Map")]);
    game_text_store::install_download(
        &config,
        Client::Wargaming,
        GameLanguage::En,
        &download_bytes,
        "v1",
        "wgc",
        None,
        None,
        None,
    )
    .expect("download");
    let mut preferences = tomato_radar_lib::preferences::load(&config);
    preferences.game_root = Some(root.to_string_lossy().into_owned());
    tomato_radar_lib::preferences::save(&config, &preferences).expect("save preferences");

    let overview = game_text_store::overview(&config);
    assert_eq!(
        overview.managed_bytes,
        directory_bytes(&config.join("game-text")),
        "managed bytes include every managed file"
    );
    let json = serde_json::to_value(&overview).expect("serialize overview");
    assert!(json.get("managedBytes").is_some());
    assert!(json.get("managed_bytes").is_none());
    let client = json["clients"]
        .as_array()
        .expect("clients")
        .iter()
        .find(|client| client["client"] == "wargaming")
        .expect("wargaming json");
    let language = client["languages"]
        .as_array()
        .expect("languages")
        .iter()
        .find(|language| language["language"] == "en")
        .expect("en json");
    for key in [
        "language",
        "effective",
        "size",
        "local",
        "localSize",
        "localVersion",
        "import",
        "download",
        "bundled",
        "mirrors",
        "sources",
    ] {
        assert!(language.get(key).is_some(), "missing status field {key}");
    }
    assert_eq!(language["effective"], "import");
    assert_eq!(
        language["size"], language["sources"][0]["size"],
        "size belongs to the first enabled available source"
    );
    assert_eq!(language["import"]["source"], "import");
    assert_eq!(language["import"]["originalName"], "import.mo");
    assert_eq!(language["download"]["version"], "v1");
    let sources = language["sources"].as_array().expect("sources");
    assert_eq!(sources.len(), 4);
    let kinds: Vec<&str> = sources
        .iter()
        .map(|source| source["kind"].as_str().expect("kind"))
        .collect();
    assert_eq!(kinds, vec!["import", "local", "download", "bundled"]);
    let import_source = &sources[0];
    assert!(import_source["id"]
        .as_str()
        .expect("id")
        .starts_with("imp-"));
    assert_eq!(import_source["name"], "import.mo");
    assert_eq!(import_source["enabled"], true);
    assert_eq!(import_source["size"], import_source["size"]);
    assert!(import_source["version"].is_null());
    assert!(import_source["layers"].is_null());
    let local_source = &sources[1];
    assert_eq!(local_source["id"], "local");
    assert_eq!(local_source["name"], "游戏文件");
    let layers = local_source["layers"].as_array().expect("layers");
    assert!(!layers.is_empty());
    for layer in layers {
        for key in ["id", "name", "enabled", "size"] {
            assert!(layer.get(key).is_some(), "missing layer field {key}");
        }
        let name = layer["name"].as_str().expect("layer name");
        assert!(
            !name.contains(&root.to_string_lossy().into_owned()) && !name.starts_with('/'),
            "layer names stay relative: {name}"
        );
    }
    let download_source = &sources[2];
    assert_eq!(download_source["id"], "download");
    assert_eq!(download_source["kind"], "download");
    assert_eq!(download_source["version"], "v1");
    let bundled = &sources[3];
    assert_eq!(bundled["id"], "bundled");
    assert_eq!(bundled["kind"], "bundled");
    assert_eq!(bundled["enabled"], true);
    assert!(bundled.get("name").is_none());
    assert!(bundled.get("layers").is_none());
    let serialized = serde_json::to_string(&overview).expect("text");
    assert!(!serialized.contains("managed_bytes"));
    assert!(!serialized.contains("original_name"));
    assert!(!serialized.contains("local_version"));

    // Download first while import is disabled: effective and size follow it.
    let import_id = import_source["id"].as_str().expect("id").to_owned();
    let download_size = download_source["size"].as_u64().expect("download size");
    game_text_store::set_sources(
        &config,
        Client::Wargaming,
        GameLanguage::En,
        Some(vec![
            SourceOrder {
                id: "download".to_owned(),
                enabled: true,
                layers: None,
            },
            SourceOrder {
                id: "local".to_owned(),
                enabled: false,
                layers: None,
            },
            SourceOrder {
                id: import_id.clone(),
                enabled: false,
                layers: None,
            },
        ]),
    )
    .expect("download first");
    let overview = game_text_store::overview(&config);
    let overview_json = serde_json::to_value(&overview).expect("serialize");
    let language = overview_json["clients"]
        .as_array()
        .expect("clients")
        .iter()
        .find(|client| client["client"] == "wargaming")
        .expect("wargaming")["languages"]
        .as_array()
        .expect("languages")
        .iter()
        .find(|language| language["language"] == "en")
        .expect("en");
    assert_eq!(language["effective"], "download");
    assert_eq!(language["size"], download_size);
    assert_eq!(
        language["sources"]
            .as_array()
            .expect("sources")
            .last()
            .expect("last")["id"],
        "bundled"
    );
    let english = language_status(&overview, Client::Wargaming, "en");
    assert!(english.import.is_some());
    assert_eq!(english.sources[2].id, import_id);
    assert!(!english.sources[2].enabled);

    // Disabling every selectable source still reports bundled last.
    game_text_store::set_sources(
        &config,
        Client::Wargaming,
        GameLanguage::En,
        Some(vec![
            SourceOrder {
                id: "download".to_owned(),
                enabled: false,
                layers: None,
            },
            SourceOrder {
                id: "local".to_owned(),
                enabled: false,
                layers: None,
            },
            SourceOrder {
                id: import_id,
                enabled: false,
                layers: None,
            },
        ]),
    )
    .expect("disable all");
    let overview = game_text_store::overview(&config);
    let english = language_status(&overview, Client::Wargaming, "en");
    assert_eq!(english.effective, game_text_store::GameTextOrigin::Bundled);
    assert_eq!(english.size, None);
    assert_eq!(english.sources.last().expect("bundled").id, "bundled");
    assert!(english.sources.last().expect("bundled").enabled);
    assert!(english.sources[..english.sources.len() - 1]
        .iter()
        .all(|source| !source.enabled));
}
