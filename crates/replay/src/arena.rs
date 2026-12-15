use serde_json::{Map, Value};

use crate::{Client, Hints, Player, Relation, ReplayError, Roster, MAX_PLAYERS};

const UTF8_BOM: [u8; 3] = [0xEF, 0xBB, 0xBF];

/// Metadata fields shared by Wargaming and Lesta arena JSON.
#[derive(Debug, Default, Clone)]
pub(crate) struct ArenaMeta {
    pub(crate) player_name: Option<String>,
    pub(crate) account_id: Option<String>,
    pub(crate) match_group: Option<String>,
    pub(crate) date_time: Option<String>,
    pub(crate) map_name: Option<String>,
}

impl ArenaMeta {
    pub(crate) fn from_json(value: &Value) -> Self {
        let object = value.as_object();
        Self {
            player_name: object.and_then(|object| field_str(object, "playerName")),
            account_id: object
                .and_then(|object| {
                    first_signed_id(object, &["playerID", "accountDBID", "accountId"])
                })
                // A zero playerID is a placeholder in live MK metadata, not an
                // account that can identify the recording player.
                .filter(|id| !is_zero_id(id)),
            match_group: object.and_then(|object| field_str(object, "matchGroup")),
            date_time: object.and_then(|object| field_str(object, "dateTime")),
            map_name: object.and_then(|object| field_str(object, "mapName")),
        }
    }
}

/// Returns whether `data` starts with a JSON object, ignoring whitespace and a BOM.
pub(crate) fn looks_like_json(data: &[u8]) -> bool {
    let data = strip_bom(data);
    for &byte in data {
        if byte.is_ascii_whitespace() {
            continue;
        }
        return byte == b'{';
    }
    false
}

/// Parses JSON with a BOM-tolerant, user-facing error message.
pub(crate) fn parse_json(data: &[u8]) -> Result<Value, ReplayError> {
    serde_json::from_slice(strip_bom(data))
        .map_err(|error| ReplayError::Invalid(format!("arena metadata is not valid JSON: {error}")))
}

/// Reads an arena JSON file, extracting both roster metadata and self hints.
pub(crate) fn hints_from_json(data: &[u8]) -> Result<Hints, ReplayError> {
    let value = parse_json(data)?;
    value
        .as_object()
        .ok_or_else(|| ReplayError::Invalid("arena metadata must be a JSON object".to_owned()))?;
    let meta = ArenaMeta::from_json(&value);
    Ok(Hints {
        player_names: meta.player_name.clone().into_iter().collect(),
        account_ids: meta.account_id.clone().into_iter().collect(),
        player_name: meta.player_name,
        match_group: meta.match_group,
        date_time: meta.date_time,
        map_name: meta.map_name,
    })
}

/// Builds a roster from a JSON arena document.
pub(crate) fn parse_arena_json(
    data: &[u8],
    client: Client,
    hints: &Hints,
    clans: Option<&crate::wows_arena::Clans<'_>>,
) -> Result<Roster, ReplayError> {
    let value = parse_json(data)?;
    let object = value
        .as_object()
        .ok_or_else(|| ReplayError::Invalid("arena metadata must be a JSON object".to_owned()))?;
    let meta = ArenaMeta::from_json(&value);
    let vehicles = object
        .get("vehicles")
        .ok_or_else(|| ReplayError::Unsupported("arena metadata has no vehicles array".to_owned()))?
        .as_array()
        .ok_or_else(|| ReplayError::Invalid("arena field 'vehicles' is not an array".to_owned()))?;
    if vehicles.is_empty() {
        return Err(ReplayError::Unsupported(
            "arena metadata contains no vehicles".to_owned(),
        ));
    }
    if vehicles.len() > MAX_PLAYERS {
        return Err(ReplayError::Invalid(format!(
            "arena metadata contains {} vehicles (limit {MAX_PLAYERS})",
            vehicles.len()
        )));
    }

    let mut players = Vec::with_capacity(vehicles.len());
    for (index, vehicle) in vehicles.iter().enumerate() {
        let object = vehicle.as_object().ok_or_else(|| {
            ReplayError::Invalid(format!("arena vehicle {index} is not a JSON object"))
        })?;
        let name = object
            .get("name")
            .and_then(Value::as_str)
            .filter(|name| !name.is_empty())
            .ok_or_else(|| {
                ReplayError::Invalid(format!("arena vehicle {index} has no player name"))
            })?;
        let ship_id = first_id(object, &["shipId", "ship_id"]);
        let account_id = first_signed_id(object, &["accountDBID", "accountId", "account_id"]);
        let team_id = first_i64(object, &["teamId", "team_id", "team"]).filter(|team| *team >= 0);
        let relation = object
            .get("relation")
            .and_then(relation_from_value)
            .unwrap_or(Relation::Unknown);
        players.push(Player {
            clan: object
                .get("clanTag")
                .and_then(Value::as_str)
                .and_then(|tag| {
                    crate::Clan::from_fields(
                        tag,
                        first_i64(object, &["clanID", "clanId"]),
                        first_i64(object, &["clanColor"]),
                    )
                })
                .or_else(|| {
                    // Pair the two live files by both vehicle id and nickname.
                    let vehicle = first_i64(object, &["id"])?;
                    clans?.get(&(name, vehicle)).cloned()
                }),
            name: name.to_owned(),
            ship_id,
            account_id,
            team_id,
            relation,
        });
    }

    Ok(assemble_roster(client, meta, players, hints))
}

