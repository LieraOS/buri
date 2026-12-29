// Copyright (C) Jörg Schröder
//! Blocking helper client — spawn, handshake, command roundtrips.
//!
//! Correlation: every command carries a unique id; the client reads
//! events until the terminator (Result or Error) for that id arrives,
//! collecting progress and log events in order. Because execution of
//! later phases may overlap, events of other commands are not an
//! error — they are buffered nowhere yet, because the current client
//! is strictly sequential; concurrent execution is a documented
//! future extension of the GTK orchestration layer, not of this type.

use std::io::{BufReader, BufWriter};
use std::process::{Child, Command as ProcCommand, Stdio};

use thiserror::Error;

use crate::protocol::frame::{read_frame, write_frame, FrameError};
use crate::protocol::message::{Command, Event, EventKind, PROTOCOL_VERSION};
use crate::protocol::verb::Verb;

/// How client operation can fail — spawn problems, protocol problems,
/// and helper-reported command failures are distinct because the UI
/// presents them differently.
#[derive(Debug, Error)]
pub enum ClientError {
    /// The helper process could not be started at all.
    #[error("cannot spawn buri-helper: {0}")]
    Spawn(#[from] std::io::Error),
    /// The wire protocol broke down.
    #[error("protocol: {0}")]
    Frame(#[from] FrameError),
    /// The helper rejected the command — carries code and message.
    #[error("{code}: {message}")]
    Helper {
        /// Machine-readable failure code.
        code: String,
        /// Human-readable explanation.
        message: String,
    },
    /// The handshake did not produce the expected pong.
    #[error("helper handshake failed")]
    Handshake,
}

/// One answered command: everything the helper emitted for it, in
/// order, ending with exactly one terminator.
pub struct Answer {
    /// Progress and log events in emission order.
    pub interim: Vec<EventKind>,
    /// The final result payload on success.
    pub result: serde_json::Value,
}

/// A live helper session.
pub struct HelperClient {
    /// The child process — kept so dropping the client reaps it.
    child: Child,
    /// Read half of the channel.
    reader: BufReader<std::process::ChildStdout>,
    /// Write half of the channel — an Option so Drop can close it
    /// explicitly before reaping the child (closing stdin is the
    /// session-end signal the helper understands).
    writer: Option<BufWriter<std::process::ChildStdin>>,
    /// Correlation id counter — monotonic per session.
    next_id: u64,
}

impl HelperClient {
    /// Spawn the helper and prove the channel with a ping handshake.
    ///
    /// Two launch modes, decided by installation layout alone — never
    /// by a flag, because the layout IS the truth:
    ///
    /// - a `buri-helper` binary next to the current executable means
    ///   development/test layout: direct spawn, no elevation machinery
    ///   anywhere, and the integration tests stay exactly as simple as
    ///   they are;
    /// - otherwise production layout: `pkexec /usr/lib/buri/buri-helper`.
    ///   The helper deliberately does NOT live in PATH — a privileged
    ///   worker is not a user command. polkit decides whether the
    ///   elevation is granted; in the live session its configuration
    ///   makes it passwordless, which is the live environment's
    ///   business, not buri's — buri's own policy ships conservative
    ///   auth_admin_keep for everywhere else.
    pub fn spawn() -> Result<Self, ClientError> {
        const PRODUCTION_HELPER: &str = "/usr/lib/buri/buri-helper";
        let beside = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|d| d.join("buri-helper")));
        let dev_helper = beside.filter(|path| path.is_file());
        let mut command = match dev_helper {
            Some(path) => ProcCommand::new(path),
            None => {
                let mut cmd = ProcCommand::new("pkexec");
                cmd.arg(PRODUCTION_HELPER);
                cmd
            }
        };
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()?;
        let stdin = child.stdin.take().expect("piped stdin");
        let stdout = child.stdout.take().expect("piped stdout");
        let mut client = Self {
            child,
            reader: BufReader::new(stdout),
            writer: Some(BufWriter::new(stdin)),
            next_id: 1,
        };
        client.handshake()?;
        Ok(client)
    }

    /// Prove the channel and the peer: ping must answer with a pong
    /// whose protocol version matches ours.
    fn handshake(&mut self) -> Result<(), ClientError> {
        let answer = self.call(&Verb::Ping)?;
        let matches = answer
            .result
            .get("v")
            .and_then(|v| v.as_u64())
            .map(|v| v as u32)
            == Some(PROTOCOL_VERSION);
        if matches {
            Ok(())
        } else {
            Err(ClientError::Handshake)
        }
    }

    /// Send one command and stream interim events to a callback the
    /// moment they arrive — the shape progress-driven UI needs: copy
    /// progress must be visible while gigabytes flow, not summarized
    /// afterwards. The callback runs on the caller's thread.
    pub fn call_with_events(
        &mut self,
        verb: &Verb,
        on_event: &mut dyn FnMut(&EventKind),
    ) -> Result<Answer, ClientError> {
        let id = self.next_id;
        self.next_id += 1;
        let command = Command {
            v: PROTOCOL_VERSION,
            id,
            verb: verb.clone(),
        };
        let writer = self.writer.as_mut().expect("writer present until drop");
        write_frame(writer, &command)?;
        let mut interim = Vec::new();
        loop {
            let event: Event = read_frame(&mut self.reader)?;
            if event.id != id {
                return Err(ClientError::Frame(FrameError::Decode(format!(
                    "event for unknown command id {}",
                    event.id
                ))));
            }
            match event.kind {
                EventKind::Result { value } => {
                    return Ok(Answer {
                        interim,
                        result: value,
                    })
                }
                EventKind::Error { code, message } => {
                    return Err(ClientError::Helper { code, message })
                }
                other => {
                    on_event(&other);
                    interim.push(other);
                }
            }
        }
    }

    /// Send one command and collect its events until the terminator.
    pub fn call(&mut self, verb: &Verb) -> Result<Answer, ClientError> {
        let id = self.next_id;
        self.next_id += 1;
        let command = Command {
            v: PROTOCOL_VERSION,
            id,
            verb: verb.clone(),
        };
        let writer = self.writer.as_mut().expect("writer present until drop");
        write_frame(writer, &command)?;
        let mut interim = Vec::new();
        loop {
            let event: Event = read_frame(&mut self.reader)?;
            if event.id != id {
                // Sequential client: no other command is in flight,
                // so an uncorrelated event is protocol corruption.
                return Err(ClientError::Frame(FrameError::Decode(format!(
                    "event for unknown command id {}",
                    event.id
                ))));
            }
            match event.kind {
                EventKind::Result { value } => {
                    return Ok(Answer {
                        interim,
                        result: value,
                    })
                }
                EventKind::Error { code, message } => {
                    return Err(ClientError::Helper { code, message })
                }
                other => interim.push(other),
            }
        }
    }
}

impl Drop for HelperClient {
    /// Closing the channel's write end is the session-end signal the
    /// helper understands — it reads EOF, exits on its own, and the
    /// wait then only reaps. Order matters: the writer must close
    /// before the wait, or the helper blocks on read forever.
    fn drop(&mut self) {
        drop(self.writer.take());
        let _ = self.child.wait();
    }
}
