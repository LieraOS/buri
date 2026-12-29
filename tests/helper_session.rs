// Copyright (C) Jörg Schröder
//! End-to-end session test: spawn the real helper binary and speak
//! the real protocol with it — no mocks anywhere, because the whole
//! point of the architecture is that this channel is the truth.

use std::io::{BufReader, BufWriter};
use std::process::{Command as ProcCommand, Stdio};

use buri::protocol::frame::{read_frame, write_frame};
use buri::protocol::message::{Command, Event, EventKind, PROTOCOL_VERSION};
use buri::protocol::verb::Verb;

/// Send one command over an open session and return all events for it.
fn exchange(
    writer: &mut BufWriter<std::process::ChildStdin>,
    reader: &mut BufReader<std::process::ChildStdout>,
    command: &Command,
) -> Vec<Event> {
    write_frame(writer, command).expect("command writable");
    let mut events = Vec::new();
    loop {
        let event: Event = read_frame(reader).expect("event readable");
        let terminal = matches!(
            event.kind,
            EventKind::Result { .. } | EventKind::Error { .. }
        );
        events.push(event);
        if terminal {
            return events;
        }
    }
}

/// Ping must answer with a pong carrying the protocol version — the
/// cheapest complete roundtrip, and the proof the binary under test
/// is really the helper the protocol describes.
#[test]
fn ping_pong_over_real_channel() {
    let mut child = ProcCommand::new(env!("CARGO_BIN_EXE_buri-helper"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("helper spawns");
    let mut writer = BufWriter::new(child.stdin.take().expect("stdin"));
    let mut reader = BufReader::new(child.stdout.take().expect("stdout"));

    let events = exchange(
        &mut writer,
        &mut reader,
        &Command {
            v: PROTOCOL_VERSION,
            id: 1,
            verb: Verb::Ping,
        },
    );
    assert_eq!(events.len(), 1);
    match &events[0].kind {
        EventKind::Result { value } => {
            assert_eq!(
                value.get("v").and_then(|v| v.as_u64()),
                Some(PROTOCOL_VERSION as u64)
            );
        }
        other => panic!("expected result, got {other:?}"),
    }

    drop(writer);
    let status = child.wait().expect("reap");
    assert!(
        status.success(),
        "helper must exit cleanly on channel close"
    );
}

/// Probe must return a real inventory of this machine: at least one
/// block device exists on any machine capable of running this test,
/// and the payload must be shaped as the UI consumes it.
#[test]
fn probe_returns_real_inventory() {
    let mut child = ProcCommand::new(env!("CARGO_BIN_EXE_buri-helper"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("helper spawns");
    let mut writer = BufWriter::new(child.stdin.take().expect("stdin"));
    let mut reader = BufReader::new(child.stdout.take().expect("stdout"));

    let events = exchange(
        &mut writer,
        &mut reader,
        &Command {
            v: PROTOCOL_VERSION,
            id: 2,
            verb: Verb::Probe,
        },
    );
    match &events[0].kind {
        EventKind::Result { value } => {
            let devices = value
                .get("devices")
                .and_then(|d| d.as_array())
                .expect("inventory carries a devices array");
            assert!(!devices.is_empty(), "a booted machine has block devices");
            let first = &devices[0];
            assert!(first.get("name").is_some(), "devices carry kernel names");
        }
        other => panic!("expected result, got {other:?}"),
    }

    drop(writer);
    let _ = child.wait();
}

/// A version-mismatched command must be answered with the honest
/// protocol error, not with service — version skew is detected, never
/// silently misinterpreted.
#[test]
fn version_mismatch_rejected() {
    let mut child = ProcCommand::new(env!("CARGO_BIN_EXE_buri-helper"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("helper spawns");
    let mut writer = BufWriter::new(child.stdin.take().expect("stdin"));
    let mut reader = BufReader::new(child.stdout.take().expect("stdout"));

    let events = exchange(
        &mut writer,
        &mut reader,
        &Command {
            v: PROTOCOL_VERSION + 99,
            id: 3,
            verb: Verb::Ping,
        },
    );
    match &events[0].kind {
        EventKind::Error { code, .. } => assert_eq!(code, "protocol.version"),
        other => panic!("expected version error, got {other:?}"),
    }

    drop(writer);
    let _ = child.wait();
}
