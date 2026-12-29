// Copyright (C) Jörg Schröder
//! The `fstab` verb — write the storage identity of the install:
//! /etc/fstab and /etc/crypttab inside the assembled target.
//!
//! Authority flows strictly one way here: the client states which
//! partitions the install consists of, and the helper proves every
//! single entry against kernel and blkid truth (see verify.rs) before
//! writing anything. The option policy is a fixed installer constant,
//! UUIDs are resolved never accepted, and both files are written
//! atomically — write-temp-then-rename — because a half-written fstab
//! is a boot failure shaped like a success.
//!
//! Ordering inside the install flow: this verb runs while the target
//! is still assembled — the mounted tree IS the proof material.
//! Entries for partitions that are not part of the assembly are
//! rejected, so the files can never describe foreign disks.

mod render;
mod verify;

use buri::plan::types::PartitionRole;
use buri::protocol::verb::FstabArgs;

use crate::dispatch::{VerbError, VerbResult};

use render::{render_crypttab, render_fstab, CrypttabLine, FstabLine};
use verify::prove_entry;

/// The fixed helper-owned target root — same constant as the mount
/// and copy verbs use, duplicated deliberately small rather than
/// exported across module trees.
pub(crate) const TARGET_ROOT: &str = "/run/buri/target";

/// Execute the fstab verb.
pub fn fstab(args: &FstabArgs) -> VerbResult {
    if args.entries.is_empty() {
        return Err(VerbError::new(
            "fstab.empty",
            "no entries given — an install without storage is nonsense".into(),
        ));
    }

    // Prove every entry first — nothing is written until everything
    // is proven. A batch that fails halfway must leave no trace.
    let mut lines: Vec<FstabLine> = Vec::new();
    let mut crypt_lines: Vec<CrypttabLine> = Vec::new();
    let mut has_root = false;
    let mut seen_devices: Vec<String> = Vec::new();
    for entry in &args.entries {
        // Bios boot carriers are raw embedding space — they never
        // produce fstab lines, and their presence in the list is the
        // orchestrator speaking in whole-disk terms, not an error.
        if entry.partition.role == PartitionRole::BiosBoot {
            continue;
        }
        if seen_devices.contains(&entry.device) {
            return Err(VerbError::new(
                "fstab.duplicate",
                format!("{} appears twice in the entries", entry.device),
            ));
        }
        seen_devices.push(entry.device.clone());
        let proven = prove_entry(entry)?;
        if entry.partition.role == PartitionRole::Root {
            has_root = true;
        }
        lines.push(build_line(entry, &proven)?);
        if let Some(crypt) = proven.crypt {
            crypt_lines.push(crypt);
        }
    }

    if !has_root {
        return Err(VerbError::new(
            "fstab.root",
            "no root entry proven — a fstab without / is a broken install".into(),
        ));
    }

    // Both files atomically, crypttab always — even empty, because
    // initramfs tooling expects the file to exist.
    let fstab_content = render_fstab(&lines);
    let crypttab_content = render_crypttab(&crypt_lines);
    atomic_write("etc/fstab", &fstab_content)?;
    atomic_write("etc/crypttab", &crypttab_content)?;

    serde_json::to_value(serde_json::json!({
        "entries": lines.len(),
        "containers": crypt_lines.len(),
        "verified": true,
    }))
    .map_err(|e| VerbError::new("fstab.encode", e.to_string()))
}

/// Build one fstab line from the proven material — the policy lookup
/// joins verification results with render inputs here and nowhere
/// else.
fn build_line(
    entry: &buri::protocol::verb::FstabEntry,
    proven: &verify::Proven,
) -> Result<FstabLine, VerbError> {
    if entry.partition.role == PartitionRole::Swap {
        return Ok(FstabLine {
            device_spec: format!("UUID={}", proven.fs_uuid),
            mountpoint: "none".into(),
            fstype: "swap".into(),
            options: "sw".into(),
            pass: 0,
        });
    }
    let filesystem = entry.partition.filesystem.expect("verified coherent");
    let mountpoint = entry
        .partition
        .mountpoint
        .clone()
        .expect("verified present");
    let (options, pass) = render::options_and_pass(filesystem, &mountpoint);
    Ok(FstabLine {
        device_spec: format!("UUID={}", proven.fs_uuid),
        mountpoint,
        fstype: render::blkid_type_of(filesystem).to_string(),
        options: options.to_string(),
        pass,
    })
}

/// Write one file inside the target atomically: full content into a
/// sibling temporary file, then rename over the destination — rename
/// within one filesystem is atomic, so readers never observe a
/// partial configuration.
fn atomic_write(relative: &str, content: &str) -> Result<(), VerbError> {
    let dir = format!("{TARGET_ROOT}/etc");
    std::fs::create_dir_all(&dir)
        .map_err(|e| VerbError::new("fstab.write", format!("cannot create {dir}: {e}")))?;
    let tmp = format!("{dir}/.buri-tmp");
    std::fs::write(&tmp, content)
        .map_err(|e| VerbError::new("fstab.write", format!("cannot write {tmp}: {e}")))?;
    std::fs::rename(&tmp, format!("{TARGET_ROOT}/{relative}")).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        VerbError::new("fstab.write", format!("cannot install {relative}: {e}"))
    })
}
