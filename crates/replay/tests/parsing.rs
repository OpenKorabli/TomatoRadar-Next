use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use flate2::write::ZlibEncoder;
use flate2::Compression;
use serde_json::{json, Map, Value};
use tomato_replay::{parse_bytes, parse_file, Client, Player, Relation, ReplayError, Roster};

const MAGIC: [u8; 4] = [0x12, 0x32, 0x34, 0x11];

#[test]
fn wargaming_json_maps_sides_and_keeps_large_ship_ids() {
    let data = json_bytes(&json!({
        "matchGroup": "battle",
        "dateTime": "14.12.2026 08:00:00",
        "mapName": "spaces/27_ice_islands",
        "playerName": "Игрок",
        "vehicles": [
            {"shipId": 3542328112u64, "relation": 0, "id": 0, "name": "Игрок"},
            {"shipId": 4294967295u64, "relation": 1, "id": 1, "name": "Союзник"},
            {"shipId": 3761090384u64, "relation": 2, "id": 2, "name": "Противник"},
            {"shipId": 42u64, "relation": 7, "id": 3, "name": "Седьмой"},
            {"shipId": 43u64, "relation": 8, "id": 4, "name": "Восьмой"},
            {"shipId": 44u64, "relation": -1, "id": 5, "name": "Отрицательный"},
            {"shipId": 45u64, "id": 6, "name": "БезКода"}
        ]
    }));

    let roster = parse_bytes(&data, Client::Wargaming).expect("valid arena JSON");

    assert_eq!(roster.client, Client::Wargaming);
    assert_eq!(roster.player_name.as_deref(), Some("Игрок"));
    assert_eq!(roster.match_group.as_deref(), Some("battle"));
    assert_eq!(roster.date_time.as_deref(), Some("14.12.2026 08:00:00"));
    assert_eq!(roster.map_name.as_deref(), Some("spaces/27_ice_islands"));
    assert_eq!(roster.players.len(), 7);

    let self_player = player(&roster, "Игрок");
    assert_eq!(self_player.relation, Relation::SelfPlayer);
    assert_eq!(self_player.ship_id.as_deref(), Some("3542328112"));
    assert_eq!(self_player.account_id, None);
    assert_eq!(self_player.team_id, None);

    assert_eq!(player(&roster, "Союзник").relation, Relation::Ally);
    assert_eq!(
        player(&roster, "Противник").ship_id.as_deref(),
        Some("3761090384")
    );
    assert_eq!(player(&roster, "Противник").relation, Relation::Enemy);
    assert_eq!(player(&roster, "Седьмой").relation, Relation::Enemy);
    assert_eq!(player(&roster, "Восьмой").relation, Relation::Enemy);
    assert_eq!(player(&roster, "Отрицательный").relation, Relation::Unknown);
    assert_eq!(player(&roster, "БезКода").relation, Relation::Unknown);
}

#[test]
fn wargaming_binary_counts_utf8_bytes_and_ignores_partial_trailing_blocks() {
    let meta = json_bytes(&json!({
        "matchGroup": "battle",
        "dateTime": "14.12.2026 08:10:00",
        "playerName": "Тестовый",
        "vehicles": [
            {"shipId": 3542328112u64, "relation": 0, "name": "Тестовый"},
            {"shipId": 4294967295u64, "relation": 2, "name": "Враг"},
            {"shipId": 43u64, "relation": 8, "name": "Восьмой"}
        ]
    }));
    let data = wargaming_binary(&meta, Some(b"\x01\x02\x03"), 2);

    let roster = parse_bytes(&data, Client::Wargaming).expect("complete metadata block");

    assert_eq!(roster.player_name.as_deref(), Some("Тестовый"));
    assert_eq!(roster.players.len(), 3);
    assert_eq!(player(&roster, "Тестовый").relation, Relation::SelfPlayer);
    assert_eq!(
        player(&roster, "Враг").ship_id.as_deref(),
        Some("4294967295")
    );
    assert_eq!(player(&roster, "Враг").relation, Relation::Enemy);
    assert_eq!(player(&roster, "Восьмой").relation, Relation::Enemy);
}

#[test]
fn wargaming_binary_reports_truncated_metadata_as_incomplete() {
    let mut data = MAGIC.to_vec();
    data.extend_from_slice(&2u32.to_le_bytes());
    data.extend_from_slice(&128u32.to_le_bytes());
    data.extend_from_slice(b"{}");

    let error = parse_bytes(&data, Client::Wargaming).expect_err("metadata is truncated");
    assert!(matches!(error, ReplayError::Incomplete(_)), "{error}");
    assert!(error.to_string().contains("incomplete"));
}

#[test]
fn wargaming_rejects_empty_and_malformed_rosters() {
    let empty = json_bytes(&json!({"playerName": "Игрок", "vehicles": []}));
    let error = parse_bytes(&empty, Client::Wargaming).expect_err("empty roster is not success");
    assert!(matches!(error, ReplayError::Unsupported(_)), "{error}");

    let malformed = b"{ this is not JSON";
    let error = parse_bytes(malformed, Client::Wargaming).expect_err("malformed JSON");
    assert!(matches!(error, ReplayError::Invalid(_)), "{error}");
}

