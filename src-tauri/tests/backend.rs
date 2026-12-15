use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use flate2::write::ZlibEncoder;
use flate2::Compression;
use serde_json::{json, Map, Value};
use tomato_radar_lib::detection::{inspect_game_directory, monitoring_client};
use tomato_radar_lib::monitor::{dedup_signature, poll_live_once, poll_live_once_detected};
use tomato_radar_lib::replay::{client_for_path, open_replay_at};
use tomato_replay::{Client, Relation};

const MAGIC: [u8; 4] = [0x12, 0x32, 0x34, 0x11];

#[test]
fn open_dispatches_by_extension_and_selected_client() {
    let directory = TempDirectory::new("open");

    let wargaming = directory.path().join("battle.wowsreplay");
    fs::write(&wargaming, wargaming_replay("14.12.2026 08:00:00")).expect("write replay");
    let roster = open_replay_at(&wargaming, Client::Lesta).expect("wowsreplay parses as Wargaming");
    assert_eq!(roster.client, Client::Wargaming);
    assert_eq!(roster.players.len(), 3);

    let lesta = directory.path().join("battle.korablireplay");
    fs::write(&lesta, lesta_replay("14.12.2026 08:10:00")).expect("write replay");
    let roster = open_replay_at(&lesta, Client::Wargaming).expect("korablireplay parses as Lesta");
    assert_eq!(roster.client, Client::Lesta);
    assert_eq!(roster.players.len(), 3);

    let arena = directory.path().join("arena.json");
    fs::write(&arena, arena_json("14.12.2026 08:20:00")).expect("write arena JSON");
    let roster = open_replay_at(&arena, Client::Lesta).expect("JSON uses the selected client");
    assert_eq!(roster.client, Client::Lesta);
    let roster = open_replay_at(&arena, Client::Wargaming).expect("JSON uses the selected client");
    assert_eq!(roster.client, Client::Wargaming);

    assert!(client_for_path(Path::new("notes.txt"), Client::Wargaming).is_err());
    let missing = directory.path().join("missing.wowsreplay");
    let error = open_replay_at(&missing, Client::Wargaming).expect_err("missing file fails");
    assert!(error.contains("找不到回放文件"), "{error}");
}

#[test]
fn monitoring_a_game_install_uses_its_replay_tree() {
    let root = TempDirectory::new("installed-replays");
    let replays = root.path().join("replays").join("versions").join("15.4");
    fs::create_dir_all(&replays).unwrap();
    fs::write(root.path().join("WorldOfWarships.exe"), []).unwrap();
    fs::write(
        root.path().join("tempArenaInfo.json"),
        arena_json("14.12.2026 09:00:00"),
    )
    .unwrap();
    assert!(
        poll_live_once_detected(root.path(), Client::Lesta, None, false)
            .unwrap()
            .is_none()
    );
    fs::write(
        replays.join("tempArenaInfo.json"),
        arena_json("14.12.2026 09:02:00"),
    )
    .unwrap();
    let live = poll_live_once_detected(root.path(), Client::Lesta, None, false)
        .unwrap()
        .unwrap();
    assert_eq!(live.roster.client, Client::Wargaming);
}

#[test]
fn poll_finds_nested_wg_arena_and_suppresses_duplicates() {
    let directory = TempDirectory::new("poll-wg");
    let nested = directory
        .path()
        .join("versions")
        .join("15.4")
        .join("replays");
    fs::create_dir_all(&nested).expect("create nested folders");
    let path = nested.join("tempArenaInfo.json");
    fs::write(&path, arena_json("14.12.2026 09:00:00")).expect("write arena JSON");

    let first = poll_live_once(directory.path(), Client::Wargaming, None, false)
        .expect("poll succeeds")
        .expect("new roster is detected");
    assert_eq!(first.roster.players.len(), 3);
    assert_eq!(first.roster.player_name.as_deref(), Some("自己"));
    assert_eq!(
        first
            .roster
            .players
            .iter()
            .find(|player| player.name == "自己")
            .map(|player| player.relation),
        Some(Relation::SelfPlayer)
    );
    assert_eq!(first.signature.len(), 16);

    // A file that grows without changing its roster must not notify again.
    let mut grown = fs::read(&path).expect("read arena JSON");
    grown.extend_from_slice(b"   ");
    fs::write(&path, grown).expect("append trailing whitespace");
    let duplicate = poll_live_once(
        directory.path(),
        Client::Wargaming,
        Some(&first.signature),
        false,
    )
    .expect("poll succeeds");
    assert!(duplicate.is_none(), "same roster must be suppressed");

    fs::write(&path, arena_json("14.12.2026 09:25:00")).expect("write next battle");
    let next = poll_live_once(
        directory.path(),
        Client::Wargaming,
        Some(&first.signature),
        false,
    )
    .expect("poll succeeds")
    .expect("next battle is detected");
    assert_ne!(next.signature, first.signature);
}

