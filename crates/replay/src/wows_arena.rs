//! Optional WoWs arena data. The header remains authoritative for the roster.
//! Only inspect the opening packets, even for long or partially written games.

use std::collections::HashMap;
use std::io::Read;

use blowfish::cipher::{BlockDecrypt, KeyInit};
use blowfish::Blowfish;
use flate2::read::ZlibDecoder;

use crate::{binary::read_u32_le, Clan};

const REPLAY_KEY: &[u8] = &[
    0x29, 0xb7, 0xc9, 0x09, 0x38, 0x3f, 0x84, 0x88, 0xfa, 0x98, 0xec, 0x4e, 0x13, 0x19, 0x79, 0xfb,
];
const PREFIX_LIMIT: usize = 64 * 1024;
pub(super) const OUTPUT_LIMIT: u64 = 512 * 1024;
pub(super) type Clans<'a> = HashMap<(&'a str, i64), Clan>;

pub(super) fn inflate_prefix(body: &[u8]) -> Vec<u8> {
    if body.len() < 8 {
        return Vec::new();
    }
    let cipher: Blowfish = Blowfish::new_from_slice(REPLAY_KEY).expect("fixed replay key");
    let mut data = body[..body.len().min(PREFIX_LIMIT) / 8 * 8].to_vec();
    let mut previous = [0; 8];
    for block in data.as_chunks_mut::<8>().0 {
        cipher.decrypt_block(block.into());
        // WoWs chains with the previous plaintext block.
        for (byte, prev) in block.iter_mut().zip(&mut previous) {
            *byte ^= *prev;
            *prev = *byte;
        }
    }

    let mut packets = Vec::new();
    // A live stream can end in the middle of a packet or a zlib block.
    // Process only complete packets from the successfully inflated prefix.
    let _ = ZlibDecoder::new(data.as_slice())
        .take(OUTPUT_LIMIT)
        .read_to_end(&mut packets);
    packets
}

pub(super) fn opening_clans(mut packets: &[u8]) -> Option<Clans<'_>> {
    // Packet header: payload length, type, clock. Entity methods have
    // a second header containing entity id, method id and argument length.
    while packets.len() >= 12 {
        let len = read_u32_le(packets, 0)? as usize;
        let kind = read_u32_le(packets, 4)?;
        let (packet, rest) = packets[12..].split_at_checked(len)?;
        packets = rest;
        if kind != 8 || len < 23 || read_u32_le(packet, 8)? as usize != len - 12 {
            continue;
        }
        // onArenaStateReceived: arena id (8), team build type (1),
        // then length-prefixed prebattle, player and bot state blobs.
        let mut args = &packet[21..];
        if let (Some(prebattle), Some(players)) = (blob(&mut args), blob(&mut args)) {
            if prebattle.starts_with(b"\x80\x02") && players.starts_with(b"\x80\x02") {
                if let Some(clans) = player_clans(&players[2..]) {
                    return Some(clans);
                }
            }
        }
    }
    None
}

fn take<'a>(input: &mut &'a [u8], count: usize) -> Option<&'a [u8]> {
    let (head, tail) = input.split_at_checked(count)?;
    *input = tail;
    Some(head)
}

fn byte(input: &mut &[u8]) -> Option<u8> {
    Some(take(input, 1)?[0])
}

fn word(input: &mut &[u8]) -> Option<u32> {
    read_u32_le(take(input, 4)?, 0)
}

fn blob<'a>(input: &mut &'a [u8]) -> Option<&'a [u8]> {
    let len = match byte(input)? {
        0xff => {
            let [a, b, c] = *take(input, 3)?.first_chunk()?;
            u32::from_le_bytes([a, b, c, 0]) as usize
        }
        n => n as usize,
    };
    take(input, len)
}

fn line<'a>(input: &mut &'a [u8]) -> Option<&'a [u8]> {
    let end = input.iter().position(|b| *b == b'\n')?;
    Some(&take(input, end + 1)?[..end])
}

#[derive(Clone, Copy)]
enum Scalar<'a> {
    Number(i64),
    Bytes(&'a [u8]),
    Other,
}

