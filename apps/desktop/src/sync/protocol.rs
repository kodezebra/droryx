//! The wire shape between two clinic PCs.
//!
//! Rows are generic: a table name, its portable id, the sync metadata and the
//! domain columns. Typed DTOs would mean one shape per table and would have to
//! change every time a column is added; this shape only needs the table list in
//! `db::sync` to stay honest.
//!
//! A row never carries the receiver's cursor. `sync_seq` is the sender's local
//! feed position and is replaced on arrival; `lamport` and `origin` are kept so
//! whole-row merges can compare `(lamport, origin)`.

use serde::{Deserialize, Serialize};

pub const PROTOCOL: i64 = 1;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct ChangeRow {
    pub table: String,
    /// Every domain column except the four metadata columns below.
    pub columns: serde_json::Map<String, serde_json::Value>,
    pub origin: String,
    pub lamport: i64,
    pub deleted_at: Option<String>,
    pub seq: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct PullRequest {
    #[serde(default)]
    pub protocol: i64,
    pub since_seq: i64,
    pub limit: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct PullResponse {
    pub protocol: i64,
    pub device_id: String,
    pub device_name: String,
    pub rows: Vec<ChangeRow>,
    /// The cursor to send next. Equals `since_seq` for an empty page.
    pub next_seq: i64,
    pub has_more: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct Ping {
    pub protocol: i64,
    pub device_id: String,
    pub device_name: String,
}
