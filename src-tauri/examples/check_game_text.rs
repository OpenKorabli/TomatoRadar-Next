//! Diagnostic download check for optional game text sources.
//!
//! The example uses the real backend download functions and validates the
//! fetched MO contents in memory. It never writes a managed file, an archive
//! or anything into the user's game or configuration folders.
//!
//! Examples:
//!
//! ```text
//! cargo run -p tomato-radar --example check_game_text
//! cargo run -p tomato-radar --example check_game_text -- --official
//! cargo run -p tomato-radar --example check_game_text -- --community
//! cargo run -p tomato-radar --example check_game_text -- --client lesta --language zh-CN --mirror gitee
//! ```
//!
//! With no arguments every official locale and every community locale is
//! checked. A failure prints the failed target and exits with code 1.

use std::env;

use tomato_game_l10n::{map_mo_key, GameLanguage, MoCatalog};
use tomato_radar_lib::game_text_download::{
    self, CommunityMirror, CommunityTransport, FetchedGameText, GcDownloadTransport,
};
use tomato_replay::Client;

enum Target {
    Official(Client, GameLanguage),
    Community(GameLanguage, CommunityMirror),
}

#[tokio::main]
async fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let targets = match plan(&args) {
        Ok(targets) => targets,
        Err(message) => {
            eprintln!("参数无效：{message}");
            print_usage();
            std::process::exit(2);
        }
    };
    let community = match CommunityTransport::http() {
        Ok(transport) => transport,
        Err(error) => {
            eprintln!("无法创建社区下载客户端：{error}");
            std::process::exit(1);
        }
    };
    let mut failures = 0usize;
    let mut processed_official: Vec<Client> = Vec::new();
    for target in &targets {
        match target {
            Target::Official(client, _) => {
                if processed_official.contains(client) {
                    continue;
                }
                processed_official.push(*client);
                let languages: Vec<GameLanguage> = targets
                    .iter()
                    .filter_map(|entry| match entry {
                        Target::Official(entry_client, language) if entry_client == client => {
                            Some(*language)
                        }
                        _ => None,
                    })
                    .collect();
                let previous = vec![None; languages.len()];
                let results = game_text_download::fetch_official_many(
                    *client,
                    &languages,
                    &previous,
                    &GcDownloadTransport,
                    None,
                )
                .await;
                for (language, result) in languages.into_iter().zip(results) {
                    let label = format!("official {} {}", client_label(*client), language.tag());
                    match result {
                        Ok(fetched) => report(&label, fetched),
                        Err(error) => {
                            failures += 1;
                            eprintln!("[FAIL] {label}: {error}");
                        }
                    }
                }
            }
            Target::Community(language, mirror) => {
                let label = format!("community {} ({})", language.tag(), mirror_label(*mirror));
                match game_text_download::fetch_community(*language, *mirror, None, &community)
                    .await
                {
                    Ok(fetched) => report(&label, fetched),
                    Err(error) => {
                        failures += 1;
                        eprintln!("[FAIL] {label}: {error}");
                    }
                }
            }
        }
    }
    if failures > 0 {
        eprintln!("检查失败：{failures} 个来源未通过。");
        std::process::exit(1);
    }
    println!(
        "检查通过：{} 个来源均完成下载、语言与 MO 校验。",
        targets.len()
    );
}

fn report(label: &str, fetched: FetchedGameText) {
    match fetched {
        FetchedGameText::Unchanged { .. } => {
            println!("[OK] {label}: 远程版本未变化（首次检查不应出现）。");
        }
        FetchedGameText::Updated(text) => match MoCatalog::parse(&text.bytes) {
            Ok(catalog) => {
                let sample = map_mo_key("spaces/28_naval_mission")
                    .and_then(|key| catalog.lookup(&key).map(str::to_owned))
                    .unwrap_or_else(|| "（缺少示例地图键）".to_owned());
                println!(
                    "[OK] {label}: {} 字节，来源 {}，版本 {}，地图示例：{}",
                    text.bytes.len(),
                    text.source,
                    text.version,
                    sample
                );
            }
            Err(error) => {
                eprintln!("[FAIL] {label}: MO 解析失败：{error}");
                std::process::exit(1);
            }
        },
    }
}

