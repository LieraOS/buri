// Copyright (C) Jörg Schröder
//! The `network_carryover` verb — carry the live system's network
//! configuration into the target, so a connection the user set up
//! during install (especially Wi-Fi, entered right there in the
//! installer) simply works after the first boot. Entering it twice
//! is a failure of the installer, not of the user.
//!
//! Two backend worlds exist and both are served, because the verb
//! copies what is actually there rather than assuming one stack:
//! - iwd (the Ragnar/Heimdall stack, LieraOS): Wi-Fi profiles live in
//!   /var/lib/iwd as <ssid>.psk and <ssid>.8021x files — iwd itself
//!   writes them after a successful join, including every connection
//!   the installer's network page just made;
//! - NetworkManager: keyfiles in /etc/NetworkManager/system-connections.
//! A system running only one backend simply yields an honest zero for
//! the other — no error, no fiction.
//!
//! Security properties, non-negotiable:
//! - profiles carry passphrases — they are copied byte-exact and are
//!   NEVER logged, never echoed, never part of any error message;
//! - permissions are enforced to 0600 after copy — both backends
//!   refuse world-readable credentials themselves, and an installer
//!   that ships them open ships a credential leak;
//! - only regular files with the backend's own extensions are copied —
//!   no symlinks, nothing else, because the target must never inherit
//!   host paths.

use crate::dispatch::{VerbError, VerbResult};

/// The fixed helper-owned target root.
const TARGET_ROOT: &str = "/run/buri/target";

/// Host source directory of NetworkManager system connections.
const NM_HOST_DIR: &str = "/etc/NetworkManager/system-connections";

/// Host source directory of iwd profiles.
const IWD_HOST_DIR: &str = "/var/lib/iwd";

/// Execute the network-carryover verb.
pub fn network_carryover() -> VerbResult {
    let nm = carry_directory(NM_HOST_DIR, &[".nmconnection"])?;
    let iwd = carry_directory(IWD_HOST_DIR, &[".psk", ".8021x"])?;

    serde_json::to_value(serde_json::json!({
        "networkmanager_carried": nm,
        "iwd_carried": iwd,
        "carried": nm + iwd,
        "verified": true,
    }))
    .map_err(|e| VerbError::new("network.encode", e.to_string()))
}

/// Carry one backend's profile directory into the target — copy only
/// regular files with the backend's own extensions, enforce 0600 on
/// every copy, verify afterwards. Returns the number of carried
/// profiles; a missing source directory is an honest zero.
fn carry_directory(host_dir: &str, extensions: &[&str]) -> Result<usize, VerbError> {
    use std::os::unix::fs::PermissionsExt;

    let source = std::path::Path::new(host_dir);
    if !source.is_dir() {
        return Ok(0);
    }

    let target_dir = format!("{TARGET_ROOT}{host_dir}");
    std::fs::create_dir_all(&target_dir).map_err(|e| {
        VerbError::new(
            "network.target",
            format!("cannot create target directory: {e}"),
        )
    })?;
    // The directory itself must not be world-browsable — connection
    // names alone are information a user did not consent to publish.
    std::fs::set_permissions(&target_dir, std::fs::Permissions::from_mode(0o700)).map_err(|e| {
        VerbError::new(
            "network.target",
            format!("cannot secure target directory: {e}"),
        )
    })?;

    let mut carried: Vec<String> = Vec::new();
    let entries = std::fs::read_dir(source)
        .map_err(|e| VerbError::new("network.source", format!("cannot read live profiles: {e}")))?;
    for entry in entries.filter_map(|e| e.ok()) {
        let name = entry.file_name().to_string_lossy().into_owned();
        if !extensions.iter().any(|ext| name.ends_with(ext)) {
            continue;
        }
        // Symlinks and anything that is not a plain file are refused —
        // the target must never inherit host paths or trickery.
        let file_type = match entry.file_type() {
            Ok(t) => t,
            Err(_) => continue,
        };
        if !file_type.is_file() {
            continue;
        }
        let dest = format!("{target_dir}/{name}");
        std::fs::copy(entry.path(), &dest)
            .map_err(|e| VerbError::new("network.copy", format!("cannot carry profile: {e}")))?;
        // 0600, enforced — never inherited. Both backends refuse
        // weaker files themselves; we enforce rather than rely.
        std::fs::set_permissions(&dest, std::fs::Permissions::from_mode(0o600)).map_err(|e| {
            VerbError::new("network.permissions", format!("cannot secure profile: {e}"))
        })?;
        carried.push(name);
    }

    // Verification: every file claimed is re-checked in the target —
    // exists, is a regular file, carries exactly 0600. Count and mode
    // are the truth, content stays unexamined by design.
    for name in &carried {
        let path = format!("{target_dir}/{name}");
        let meta = std::fs::metadata(&path).map_err(|e| {
            VerbError::new(
                "network.verify",
                format!("carried file missing afterwards: {e}"),
            )
        })?;
        if meta.permissions().mode() & 0o777 != 0o600 {
            return Err(VerbError::new(
                "network.verify",
                "carried file does not carry 0600 — refusing to ship a credential leak".into(),
            ));
        }
    }

    Ok(carried.len())
}
