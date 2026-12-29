// Copyright (C) Jörg Schröder
//! Verb dispatch — routes one decoded command to its implementation
//! and shapes the answering events.
//!
//! Dispatch is deliberately dumb: it knows nothing about what verbs
//! do, only how their results become events. All knowledge lives in
//! the verbs themselves. The version check happens here because it is
//! protocol business, not verb business.

use buri::protocol::message::Command;
use buri::protocol::message::{EventKind, PROTOCOL_VERSION};
use buri::protocol::verb::Verb;

use crate::verbs;

/// What a verb implementation returns on success — the result payload
/// is verb-shaped JSON the UI knows how to read per verb.
pub type VerbResult = Result<serde_json::Value, VerbError>;

/// How a verb reports failure: machine-readable code, human message.
/// Carried as a struct so verbs construct errors uniformly.
#[derive(Debug)]
pub struct VerbError {
    /// Machine-readable failure code, e.g. "probe.lsblk".
    pub code: String,
    /// Human-readable explanation.
    pub message: String,
}

impl VerbError {
    /// Construct one verb error — the single construction point.
    pub fn new(code: &str, message: String) -> Self {
        Self {
            code: code.to_string(),
            message,
        }
    }
}

/// Execute one command, emitting events through `emit`.
///
/// Progress and log events flow through the sink the moment they
/// happen — a copy of gigabytes reports its truth continuously instead
/// of summarizing at the end. Exactly one terminating event (Result or
/// Error) is emitted last, because the UI's state machine relies on
/// every command ending observably.
pub fn execute(command: &Command, emit: &mut dyn FnMut(EventKind)) {
    if command.v != PROTOCOL_VERSION {
        emit(EventKind::Error {
            code: "protocol.version".to_string(),
            message: format!(
                "protocol version mismatch: command speaks v{}, helper speaks v{PROTOCOL_VERSION}",
                command.v
            ),
        });
        return;
    }
    let result = match &command.verb {
        Verb::Ping => verbs::ping::ping(),
        Verb::Probe => verbs::probe::probe(),
        Verb::Partition(disk) => verbs::partition::partition(disk),
        Verb::Format(args) => verbs::format::format(args),
        Verb::LuksFormat(args) => verbs::luks::luks_format(args),
        Verb::LuksOpen(args) => verbs::luks::luks_open(args),
        Verb::LuksClose(args) => verbs::luks::luks_close(args),
        Verb::ResetTarget(args) => verbs::reset::reset_target(args),
        Verb::Mount(args) => verbs::mounts::mount(args),
        Verb::Unmount(args) => verbs::mounts::unmount(args),
        Verb::Copy(args) => verbs::copy::copy(args, emit),
        Verb::SourceMount(args) => verbs::source::source_mount(args),
        Verb::SourceUnmount => verbs::source::source_unmount(),
        Verb::RemovePackages(args) => verbs::remove::remove_packages(args),
        Verb::SystemUpdate => verbs::update::system_update(),
        Verb::InstallMediumDebs(args) => verbs::medium_debs::install_medium_debs(args),
        Verb::InstallGithubRelease(args) => verbs::github_release::install_github_release(args),
        Verb::InstallFlatpak(args) => verbs::flatpak::install_flatpak(args),
        Verb::Fstab(args) => verbs::fstab::fstab(args),
        Verb::Hostname(args) => verbs::hostname::hostname(args),
        Verb::Locale(args) => verbs::locale::locale(args),
        Verb::Users(args) => verbs::users::users(args),
        Verb::Initramfs => verbs::initramfs::initramfs(),
        Verb::Bootloader(args) => verbs::bootloader::bootloader(args),
        Verb::Software(args) => verbs::software::software(args),
        Verb::NetworkCarryover => verbs::network::network_carryover(),
    };
    emit(match result {
        Ok(value) => EventKind::Result { value },
        Err(err) => EventKind::Error {
            code: err.code,
            message: err.message,
        },
    });
}