#[test]
fn lesta_prefixed_blocks_with_partial_tail_decode_roster() {
    let meta = lesta_meta("Игрок");
    let public = players_public_info(&[
        ("1001", "Игрок", 0, 3761090384),
        ("1002", "Союзник", 0, 3542328112),
        ("1003", "Противник", 1, 4294967295),
    ]);
    let data = lesta_replay(b"LEGACY-ARENA", &[&meta, &public], 3, Some(b"partial"));

    let roster = parse_bytes(&data, Client::Lesta).expect("complete leading blocks");

    assert_eq!(roster.client, Client::Lesta);
    assert_eq!(roster.player_name.as_deref(), Some("Игрок"));
    assert_eq!(roster.match_group.as_deref(), Some("battle"));
    assert_eq!(roster.players.len(), 3);

    let self_player = player(&roster, "Игрок");
    assert_eq!(self_player.relation, Relation::SelfPlayer);
    assert_eq!(self_player.account_id.as_deref(), Some("1001"));
    assert_eq!(self_player.ship_id.as_deref(), Some("3761090384"));
    assert_eq!(self_player.team_id, Some(0));

    let ally = player(&roster, "Союзник");
    assert_eq!(ally.relation, Relation::Ally);
    assert_eq!(ally.team_id, Some(0));

    let enemy = player(&roster, "Противник");
    assert_eq!(enemy.relation, Relation::Enemy);
    assert_eq!(enemy.team_id, Some(1));
    assert_eq!(enemy.ship_id.as_deref(), Some("4294967295"));
}

#[test]
fn lesta_empty_second_block_uses_compressed_fallback() {
    let meta = lesta_meta("Self");
    let empty_block: &[u8] = &[];
    let mut data = lesta_replay(b"", &[&meta, empty_block], 2, None);
    data.extend_from_slice(&zlib_compress(&msgpack_roster()));

    let roster = parse_bytes(&data, Client::Lesta).expect("compressed fallback after empty block");

    assert_eq!(roster.players.len(), 4);
    assert_eq!(player(&roster, "Self").relation, Relation::SelfPlayer);
    assert_eq!(player(&roster, "Альфа").relation, Relation::Ally);
    assert_eq!(player(&roster, "Enemy").relation, Relation::Enemy);
}

#[test]
fn lesta_empty_second_block_without_roster_reports_clear_unsupported() {
    let meta = lesta_meta("Игрок");
    let empty_block: &[u8] = &[];
    let data = lesta_replay(b"", &[&meta, empty_block], 2, None);

    let error = parse_bytes(&data, Client::Lesta).expect_err("empty block has no roster");

    assert!(
        matches!(
            error,
            ReplayError::Unsupported(_) | ReplayError::Incomplete(_)
        ),
        "{error}"
    );
    assert!(
        error.to_string().contains("empty playersPublicInfo"),
        "{error}"
    );
}

#[test]
fn lesta_unknown_self_keeps_team_ids_and_does_not_fabricate_sides() {
    let meta = lesta_meta("Отсутствующий");
    let public = players_public_info(&[
        ("2001", "Первый", 0, 3542328112),
        ("2002", "Второй", 1, 3761090384),
    ]);
    let data = lesta_replay(b"", &[&meta, &public], 2, None);

    let roster = parse_bytes(&data, Client::Lesta).expect("roster is still present");

    assert_eq!(roster.players.len(), 2);
    assert!(roster
        .players
        .iter()
        .all(|player| player.relation == Relation::Unknown));
    assert_eq!(player(&roster, "Первый").team_id, Some(0));
    assert_eq!(player(&roster, "Второй").team_id, Some(1));
}

#[test]
fn lesta_uses_metadata_account_id_for_self_when_name_is_missing() {
    let meta = json_bytes(&json!({
        "matchGroup": "battle",
        "dateTime": "14.12.2026 08:30:00",
        "playerID": 1001
    }));
    let public = players_public_info(&[
        ("1001", "Первый", 0, 3542328112),
        ("1002", "Второй", 1, 3761090384),
    ]);
    let data = lesta_replay(b"", &[&meta, &public], 2, None);

    let roster = parse_bytes(&data, Client::Lesta).expect("account id identifies self");

    assert_eq!(roster.player_name, None);
    assert_eq!(player(&roster, "Первый").relation, Relation::SelfPlayer);
    assert_eq!(player(&roster, "Второй").relation, Relation::Enemy);
}

#[test]
fn lesta_partial_players_block_is_incomplete() {
    let meta = lesta_meta("Игрок");
    let data = lesta_replay(b"", &[&meta], 2, Some(b""));

    let error = parse_bytes(&data, Client::Lesta).expect_err("playersPublicInfo is incomplete");
    assert!(matches!(error, ReplayError::Incomplete(_)), "{error}");
}

#[test]
fn lesta_truncated_metadata_is_incomplete() {
    let mut data = MAGIC.to_vec();
    data.extend_from_slice(&2u32.to_le_bytes());
    data.extend_from_slice(&100u32.to_le_bytes());
    data.extend_from_slice(b"{}");

    let error = parse_bytes(&data, Client::Lesta).expect_err("metadata is truncated");
    assert!(matches!(error, ReplayError::Incomplete(_)), "{error}");
}

#[test]
fn lesta_oversized_block_length_is_invalid() {
    let mut data = MAGIC.to_vec();
    data.extend_from_slice(&2u32.to_le_bytes());
    data.extend_from_slice(&u32::MAX.to_le_bytes());

    let error = parse_bytes(&data, Client::Lesta).expect_err("length exceeds the bound");
    assert!(matches!(error, ReplayError::Invalid(_)), "{error}");
    assert!(error.to_string().contains("limit"));
}

#[test]
fn lesta_unrecognized_input_is_unsupported() {
    let error = parse_bytes(b"not a replay at all", Client::Lesta).expect_err("unknown layout");
    assert!(matches!(error, ReplayError::Unsupported(_)), "{error}");
}

#[test]
fn lesta_compressed_messagepack_roster_without_self_hint_keeps_teams() {
    let compressed = zlib_compress(&msgpack_roster());
    let mut data = b"LEGACY-ARENA:".to_vec();
    data.extend_from_slice(&compressed);

    let roster = parse_bytes(&data, Client::Lesta).expect("MessagePack arena roster");

    assert_eq!(roster.players.len(), 4);
    assert_eq!(roster.player_name, None);
    assert!(roster
        .players
        .iter()
        .all(|player| player.relation == Relation::Unknown));

    let self_player = player(&roster, "Self");
    assert_eq!(self_player.account_id.as_deref(), Some("1001"));
    assert_eq!(self_player.ship_id.as_deref(), Some("3761090384"));
    assert_eq!(self_player.team_id, Some(0));
    assert_eq!(player(&roster, "Альфа").team_id, Some(0));
    assert_eq!(player(&roster, "Enemy").team_id, Some(1));
}

