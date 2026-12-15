//! End-to-end check for the ship catalog update, verification, and cache path.
//!
//! Offline mode reads the two host fixture pairs from a directory and runs the
//! exact production validation and cache code with an isolated temporary
//! config directory:
//!
//! ```text
//! cargo run -p tomato-radar --example check_catalog -- .development/catalog-translations
//! ```
//!
//! Validate one newly generated catalog before publishing (wg or lesta):
//!
//! ```text
//! cargo run -p tomato-radar --example check_catalog -- --verify wg wg.json wg.zip
//! ```
//!
//! Live mode performs the real downloads from the two fixed public catalog
//! endpoints into an isolated temporary config directory:
//!
//! ```text
//! cargo run -p tomato-radar --example check_catalog -- --live
//! ```
//!
//! The user profile and application config directory are never touched.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::Value;
use tomato_radar_lib::catalog::{self, CatalogInfo, CatalogSource, Downloader};
use tomato_replay::Client;

const WG_MANIFEST_URL: &str =
    "https://ok-meta.vulpestela.dev/openkorabli/tomatoradar/ships/wg.json";
const LESTA_MANIFEST_URL: &str =
    "https://ok-meta.vulpestela.dev/openkorabli/tomatoradar/ships/lesta.json";

#[tokio::main]
async fn main() {
    let first = env::args().nth(1);
    let result = match first.as_deref() {
        Some("--live") => run_live().await,
        Some("--verify") => verify_release(&env::args().skip(2).collect::<Vec<_>>()).await,
        Some(directory) => run_fixtures(Path::new(directory)).await,
        None => run_fixtures(Path::new(".development/catalog-translations")).await,
    };
    if let Err(error) = result {
        eprintln!("舰艇目录检查失败：{error}");
        std::process::exit(1);
    }
}

async fn run_fixtures(directory: &Path) -> Result<(), String> {
    println!("番茄雷达舰艇目录检查（离线样本：{}）", directory.display());
    let downloader = fixture_downloader(directory)?;
    let config = TempDirectory::new("offline");

    let wg = catalog::refresh_with(config.path(), Client::Wargaming, &downloader)
        .await
        .map_err(|error| error.to_string())?;
    expect(&wg, Client::Wargaming, "15.11", "20261214", 1257)?;

    let lesta = catalog::refresh_with(config.path(), Client::Lesta, &downloader)
        .await
        .map_err(|error| error.to_string())?;
    expect(&lesta, Client::Lesta, "26.12", "20261214", 1183)?;

    // Call the synchronous lookup again to prove the caches are read from disk
    // exactly as they would be after an application restart.
    let wg_again = catalog::info(config.path(), Client::Wargaming);
    expect_cache(&wg_again, Client::Wargaming, "15.11", "20261214", 1257)?;
    let lesta_again = catalog::info(config.path(), Client::Lesta);
    expect_cache(&lesta_again, Client::Lesta, "26.12", "20261214", 1183)?;

    // The same manifests must report up-to-date without needing their archives.
    let wg_current = catalog::refresh_with(config.path(), Client::Wargaming, &downloader)
        .await
        .map_err(|error| error.to_string())?;
    expect_cache(&wg_current, Client::Wargaming, "15.11", "20261214", 1257)?;
    let lesta_current = catalog::refresh_with(config.path(), Client::Lesta, &downloader)
        .await
        .map_err(|error| error.to_string())?;
    expect_cache(&lesta_current, Client::Lesta, "26.12", "20261214", 1183)?;

    let wg_ships = catalog::effective_ships(config.path(), Client::Wargaming);
    let wg_ship = wg_ships
        .get("3540956368")
        .ok_or_else(|| "WG 目录缺少天津".to_owned())?;
    if wg_ship.name != "天津" || wg_ship.class != "巡洋舰" || wg_ship.tier != 9 {
        return Err(format!("WG 本地化条目异常：{wg_ship:?}"));
    }
    let lesta_ships = catalog::effective_ships(config.path(), Client::Lesta);
    let lesta_ship = lesta_ships
        .get("3720263664")
        .ok_or_else(|| "MK 目录缺少圣地亚哥".to_owned())?;
    if lesta_ship.name != "圣地亚哥" || lesta_ship.class != "巡洋舰" {
        return Err(format!("MK 本地化条目异常：{lesta_ship:?}"));
    }

    // Both verified archives carry Traditional Chinese, English, Japanese and
    // German names, but no Spanish field. Check the translated readback of one
    // ship whose names differ in every language.
    for (client, ships) in [
        (Client::Wargaming, &wg_ships),
        (Client::Lesta, &lesta_ships),
    ] {
        let ship = ships
            .get("4259591440")
            .ok_or_else(|| format!("{} 目录缺少布雷舰", label(client)))?;
        expect_name(ship, "zh-TW", "布雷艦")?;
        expect_name(ship, "en", "Minelayer")?;
        expect_name(ship, "ja", "機雷敷設艦")?;
        expect_name(ship, "de", "Minenleger")?;
        if ship.names.contains_key("es") {
            return Err(format!(
                "{} 目录意外带有西班牙语名称：{ship:?}",
                label(client)
            ));
        }
        if ship.names.get("en").map(String::as_str) != Some("Minelayer") {
            return Err(format!(
                "{} 德/西回退样本缺少英语名称：{ship:?}",
                label(client)
            ));
        }
    }
    // Tianjin's German translation equals English and can be omitted.
    expect_name(wg_ship, "en", "Tianjin")?;
    if wg_ship.names.contains_key("de") {
        expect_name(wg_ship, "de", "Tianjin")?;
    }

    for client in [Client::Wargaming, Client::Lesta] {
        if !catalog::cache_file(config.path(), client).exists() {
            return Err(format!("{client:?} 目录缓存未写入"));
        }
    }
    println!("检查通过：WG 1257 艘 / MK 1183 艘，缓存已隔离并在重启后读取。");
    Ok(())
}

