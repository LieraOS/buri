// Copyright (C) Jörg Schröder
//! The `ping` verb — liveness and version proof of the helper.
//!
//! The UI sends ping immediately after spawn: a correct pong proves
//! the channel works in both directions, the peer is really a
//! buri-helper (not a stray process a broken pkexec invocation chained
//! into), and the protocol versions match. It is small on purpose —
//! its job is to be the cheapest possible complete roundtrip.

use crate::dispatch::VerbResult;
use buri::protocol::message::PROTOCOL_VERSION;

/// Answer the ping with the helper's protocol version.
pub fn ping() -> VerbResult {
    Ok(serde_json::json!({
        "pong": true,
        "v": PROTOCOL_VERSION,
    }))
}