#[test]
fn lesta_compressed_messagepack_uses_prefix_metadata_for_self() {
    let meta = lesta_meta("Self");
    let mut data = lesta_replay(b"", &[&meta], 2, None);
    data.extend_from_slice(&zlib_compress(&msgpack_roster()));

    let roster = parse_bytes(&data, Client::Lesta).expect("prefixed MessagePack roster");

    assert_eq!(roster.player_name.as_deref(), Some("Self"));
    assert_eq!(player(&roster, "Self").relation, Relation::SelfPlayer);
    assert_eq!(player(&roster, "Альфа").relation, Relation::Ally);
    assert_eq!(player(&roster, "Enemy").relation, Relation::Enemy);
    assert_eq!(player(&roster, "Enemy2").relation, Relation::Enemy);
}

#[test]
fn lesta_compressed_messagepack_uses_neighbor_temp_arena_info_for_self() {
    let directory = TempDirectory::new("neighbor");
    let replay_path = directory.path.join("battle.korablireplay");
    let mut data = b"LEGACY-ARENA:".to_vec();
    data.extend_from_slice(&zlib_compress(&msgpack_roster()));
    fs::write(&replay_path, &data).expect("write replay fixture");
    fs::write(
        directory.path.join("tempArenaInfo.json"),
        json_bytes(&json!({
            "playerName": "Self",
            "playerID": 1001,
            "matchGroup": "battle",
            "dateTime": "14.12.2026 09:00:00",
            "mapName": "spaces/27_ice_islands"
        })),
    )
    .expect("write neighbor fixture");

    let roster = parse_file(&replay_path, Client::Lesta).expect("neighbor self hint");

    assert_eq!(roster.player_name.as_deref(), Some("Self"));
    assert_eq!(roster.match_group.as_deref(), Some("battle"));
    assert_eq!(roster.map_name.as_deref(), Some("spaces/27_ice_islands"));
    assert_eq!(player(&roster, "Self").relation, Relation::SelfPlayer);
    assert_eq!(player(&roster, "Альфа").relation, Relation::Ally);
    assert_eq!(player(&roster, "Enemy").relation, Relation::Enemy);

    // The same bytes have no self hint when parsed without the neighbor file.
    let without_hint = parse_bytes(&data, Client::Lesta).expect("bytes without hints");
    assert!(without_hint
        .players
        .iter()
        .all(|player| player.relation == Relation::Unknown));
}

#[test]
fn lesta_truncated_messagepack_is_not_success() {
    let payload = msgpack_roster();
    let truncated = &payload[..payload.len() - 5];
    let mut data = b"LEGACY-ARENA:".to_vec();
    data.extend_from_slice(&zlib_compress(truncated));

    let error = parse_bytes(&data, Client::Lesta).expect_err("truncated MessagePack has no roster");
    assert!(matches!(error, ReplayError::Unsupported(_)), "{error}");
}

#[test]
fn parse_file_reads_synthetic_wargaming_replay() {
    let directory = TempDirectory::new("wowsreplay");
    let replay_path = directory.path.join("battle.wowsreplay");
    let meta = json_bytes(&json!({
        "matchGroup": "battle",
        "dateTime": "14.12.2026 10:00:00",
        "playerName": "Тестовый",
        "vehicles": [
            {"shipId": 3542328112u64, "relation": 0, "name": "Тестовый"},
            {"shipId": 3761090384u64, "relation": 2, "name": "Противник"}
        ]
    }));
    fs::write(&replay_path, wargaming_binary(&meta, Some(b"\x00\x01"), 2))
        .expect("write replay fixture");

    let roster = parse_file(&replay_path, Client::Wargaming).expect("read replay file");

    assert_eq!(roster.players.len(), 2);
    assert_eq!(player(&roster, "Тестовый").relation, Relation::SelfPlayer);
    assert_eq!(player(&roster, "Противник").relation, Relation::Enemy);
}

#[test]
fn parse_file_missing_replay_returns_io_error() {
    let directory = TempDirectory::new("missing");
    let missing = directory.path.join("absent.wowsreplay");

    let error = parse_file(&missing, Client::Wargaming).expect_err("missing path");

    assert!(matches!(error, ReplayError::Io(_)), "{error}");
    assert!(error.to_string().contains("failed to read replay"));
}

#[test]
fn serde_uses_camel_case_field_names_and_variant_names() {
    let roster = Roster {
        client: Client::Lesta,
        player_name: Some("Self".to_owned()),
        match_group: None,
        date_time: Some("14.12.2026 08:00:00".to_owned()),
        map_name: None,
        players: vec![Player {
            name: "Self".to_owned(),
            clan: None,
            ship_id: Some("4294967295".to_owned()),
            account_id: Some("1001".to_owned()),
            team_id: Some(1),
            relation: Relation::SelfPlayer,
        }],
    };

    let value = serde_json::to_value(&roster).expect("serialize roster");
    assert_eq!(value["client"], "lesta");
    assert_eq!(value["playerName"], "Self");
    assert_eq!(value["dateTime"], "14.12.2026 08:00:00");
    assert!(value.get("matchGroup").is_some());
    assert_eq!(value["players"][0]["shipId"], "4294967295");
    assert_eq!(value["players"][0]["accountId"], "1001");
    assert_eq!(value["players"][0]["teamId"], 1);
    assert_eq!(value["players"][0]["relation"], "selfPlayer");

    let decoded: Roster = serde_json::from_value(value).expect("deserialize roster");
    assert_eq!(decoded, roster);

    for (relation, expected) in [
        (Relation::SelfPlayer, "selfPlayer"),
        (Relation::Ally, "ally"),
        (Relation::Enemy, "enemy"),
        (Relation::Unknown, "unknown"),
    ] {
        assert_eq!(serde_json::to_value(relation).expect("relation"), expected);
    }
}