#[test]
fn poll_finds_lesta_temp_replay_and_filters_by_client() {
    let directory = TempDirectory::new("poll-lesta");
    let nested = directory.path().join("26.5").join("replays");
    fs::create_dir_all(&nested).expect("create nested folders");
    fs::write(
        nested.join("temp.korablireplay"),
        lesta_replay("14.12.2026 10:00:00"),
    )
    .expect("write Lesta replay");

    let match_ = poll_live_once(directory.path(), Client::Lesta, None, false)
        .expect("poll succeeds")
        .expect("Lesta roster is detected");
    assert_eq!(match_.roster.client, Client::Lesta);
    assert_eq!(match_.roster.players.len(), 3);

    let wrong_client =
        poll_live_once(directory.path(), Client::Wargaming, None, false).expect("poll succeeds");
    assert!(
        wrong_client.is_none(),
        "Wargaming monitoring must ignore temp.korablireplay"
    );
}

#[test]
fn poll_retries_files_that_are_still_being_written() {
    let directory = TempDirectory::new("poll-partial");
    fs::create_dir_all(directory.path()).expect("create folder");
    let path = directory.path().join("temp.wowsreplay");
    let complete = wargaming_replay("14.12.2026 11:00:00");
    fs::write(&path, &complete[..2]).expect("write partial replay");

    let writer = {
        let path = path.clone();
        thread::spawn(move || {
            thread::sleep(Duration::from_millis(80));
            fs::write(path, complete).expect("finish replay");
        })
    };
    let detected = poll_live_once(directory.path(), Client::Wargaming, None, false)
        .expect("poll succeeds")
        .expect("completed replay is detected after retries");
    writer.join().expect("writer thread");
    assert_eq!(detected.roster.players.len(), 3);
}

#[test]
fn poll_reports_missing_directory_and_ignores_empty_one() {
    let directory = TempDirectory::new("poll-empty");
    let empty =
        poll_live_once(directory.path(), Client::Wargaming, None, false).expect("empty is fine");
    assert!(empty.is_none());

    fs::write(directory.path().join("temp.wowsreplay"), b"").expect("write empty candidate");
    let zero_length = poll_live_once(directory.path(), Client::Wargaming, None, false)
        .expect("a file that just appeared is not an error");
    assert!(zero_length.is_none());

    let missing = directory.path().join("does-not-exist");
    let error =
        poll_live_once(&missing, Client::Wargaming, None, false).expect_err("missing folder fails");
    assert!(error.contains("监控目录不存在"), "{error}");
}

#[test]
fn poll_pairs_mk_replay_with_newer_metadata_and_ignores_metadata_only() {
    let directory = TempDirectory::new("poll-mk-live");
    let replay = directory.path().join("temp.korablireplay");
    let metadata = directory.path().join("tempArenaInfo.json");
    fs::write(&replay, live_replay(2)).expect("write live replay");
    thread::sleep(Duration::from_millis(20));
    fs::write(
        &metadata,
        serde_json::to_vec(&json!({
            "matchGroup": "pve",
            "playerID": 0,
            "playerName": "Self",
            "playersPerTeam": 7,
            "mapName": "spaces/s02_Naval_Defense"
        }))
        .expect("serialize metadata"),
    )
    .expect("write newer metadata");

    let first = poll_live_once(directory.path(), Client::Lesta, None, false)
        .expect("poll succeeds")
        .expect("replay is the live source even when metadata is newer");
    assert_eq!(first.roster.players.len(), 2);
    assert_eq!(
        first
            .roster
            .players
            .iter()
            .find(|player| player.name == "Self")
            .map(|player| player.relation),
        Some(Relation::SelfPlayer)
    );
    let duplicate = poll_live_once(
        directory.path(),
        Client::Lesta,
        Some(&first.signature),
        false,
    )
    .expect("poll succeeds");
    assert!(duplicate.is_none(), "unchanged roster is suppressed");

    fs::remove_file(&replay).expect("remove replay");
    let metadata_only = poll_live_once(directory.path(), Client::Lesta, None, false)
        .expect("metadata-only directory is not an error");
    assert!(metadata_only.is_none());

    fs::write(&replay, live_replay(3)).expect("write grown live replay");
    let grown = poll_live_once(
        directory.path(),
        Client::Lesta,
        Some(&first.signature),
        false,
    )
    .expect("poll succeeds")
    .expect("growth is reported without a duplicate");
    assert_eq!(grown.roster.players.len(), 3);
    assert_ne!(grown.signature, first.signature);
}

