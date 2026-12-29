// Copyright (C) Jörg Schröder
//! Newline-delimited JSON framing with a hard length cap.
//!
//! One JSON object per line in both directions. The cap exists because
//! the helper treats the channel as untrusted input: a peer that never
//! terminates a line must not be able to grow memory without bound.
//! JSON itself is a good fit here — the payloads are structured and
//! small, and the bytes-volume of an install travels through the copy
//! phase's own machinery, not through this control channel.

use std::io::{BufRead, Write};

use serde::{de::DeserializeOwned, Serialize};
use thiserror::Error;

/// Maximum accepted length of one frame line in bytes. One MiB is
/// orders of magnitude beyond any legitimate protocol object while
/// small enough to make exhaustion attacks pointless.
pub const MAX_FRAME_BYTES: usize = 1 << 20;

/// Everything that can go wrong reading or writing one frame.
#[derive(Debug, Error)]
pub enum FrameError {
    /// The peer closed the channel — clean end of session.
    #[error("channel closed")]
    Closed,
    /// A line exceeded MAX_FRAME_BYTES without terminating.
    #[error("frame exceeds {MAX_FRAME_BYTES} byte cap")]
    Oversized,
    /// The line was not valid JSON for the expected type — in the
    /// helper this means a malformed or hostile peer; the frame is
    /// rejected, not acted upon.
    #[error("frame does not decode: {0}")]
    Decode(String),
    /// Underlying I/O failure of the pipe.
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
}

/// Read exactly one frame of type `T` from `reader`.
///
/// Implemented directly over fill_buf/consume rather than read_until
/// on a limited adapter — the cap must hold even when a peer streams
/// an endless line, and the borrow checker does not accept a moving
/// adapter over a shared reader. Returns `FrameError::Closed` on clean
/// EOF so the caller ends the session deliberately; EOF in the middle
/// of an unterminated frame is a truncated frame, hence a decode error.
pub fn read_frame<T: DeserializeOwned>(reader: &mut impl BufRead) -> Result<T, FrameError> {
    let mut line = Vec::new();
    loop {
        let available = reader.fill_buf()?;
        if available.is_empty() {
            return Err(if line.is_empty() {
                FrameError::Closed
            } else {
                FrameError::Decode("truncated final frame".to_string())
            });
        }
        let newline = available.iter().position(|&b| b == b'\n');
        let take = newline.map(|pos| pos + 1).unwrap_or(available.len());
        if line.len() + take > MAX_FRAME_BYTES {
            return Err(FrameError::Oversized);
        }
        line.extend_from_slice(&available[..take]);
        reader.consume(take);
        if newline.is_some() {
            break;
        }
    }
    serde_json::from_slice(&line).map_err(|e| FrameError::Decode(e.to_string()))
}

/// Write exactly one frame of type `T` to `writer` and flush.
///
/// The flush is part of the contract: progress events are time-critical
/// for the UI's animation, buffering them would lie about aliveness.
pub fn write_frame<T: Serialize>(writer: &mut impl Write, value: &T) -> Result<(), FrameError> {
    let mut bytes = serde_json::to_vec(value).map_err(|e| FrameError::Decode(e.to_string()))?;
    bytes.push(b'\n');
    writer.write_all(&bytes)?;
    writer.flush()?;
    Ok(())
}