#[test]
fn mk_clans_match_live_and_settled_records_and_skip_bots() {
    let mut stream = msgpack_stream(&[
        mk_human(1001, "Self", Some(100), 0, true),
        mk_bot(-1, "Bot", Some(101), 1),
    ]);
    let update = |id| {
        msgpack_array(&[
            msgpack_pair(0, msgpack_int(id)),
            msgpack_pair(6, msgpack_uint(0xcc9966)),
            msgpack_pair(7, msgpack_uint(321)),
            msgpack_pair(8, msgpack_bin(b"T-M")),
        ])
    };
    stream.extend(msgpack_stream(&[update(1001), update(-1)]));
    let live = parse_bytes(&stream, Client::Lesta).unwrap();
    let tag = player(&live, "Self").clan.as_ref().unwrap();
    assert_eq!(tag.tag, "T-M");
    assert_eq!(tag.id.as_deref(), Some("321"));
    assert_eq!(tag.color, Some(0xcc9966));
    assert!(player(&live, "Bot").clan.is_none());

    let public = json_bytes(&json!({"playersPublicInfo":{
        "1001": [1001, "Self", 321, "T-M", 0xcc9966, 0, 0, 100],
        "1002": [1002, "Other", 0, "", 0, 0, 1, 101]
    }}));
    let data = lesta_replay(b"", &[&lesta_meta("Self"), &public], 2, None);
    let settled = parse_bytes(&data, Client::Lesta).unwrap();
    assert_eq!(player(&settled, "Self").clan.as_ref(), Some(tag));
    assert!(player(&settled, "Other").clan.is_none());
    let value = serde_json::to_value(&settled).unwrap();
    assert_eq!(value["players"][0]["name"], "Self");
    assert_eq!(value["players"][0]["clan"]["tag"], "T-M");
}

// Minimal onArenaStateReceived packet. Two records share a memoized clan
// pair, and use the distinct vehicle/name key pairs seen in 15.8 and 15.10.
fn arena_packet() -> Vec<u8> {
    let state = b"\x80\x02](](K\x04J\x66\x99\xcc\x00\x86K\x05M\x41\x01\x86K\x06X\x03\0\0\0T-M\x86q\x01K\x0bK\x07\x86K\x0cK\x01\x86K\x19U\x04Self\x86e](h\x01K\x0cK\x08\x86K\x1aU\x04Ally\x86ee.";
    let mut args = vec![0; 9];
    args.extend_from_slice(b"\x04\x80\x02].");
    args.push(0xff);
    args.extend_from_slice(&(state.len() as u32).to_le_bytes()[..3]);
    args.extend_from_slice(state);
    let mut packet = Vec::new();
    packet.extend_from_slice(&(12 + args.len() as u32).to_le_bytes());
    packet.extend_from_slice(&8u32.to_le_bytes());
    packet.extend_from_slice(&[0; 12]);
    packet.extend_from_slice(&(args.len() as u32).to_le_bytes());
    packet.extend(args);
    packet
}

#[test]
fn wows_live_sources_join_by_vehicle_and_name_and_tolerate_partial_writes() {
    let directory = TempDirectory::new("live-clans");
    fs::create_dir_all(&directory.path).unwrap();
    let json = directory.path.join("tempArenaInfo.json");
    let replay = directory.path.join("temp.wowsreplay");
    fs::write(
        &json,
        br#"{"vehicles":[{"name":"Ally","id":8},{"name":"Self","id":7},{"name":"Other","id":9}]}"#,
    )
    .unwrap();
    let initial = parse_file(&json, Client::Wargaming).unwrap();
    assert!(initial.players.iter().all(|p| p.clan.is_none()));
    assert!(matches!(
        parse_file(&replay, Client::Wargaming),
        Err(ReplayError::Io(_))
    ));
    let packet = arena_packet();
    let mut unsupported = packet.clone();
    *unsupported.last_mut().unwrap() = 0xff;
    fs::write(&replay, unsupported).unwrap();
    assert_eq!(parse_file(&json, Client::Wargaming).unwrap(), initial);
    fs::write(&replay, &packet[..packet.len() - 1]).unwrap();
    assert_eq!(parse_file(&replay, Client::Wargaming).unwrap(), initial);
    // Raw packets may start with 0x7b, which also opens JSON objects.
    let mut stream = vec![0; 12 + 123];
    stream[0] = 123;
    stream.extend(packet);
    fs::write(&replay, stream).unwrap();
    let live = parse_file(&json, Client::Wargaming).unwrap();
    assert_eq!(parse_file(&replay, Client::Wargaming).unwrap(), live);
    for name in ["Self", "Ally"] {
        let row = player(&live, name);
        assert_eq!(row.clan.as_ref().unwrap().tag, "T-M");
        assert_eq!(row.account_id, None);
    }
    assert!(player(&live, "Other").clan.is_none());
    fs::write(
        &json,
        br#"{"vehicles":[{"name":"Self","id":8},{"name":"Ally","id":7}]}"#,
    )
    .unwrap();
    let stale = parse_file(&json, Client::Wargaming).unwrap();
    assert!(stale.players.iter().all(|p| p.clan.is_none()));
}

