// Copyright (C) Jörg Schröder
//! buri-helper — the privileged worker of the buri installer.
//!
//! This binary is the only component of the installer that ever holds
//! root rights. It is spawned once per install run by the UI through
//! pkexec and speaks the wire protocol on its stdin/stdout: newline-
//! delimited JSON commands in, newline-delimited JSON events out.
//!
//! Security contract:
//! - closed verb set — anything serde cannot decode is rejected at
//!   the protocol edge and never reaches a dispatcher;
//! - no shell anywhere — tools run through direct argument vectors;
//! - every input is untrusted — the UI is the caller, not the boss.

mod blockdev;
mod chroot;
mod dispatch;
mod exec;
mod tools;
mod udisks_inhibit;
mod verbs;

use std::io::{BufReader, BufWriter};

use buri::protocol::frame::{read_frame, write_frame, FrameError};
use buri::protocol::message::{Command, Event, EventKind, PROTOCOL_VERSION};

fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .with_writer(std::io::stderr)
        .init();

    // One-shot mode: `buri-helper reset-target <mapping-name>` runs
    // the stage reconciliation outside any protocol session and
    // exits. This exists for callers who need the reset in a
    // different mount namespace than the test or install run itself
    // — the root-test harness uses it in the HOST namespace before
    // entering its isolated one, because a device-mapper corpse
    // pinned by a host mount is kernel-level unreachable from inside
    // any child namespace. Exit code carries the truth: 0 clean or
    // cleaned, 1 the stage could not be reconciled.
    let argv: Vec<String> = std::env::args().collect();
    if argv.get(1).map(String::as_str) == Some("reset-target") {
        let Some(name) = argv.get(2) else {
            eprintln!("usage: buri-helper reset-target <mapping-name>");
            std::process::exit(2);
        };
        match verbs::reset::reset_target(&buri::protocol::verb::ResetTargetArgs {
            mapping_name: name.clone(),
        }) {
            Ok(result) => {
                println!("{result}");
                std::process::exit(0);
            }
            Err(e) => {
                eprintln!("reset-target failed: {} — {}", e.code, e.message);
                std::process::exit(1);
            }
        }
    }

    // Inhibit udisks2 for the session — before ANY verb can possibly
    // run. The inhibition lives exactly as long as this process: the
    // value is held until main returns, and a crash ends it even
    // faster. Best-effort with truthful logging, never a hard failure
    // — systems without udisks simply have nothing to inhibit.
    let _inhibit = match udisks_inhibit::inhibit() {
        udisks_inhibit::InhibitOutcome::Active(guard) => Some(guard),
        udisks_inhibit::InhibitOutcome::NoSystemBus => {
            tracing::info!("no system bus — automount threat structurally absent");
            None
        }
        udisks_inhibit::InhibitOutcome::UdisksAbsent => {
            tracing::info!("udisks2 not running — automount threat absent");
            None
        }
        udisks_inhibit::InhibitOutcome::Refused(reason) => {
            // Deliberately loud at session level too: the install
            // proceeds, but anyone reading the session log must see
            // that automount protection was off for it. When the UI
            // lands, this becomes a user-visible warning event.
            tracing::warn!("INSTALL RUNNING WITHOUT AUTOMOUNT PROTECTION: {reason}");
            None
        }
    };

    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    let mut reader = BufReader::new(stdin.lock());
    let mut writer = BufWriter::new(stdout.lock());

    loop {
        match read_frame::<Command>(&mut reader) {
            Err(FrameError::Closed) => {
                tracing::info!("channel closed — session ends");
                return;
            }
            Err(err) => {
                // A frame that does not decode has no trustworthy id —
                // report it under the reserved id 0 as a protocol error
                // and keep serving; one hostile or corrupted frame must
                // not kill the session for the well-formed rest.
                let event = Event {
                    v: PROTOCOL_VERSION,
                    id: 0,
                    kind: EventKind::Error {
                        code: "protocol.frame".to_string(),
                        message: err.to_string(),
                    },
                };
                if write_frame(&mut writer, &event).is_err() {
                    tracing::error!("channel unwritable — session ends");
                    return;
                }
            }
            Ok(command) => {
                let mut failed = false;
                dispatch::execute(&command, &mut |kind| {
                    if failed {
                        return;
                    }
                    let event = Event {
                        v: PROTOCOL_VERSION,
                        id: command.id,
                        kind,
                    };
                    if write_frame(&mut writer, &event).is_err() {
                        tracing::error!("channel unwritable — session ends");
                        failed = true;
                    }
                });
                if failed {
                    return;
                }
            }
        }
    }
}