#[test]
fn poll_treats_partial_mk_replay_as_not_ready() {
    let directory = TempDirectory::new("poll-mk-partial");
    let replay = directory.path().join("temp.korablireplay");
    let complete = live_replay(2);
    fs::write(&replay, &complete[..3]).expect("write partial live replay");

    let partial = poll_live_once(directory.path(), Client::Lesta, None, false)
        .expect("partial file is not an error");
    assert!(partial.is_none());

    fs::write(&replay, complete).expect("finish live replay");
    let detected = poll_live_once(directory.path(), Client::Lesta, None, false)
        .expect("poll succeeds")
        .expect("completed replay is detected");
    assert_eq!(detected.roster.players.len(), 2);
}

#[test]
fn poll_detects_live_wow_region_and_reports_a_realm_change() {
    let directory = TempDirectory::new("poll-live-region");
    fs::write(
        directory.path().join("temp.wowsreplay"),
        wargaming_replay("14.12.2026 12:00:00"),
    )
    .expect("write replay");
    let profile = directory.path().join("profile");
    fs::create_dir_all(&profile).expect("create profile folder");
    let log = profile.join("clientrunner.log");
    fs::write(&log, b"10:00:00 Selected realm: eu\r\n").expect("write log");

    let first = poll_live_once(directory.path(), Client::Wargaming, None, true)
        .expect("poll succeeds")
        .expect("roster is detected");
    assert_eq!(first.region, Some(tomato_stats::Region::Eu));

    // The same roster is suppressed while the region is unchanged.
    let key = dedup_signature(&first.signature, first.region);
    let duplicate = poll_live_once(directory.path(), Client::Wargaming, Some(&key), true)
        .expect("poll succeeds");
    assert!(duplicate.is_none());

    // A new realm line invalidates the dedup key without changing the roster.
    fs::write(
        &log,
        b"10:00:00 Selected realm: eu\r\n10:10:00 Selected realm: na\r\n",
    )
    .expect("update log");
    let changed = poll_live_once(directory.path(), Client::Wargaming, Some(&key), true)
        .expect("poll succeeds")
        .expect("region change is reported");
    assert_eq!(changed.region, Some(tomato_stats::Region::Na));
    assert_eq!(changed.signature, first.signature);

    // Automatic detection off never reads the log.
    let manual = poll_live_once(directory.path(), Client::Wargaming, None, false)
        .expect("poll succeeds")
        .expect("roster is still detected");
    assert_eq!(manual.region, None);
}

#[test]
fn poll_keeps_lesta_on_ru_and_never_reads_a_log() {
    let directory = TempDirectory::new("poll-lesta-region");
    fs::write(directory.path().join("temp.korablireplay"), live_replay(2)).expect("write replay");
    let profile = directory.path().join("profile");
    fs::create_dir_all(&profile).expect("create profile folder");
    fs::write(
        profile.join("clientrunner.log"),
        b"10:00:00 Selected realm: eu\r\n",
    )
    .expect("write unrelated log");

    let matched = poll_live_once(directory.path(), Client::Lesta, None, true)
        .expect("poll succeeds")
        .expect("roster is detected");
    assert_eq!(matched.region, Some(tomato_stats::Region::Ru));
}

