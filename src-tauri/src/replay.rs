use std::path::Path;

use tomato_replay::{Client, ReplayError, Roster};

/// Chooses the parser for a file.
///
/// `.wowsreplay` and `.korablireplay` are identified by their own extension;
/// JSON files use the user's selected client.
pub fn client_for_path(path: &Path, selected: Client) -> Result<Client, String> {
    let extension = path
        .extension()
        .and_then(|value| value.to_str())
        .map(str::to_ascii_lowercase);
    match extension.as_deref() {
        Some("wowsreplay") => Ok(Client::Wargaming),
        Some("korablireplay") => Ok(Client::Lesta),
        Some("json") => Ok(selected),
        Some(other) => Err(format!(
            "不支持的文件类型“{other}”。请选择 .wowsreplay、.korablireplay 或 .json 文件。"
        )),
        None => {
            Err("所选文件没有扩展名。请选择 .wowsreplay、.korablireplay 或 .json 文件。".to_owned())
        }
    }
}

/// Opens and parses a replay or arena JSON file.
pub fn open_replay_at(path: &Path, selected: Client) -> Result<Roster, String> {
    if !path.is_file() {
        return Err(format!("找不到回放文件：{}", path.display()));
    }
    let client = client_for_path(path, selected)?;
    tomato_replay::parse_file(path, client).map_err(|error| {
        format!(
            "无法读取回放 {}：{}",
            path.display(),
            describe_error(&error)
        )
    })
}

/// Turns a parser error into a clear Chinese status message.
pub fn describe_error(error: &ReplayError) -> String {
    match error {
        ReplayError::Incomplete(detail) => {
            format!("回放仍在写入或数据不完整：{detail}。请稍后重试。")
        }
        ReplayError::Unsupported(detail) if detail.contains("empty playersPublicInfo") => {
            "结算名单仍为空，可能仍在写入；请等待回放文件更新后重试。".to_owned()
        }
        ReplayError::Unsupported(detail) => format!("该回放格式或版本暂不支持：{detail}。"),
        ReplayError::Invalid(detail) => format!("回放数据无效：{detail}。"),
        ReplayError::Io(source) => format!("无法读取回放文件：{source}。"),
    }
}