#[derive(Clone, Copy)]
enum Item<'a> {
    Value(Scalar<'a>),
    Field(i64, Scalar<'a>),
    List,
    Mark,
}

fn collect_record<'a>(fields: &[Item<'a>], clans: &mut Clans<'a>) {
    let mut names = [None; 2];
    let mut vehicles = [None; 2];
    let mut tag = None;
    let mut id = None;
    let mut color = None;
    for item in fields {
        match *item {
            Item::Field(4, Scalar::Number(n)) => color = Some(n),
            Item::Field(5, Scalar::Number(n)) => id = Some(n),
            Item::Field(6, Scalar::Bytes(bytes)) if bytes.len() <= 5 => {
                tag = std::str::from_utf8(bytes).ok()
            }
            // 15.10 inserted a field before the vehicle id and nickname.
            Item::Field(k @ 11..=12, Scalar::Number(n)) => vehicles[k as usize - 11] = Some(n),
            Item::Field(k @ 25..=26, Scalar::Bytes(bytes)) if bytes.len() <= 128 => {
                names[k as usize - 25] = std::str::from_utf8(bytes).ok();
            }
            _ => {}
        }
    }
    let identity = names[0]
        .zip(vehicles[0])
        .or_else(|| names[1].zip(vehicles[1]));
    if let (Some(key), Some(clan)) = (identity, tag.and_then(|t| Clan::from_fields(t, id, color))) {
        clans.insert(key, clan);
    }
}

// Read just the scalar (key, value) pairs in the list of player records.
// Protocol 2 memo references may share tags, strings or whole pairs. Retain
// only flat values, skip object state, and abandon unknown encodings.
fn player_clans(mut input: &[u8]) -> Option<Clans<'_>> {
    use Item::{Field, List, Mark, Value};
    use Scalar::{Bytes, Number, Other};

    let mut clans = HashMap::new();
    let mut stack = Vec::new();
    let mut memo = HashMap::new();
    let mut marks = Vec::new();
    while stack.len() < 4096 && memo.len() < 16384 && marks.len() < 64 {
        let op = byte(&mut input)?;
        let item = match op {
            b']' => List,
            b'(' => {
                marks.push(stack.len());
                Mark
            }
            b'K' => Value(Number(byte(&mut input)?.into())),
            b'M' => Value(Number(
                u16::from_le_bytes(*take(&mut input, 2)?.first_chunk()?).into(),
            )),
            b'J' => Value(Number(word(&mut input)? as i32 as i64)),
            b'I' => Value(Number(
                std::str::from_utf8(line(&mut input)?).ok()?.parse().ok()?,
            )),
            b'U' | b'T' | b'X' => {
                let n = if op == b'U' {
                    byte(&mut input)? as usize
                } else {
                    word(&mut input)? as usize
                };
                Value(Bytes(take(&mut input, n)?))
            }
            b'q' | b'r' | b'h' | b'j' => {
                let key = if matches!(op, b'q' | b'h') {
                    byte(&mut input)?.into()
                } else {
                    word(&mut input)?
                };
                if matches!(op, b'q' | b'r') {
                    memo.insert(key, *stack.last()?);
                    continue;
                }
                *memo.get(&key)?
            }
            0x86 => {
                // TUPLE2
                let value = stack.pop()?;
                match (stack.pop()?, value) {
                    (Value(Number(k)), Value(v)) => Field(k, v),
                    _ => Value(Other),
                }
            }
            b'e' | b'u' => {
                // APPENDS / SETITEMS
                let start = marks.pop()?;
                let values = stack.get(start + 1..)?;
                if op == b'e'
                    && matches!(stack.get(start.checked_sub(1)?), Some(List))
                    && (marks.len() == 1 || (marks.is_empty() && start == 2))
                {
                    collect_record(values, &mut clans);
                }
                stack.truncate(start);
                continue;
            }
            b'a' | b'b' => {
                // APPEND / BUILD
                stack.pop()?;
                continue;
            }
            b'c' => {
                // GLOBAL: skip the module and symbol without resolving either.
                line(&mut input)?;
                line(&mut input)?;
                Value(Other)
            }
            0x81 => {
                // NEWOBJ: discard class and constructor arguments.
                stack.pop()?;
                stack.pop()?;
                Value(Other)
            }
            b'N' | b')' | b'}' | 0x88 | 0x89 => Value(Other),
            b'.' if input.is_empty() && marks.is_empty() && matches!(stack.as_slice(), [List]) => {
                return Some(clans)
            }
            _ => return None,
        };
        stack.push(item);
    }
    None
}
