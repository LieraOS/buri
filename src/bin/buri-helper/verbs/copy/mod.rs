// Copyright (C) Jörg Schröder
//! The `copy` verb — replicate the live system into the assembled
//! target tree. The heart of the installation, and deliberately an
//! own engine rather than a shell-out to rsync or tar: the vision
//! demands dense copying, truthful byte-exact progress, and builtin
//! verification — properties that must be design features, not
//! behavior squeezed out of tools built for other purposes.
//!
//! Safety contract:
//! - the target is the fixed helper-owned assembly root, and it must
//!   BE A MOUNTPOINT — copying into an unmounted target would fill
//!   the tmpfs silently while the real system disk stays empty, the
//!   worst silent-failure shape an installer can have;
//! - the source must be an absolute existing directory. In production
//!   it is the live system's root; tests use fixture trees.

use buri::protocol::message::EventKind;
use buri::protocol::verb::CopyArgs;

use crate::dispatch::{VerbError, VerbResult};

mod engine;
mod exclude;
mod metadata;
mod walk;

/// The fixed helper-owned target root — same constant as the mount
/// verbs use, duplicated deliberately small rather than exported
/// across module trees.
const TARGET_ROOT: &str = "/run/buri/target";

/// Execute the copy verb.
pub fn copy(args: &CopyArgs, emit: &mut dyn FnMut(EventKind)) -> VerbResult {
    let source = std::path::Path::new(&args.source);
    if !source.is_absolute() {
        return Err(VerbError::new(
            "copy.source",
            "source must be an absolute path".into(),
        ));
    }
    let meta = std::fs::metadata(source).map_err(|e| {
        VerbError::new(
            "copy.source",
            format!("source '{}' cannot be stat'd: {e}", args.source),
        )
    })?;
    if !meta.is_dir() {
        return Err(VerbError::new(
            "copy.source",
            "source is not a directory".into(),
        ));
    }
    let target = std::path::Path::new(TARGET_ROOT);
    if !target.is_dir() {
        return Err(VerbError::new(
            "copy.target",
            format!("target {TARGET_ROOT} does not exist — assemble the mount tree first"),
        ));
    }
    if !is_mounted(TARGET_ROOT) {
        return Err(VerbError::new(
            "copy.target",
            format!("target {TARGET_ROOT} is not a mountpoint — refusing to copy into tmpfs"),
        ));
    }

    let result = engine::execute(source, target, &mut |permille, detail| {
        emit(EventKind::Progress { permille, detail });
    })
    .map_err(|e| VerbError::new("copy.engine", e))?;

    serde_json::to_value(serde_json::json!({
        "files": result.files,
        "dirs": result.dirs,
        "symlinks": result.symlinks,
        "hardlinks": result.hardlinks,
        "bytes": result.bytes,
        "skipped": result.skipped,
        "verified": result.verified,
    }))
    .map_err(|e| VerbError::new("copy.encode", e.to_string()))
}

/// Kernel truth: is this exact path a mountpoint?
fn is_mounted(target: &str) -> bool {
    std::fs::read_to_string("/proc/mounts")
        .unwrap_or_default()
        .lines()
        .any(|line| line.split_whitespace().nth(1) == Some(target))
}