async fn run_live() -> Result<(), String> {
    println!("番茄雷达舰艇目录检查（生产下载，隔离临时配置）");
    let config = TempDirectory::new("live");
    for client in [Client::Wargaming, Client::Lesta] {
        let info = catalog::refresh(config.path(), client)
            .await
            .map_err(|error| error.to_string())?;
        if info.source != CatalogSource::Cache || info.count == 0 || info.date.len() != 8 {
            return Err(format!("{client:?} 目录结果异常：{info:?}"));
        }
        println!(
            "[{}] 已更新：{}（{}），{} 艘",
            label(client),
            info.version,
            info.date,
            info.count
        );
        let read_back = catalog::info(config.path(), client);
        if read_back != info {
            return Err(format!(
                "{client:?} 重启读取不一致：{:?} != {:?}",
                read_back, info
            ));
        }
    }
    println!("检查通过：两个固定目录端点均完成下载、校验和缓存。");
    Ok(())
}

async fn verify_release(args: &[String]) -> Result<(), String> {
    let [key, manifest, archive] = args else {
        return Err("用法：--verify <wg|lesta> <清单.json> <压缩包.zip>".to_owned());
    };
    let client = match key.as_str() {
        "wg" => Client::Wargaming,
        "lesta" => Client::Lesta,
        _ => return Err("客户端标识应为 wg 或 lesta".to_owned()),
    };
    let entries = catalog_pair(client, Path::new(manifest), Path::new(archive))?;
    let config = TempDirectory::new("verify");
    let downloader = Downloader::fixtures(entries);
    let info = catalog::refresh_with(config.path(), client, &downloader)
        .await
        .map_err(|error| error.to_string())?;
    if info.source != CatalogSource::Cache {
        return Err("该清单未触发更新，请核对日期和版本是否比内置列表新".to_owned());
    }
    if catalog::info(config.path(), client) != info {
        return Err("缓存回读与下载结果不一致".to_owned());
    }
    println!(
        "[{}] {} ({})，{} 艘，校验和缓存回读通过",
        key, info.version, info.date, info.count
    );
    Ok(())
}

fn fixture_downloader(directory: &Path) -> Result<Downloader, String> {
    let mut entries = Vec::new();
    for (client, key) in [(Client::Wargaming, "wg"), (Client::Lesta, "lesta")] {
        entries.extend(catalog_pair(
            client,
            &directory.join(format!("{key}.json")),
            &directory.join(format!("{key}.zip")),
        )?);
    }
    Ok(Downloader::fixtures(entries))
}

fn catalog_pair(
    client: Client,
    manifest_path: &Path,
    archive_path: &Path,
) -> Result<[(String, Vec<u8>); 2], String> {
    let manifest_url = match client {
        Client::Wargaming => WG_MANIFEST_URL,
        Client::Lesta => LESTA_MANIFEST_URL,
    };
    let manifest = fs::read(manifest_path)
        .map_err(|error| format!("无法读取 {}：{error}", manifest_path.display()))?;
    let archive = fs::read(archive_path)
        .map_err(|error| format!("无法读取 {}：{error}", archive_path.display()))?;
    let value: Value = serde_json::from_slice(&manifest)
        .map_err(|error| format!("{} 不是有效 JSON：{error}", manifest_path.display()))?;
    let archive_url = value["shiplist_latest_url"]
        .as_str()
        .ok_or_else(|| format!("{} 缺少 shiplist_latest_url", manifest_path.display()))?;
    Ok([
        (manifest_url.to_owned(), manifest),
        (archive_url.to_owned(), archive),
    ])
}

fn expect(
    info: &CatalogInfo,
    client: Client,
    version: &str,
    date: &str,
    count: usize,
) -> Result<(), String> {
    if info.client != client
        || info.version != version
        || info.date != date
        || info.count != count
        || info.source != CatalogSource::Cache
    {
        return Err(format!(
            "{} 目录应为 {version}/{date}/{count}（缓存），实际为 {info:?}",
            label(client)
        ));
    }
    println!(
        "[{}] 已更新：{}（{}），{} 艘",
        label(client),
        info.version,
        info.date,
        info.count
    );
    Ok(())
}

fn expect_cache(
    info: &CatalogInfo,
    client: Client,
    version: &str,
    date: &str,
    count: usize,
) -> Result<(), String> {
    if info.version != version || info.date != date || info.count != count {
        return Err(format!(
            "{} 重启读取应为 {version}/{date}/{count}，实际为 {info:?}",
            label(client)
        ));
    }
    if info.source != CatalogSource::Cache {
        return Err(format!("{} 重启后未使用缓存：{info:?}", label(client)));
    }
    Ok(())
}

fn label(client: Client) -> &'static str {
    match client {
        Client::Wargaming => "WG",
        Client::Lesta => "MK",
    }
}

fn expect_name(
    ship: &tomato_radar_lib::ships::ShipInfo,
    locale: &str,
    expected: &str,
) -> Result<(), String> {
    match ship.names.get(locale).map(String::as_str) {
        Some(value) if value == expected => Ok(()),
        other => Err(format!(
            "舰艇 {} 的 {locale} 名称应为 {expected}，实际为 {other:?}",
            ship.name
        )),
    }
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
        let path = env::temp_dir().join(format!(
            "tomato-radar-catalog-check-{label}-{}-{timestamp}-{sequence}",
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