#[test]
fn wows_encrypted_body_enriches_header_and_corruption_keeps_the_roster() {
    use blowfish::cipher::{BlockEncrypt, KeyInit};
    let meta = br#"{"vehicles":[{"name":"Self","id":7}]}"#;
    let mut data = wargaming_binary(meta, None, 3);
    data.extend_from_slice(&[0; 16]); // two empty blocks and two lengths
    let initial = parse_bytes(&data, Client::Wargaming).unwrap();
    let mut body = zlib_compress(&arena_packet());
    body.resize(body.len().next_multiple_of(8), 0);
    let cipher: blowfish::Blowfish = blowfish::Blowfish::new_from_slice(
        b"\x29\xb7\xc9\x09\x38\x3f\x84\x88\xfa\x98\xec\x4e\x13\x19\x79\xfb",
    )
    .unwrap();
    let mut previous = [0; 8];
    for block in body.as_chunks_mut::<8>().0 {
        for (byte, prev) in block.iter_mut().zip(&mut previous) {
            let plain = *byte;
            *byte ^= *prev;
            *prev = plain;
        }
        cipher.encrypt_block(block.into());
    }
    let offset = data.len();
    data.extend(body);
    let parsed = parse_bytes(&data, Client::Wargaming).unwrap();
    assert_eq!(parsed.players.len(), 1);
    let clan = parsed.players[0].clan.as_ref().unwrap();
    assert_eq!(clan.id.as_deref(), Some("321"));
    assert_eq!(clan.color, Some(0xcc9966));
    data[offset] ^= 0xff;
    assert_eq!(parse_bytes(&data, Client::Wargaming).unwrap(), initial);
}

#[test]
fn mk_live_stream_merges_fog_reveals_repeats_and_negative_bots() {
    let first = vec![
        mk_human(1001, "Self", Some(100), 0, true),
        mk_bot(-1, "AllyOne", Some(101), 0),
        mk_bot(-2, "AllyTwo", Some(102), 0),
        mk_bot(-3, "EnemyOne", None, 1),
        mk_bot(-4, "EnemyTwo", None, 1),
    ];
    let update = vec![
        mk_human(1001, "Self", Some(100), 0, true),
        mk_bot(-3, "EnemyOne", Some(103), 1),
        mk_bot(-5, "EnemyThree", Some(105), 1),
    ];
    let mut data = msgpack_stream(&first);
    data.extend_from_slice(&msgpack_stream(&update));

    let roster = parse_bytes(&data, Client::Lesta).expect("live MK roster");

    assert_eq!(roster.player_name, None);
    assert_eq!(roster.players.len(), 6);
    assert!(roster
        .players
        .iter()
        .all(|player| player.relation == Relation::Unknown));
    let names: Vec<&str> = roster
        .players
        .iter()
        .map(|player| player.name.as_str())
        .collect();
    assert_eq!(
        names,
        vec![
            "Self",
            "AllyOne",
            "AllyTwo",
            "EnemyOne",
            "EnemyTwo",
            "EnemyThree"
        ]
    );
    assert_eq!(player(&roster, "EnemyOne").ship_id.as_deref(), Some("103"));
    assert_eq!(player(&roster, "EnemyTwo").ship_id, None);
    assert_eq!(
        player(&roster, "EnemyThree").ship_id.as_deref(),
        Some("105")
    );
    assert_eq!(player(&roster, "AllyOne").account_id.as_deref(), Some("-1"));
    let unique: std::collections::HashSet<_> = roster
        .players
        .iter()
        .filter_map(|player| player.account_id.as_deref())
        .collect();
    assert_eq!(unique.len(), roster.players.len());
}

#[test]
fn mk_live_stream_accepts_binary_extension_text_and_signed_integers() {
    let data = msgpack_stream(&[
        mk_human(1001, "Self", Some(100), 0, true),
        mk_bot_ext(-70_000, "DeepBot", Some(300), 1),
    ]);

    let roster = parse_bytes(&data, Client::Lesta).expect("typed live MK records");

    assert_eq!(roster.players.len(), 2);
    assert_eq!(player(&roster, "Self").ship_id.as_deref(), Some("100"));
    assert_eq!(
        player(&roster, "DeepBot").account_id.as_deref(),
        Some("-70000")
    );
    assert_eq!(player(&roster, "DeepBot").ship_id.as_deref(), Some("300"));
}

#[test]
fn mk_live_stream_finds_late_blocks_and_ignores_partial_tails() {
    let complete = msgpack_stream(&[mk_human(1001, "Self", Some(100), 0, true)]);
    let tail = msgpack_stream(&[mk_bot(-1, "Enemy", Some(200), 1)]);
    let mut data = Vec::new();
    // Many zlib-looking candidates before the real stream must not exhaust the
    // bounded scan.
    for _ in 0..600 {
        data.extend_from_slice(&[0x78, 0x01, 0xff, 0x00]);
    }
    data.extend_from_slice(&complete);
    data.extend_from_slice(&tail[..tail.len().saturating_sub(4)]);

    let roster = parse_bytes(&data, Client::Lesta).expect("late complete stream");

    assert_eq!(roster.players.len(), 1);
    assert_eq!(player(&roster, "Self").relation, Relation::Unknown);
}

