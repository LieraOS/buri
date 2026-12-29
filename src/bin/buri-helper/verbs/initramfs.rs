// Copyright (C) Jörg Schröder
//! The `initramfs` verb — regenerate the initramfs inside the target.
//!
//! Why this verb exists and why it takes no arguments: after fstab
//! and crypttab are written, the initramfs must be rebuilt because
//! the cryptsetup unlock hooks read those files at build time — a
//! LUKS system with a stale initramfs boots into a black screen that
//! cannot even ask for the passphrase. The command is fixed
//! (update-initramfs -u -k all, every installed kernel) because
//! variation here is not a feature: there is exactly one correct
//! regeneration for an installer.
//!
//! Verification: at least one initrd image must exist in the target's
//! /boot afterwards and be non-empty — exit-code-zero-without-output
//! is a failure shape this verb refuses to accept.

use crate::chroot::ChrootEnv;
use crate::dispatch::{VerbError, VerbResult};

/// The fixed helper-owned target root.
const TARGET_ROOT: &str = "/run/buri/target";

/// Execute the initramfs verb.
pub fn initramfs() -> VerbResult {
    let env = ChrootEnv::enter()?;
    env.run("/usr/sbin/update-initramfs", &["-u", "-k", "all"])
        .map_err(|e| VerbError::new("initramfs.exec", e.to_string()))?;

    // Verification: real images, real bytes.
    let boot = format!("{TARGET_ROOT}/boot");
    let images: Vec<(String, u64)> = std::fs::read_dir(&boot)
        .map_err(|e| VerbError::new("initramfs.verify", format!("cannot read {boot}: {e}")))?
        .filter_map(|e| e.ok())
        .filter(|e| e.file_name().to_string_lossy().starts_with("initrd.img-"))
        .filter_map(|e| {
            let size = e.metadata().ok()?.len();
            Some((e.file_name().to_string_lossy().into_owned(), size))
        })
        .collect();
    if images.is_empty() {
        return Err(VerbError::new(
            "initramfs.verify",
            "no initrd image exists in /boot after regeneration".into(),
        ));
    }
    if let Some((name, _)) = images.iter().find(|(_, size)| *size == 0) {
        return Err(VerbError::new(
            "initramfs.verify",
            format!("initrd image {name} is empty"),
        ));
    }

    serde_json::to_value(serde_json::json!({
        "images": images.iter().map(|(n, _)| n).collect::<Vec<_>>(),
        "verified": true,
    }))
    .map_err(|e| VerbError::new("initramfs.encode", e.to_string()))
}
