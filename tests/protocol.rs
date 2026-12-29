// Copyright (C) Jörg Schröder
//! Protocol conformance tests — framing rules and the structural
//! enforcement of the closed verb set.

use std::io::Cursor;

use buri::protocol::frame::{read_frame, write_frame, FrameError, MAX_FRAME_BYTES};
use buri::protocol::message::{Command, Event, EventKind, PROTOCOL_VERSION};
use buri::protocol::verb::Verb;

/// A command written through the framing layer must come back
/// byte-identical in meaning — the roundtrip is the baseline every
/// other test relies on.
#[test]
fn command_roundtrip() {
    let command = Command {
        v: PROTOCOL_VERSION,
        id: 42,
        verb: Verb::Probe,
    };
    let mut buffer = Vec::new();
    write_frame(&mut buffer, &command).expect("write");
    let mut cursor = Cursor::new(buffer);
    let back: Command = read_frame(&mut cursor).expect("read");
    assert_eq!(back, command);
}

/// Events roundtrip identically — both directions of the channel obey
/// the same framing rules.
#[test]
fn event_roundtrip() {
    let event = Event {
        v: PROTOCOL_VERSION,
        id: 7,
        kind: EventKind::Progress {
            permille: 500,
            detail: "copying".into(),
        },
    };
    let mut buffer = Vec::new();
    write_frame(&mut buffer, &event).expect("write");
    let mut cursor = Cursor::new(buffer);
    let back: Event = read_frame(&mut cursor).expect("read");
    assert_eq!(back, event);
}

/// An unterminated line beyond the cap must be rejected as oversized —
/// this is the memory-exhaustion guard of the helper's input edge.
#[test]
fn oversized_frame_rejected() {
    let payload = vec![b'x'; MAX_FRAME_BYTES + 10];
    let mut cursor = Cursor::new(payload);
    let result = read_frame::<Command>(&mut cursor);
    assert!(matches!(result, Err(FrameError::Oversized)));
}

/// Garbage on the wire must be rejected as a decode error — never
/// interpreted, never acted upon.
#[test]
fn garbage_frame_rejected() {
    let payload = b"this is not json\n".to_vec();
    let mut cursor = Cursor::new(payload);
    let result = read_frame::<Command>(&mut cursor);
    assert!(matches!(result, Err(FrameError::Decode(_))));
}

/// The closed verb set is enforced structurally: a well-formed JSON
/// command naming a verb that does not exist must fail to decode.
/// This test is the contract proof that no unknown capability can
/// ever reach the dispatcher through the wire.
#[test]
fn unknown_verb_rejected_structurally() {
    let raw = br#"{"v":1,"id":1,"verb":"run_arbitrary_shell","args":{}}"#;
    let mut cursor = Cursor::new(raw.to_vec());
    let result = read_frame::<Command>(&mut cursor);
    assert!(
        matches!(result, Err(FrameError::Decode(_))),
        "unknown verb must not decode"
    );
}

/// A known verb with wrongly-shaped arguments must equally fail —
/// typed arguments are part of the closed surface.
#[test]
fn malformed_args_rejected() {
    let raw = br#"{"v":1,"id":1,"verb":"ping","args":"unexpected-string"}"#;
    let mut cursor = Cursor::new(raw.to_vec());
    let result = read_frame::<Command>(&mut cursor);
    assert!(
        matches!(result, Err(FrameError::Decode(_))),
        "bad args must not decode"
    );
}

/// End of input is reported as a clean channel close, so sessions end
/// deliberately rather than as corruption.
#[test]
fn eof_is_clean_close() {
    let mut cursor = Cursor::new(Vec::new());
    let result = read_frame::<Command>(&mut cursor);
    assert!(matches!(result, Err(FrameError::Closed)));
}
