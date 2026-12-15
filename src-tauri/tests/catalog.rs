use std::fs;
use std::io::{Cursor, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use tomato_radar_lib::catalog::{self, CatalogError, CatalogSource, Downloader};
use tomato_radar_lib::progress::{ProgressKind, ProgressSink, ProgressState, TransferProgress};
use tomato_radar_lib::ships;
use tomato_replay::Client;
use zip::write::SimpleFileOptions;
use zip::ZipWriter;

const WG_MANIFEST: &str = "https://ok-meta.vulpestela.dev/openkorabli/tomatoradar/ships/wg.json";
const LESTA_MANIFEST: &str =
    "https://ok-meta.vulpestela.dev/openkorabli/tomatoradar/ships/lesta.json";

#[tokio::test]
async fn refresh_installs_both_clients_into_isolated_caches() {
    let directory = TempDirectory::new("both-clients");

    let wg_catalog = catalog_json(
        "15.11",
        "20261214",
        json!({
            "3540956368": {"translations": {"zh-cn": "天津", "zh-tw": "天津", "en-us": "Tianjin", "ja-jp": "天津", "de-de": "Tianjin", "ru-ru": "Тяньцзинь"}, "tier": 9, "type": "Cruiser"},
            "4179605488": {"translations": {"zh-cn": "中途岛", "en-us": "Midway"}, "tier": 10, "type": "AirCarrier"}
        }),
    );
    let wg = fixture(
        Client::Wargaming,
        "15.11",
        "20261214",
        &wg_catalog,
        "ships_wg.json",
    );

    let lesta_catalog = catalog_json(
        "26.12",
        "20261214",
        json!({
            "3720263664": {"translations": {"zh-cn": "圣地亚哥", "zh-tw": "聖地牙哥", "en-us": "San Diego", "ja-jp": "サンディエゴ", "de-de": "San Diego", "ru-ru": "Сан-Диего"}, "tier": 8, "type": "Cruiser"},
            "4255397136": {"translations": {"zh-cn": "大发", "en-us": "Dafa"}, "tier": 2, "type": "Auxiliary"}
        }),
    );
    let lesta = fixture(
        Client::Lesta,
        "26.12",
        "20261214",
        &lesta_catalog,
        "ships_lesta.json",
    );

    let source = Downloader::fixtures([
        (WG_MANIFEST.to_owned(), wg.manifest),
        (wg.archive_url, wg.archive),
        (LESTA_MANIFEST.to_owned(), lesta.manifest),
        (lesta.archive_url, lesta.archive),
    ]);

    let info = catalog::refresh_with(directory.path(), Client::Wargaming, &source)
        .await
        .expect("Wargaming catalog installs");
    assert_eq!(info.client, Client::Wargaming);
    assert_eq!(info.version, "15.11");
    assert_eq!(info.date, "20261214");
    assert_eq!(info.count, 2);
    assert_eq!(info.source, CatalogSource::Cache);

    let lesta_before = catalog::info(directory.path(), Client::Lesta);
    assert_eq!(lesta_before.source, CatalogSource::Bundled);
    assert_eq!(lesta_before.date, ships::BUNDLED_DATE);
    assert_eq!(lesta_before.count, ships::catalog(Client::Lesta).len());

    let info = catalog::refresh_with(directory.path(), Client::Lesta, &source)
        .await
        .expect("Lesta catalog installs");
    assert_eq!(info.client, Client::Lesta);
    assert_eq!(info.version, "26.12");
    assert_eq!(info.count, 2);
    assert_eq!(info.source, CatalogSource::Cache);

    // A fresh lookup behaves like a process restart: caches come from disk.
    let wg = catalog::info(directory.path(), Client::Wargaming);
    assert_eq!(wg.source, CatalogSource::Cache);
    assert_eq!(wg.count, 2);
    let lesta = catalog::info(directory.path(), Client::Lesta);
    assert_eq!(lesta.source, CatalogSource::Cache);
    assert_eq!(lesta.count, 2);

    let wg_ships = catalog::effective_ships(directory.path(), Client::Wargaming);
    assert_eq!(wg_ships["3540956368"].name, "天津");
    assert_eq!(wg_ships["3540956368"].names["zh-TW"], "天津");
    assert_eq!(wg_ships["3540956368"].names["en"], "Tianjin");
    assert_eq!(wg_ships["3540956368"].names["ja"], "天津");
    assert_eq!(wg_ships["3540956368"].names["de"], "Tianjin");
    assert_eq!(wg_ships["3540956368"].names["ru"], "Тяньцзинь");
    assert_eq!(wg_ships["4179605488"].class, "航空母舰");
    let lesta_ships = catalog::effective_ships(directory.path(), Client::Lesta);
    assert_eq!(lesta_ships["4255397136"].class, "辅助舰");
    assert_eq!(lesta_ships["3720263664"].names["zh-TW"], "聖地牙哥");
    assert_eq!(lesta_ships["3720263664"].names["en"], "San Diego");
    assert_eq!(lesta_ships["3720263664"].names["ja"], "サンディエゴ");
    assert_eq!(lesta_ships["3720263664"].names["de"], "San Diego");
    assert_eq!(lesta_ships["3720263664"].names["ru"], "Сан-Диего");

    // The publisher can omit all four redundant translations. Cache
    // readback should retain just the two source names for the UI.
    for (ship, chinese, english) in [
        (&wg_ships["4179605488"], "中途岛", "Midway"),
        (&lesta_ships["4255397136"], "大发", "Dafa"),
    ] {
        assert_eq!(ship.names.len(), 2);
        assert_eq!(ship.names["zh-CN"], chinese);
        assert_eq!(ship.names["en"], english);
    }

    assert!(catalog::cache_file(directory.path(), Client::Wargaming).exists());
    assert!(catalog::cache_file(directory.path(), Client::Lesta).exists());
}

#[tokio::test]
async fn refresh_is_up_to_date_without_downloading_and_never_downgrades() {
    let directory = TempDirectory::new("up-to-date");
    let catalog = catalog_json(
        "15.11",
        "20261214",
        json!({"1": {"translations": {"zh-cn": "测试舰"}, "tier": 10, "type": "Battleship"}}),
    );
    let installed = fixture(
        Client::Wargaming,
        "15.11",
        "20261214",
        &catalog,
        "ships_wg.json",
    );
    let installed_manifest = installed.manifest.clone();
    let mut entries = vec![
        (WG_MANIFEST.to_owned(), installed.manifest),
        (installed.archive_url, installed.archive),
    ];
    let source = Downloader::fixtures(entries.clone());
    catalog::refresh_with(directory.path(), Client::Wargaming, &source)
        .await
        .expect("initial install");

    // An older date and an older version on the same date must not downgrade.
    for (version, date) in [("99.0", "20261213"), ("15.10", "20261214")] {
        let next = fixture(Client::Wargaming, version, date, &catalog, "ships_wg.json");
        entries.clear();
        entries.push((WG_MANIFEST.to_owned(), next.manifest));
        let source = Downloader::fixtures(entries.clone());
        let info = catalog::refresh_with(directory.path(), Client::Wargaming, &source)
            .await
            .expect("up-to-date refresh succeeds");
        assert_eq!(info.version, "15.11");
        assert_eq!(info.date, "20261214");
        assert_eq!(info.source, CatalogSource::Cache);
    }

    // The exact same release and digest must not download the archive again.
    entries.clear();
    entries.push((WG_MANIFEST.to_owned(), installed_manifest.clone()));
    let source = Downloader::fixtures(entries.clone());
    let info = catalog::refresh_with(directory.path(), Client::Wargaming, &source)
        .await
        .expect("same digest is up to date");
    assert_eq!(info.version, "15.11");
    assert!(info.digest.is_some());

    // A republished archive with the same version and date but a new digest is
    // installed once, then reported up to date by its manifest alone.
    let republished = fixture(
        Client::Wargaming,
        "15.11",
        "20261214",
        &catalog,
        "ships_wg.json",
    );
    let republished_manifest = republished.manifest.clone();
    entries.clear();
    entries.push((WG_MANIFEST.to_owned(), republished.manifest));
    entries.push((republished.archive_url, republished.archive));
    let source = Downloader::fixtures(entries.clone());
    let info = catalog::refresh_with(directory.path(), Client::Wargaming, &source)
        .await
        .expect("republished equal release is installed once");
    assert_eq!(info.version, "15.11");
    assert_ne!(info.digest, Some(sha256_hex(&installed_manifest)));

    entries.clear();
    entries.push((WG_MANIFEST.to_owned(), republished_manifest));
    let source = Downloader::fixtures(entries);
    let info = catalog::refresh_with(directory.path(), Client::Wargaming, &source)
        .await
        .expect("same republished digest is up to date");
    assert_eq!(info.version, "15.11");
}

#[tokio::test]
async fn failed_digest_preserves_the_last_good_cache() {
    let directory = TempDirectory::new("digest");
    let good = catalog_json(
        "15.11",
        "20261214",
        json!({"1": {"translations": {"zh-cn": "旧目录"}, "tier": 8, "type": "Cruiser"}}),
    );
    let installed = fixture(
        Client::Wargaming,
        "15.11",
        "20261214",
        &good,
        "ships_wg.json",
    );
    let source = Downloader::fixtures([
        (WG_MANIFEST.to_owned(), installed.manifest),
        (installed.archive_url, installed.archive),
    ]);
    catalog::refresh_with(directory.path(), Client::Wargaming, &source)
        .await
        .expect("initial install");

    let bad = catalog_json(
        "15.12",
        "20261215",
        json!({"2": {"translations": {"zh-cn": "新目录"}, "tier": 9, "type": "Cruiser"}}),
    );
    let next = fixture(
        Client::Wargaming,
        "15.12",
        "20261215",
        &bad,
        "ships_wg.json",
    );
    let mut tampered = next.archive;
    tampered.push(0);
    let source = Downloader::fixtures([
        (WG_MANIFEST.to_owned(), next.manifest),
        (next.archive_url, tampered),
    ]);
    let error = catalog::refresh_with(directory.path(), Client::Wargaming, &source)
        .await
        .expect_err("wrong digest is rejected");
    assert!(matches!(error, CatalogError::Digest), "{error}");

    let info = catalog::info(directory.path(), Client::Wargaming);
    assert_eq!(info.version, "15.11");
    assert_eq!(info.count, 1);
    assert_eq!(info.source, CatalogSource::Cache);
    let ships = catalog::effective_ships(directory.path(), Client::Wargaming);
    assert_eq!(ships["1"].name, "旧目录");
    assert!(!ships.contains_key("2"));
}

#[tokio::test]
async fn mismatched_member_untrusted_url_and_invalid_archive_are_rejected() {
    let directory = TempDirectory::new("rejections");
    let catalog = catalog_json(
        "15.11",
        "20261214",
        json!({"1": {"translations": {"zh-cn": "测试舰"}, "tier": 10, "type": "Cruiser"}}),
    );

    let mismatched = fixture_with_archive(
        Client::Wargaming,
        "15.11",
        "20261214",
        wg_archive(&catalog, "ships_lesta.json"),
    );
    let source = Downloader::fixtures([
        (WG_MANIFEST.to_owned(), mismatched.manifest),
        (mismatched.archive_url, mismatched.archive),
    ]);
    let error = catalog::refresh_with(directory.path(), Client::Wargaming, &source)
        .await
        .expect_err("other client member is rejected");
    assert!(matches!(error, CatalogError::ClientMismatch), "{error}");

    for url in [
        "http://dl.vulpestela.dev/openkorabli/tomatoradar/ships/wg/15.11-000000000000.zip",
        "https://evil.example/openkorabli/tomatoradar/ships/wg/15.11-000000000000.zip",
        "https://dl.vulpestela.dev/other/wg/15.11-000000000000.zip",
        "https://dl.vulpestela.dev/openkorabli/tomatoradar/ships/wg/15.11-000000000000.exe",
    ] {
        let manifest = manifest_bytes("15.11", "20261214", url, &"00".repeat(32));
        let source = Downloader::fixtures([(WG_MANIFEST.to_owned(), manifest)]);
        let error = catalog::refresh_with(directory.path(), Client::Wargaming, &source)
            .await
            .expect_err("untrusted URL is rejected");
        assert!(matches!(error, CatalogError::UntrustedUrl), "{error}");
    }

    let invalid = fixture_with_archive(
        Client::Wargaming,
        "15.11",
        "20261214",
        b"not a zip".to_vec(),
    );
    let source = Downloader::fixtures([
        (WG_MANIFEST.to_owned(), invalid.manifest),
        (invalid.archive_url, invalid.archive),
    ]);
    let error = catalog::refresh_with(directory.path(), Client::Wargaming, &source)
        .await
        .expect_err("invalid archive is rejected");
    assert!(matches!(error, CatalogError::Archive(_)), "{error}");

    let missing = fixture_with_archive(
        Client::Wargaming,
        "15.11",
        "20261214",
        wg_archive(&catalog, "other.json"),
    );
    let source = Downloader::fixtures([
        (WG_MANIFEST.to_owned(), missing.manifest),
        (missing.archive_url, missing.archive),
    ]);
    let error = catalog::refresh_with(directory.path(), Client::Wargaming, &source)
        .await
        .expect_err("missing member is rejected");
    assert!(
        matches!(error, CatalogError::MissingMember("ships_wg.json")),
        "{error}"
    );

    let source = Downloader::fixtures([(WG_MANIFEST.to_owned(), b"{}".to_vec())]);
    let error = catalog::refresh_with(directory.path(), Client::Wargaming, &source)
        .await
        .expect_err("manifest without fields is rejected");
    assert!(matches!(error, CatalogError::Manifest(_)), "{error}");

    for (version, date) in [
        ("15.11", "20261314"),
        ("15.11", "20260230"),
        ("15.x", "20261214"),
    ] {
        let manifest = manifest_bytes(
            version,
            date,
            "https://dl.vulpestela.dev/openkorabli/tomatoradar/ships/wg/15.11-000000000000.zip",
            &"00".repeat(32),
        );
        let source = Downloader::fixtures([(WG_MANIFEST.to_owned(), manifest)]);
        let error = catalog::refresh_with(directory.path(), Client::Wargaming, &source)
            .await
            .expect_err("invalid manifest metadata is rejected");
        assert!(matches!(error, CatalogError::Manifest(_)), "{error}");
    }

    let manifest = manifest_bytes(
        "15.11",
        "20261214",
        "https://dl.vulpestela.dev/openkorabli/tomatoradar/ships/wg/15.11-000000000000.zip",
        "not-a-digest",
    );
    let source = Downloader::fixtures([(WG_MANIFEST.to_owned(), manifest)]);
    let error = catalog::refresh_with(directory.path(), Client::Wargaming, &source)
        .await
        .expect_err("invalid manifest digest is rejected");
    assert!(matches!(error, CatalogError::Manifest(_)), "{error}");

    let newer = manifest_bytes(
        "15.12",
        "20261215",
        "https://dl.vulpestela.dev/openkorabli/tomatoradar/ships/wg/15.12-000000000000.zip",
        &"00".repeat(32),
    );
    let source = Downloader::fixtures([(WG_MANIFEST.to_owned(), newer)]);
    let error = catalog::refresh_with(directory.path(), Client::Wargaming, &source)
        .await
        .expect_err("missing archive is a network error");
    assert!(matches!(error, CatalogError::Network(_)), "{error}");

    let info = catalog::info(directory.path(), Client::Wargaming);
    assert_eq!(info.source, CatalogSource::Bundled);
}

#[tokio::test]
async fn invalid_catalog_fields_are_rejected_without_touching_the_cache() {
    let directory = TempDirectory::new("invalid-catalog");
    let cases = [
        json!({}),
        json!({"1": {"name": "PZSC719", "name_en-us": "obsolete"}}),
        json!({"1": {"translations": []}}),
        json!({"1": {"translations": {"en-us": 123}}}),
        json!({"abc": {"translations": {"zh-cn": "坏 ID"}, "tier": 10, "type": "Cruiser"}}),
        json!({"1": {"translations": {"zh-cn": "坏等级"}, "tier": 12, "type": "Cruiser"}}),
        json!({"1": {"translations": {"zh-cn": "坏等级"}, "tier": "10", "type": "Cruiser"}}),
        json!({"1": {"translations": {"zh-cn": "坏对象"}, "tier": 10, "type": 3}}),
    ];
    for ships in cases {
        let catalog = catalog_json("15.11", "20261214", ships);
        let current = fixture(
            Client::Wargaming,
            "15.11",
            "20261214",
            &catalog,
            "ships_wg.json",
        );
        let source = Downloader::fixtures([
            (WG_MANIFEST.to_owned(), current.manifest),
            (current.archive_url, current.archive),
        ]);
        let error = catalog::refresh_with(directory.path(), Client::Wargaming, &source)
            .await
            .expect_err("invalid catalog is rejected");
        assert!(matches!(error, CatalogError::InvalidCatalog(_)), "{error}");
    }

    let mismatched_catalog = catalog_json(
        "15.11",
        "20260101",
        json!({"1": {"translations": {"zh-cn": "日期不符"}, "tier": 10, "type": "Cruiser"}}),
    );
    let mismatched = fixture(
        Client::Wargaming,
        "15.11",
        "20261214",
        &mismatched_catalog,
        "ships_wg.json",
    );
    let source = Downloader::fixtures([
        (WG_MANIFEST.to_owned(), mismatched.manifest),
        (mismatched.archive_url, mismatched.archive),
    ]);
    let error = catalog::refresh_with(directory.path(), Client::Wargaming, &source)
        .await
        .expect_err("internal date must match the manifest");
    assert!(matches!(error, CatalogError::InvalidCatalog(_)), "{error}");

    let missing_date = serde_json::to_vec(&json!({
        "version": "15.11",
        "ships": {"1": {"translations": {"zh-cn": "缺日期"}, "tier": 10, "type": "Cruiser"}}
    }))
    .expect("serialize catalog without date");
    let missing_version = serde_json::to_vec(&json!({
        "date": "20261214",
        "ships": {"1": {"translations": {"zh-cn": "缺版本"}, "tier": 10, "type": "Cruiser"}}
    }))
    .expect("serialize catalog without version");
    let bad_date = catalog_json(
        "15.11",
        "20261314",
        json!({"1": {"translations": {"zh-cn": "坏日期"}, "tier": 10, "type": "Cruiser"}}),
    );
    let bad_version = catalog_json(
        "15.x",
        "20261214",
        json!({"1": {"translations": {"zh-cn": "坏版本"}, "tier": 10, "type": "Cruiser"}}),
    );
    for catalog in [missing_date, missing_version, bad_date, bad_version] {
        let current = fixture(
            Client::Wargaming,
            "15.11",
            "20261214",
            &catalog,
            "ships_wg.json",
        );
        let source = Downloader::fixtures([
            (WG_MANIFEST.to_owned(), current.manifest),
            (current.archive_url, current.archive),
        ]);
        let error = catalog::refresh_with(directory.path(), Client::Wargaming, &source)
            .await
            .expect_err("invalid internal metadata is rejected");
        assert!(matches!(error, CatalogError::InvalidCatalog(_)), "{error}");
    }

    let info = catalog::info(directory.path(), Client::Wargaming);
    assert_eq!(info.source, CatalogSource::Bundled);
    assert_eq!(info.date, ships::BUNDLED_DATE);
}

#[tokio::test]
async fn corrupted_cache_falls_back_to_backup_then_bundled() {
    let directory = TempDirectory::new("cache-rollback");
    let catalog = catalog_json(
        "15.11",
        "20261214",
        json!({"1": {"translations": {"zh-cn": "缓存舰"}, "tier": 10, "type": "Cruiser"}}),
    );
    let installed = fixture(
        Client::Wargaming,
        "15.11",
        "20261214",
        &catalog,
        "ships_wg.json",
    );
    let source = Downloader::fixtures([
        (WG_MANIFEST.to_owned(), installed.manifest),
        (installed.archive_url, installed.archive),
    ]);
    catalog::refresh_with(directory.path(), Client::Wargaming, &source)
        .await
        .expect("initial install");

    let cache = catalog::cache_file(directory.path(), Client::Wargaming);
    let backup = catalog::backup_file(directory.path(), Client::Wargaming);
    fs::rename(&cache, &backup).expect("simulate interrupted replacement");
    let info = catalog::info(directory.path(), Client::Wargaming);
    assert_eq!(info.source, CatalogSource::Cache);
    assert_eq!(info.count, 1);

    fs::write(&cache, b"not a cache").expect("corrupt active cache");
    let info = catalog::info(directory.path(), Client::Wargaming);
    assert_eq!(info.source, CatalogSource::Cache, "backup is used");

    fs::write(&backup, b"not a cache either").expect("corrupt backup cache");
    let info = catalog::info(directory.path(), Client::Wargaming);
    assert_eq!(info.source, CatalogSource::Bundled);

    let stale = json!({
        "version": "99.0",
        "date": "20250101",
        "ships": {"1": {"name": "旧缓存", "class": "巡洋舰", "tier": 10}}
    });
    fs::write(&cache, serde_json::to_vec(&stale).expect("serialize stale")).expect("write stale");
    let info = catalog::info(directory.path(), Client::Wargaming);
    assert_eq!(info.source, CatalogSource::Bundled);
    assert_eq!(info.date, ships::BUNDLED_DATE);
}

#[tokio::test]
async fn cache_localizes_names_and_class_labels() {
    let directory = TempDirectory::new("localization");
    let catalog = catalog_json(
        "15.11",
        "20261214",
        json!({
            "1": {"translations": {"zh-cn": "天津", "zh-tw": "天津", "en-us": "Tianjin", "ja-jp": "天津", "de-de": "Tianjin", "ru-ru": "Тяньцзинь"}, "name": "PZSC719", "tier": 9, "type": "Cruiser"},
            "2": {"name_en-us": "obsolete", "translations": {"en-us": "  Bogue ", "zh-tw": " ", "de-de": "Bogue (alt)"}, "name": "BOGUE", "tier": 5, "type": "AirCarrier"},
            "3": {"translations": {}, "name": "Internal Only", "tier": 4, "type": "Destroyer"},
            "4": {"translations": {}, "tier": 2, "type": "Auxiliary"},
            "5": {"translations": {"zh-cn": "  ", "en-us": ""}, "name": "Fallback", "tier": 10, "type": "Submarine"},
            "6": {"translations": {"zh-cn": "未知舰种"}, "tier": 1, "type": "Weird"},
            "7": {"translations": {"zh-cn": "零等级", "es-mx": "Cero"}, "type": "Battleship"}
        }),
    );
    let installed = fixture(
        Client::Wargaming,
        "15.11",
        "20261214",
        &catalog,
        "ships_wg.json",
    );
    let source = Downloader::fixtures([
        (WG_MANIFEST.to_owned(), installed.manifest),
        (installed.archive_url, installed.archive),
    ]);
    let info = catalog::refresh_with(directory.path(), Client::Wargaming, &source)
        .await
        .expect("localized catalog installs");
    assert_eq!(info.count, 7);

    let ships = catalog::effective_ships(directory.path(), Client::Wargaming);
    assert_eq!(ships["1"].name, "天津");
    assert_eq!(ships["1"].class, "巡洋舰");
    assert_eq!(ships["1"].names["zh-CN"], "天津");
    assert_eq!(ships["1"].names["zh-TW"], "天津");
    assert_eq!(ships["1"].names["en"], "Tianjin");
    assert_eq!(ships["1"].names["ja"], "天津");
    assert_eq!(ships["1"].names["de"], "Tianjin");
    assert_eq!(ships["1"].names["ru"], "Тяньцзинь");
    assert_eq!(
        ships["1"].index.as_deref(),
        Some("PZSC719"),
        "the downloaded catalogue's raw name is carried as the game ship index"
    );
    assert_eq!(ships["2"].name, "Bogue");
    assert_eq!(ships["2"].names["en"], "Bogue");
    assert_eq!(ships["2"].class, "航空母舰");
    assert!(
        !ships["2"].names.contains_key("zh-TW"),
        "blank names are ignored"
    );
    assert_eq!(ships["2"].names["de"], "Bogue (alt)");
    assert_eq!(ships["2"].index.as_deref(), Some("BOGUE"));
    assert_eq!(ships["3"].name, "Internal Only");
    assert_eq!(ships["3"].class, "驱逐舰");
    assert_eq!(
        ships["3"].index, None,
        "a value that is not a valid game index is ignored"
    );
    assert!(
        ships["3"].names.is_empty(),
        "empty translation objects leave the names map empty"
    );
    assert_eq!(ships["4"].name, "4");
    assert_eq!(ships["4"].class, "辅助舰");
    assert_eq!(ships["4"].index, None);
    assert_eq!(ships["5"].name, "Fallback");
    assert_eq!(ships["5"].class, "潜艇");
    assert!(ships["5"].names.is_empty());
    assert_eq!(ships["6"].class, "Weird");
    assert_eq!(ships["7"].tier, 0);
    assert_eq!(ships["7"].names["es"], "Cero", "es-mx is accepted");
    assert!(
        !ships["7"].names.contains_key("ru"),
        "missing Russian names are not invented"
    );
    assert!(!ships["7"].names.contains_key("en"));
}

#[test]
fn bundled_lookup_reports_release_date_and_entries() {
    let directory = TempDirectory::new("bundled");
    for client in [Client::Wargaming, Client::Lesta] {
        let info = catalog::info(directory.path(), client);
        let bundled = ships::bundled(client);
        assert_eq!(info.source, CatalogSource::Bundled);
        assert_eq!(info.date, ships::BUNDLED_DATE);
        assert_eq!(info.version, bundled.version);
        assert_eq!(info.count, bundled.ships.len());
        assert_eq!(
            catalog::effective_ships(directory.path(), client).len(),
            bundled.ships.len()
        );
        let effective = catalog::effective_ships(directory.path(), client);
        let (id, index) = match client {
            Client::Wargaming => ("3540956368", "PZSC719"),
            Client::Lesta => ("4292851696", "PASA002"),
        };
        assert_eq!(
            effective[id].index.as_deref(),
            Some(index),
            "bundled ships receive their index from the generated map"
        );
    }
}

#[tokio::test]
async fn legacy_cache_without_digest_upgrades_once_and_failure_keeps_it() {
    let directory = TempDirectory::new("legacy-digest");
    let cache = catalog::cache_file(directory.path(), Client::Wargaming);
    fs::create_dir_all(cache.parent().expect("cache directory")).expect("create cache directory");
    let legacy = json!({
        "version": "15.11",
        "date": "20261214",
        // The old schema had no digest and no localized names map.
        "ships": {"1": {"name": "旧名称", "class": "巡洋舰", "tier": 10}}
    });
    fs::write(
        &cache,
        serde_json::to_vec(&legacy).expect("serialize legacy"),
    )
    .expect("write legacy cache");

    let translated = catalog_json(
        "15.11",
        "20261214",
        json!({
            "1": {"translations": {"zh-cn": "新名称", "zh-tw": "新名稱", "en-us": "New Name", "ja-jp": "新しい名前", "de-de": "Neuer Name"}, "tier": 10, "type": "Cruiser"}
        }),
    );
    let installed = fixture(
        Client::Wargaming,
        "15.11",
        "20261214",
        &translated,
        "ships_wg.json",
    );
    let manifest = installed.manifest.clone();
    let source = Downloader::fixtures([
        (WG_MANIFEST.to_owned(), installed.manifest),
        (installed.archive_url, installed.archive),
    ]);
    let info = catalog::refresh_with(directory.path(), Client::Wargaming, &source)
        .await
        .expect("equal release upgrades a legacy cache once");
    assert_eq!(info.source, CatalogSource::Cache);
    assert!(info.digest.is_some());

    let ships = catalog::effective_ships(directory.path(), Client::Wargaming);
    assert_eq!(ships["1"].name, "新名称");
    assert_eq!(ships["1"].names["en"], "New Name");
    assert_eq!(ships["1"].names["zh-TW"], "新名稱");

    // A fresh lookup behaves like an application restart.
    let restarted = catalog::info(directory.path(), Client::Wargaming);
    assert_eq!(restarted.digest, info.digest);
    let ships = catalog::effective_ships(directory.path(), Client::Wargaming);
    assert_eq!(ships["1"].names["de"], "Neuer Name");

    // The same manifest must not download the archive again.
    let source = Downloader::fixtures([(WG_MANIFEST.to_owned(), manifest)]);
    let info_again = catalog::refresh_with(directory.path(), Client::Wargaming, &source)
        .await
        .expect("same digest needs no archive");
    assert_eq!(info_again, restarted);

    // A republished equal release whose archive fails verification must leave
    // the upgraded cache and its translations untouched.
    let broken = fixture(
        Client::Wargaming,
        "15.11",
        "20261214",
        &catalog_json(
            "15.11",
            "20261214",
            json!({"1": {"translations": {"zh-cn": "坏名称"}, "tier": 10, "type": "Cruiser"}}),
        ),
        "ships_wg.json",
    );
    let mut tampered = broken.archive;
    tampered.push(0);
    let source = Downloader::fixtures([
        (WG_MANIFEST.to_owned(), broken.manifest),
        (broken.archive_url, tampered),
    ]);
    let error = catalog::refresh_with(directory.path(), Client::Wargaming, &source)
        .await
        .expect_err("failed verification is rejected");
    assert!(matches!(error, CatalogError::Digest), "{error}");

    let retained = catalog::info(directory.path(), Client::Wargaming);
    assert_eq!(retained.digest, info.digest);
    let ships = catalog::effective_ships(directory.path(), Client::Wargaming);
    assert_eq!(ships["1"].name, "新名称");
    assert_eq!(ships["1"].names["en"], "New Name");
}

#[tokio::test]
async fn catalog_refresh_reports_scoped_archive_progress_and_cleans_up() {
    let directory = TempDirectory::new("progress");
    let catalog = catalog_json(
        "15.11",
        "20261214",
        json!({
            "3540956368": {"translations": {"zh-cn": "天津", "en-us": "Tianjin"}, "tier": 9, "type": "Cruiser"}
        }),
    );
    let wg = fixture(
        Client::Wargaming,
        "15.11",
        "20261214",
        &catalog,
        "ships_wg.json",
    );
    let archive_size = wg.archive.len() as u64;
    let source = Downloader::fixtures([
        (WG_MANIFEST.to_owned(), wg.manifest),
        (wg.archive_url, wg.archive),
    ]);
    let events = Arc::new(Mutex::new(Vec::<TransferProgress>::new()));
    let sink_events = Arc::clone(&events);
    let sink = ProgressSink::new(move |event| {
        sink_events.lock().expect("events").push(event);
    });
    let info =
        catalog::refresh_with_progress(directory.path(), Client::Wargaming, &source, Some(&sink))
            .await
            .expect("progress catalog refresh");
    assert_eq!(info.version, "15.11");
    let events = events.lock().expect("events").clone();
    assert!(!events.is_empty());
    assert!(events.iter().all(|event| {
        event.scope == "catalog:wargaming"
            && event.kind == ProgressKind::Catalog
            && event.client.as_deref() == Some("wargaming")
            && event.total == Some(archive_size)
    }));
    assert_eq!(events.first().expect("start").received, 0);
    let last = events.last().expect("completion");
    assert_eq!(last.state, ProgressState::Completed);
    assert_eq!(last.received, archive_size);
}

struct Fixture {
    manifest: Vec<u8>,
    archive_url: String,
    archive: Vec<u8>,
}

fn fixture(client: Client, version: &str, date: &str, catalog: &[u8], member: &str) -> Fixture {
    fixture_with_archive(client, version, date, wg_archive(catalog, member))
}

fn fixture_with_archive(client: Client, version: &str, date: &str, archive: Vec<u8>) -> Fixture {
    let digest = sha256_hex(&archive);
    let archive_url = format!(
        "https://dl.vulpestela.dev/openkorabli/tomatoradar/ships/{}/{version}-{}.zip",
        client_key(client),
        &digest[..12]
    );
    let manifest = manifest_bytes(version, date, &archive_url, &digest);
    Fixture {
        manifest,
        archive_url,
        archive,
    }
}

fn client_key(client: Client) -> &'static str {
    match client {
        Client::Wargaming => "wg",
        Client::Lesta => "lesta",
    }
}

fn manifest_bytes(version: &str, date: &str, archive_url: &str, digest: &str) -> Vec<u8> {
    serde_json::to_vec(&json!({
        "shiplist_hash_validate_enabled": true,
        "shiplist_latest_version": version,
        "shiplist_latest_date": date,
        "shiplist_latest_url": archive_url,
        "shiplist_latest_sha256": digest
    }))
    .expect("serialize manifest")
}

fn catalog_json(version: &str, date: &str, ships: Value) -> Vec<u8> {
    serde_json::to_vec(&json!({
        "version": version,
        "date": date,
        "ships": ships
    }))
    .expect("serialize catalog")
}

fn wg_archive(catalog: &[u8], member: &str) -> Vec<u8> {
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    writer
        .start_file(member, SimpleFileOptions::default())
        .expect("start zip member");
    writer.write_all(catalog).expect("write zip member");
    writer.finish().expect("finish zip").into_inner()
}

fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut output = String::with_capacity(64);
    for byte in digest {
        output.push_str(&format!("{byte:02x}"));
    }
    output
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
            "tomato-radar-catalog-{label}-{}-{timestamp}-{sequence}",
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
