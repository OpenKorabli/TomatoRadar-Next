//! Prints aggregate replay metadata and side counts.
//!
//! Run with `cargo run -p tomato-replay --example inspect -- <wg|mk> <path>`.
//! The output deliberately omits player names, ship ids, and account ids so it
//! can be used to verify a real sample without exposing personal data.

use std::path::Path;
use std::process;

use tomato_replay::{parse_file, Client, Relation};

fn main() {
    let mut arguments = std::env::args().skip(1);
    let Some(mode) = arguments.next() else {
        usage();
    };
    let Some(path) = arguments.next() else {
        usage();
    };
    if arguments.next().is_some() {
        usage();
    }

    let client = match mode.as_str() {
        "wg" => Client::Wargaming,
        "mk" => Client::Lesta,
        _ => usage(),
    };

    let roster = match parse_file(Path::new(&path), client) {
        Ok(roster) => roster,
        Err(error) => {
            eprintln!("inspect: {error}");
            process::exit(1);
        }
    };

    println!("client: {}", client_label(roster.client));
    println!(
        "matchGroup: {}",
        roster.match_group.as_deref().unwrap_or("-")
    );
    println!("dateTime: {}", roster.date_time.as_deref().unwrap_or("-"));
    println!("mapName: {}", roster.map_name.as_deref().unwrap_or("-"));
    println!(
        "selfPlayer: {}",
        if roster.player_name.is_some() {
            "identified"
        } else {
            "not identified"
        }
    );
    println!("players: {}", roster.players.len());
    println!(
        "tagged: {}",
        roster.players.iter().filter(|p| p.clan.is_some()).count()
    );

    for (label, relation) in [
        ("self", Relation::SelfPlayer),
        ("ally", Relation::Ally),
        ("enemy", Relation::Enemy),
        ("unknown", Relation::Unknown),
    ] {
        let count = roster
            .players
            .iter()
            .filter(|player| player.relation == relation)
            .count();
        println!("{label}: {count}");
    }
}

fn client_label(client: Client) -> &'static str {
    match client {
        Client::Wargaming => "wargaming",
        Client::Lesta => "lesta",
    }
}

fn usage() -> ! {
    eprintln!("usage: inspect <wg|mk> <replay-path>");
    process::exit(2);
}
