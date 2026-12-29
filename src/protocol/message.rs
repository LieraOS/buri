// Copyright (C) Jörg Schröder
//! Envelope types of the wire protocol: commands travel UI → helper,
//! events travel helper → UI.
//!
//! Both envelopes carry a protocol version so that a future UI and a
//! future helper can detect a mismatch honestly instead of
//! misinterpreting each other. Commands carry a caller-chosen id that
//! every event produced in answer echoes back — that is how the UI
//! matches progress and results to the request that caused them,
//! since execution of later phases may overlap.

use serde::{Deserialize, Serialize};

use super::verb::Verb;

/// Protocol version of this implementation. Bumped whenever the wire
/// shape changes incompatibly; peers compare it at handshake time.
pub const PROTOCOL_VERSION: u32 = 1;

/// One command line on the wire, UI → helper.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Command {
    /// Protocol version the sender speaks.
    pub v: u32,
    /// Caller-chosen correlation id, unique per install run.
    pub id: u64,
    /// The verb and its typed arguments.
    #[serde(flatten)]
    pub verb: Verb,
}

/// The kind of one event line on the wire, helper → UI.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "data", rename_all = "snake_case")]
pub enum EventKind {
    /// Answer to `ping` — carries the helper's protocol version.
    Pong { v: u32 },
    /// The command finished successfully; payload shape depends on
    /// the verb (probe → inventory, mutation verbs → a summary).
    Result { value: serde_json::Value },
    /// The command failed; `code` is machine-readable, `message` is
    /// for humans. A failed command never produces partial silence —
    /// the UI is always told what happened.
    Error { code: String, message: String },
    /// Progress within a long-running command: `permille` of the
    /// phase plus a human-readable detail line. Emitted throttled —
    /// copying gigabytes must not flood the channel.
    Progress { permille: u16, detail: String },
    /// A log line for the install journal the UI displays on demand.
    Log { line: String },
}

/// One event line on the wire, helper → UI.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Event {
    /// Protocol version the sender speaks.
    pub v: u32,
    /// Correlation id of the command this event answers.
    pub id: u64,
    /// The event payload.
    #[serde(flatten)]
    pub kind: EventKind,
}
