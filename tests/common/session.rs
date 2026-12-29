// Copyright (C) Jörg Schröder
//! The helper protocol client — one spawned buri-helper process,
//! framed commands in, framed events out, exactly the wire shape
//! the production wizard speaks.
#![allow(dead_code)]

use std::io::{BufReader, BufWriter};
use std::process::{Command as ProcCommand, Stdio};

use buri::protocol::frame::{read_frame, write_frame};
use buri::protocol::message::{Command, Event, EventKind, PROTOCOL_VERSION};
use buri::protocol::verb::Verb;

/// One open protocol session to the real helper binary.
pub struct Session {
    child: std::process::Child,
    writer: Option<BufWriter<std::process::ChildStdin>>,
    reader: BufReader<std::process::ChildStdout>,
    next_id: u64,
}

impl Session {
    /// Spawn the helper and prepare the channel.
    pub fn spawn() -> Session {
        let mut child = ProcCommand::new(env!("CARGO_BIN_EXE_buri-helper"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("helper spawns");
        Session {
            writer: Some(BufWriter::new(child.stdin.take().expect("stdin"))),
            reader: BufReader::new(child.stdout.take().expect("stdout")),
            child,
            next_id: 0,
        }
    }

    /// Send one verb, return the single terminal event.
    pub fn call(&mut self, verb: Verb) -> EventKind {
        self.next_id += 1;
        write_frame(
            self.writer.as_mut().expect("writer present"),
            &Command {
                v: PROTOCOL_VERSION,
                id: self.next_id,
                verb,
            },
        )
        .expect("command writable");
        loop {
            let event: Event = read_frame(&mut self.reader).expect("event readable");
            if matches!(
                event.kind,
                EventKind::Result { .. } | EventKind::Error { .. }
            ) {
                return event.kind;
            }
        }
    }
}

impl Drop for Session {
    /// Teardown order is load-bearing: the writer must be dropped —
    /// closing the helper's stdin — BEFORE wait(), or the helper never
    /// sees EOF, never exits, and wait() blocks forever.
    fn drop(&mut self) {
        drop(self.writer.take());
        let _ = self.child.wait();
    }
}