/// Fills self/ally/enemy relations and metadata fallbacks from neighboring hints.
pub(crate) fn assemble_roster(
    client: Client,
    meta: ArenaMeta,
    mut players: Vec<Player>,
    hints: &Hints,
) -> Roster {
    resolve_self_relations(
        &mut players,
        meta.player_name.as_deref(),
        meta.account_id.as_deref(),
        hints,
    );
    Roster {
        client,
        player_name: meta.player_name.or_else(|| hints.player_name.clone()),
        match_group: meta.match_group.or_else(|| hints.match_group.clone()),
        date_time: meta.date_time.or_else(|| hints.date_time.clone()),
        map_name: meta.map_name.or_else(|| hints.map_name.clone()),
        players,
    }
}

fn resolve_self_relations(
    players: &mut [Player],
    meta_name: Option<&str>,
    meta_account: Option<&str>,
    hints: &Hints,
) {
    let mut self_index = players
        .iter()
        .position(|player| player.relation == Relation::SelfPlayer);

    if self_index.is_none() {
        self_index = meta_name.and_then(|name| {
            players
                .iter()
                .position(|player| names_equal(&player.name, name))
        });
    }
    if self_index.is_none() {
        self_index = meta_account.and_then(|account| {
            players
                .iter()
                .position(|player| player.account_id.as_deref() == Some(account))
        });
    }
    if self_index.is_none() {
        self_index = hints.player_names.iter().find_map(|name| {
            players
                .iter()
                .position(|player| names_equal(&player.name, name))
        });
    }
    if self_index.is_none() {
        self_index = players.iter().position(|player| {
            player.account_id.as_deref().is_some_and(|account| {
                hints
                    .account_ids
                    .iter()
                    .any(|hint| hint.as_str() == account)
            })
        });
    }

    let Some(self_index) = self_index else {
        return;
    };

    players[self_index].relation = Relation::SelfPlayer;
    let self_team = players[self_index].team_id.filter(|team| *team >= 0);
    let Some(self_team) = self_team else {
        return;
    };
    for (index, player) in players.iter_mut().enumerate() {
        if index == self_index || player.relation != Relation::Unknown {
            continue;
        }
        let Some(team) = player.team_id.filter(|team| *team >= 0) else {
            continue;
        };
        player.relation = if team == self_team {
            Relation::Ally
        } else {
            Relation::Enemy
        };
    }
}

fn names_equal(left: &str, right: &str) -> bool {
    left == right || left.to_lowercase() == right.to_lowercase()
}

fn strip_bom(data: &[u8]) -> &[u8] {
    if data.starts_with(&UTF8_BOM) {
        &data[UTF8_BOM.len()..]
    } else {
        data
    }
}

fn field_str(object: &Map<String, Value>, key: &str) -> Option<String> {
    object
        .get(key)
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
}

fn first_id(object: &Map<String, Value>, keys: &[&str]) -> Option<String> {
    keys.iter()
        .find_map(|key| object.get(*key).and_then(json_id_value))
}

fn first_signed_id(object: &Map<String, Value>, keys: &[&str]) -> Option<String> {
    keys.iter()
        .find_map(|key| object.get(*key).and_then(json_signed_id_value))
}

fn first_i64(object: &Map<String, Value>, keys: &[&str]) -> Option<i64> {
    keys.iter()
        .find_map(|key| object.get(*key).and_then(json_i64_value))
}

pub(crate) fn json_id_value(value: &Value) -> Option<String> {
    match value {
        Value::String(text) if !text.is_empty() && !is_zero_id(text) => Some(text.clone()),
        Value::Number(number) => number
            .as_u64()
            .filter(|id| *id != 0)
            .map(|id| id.to_string())
            .or_else(|| {
                number
                    .as_i64()
                    .filter(|id| *id > 0)
                    .map(|id| id.to_string())
            }),
        _ => None,
    }
}

pub(crate) fn json_i64_value(value: &Value) -> Option<i64> {
    match value {
        Value::Number(number) => number
            .as_i64()
            .or_else(|| number.as_u64().and_then(|id| i64::try_from(id).ok())),
        Value::String(text) => text.parse().ok(),
        _ => None,
    }
}

/// Reads a signed account identifier, preserving a leading minus for bots.
pub(crate) fn json_signed_id_value(value: &Value) -> Option<String> {
    match value {
        Value::String(text) if is_signed_id(text) => Some(text.clone()),
        Value::Number(number) => number
            .as_i64()
            .map(|id| id.to_string())
            .or_else(|| number.as_u64().map(|id| id.to_string())),
        _ => None,
    }
}

pub(crate) fn is_signed_id(value: &str) -> bool {
    let digits = value.strip_prefix('-').unwrap_or(value);
    !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit())
}

pub(crate) fn is_zero_id(value: &str) -> bool {
    value
        .strip_prefix('-')
        .unwrap_or(value)
        .bytes()
        .all(|byte| byte == b'0')
}

fn relation_from_value(value: &Value) -> Option<Relation> {
    match value {
        Value::Number(number) => number.as_i64().map(relation_from_i64),
        Value::String(text) => Some(match text.to_ascii_lowercase().as_str() {
            "self" | "selfplayer" | "self_player" => Relation::SelfPlayer,
            "ally" => Relation::Ally,
            "enemy" => Relation::Enemy,
            _ => Relation::Unknown,
        }),
        _ => None,
    }
}

fn relation_from_i64(value: i64) -> Relation {
    match value {
        0 => Relation::SelfPlayer,
        1 => Relation::Ally,
        // Every value above ally, including the legacy 8 sentinel, is enemy.
        2.. => Relation::Enemy,
        _ => Relation::Unknown,
    }
}