#[test]
fn install_detection_prefers_a_unique_marker_over_the_saved_client() {
    let root = TempDirectory::new("install-detect");
    fs::write(root.path().join("Korabli.exe"), b"synthetic").expect("write marker");
    let replays = root.path().join("replays");
    fs::create_dir_all(&replays).expect("create replay folder");
    let inspection = inspect_game_directory(&replays);
    assert_eq!(inspection.client, Some(Client::Lesta));
    assert_eq!(
        monitoring_client(inspection.client, Client::Wargaming),
        Client::Lesta
    );

    fs::write(root.path().join("WorldOfWarships.exe"), b"synthetic").expect("write second marker");
    assert_eq!(inspect_game_directory(&replays).client, None);
}

#[test]
fn poll_ipc_rechecks_the_install_marker_before_choosing_a_parser() {
    let root = TempDirectory::new("poll-detect-client");
    fs::write(root.path().join("Korabli.exe"), b"synthetic").expect("write marker");
    fs::write(root.path().join("temp.korablireplay"), live_replay(2)).expect("write MK replay");

    // The saved preference says WoWs, but the folder marker says MK.
    let detected = poll_live_once_detected(root.path(), Client::Wargaming, None, false)
        .expect("poll succeeds")
        .expect("MK roster is detected");
    assert_eq!(detected.roster.client, Client::Lesta);
    assert_eq!(detected.region, Some(tomato_stats::Region::Ru));
}

#[test]
fn open_empty_mk_settlement_reports_waiting_and_retry() {
    let directory = TempDirectory::new("open-mk-empty");
    let replay = directory.path().join("battle.korablireplay");
    fs::write(&replay, empty_lesta_settlement()).expect("write empty settlement");

    let error = open_replay_at(&replay, Client::Lesta).expect_err("empty roster is not openable");
    assert!(error.contains("结算名单仍为空"), "{error}");
    assert!(error.contains("重试"), "{error}");
}

fn arena_json(date: &str) -> Vec<u8> {
    serde_json::to_vec(&json!({
        "matchGroup": "battle",
        "dateTime": date,
        "mapName": "spaces/27_ice_islands",
        "playerName": "自己",
        "vehicles": [
            {"shipId": 3542328112u64, "relation": 0, "name": "自己"},
            {"shipId": 3761090384u64, "relation": 1, "name": "队友"},
            {"shipId": 4294967295u64, "relation": 2, "name": "对手"}
        ]
    }))
    .expect("serialize arena JSON")
}

fn wargaming_replay(date: &str) -> Vec<u8> {
    let metadata = arena_json(date);
    let mut data = MAGIC.to_vec();
    data.extend_from_slice(&1u32.to_le_bytes());
    data.extend_from_slice(&(metadata.len() as u32).to_le_bytes());
    data.extend_from_slice(&metadata);
    data
}

fn lesta_replay(date: &str) -> Vec<u8> {
    let metadata = serde_json::to_vec(&json!({
        "matchGroup": "battle",
        "dateTime": date,
        "mapName": "spaces/27_ice_islands",
        "playerName": "自己"
    }))
    .expect("serialize Lesta metadata");
    let public = players_public_info(&[
        ("1001", "自己", 0, 3542328112u64),
        ("1002", "队友", 0, 3761090384u64),
        ("1003", "对手", 1, 4294967295u64),
    ]);
    let mut data = b"LEGACY-ARENA".to_vec();
    data.extend_from_slice(&MAGIC);
    data.extend_from_slice(&2u32.to_le_bytes());
    for block in [metadata.as_slice(), public.as_slice()] {
        data.extend_from_slice(&(block.len() as u32).to_le_bytes());
        data.extend_from_slice(block);
    }
    data
}

fn empty_lesta_settlement() -> Vec<u8> {
    let metadata = serde_json::to_vec(&json!({
        "matchGroup": "cooperative",
        "dateTime": "14.12.2026 09:00:00",
        "mapName": "spaces/22_tierra_del_fuego",
        "playerName": "自己"
    }))
    .expect("serialize Lesta metadata");
    let mut data = MAGIC.to_vec();
    data.extend_from_slice(&2u32.to_le_bytes());
    for block in [metadata.as_slice(), &[][..]] {
        data.extend_from_slice(&(block.len() as u32).to_le_bytes());
        data.extend_from_slice(block);
    }
    data
}

fn live_replay(players: usize) -> Vec<u8> {
    let mut records = vec![mk_human(1001, "Self", 100, 0)];
    for index in 1..players {
        records.push(mk_bot(-(index as i64), "Bot", 200 + index as u64, 1));
    }
    zlib_compress(&msgpack_array(&records))
}

