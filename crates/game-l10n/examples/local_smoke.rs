//! Explicit smoke check against local game installations.
//!
//! Usage:
//!   cargo run -p tomato-game-l10n --example local_smoke -- --wg <dir> --mk <dir>
//!
//! or set `WOWS_GAME_ROOT` and `MK_GAME_ROOT`. The example only reads files,
//! prints the observed samples and exits non-zero when an expectation fails.

use std::path::PathBuf;

use tomato_game_l10n::{bundled_text, GameClient, GameLanguage, LocalText};

fn main() {
    let mut arguments = std::env::args().skip(1);
    let mut wows = std::env::var("WOWS_GAME_ROOT").ok().map(PathBuf::from);
    let mut mk = std::env::var("MK_GAME_ROOT").ok().map(PathBuf::from);
    while let Some(argument) = arguments.next() {
        match argument.as_str() {
            "--wg" => wows = arguments.next().map(PathBuf::from),
            "--mk" => mk = arguments.next().map(PathBuf::from),
            other => {
                eprintln!("unknown argument: {other}");
                std::process::exit(2);
            }
        }
    }
    let Some(wows) = wows else {
        eprintln!("pass --wg <game root> or set WOWS_GAME_ROOT");
        std::process::exit(2);
    };
    let Some(mk) = mk else {
        eprintln!("pass --mk <game root> or set MK_GAME_ROOT");
        std::process::exit(2);
    };

    let mut failures = 0usize;
    let check = |label: &str, actual: Option<&str>, expected: &str, failures: &mut usize| {
        if actual == Some(expected) {
            println!("PASS {label} = {actual:?}");
        } else {
            println!("FAIL {label} = {actual:?}, expected {expected:?}");
            *failures += 1;
        }
    };

    match LocalText::discover(GameClient::Wargaming, &wows) {
        Some(local) => {
            println!(
                "WoWs build {} languages {:?}",
                local.build(),
                local.languages()
            );
            for language in GameLanguage::ALL {
                if local.layer_count(language) == 0 {
                    println!("FAIL WoWs local has no {language:?} layer");
                    failures += 1;
                }
            }
            check(
                "WoWs zh-CN IDS_SPACES/28_NAVAL_MISSION",
                local.lookup(GameLanguage::ZhCn, "IDS_SPACES/28_NAVAL_MISSION"),
                "荒漠之泪",
                &mut failures,
            );
            check(
                "WoWs en IDS_SPACES/28_NAVAL_MISSION",
                local.lookup(GameLanguage::En, "IDS_SPACES/28_NAVAL_MISSION"),
                "Tears of the Desert",
                &mut failures,
            );
        }
        None => {
            println!("FAIL no WoWs local text under {}", wows.display());
            failures += 1;
        }
    }

    match LocalText::discover(GameClient::Lesta, mk.as_path()) {
        Some(local) => {
            println!(
                "MK build {} languages {:?}",
                local.build(),
                local.languages()
            );
            check(
                "MK zh-CN IDS_SPACES/40_OKINAWA",
                local.lookup(GameLanguage::ZhCn, "IDS_SPACES/40_OKINAWA"),
                "冲绳岛",
                &mut failures,
            );
            check(
                "MK ru IDS_SPACES/40_OKINAWA",
                local.lookup(GameLanguage::Ru, "IDS_SPACES/40_OKINAWA"),
                "Окинава",
                &mut failures,
            );
            check(
                "MK zh-CN IDS_OP_01_04_ATAKER_C1",
                local.lookup(GameLanguage::ZhCn, "IDS_OP_01_04_ATAKER_C1"),
                "Dami",
                &mut failures,
            );
            if local.layer_count(GameLanguage::Ru) != 1 {
                println!(
                    "FAIL MK ru layer count is {}, expected the built-in file only",
                    local.layer_count(GameLanguage::Ru)
                );
                failures += 1;
            }
        }
        None => {
            println!("FAIL no MK local text under {}", mk.display());
            failures += 1;
        }
    }

    for language in GameLanguage::ALL {
        check(
            &format!("bundled MK {language:?} IDS_OP_01_04_ATAKER_C1"),
            bundled_text(GameClient::Lesta, language, "IDS_OP_01_04_ATAKER_C1"),
            if language == GameLanguage::Ru {
                "Дами"
            } else {
                "Dami"
            },
            &mut failures,
        );
        if bundled_text(
            GameClient::Wargaming,
            language,
            "IDS_SPACES/28_NAVAL_MISSION",
        )
        .is_none()
        {
            println!("FAIL bundled WoWs {language:?} lacks IDS_SPACES/28_NAVAL_MISSION");
            failures += 1;
        }
    }

    if failures == 0 {
        println!("RESULT PASS");
    } else {
        println!("RESULT FAIL {failures}");
        std::process::exit(1);
    }
}