#[test]
fn mk_live_stream_grows_asymmetrically_despite_players_per_team() {
    let directory = TempDirectory::new("mk-growth");
    let replay_path = directory.path.join("temp.korablireplay");
    let hints_path = directory.path.join("tempArenaInfo.json");
    let humans = (1001..=1007)
        .map(|account| {
            mk_human(
                account,
                if account == 1005 { "Self" } else { "Human" },
                Some(100 + account as u64),
                0,
                false,
            )
        })
        .collect::<Vec<_>>();
    fs::write(&replay_path, msgpack_stream(&humans)).expect("write seven humans");

    let before_metadata =
        parse_file(&replay_path, Client::Lesta).expect("seven humans without metadata");
    assert_eq!(before_metadata.players.len(), 7);
    assert!(before_metadata
        .players
        .iter()
        .all(|player| player.relation == Relation::Unknown));

    fs::write(
        &hints_path,
        json_bytes(&json!({
            "matchGroup": "pve",
            "playerID": 0,
            "playerName": "Self",
            "playersPerTeam": 7,
            "mapName": "spaces/s02_Naval_Defense"
        })),
    )
    .expect("write metadata");
    let after_metadata = parse_file(&replay_path, Client::Lesta).expect("self is not first");
    assert_eq!(after_metadata.players.len(), 7);
    assert_eq!(
        player(&after_metadata, "Self").relation,
        Relation::SelfPlayer
    );
    assert_eq!(
        after_metadata
            .players
            .iter()
            .filter(|player| player.relation == Relation::Ally)
            .count(),
        6
    );
    assert_eq!(after_metadata.players[4].name, "Self");

    let mut grown = msgpack_stream(&humans);
    let mut more = Vec::new();
    for index in 0..4 {
        more.push(mk_bot(-(index + 1), "AllyBot", Some(400 + index as u64), 0));
    }
    for index in 0..24 {
        more.push(mk_bot(
            -(index + 101),
            "EnemyBot",
            Some(500 + index as u64),
            1,
        ));
    }
    grown.extend_from_slice(&msgpack_stream(&more));
    fs::write(&replay_path, grown).expect("write grown roster");

    let after_growth = parse_file(&replay_path, Client::Lesta).expect("grown roster");
    assert_eq!(after_growth.players.len(), 35);
    let counts = relation_counts(&after_growth);
    assert_eq!(counts, (1, 10, 24, 0));
    assert_eq!(
        after_growth
            .players
            .iter()
            .filter(|player| player
                .account_id
                .as_deref()
                .is_some_and(|id| id.starts_with('-')))
            .count(),
        28
    );
}

#[test]
fn mk_live_sparse_updates_keep_unknown_schema_fields() {
    let first = msgpack_stream(&[
        mk_human(1001, "Self", Some(100), 0, false),
        mk_bot(-1, "Enemy", Some(200), 1),
    ]);
    // A sparse record can arrive before the full bot record. Its ship must not
    // be dropped when the name is merged later.
    let sparse = msgpack_stream(&[
        msgpack_array(&[
            msgpack_pair(0, msgpack_int(-2)),
            msgpack_pair(30, msgpack_uint(201)),
        ]),
        msgpack_array(&[
            msgpack_pair(0, msgpack_int(-1)),
            msgpack_pair(30, msgpack_uint(202)),
        ]),
    ]);
    let full = msgpack_stream(&[
        mk_human(1001, "Self", Some(100), 0, false),
        mk_bot(-2, "SparseEnemy", None, 1),
    ]);
    let mut data = first;
    data.extend_from_slice(&sparse);
    data.extend_from_slice(&full);

    let roster = parse_bytes(&data, Client::Lesta).expect("sparse updates");

    assert_eq!(roster.players.len(), 3);
    assert_eq!(
        player(&roster, "SparseEnemy").ship_id.as_deref(),
        Some("201")
    );
    assert_eq!(player(&roster, "Enemy").ship_id.as_deref(), Some("202"));
}

#[test]
fn mk_metadata_only_json_is_not_a_roster_but_still_supplies_hints() {
    let directory = TempDirectory::new("mk-metadata");
    let replay_path = directory.path.join("temp.korablireplay");
    let hints_path = directory.path.join("tempArenaInfo.json");
    let data = msgpack_stream(&[
        mk_human(1001, "Someone", Some(100), 0, false),
        mk_human(1002, "Self", Some(101), 0, false),
        mk_bot(-1, "Enemy", Some(200), 1),
    ]);
    fs::write(&replay_path, data).expect("write live replay");
    fs::write(
        &hints_path,
        json_bytes(&json!({
            "matchGroup": "battle",
            "playerID": 0,
            "playerName": "Self",
            "playersPerTeam": 9,
            "mapName": "spaces/28_naval_mission"
        })),
    )
    .expect("write metadata-only sibling");

    let roster = parse_file(&replay_path, Client::Lesta).expect("metadata pairs with replay");
    assert_eq!(roster.players.len(), 3);
    assert_eq!(player(&roster, "Self").relation, Relation::SelfPlayer);
    assert_eq!(player(&roster, "Someone").relation, Relation::Ally);
    assert_eq!(player(&roster, "Enemy").relation, Relation::Enemy);

    let error = parse_file(&hints_path, Client::Lesta).expect_err("metadata alone has no roster");
    assert!(matches!(error, ReplayError::Unsupported(_)), "{error}");
}

#[test]
fn mk_empty_final_then_populated_public_info_can_be_retried() {
    let directory = TempDirectory::new("mk-empty-then-full");
    let replay_path = directory.path.join("battle.korablireplay");
    let meta = lesta_meta("Self");
    let empty_block: &[u8] = &[];
    fs::write(
        &replay_path,
        lesta_replay(b"", &[&meta, empty_block], 2, None),
    )
    .expect("write empty settlement");

    let error = parse_file(&replay_path, Client::Lesta).expect_err("empty settlement");
    assert!(matches!(error, ReplayError::Unsupported(_)), "{error}");
    assert!(
        error.to_string().contains("empty playersPublicInfo"),
        "{error}"
    );

    let public = players_public_info(&[
        ("1001", "Self", 0, 3761090384),
        ("1002", "Ally", 0, 3542328112),
        ("-1", "Bot", 1, 4294967295),
    ]);
    fs::write(&replay_path, lesta_replay(b"", &[&meta, &public], 2, None))
        .expect("rewrite populated settlement");
    let roster = parse_file(&replay_path, Client::Lesta).expect("retry succeeds");
    assert_eq!(roster.players.len(), 3);
    assert_eq!(player(&roster, "Self").relation, Relation::SelfPlayer);
    assert_eq!(player(&roster, "Bot").account_id.as_deref(), Some("-1"));
}

