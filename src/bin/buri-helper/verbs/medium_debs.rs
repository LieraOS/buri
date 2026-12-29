// Copyright (C) Jörg Schröder
//! The `install_medium_debs` verb — install the .deb bundles the
//! distribution carries on its own installation medium. This is the
//! channel for everything the base distribution's repositories are
//! deliberately NOT the source of: the distribution's own driver
//! branches, its own kernels, its own packages. The installation
//! mechanism itself lives in `deb_bundle` — shared with every other
//! channel whose artifacts end up as .deb files, because copied
//! dpkg/apt sequences are how installers diverge into
//! unreproducible failures.
//!
//! Failure truth: a failed driver installation must report loudly but
//! the decision whether it aborts the installation belongs to the
//! caller — the verb reports, the orchestrator decides.

use std::path::Path;

use buri::protocol::verb::InstallMediumDebsArgs;

use crate::dispatch::{VerbError, VerbResult};
use crate::verbs::deb_bundle::{install_staged_bundle, valid_deb_name, STAGE_DIR, TARGET_ROOT};

/// Execute the install_medium_debs verb.
pub fn install_medium_debs(args: &InstallMediumDebsArgs) -> VerbResult {
    let source_dir = Path::new(&args.directory);
    if !source_dir.is_absolute() {
        return Err(VerbError::new(
            "mediumdebs.path",
            "directory must be an absolute path".into(),
        ));
    }
    let entries = std::fs::read_dir(source_dir).map_err(|e| {
        VerbError::new(
            "mediumdebs.path",
            format!("cannot read '{}': {e}", args.directory),
        )
    })?;
    let mut debs: Vec<String> = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if valid_deb_name(&name) {
            debs.push(name);
        }
    }
    if debs.is_empty() {
        return Err(VerbError::new(
            "mediumdebs.empty",
            format!("no .deb files in '{}' — nothing to install", args.directory),
        ));
    }
    debs.sort();

    // Stage into the target — the chroot cannot see the medium.
    let stage_host = Path::new(TARGET_ROOT).join(STAGE_DIR);
    std::fs::create_dir_all(&stage_host)
        .map_err(|e| VerbError::new("mediumdebs.stage", format!("cannot create staging: {e}")))?;
    let result = install_staged_bundle(source_dir, &stage_host, &debs);
    // Cleanup is unconditional — success and failure both owe the
    // target a clean tree.
    let _ = std::fs::remove_dir_all(&stage_host);
    result
}