fn plan(args: &[String]) -> Result<Vec<Target>, String> {
    if args.is_empty() || args.iter().any(|arg| arg == "--all") {
        let mut targets = Vec::new();
        for language in GameLanguage::ALL {
            targets.push(Target::Official(Client::Wargaming, language));
        }
        targets.push(Target::Official(Client::Lesta, GameLanguage::Ru));
        for language in [
            GameLanguage::ZhCn,
            GameLanguage::ZhTw,
            GameLanguage::En,
            GameLanguage::De,
            GameLanguage::Es,
            GameLanguage::Ja,
        ] {
            targets.push(Target::Community(language, CommunityMirror::Auto));
        }
        return Ok(targets);
    }
    if args.iter().any(|arg| arg == "--official") {
        let mut targets = Vec::new();
        for language in GameLanguage::ALL {
            targets.push(Target::Official(Client::Wargaming, language));
        }
        targets.push(Target::Official(Client::Lesta, GameLanguage::Ru));
        return Ok(targets);
    }
    if args.iter().any(|arg| arg == "--community") {
        return Ok([
            (GameLanguage::ZhCn, CommunityMirror::Auto),
            (GameLanguage::ZhTw, CommunityMirror::Auto),
            (GameLanguage::En, CommunityMirror::Auto),
            (GameLanguage::De, CommunityMirror::Auto),
            (GameLanguage::Es, CommunityMirror::Auto),
            (GameLanguage::Ja, CommunityMirror::Auto),
        ]
        .into_iter()
        .map(|(language, mirror)| Target::Community(language, mirror))
        .collect());
    }
    let mut client = None;
    let mut language = None;
    let mut mirror = CommunityMirror::Auto;
    let mut index = 0usize;
    while index < args.len() {
        let flag = args[index].as_str();
        let value = args
            .get(index + 1)
            .ok_or_else(|| format!("{flag} 缺少参数"))?;
        match flag {
            "--client" => {
                client = Some(match value.to_ascii_lowercase().as_str() {
                    "wargaming" | "wg" | "wows" => Client::Wargaming,
                    "lesta" | "mk" => Client::Lesta,
                    _ => return Err(format!("未知客户端 {value}")),
                });
            }
            "--language" => {
                language = Some(
                    GameLanguage::from_tag(value).ok_or_else(|| format!("未知游戏语言 {value}"))?,
                );
            }
            "--mirror" => {
                mirror = match value.to_ascii_lowercase().as_str() {
                    "auto" => CommunityMirror::Auto,
                    "github" => CommunityMirror::Github,
                    "gitlab" => CommunityMirror::Gitlab,
                    "gitee" => CommunityMirror::Gitee,
                    _ => return Err(format!("未知社区来源 {value}")),
                };
            }
            other => return Err(format!("未知参数 {other}")),
        }
        index += 2;
    }
    let client = client.ok_or_else(|| "需要 --client".to_owned())?;
    let language = language.ok_or_else(|| "需要 --language".to_owned())?;
    match (client, language) {
        (Client::Lesta, GameLanguage::Ru) | (Client::Wargaming, _) => {
            if mirror != CommunityMirror::Auto {
                return Err(format!(
                    "{} 只使用官方来源，--mirror 只能为 auto",
                    client_label(client)
                ));
            }
            Ok(vec![Target::Official(client, language)])
        }
        (Client::Lesta, _) => {
            // Validate the selected mirror against the real language routes
            // before trying the network.
            let _ = game_text_download::ordered_community_routes(language, mirror)
                .map_err(|error| error.to_string())?;
            Ok(vec![Target::Community(language, mirror)])
        }
    }
}

fn client_label(client: Client) -> &'static str {
    match client {
        Client::Wargaming => "wows",
        Client::Lesta => "mk",
    }
}

fn mirror_label(mirror: CommunityMirror) -> &'static str {
    match mirror {
        CommunityMirror::Auto => "auto",
        CommunityMirror::Github => "github",
        CommunityMirror::Gitlab => "gitlab",
        CommunityMirror::Gitee => "gitee",
    }
}

fn print_usage() {
    eprintln!(
        "用法：check_game_text [--all | --official | --community | --client <wows|mk> --language <zh-CN|zh-TW|en|ru|de|ja|es> [--mirror <auto|github|gitlab|gitee>]]"
    );
}