#[test]
fn mk_live_stream_with_truncated_tail_returns_available_roster() {
    let humans = (1001..=1006)
        .map(|account| mk_human(account, "Human", Some(100), 0, false))
        .collect::<Vec<_>>();
    let complete = msgpack_stream(&humans);
    let truncated = msgpack_stream(&[mk_bot(-1, "Enemy", Some(200), 1)]);
    let mut data = complete;
    data.extend_from_slice(&truncated[..truncated.len() / 2]);

    let roster = parse_bytes(&data, Client::Lesta).expect("partial tail is normal");
    assert_eq!(roster.players.len(), 6);
    assert_eq!(
        roster
            .players
            .iter()
            .filter(|player| player
                .account_id
                .as_deref()
                .is_some_and(|id| id.starts_with('-')))
            .count(),
        0
    );
}

#[test]
fn wargaming_keeps_negative_vehicle_account_ids() {
    let data = json_bytes(&json!({
        "playerName": "Self",
        "vehicles": [
            {"shipId": 3542328112u64, "relation": 0, "name": "Self", "accountDBID": 1001},
            {"shipId": 3761090384u64, "relation": 2, "name": "Bot", "accountDBID": -7}
        ]
    }));

    let roster = parse_bytes(&data, Client::Wargaming).expect("WoWs arena JSON");
    assert_eq!(player(&roster, "Self").account_id.as_deref(), Some("1001"));
    assert_eq!(player(&roster, "Bot").account_id.as_deref(), Some("-7"));
}

fn player<'a>(roster: &'a Roster, name: &str) -> &'a Player {
    roster
        .players
        .iter()
        .find(|player| player.name == name)
        .unwrap_or_else(|| panic!("missing player {name}"))
}

fn relation_counts(roster: &Roster) -> (usize, usize, usize, usize) {
    let mut counts = (0, 0, 0, 0);
    for player in &roster.players {
        match player.relation {
            Relation::SelfPlayer => counts.0 += 1,
            Relation::Ally => counts.1 += 1,
            Relation::Enemy => counts.2 += 1,
            Relation::Unknown => counts.3 += 1,
        }
    }
    counts
}

fn json_bytes(value: &Value) -> Vec<u8> {
    serde_json::to_vec(value).expect("serialize fixture")
}

fn wargaming_binary(meta: &[u8], tail: Option<&[u8]>, block_count: u32) -> Vec<u8> {
    let mut data = MAGIC.to_vec();
    data.extend_from_slice(&block_count.to_le_bytes());
    data.extend_from_slice(&(meta.len() as u32).to_le_bytes());
    data.extend_from_slice(meta);
    if let Some(tail) = tail {
        data.extend_from_slice(&100u32.to_le_bytes());
        data.extend_from_slice(tail);
    }
    data
}

fn lesta_replay(prefix: &[u8], blocks: &[&[u8]], block_count: u32, tail: Option<&[u8]>) -> Vec<u8> {
    let mut data = prefix.to_vec();
    data.extend_from_slice(&MAGIC);
    data.extend_from_slice(&block_count.to_le_bytes());
    for block in blocks {
        data.extend_from_slice(&(block.len() as u32).to_le_bytes());
        data.extend_from_slice(block);
    }
    if let Some(tail) = tail {
        data.extend_from_slice(&100u32.to_le_bytes());
        data.extend_from_slice(tail);
    }
    data
}

fn lesta_meta(player_name: &str) -> Vec<u8> {
    json_bytes(&json!({
        "matchGroup": "battle",
        "dateTime": "14.12.2026 08:30:00",
        "playerName": player_name,
        "mapName": "spaces/27_ice_islands"
    }))
}

fn players_public_info(entries: &[(&str, &str, i64, u64)]) -> Vec<u8> {
    let mut public = Map::new();
    for (account, name, team, ship) in entries {
        let account_number: i64 = account.parse().expect("numeric test account");
        public.insert(
            (*account).to_owned(),
            json!([account_number, *name, 0, 0, 0, 0, *team, *ship]),
        );
    }
    json_bytes(&json!({"playersPublicInfo": public}))
}

fn msgpack_roster() -> Vec<u8> {
    msgpack_array(&[
        msgpack_player(1001, "Self", 3761090384, 0),
        msgpack_player(1002, "Альфа", 3542328112, 0),
        msgpack_player(1003, "Enemy", 4294967295, 1),
        msgpack_player(1004, "Enemy2", 3760000000, 1),
    ])
}

fn msgpack_player(account: u64, name: &str, ship: u64, team: u64) -> Vec<u8> {
    let observed = msgpack_map(&[(msgpack_str("observedTeamId"), msgpack_uint(team))]);
    msgpack_array(&[
        msgpack_array(&[msgpack_uint(0), msgpack_uint(account)]),
        msgpack_array(&[msgpack_uint(29), msgpack_str(name)]),
        msgpack_array(&[msgpack_uint(38), msgpack_uint(ship)]),
        msgpack_array(&[msgpack_uint(30), observed]),
    ])
}

fn msgpack_array(items: &[Vec<u8>]) -> Vec<u8> {
    let mut data = msgpack_collection_header(0x90, 0xdc, 0xdd, items.len());
    for item in items {
        data.extend_from_slice(item);
    }
    data
}

fn msgpack_map(entries: &[(Vec<u8>, Vec<u8>)]) -> Vec<u8> {
    let mut data = msgpack_collection_header(0x80, 0xde, 0xdf, entries.len());
    for (key, value) in entries {
        data.extend_from_slice(key);
        data.extend_from_slice(value);
    }
    data
}

fn msgpack_collection_header(fix: u8, marker16: u8, marker32: u8, count: usize) -> Vec<u8> {
    let mut data = Vec::new();
    if count <= 15 {
        data.push(fix | count as u8);
    } else if count <= u16::MAX as usize {
        data.push(marker16);
        data.extend_from_slice(&(count as u16).to_be_bytes());
    } else {
        data.push(marker32);
        data.extend_from_slice(&(count as u32).to_be_bytes());
    }
    data
}