fn mk_human(account: i64, name: &str, ship: u64, team: i64) -> Vec<u8> {
    msgpack_array(&[
        msgpack_pair(0, msgpack_int(account)),
        msgpack_pair(31, msgpack_str(name)),
        msgpack_pair(40, msgpack_uint(ship)),
        msgpack_pair(42, msgpack_int(team)),
        msgpack_pair(
            32,
            msgpack_map(&[(msgpack_str("observedTeamId"), msgpack_int(team))]),
        ),
    ])
}

fn mk_bot(account: i64, name: &str, ship: u64, team: i64) -> Vec<u8> {
    msgpack_array(&[
        msgpack_pair(0, msgpack_int(account)),
        msgpack_pair(25, msgpack_str(name)),
        msgpack_pair(30, msgpack_uint(ship)),
        msgpack_pair(32, msgpack_int(team)),
    ])
}

fn msgpack_pair(key: u64, value: Vec<u8>) -> Vec<u8> {
    msgpack_array(&[msgpack_uint(key), value])
}

fn msgpack_array(items: &[Vec<u8>]) -> Vec<u8> {
    let mut data = Vec::new();
    if items.len() <= 15 {
        data.push(0x90 | items.len() as u8);
    } else {
        data.push(0xdc);
        data.extend_from_slice(&(items.len() as u16).to_be_bytes());
    }
    for item in items {
        data.extend_from_slice(item);
    }
    data
}

fn msgpack_map(entries: &[(Vec<u8>, Vec<u8>)]) -> Vec<u8> {
    let mut data = Vec::new();
    if entries.len() <= 15 {
        data.push(0x80 | entries.len() as u8);
    } else {
        data.push(0xde);
        data.extend_from_slice(&(entries.len() as u16).to_be_bytes());
    }
    for (key, value) in entries {
        data.extend_from_slice(key);
        data.extend_from_slice(value);
    }
    data
}

fn msgpack_str(text: &str) -> Vec<u8> {
    let bytes = text.as_bytes();
    let mut data = Vec::new();
    if bytes.len() <= 31 {
        data.push(0xa0 | bytes.len() as u8);
    } else {
        data.push(0xd9);
        data.push(bytes.len() as u8);
    }
    data.extend_from_slice(bytes);
    data
}

fn msgpack_uint(value: u64) -> Vec<u8> {
    if value <= 0x7f {
        vec![value as u8]
    } else if value <= u64::from(u8::MAX) {
        let mut data = vec![0xcc, value as u8];
        data.truncate(2);
        data
    } else {
        let mut data = vec![0xcd];
        data.extend_from_slice(&(value as u16).to_be_bytes());
        data
    }
}

fn msgpack_int(value: i64) -> Vec<u8> {
    if value >= 0 {
        return msgpack_uint(value as u64);
    }
    if value >= -32 {
        vec![value as i8 as u8]
    } else if value >= i64::from(i8::MIN) {
        vec![0xd0, value as i8 as u8]
    } else {
        let mut data = vec![0xd1];
        data.extend_from_slice(&(value as i16).to_be_bytes());
        data
    }
}

fn zlib_compress(data: &[u8]) -> Vec<u8> {
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(data).expect("compress fixture");
    encoder.finish().expect("finish fixture compression")
}

fn players_public_info(entries: &[(&str, &str, i64, u64)]) -> Vec<u8> {
    let mut public = Map::new();
    for (account, name, team, ship) in entries {
        let account_number: u64 = account.parse().expect("numeric test account");
        public.insert(
            (*account).to_owned(),
            json!([account_number, *name, 0, 0, 0, 0, *team, *ship]),
        );
    }
    serde_json::to_vec(&Value::Object(
        [("playersPublicInfo".to_owned(), Value::Object(public))]
            .into_iter()
            .collect(),
    ))
    .expect("serialize public info")
}

static NEXT_DIRECTORY: AtomicU64 = AtomicU64::new(0);

struct TempDirectory {
    path: PathBuf,
}

impl TempDirectory {
    fn new(label: &str) -> Self {
        let timestamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system clock")
            .as_nanos();
        let sequence = NEXT_DIRECTORY.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "tomato-radar-{label}-{}-{timestamp}-{sequence}",
            std::process::id()
        ));
        fs::create_dir_all(&path).expect("create temp directory");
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