fn msgpack_str(text: &str) -> Vec<u8> {
    let bytes = text.as_bytes();
    let mut data = Vec::new();
    if bytes.len() <= 31 {
        data.push(0xa0 | bytes.len() as u8);
    } else if bytes.len() <= u8::MAX as usize {
        data.push(0xd9);
        data.push(bytes.len() as u8);
    } else {
        data.push(0xda);
        data.extend_from_slice(&(bytes.len() as u16).to_be_bytes());
    }
    data.extend_from_slice(bytes);
    data
}

fn msgpack_uint(value: u64) -> Vec<u8> {
    if value <= 0x7f {
        vec![value as u8]
    } else if value <= u64::from(u8::MAX) {
        let mut data = vec![0xcc];
        data.push(value as u8);
        data
    } else if value <= u64::from(u16::MAX) {
        let mut data = vec![0xcd];
        data.extend_from_slice(&(value as u16).to_be_bytes());
        data
    } else if value <= u64::from(u32::MAX) {
        let mut data = vec![0xce];
        data.extend_from_slice(&(value as u32).to_be_bytes());
        data
    } else {
        let mut data = vec![0xcf];
        data.extend_from_slice(&value.to_be_bytes());
        data
    }
}

fn msgpack_int(value: i64) -> Vec<u8> {
    if value >= 0 {
        return msgpack_uint(value as u64);
    }
    if value >= -32 {
        return vec![value as i8 as u8];
    }
    if value >= i64::from(i8::MIN) {
        return vec![0xd0, value as i8 as u8];
    }
    if value >= i64::from(i16::MIN) {
        let mut data = vec![0xd1];
        data.extend_from_slice(&(value as i16).to_be_bytes());
        return data;
    }
    if value >= i64::from(i32::MIN) {
        let mut data = vec![0xd2];
        data.extend_from_slice(&(value as i32).to_be_bytes());
        return data;
    }
    let mut data = vec![0xd3];
    data.extend_from_slice(&value.to_be_bytes());
    data
}

fn msgpack_nil() -> Vec<u8> {
    vec![0xc0]
}

fn msgpack_bin(bytes: &[u8]) -> Vec<u8> {
    let mut data = Vec::new();
    if bytes.len() <= u8::MAX as usize {
        data.push(0xc4);
        data.push(bytes.len() as u8);
    } else {
        data.push(0xc5);
        data.extend_from_slice(&(bytes.len() as u16).to_be_bytes());
    }
    data.extend_from_slice(bytes);
    data
}

fn msgpack_ext(type_tag: u8, bytes: &[u8]) -> Vec<u8> {
    let mut data = Vec::new();
    if bytes.len() <= u8::MAX as usize {
        data.push(0xc7);
        data.push(bytes.len() as u8);
    } else {
        data.push(0xc8);
        data.extend_from_slice(&(bytes.len() as u16).to_be_bytes());
    }
    data.push(type_tag);
    data.extend_from_slice(bytes);
    data
}

fn msgpack_pair(key: u64, value: Vec<u8>) -> Vec<u8> {
    msgpack_array(&[msgpack_uint(key), value])
}

fn mk_human(account: i64, name: &str, ship: Option<u64>, team: i64, binary_name: bool) -> Vec<u8> {
    let name = if binary_name {
        msgpack_bin(name.as_bytes())
    } else {
        msgpack_str(name)
    };
    let mut pairs = vec![
        msgpack_pair(0, msgpack_int(account)),
        msgpack_pair(31, name),
        msgpack_pair(42, msgpack_int(team)),
        msgpack_pair(
            32,
            msgpack_map(&[(msgpack_str("observedTeamId"), msgpack_int(team))]),
        ),
    ];
    if let Some(ship) = ship {
        pairs.push(msgpack_pair(40, msgpack_uint(ship)));
    }
    for key in [
        1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 26, 27,
        28, 29, 30, 33, 34, 35, 36, 37, 38, 39, 41, 43,
    ] {
        pairs.push(msgpack_pair(key, msgpack_nil()));
    }
    msgpack_array(&pairs)
}

fn mk_bot(account: i64, name: &str, ship: Option<u64>, team: i64) -> Vec<u8> {
    let mut pairs = vec![
        msgpack_pair(0, msgpack_int(account)),
        msgpack_pair(25, msgpack_str(name)),
        msgpack_pair(30, ship.map_or_else(msgpack_nil, msgpack_uint)),
        msgpack_pair(32, msgpack_int(team)),
    ];
    for key in [
        1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 21, 22, 23, 24, 26, 27,
        28, 29, 31, 33,
    ] {
        pairs.push(msgpack_pair(key, msgpack_nil()));
    }
    msgpack_array(&pairs)
}

fn mk_bot_ext(account: i64, name: &str, ship: Option<u64>, team: i64) -> Vec<u8> {
    let mut pairs = vec![
        msgpack_pair(0, msgpack_int(account)),
        msgpack_pair(25, msgpack_ext(0x41, name.as_bytes())),
        msgpack_pair(30, ship.map_or_else(msgpack_nil, msgpack_uint)),
        msgpack_pair(32, msgpack_int(team)),
    ];
    for key in [1, 2, 3, 4, 5, 6, 7] {
        pairs.push(msgpack_pair(key, msgpack_nil()));
    }
    msgpack_array(&pairs)
}

fn msgpack_stream(records: &[Vec<u8>]) -> Vec<u8> {
    zlib_compress(&msgpack_array(records))
}

fn zlib_compress(data: &[u8]) -> Vec<u8> {
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(data).expect("compress fixture");
    encoder.finish().expect("finish fixture compression")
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
            "tomato-replay-{label}-{}-{timestamp}-{sequence}",
            std::process::id()
        ));
        fs::create_dir_all(&path).expect("create temp directory");
        Self { path }
    }
}

impl Drop for TempDirectory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}
