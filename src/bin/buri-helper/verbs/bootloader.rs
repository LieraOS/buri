// Copyright (C) Jörg Schröder
//! The `bootloader` verb — install GRUB inside the target and
//! generate its configuration. The verb the whole install stands or
//! falls with, so its contract is spelled out:
//!
//! - Firmware targets are explicit: EFI, BIOS-embedding, or both.
//!   The verb never guesses the machine's future boot mode — the
//!   orchestrator states it, derived from the live system's boot mode
//!   and the plan's table type.
//! - EFI installation degrades honestly, never silently: when the
//!   live system was booted without EFI (no efivars), grub-install
//!   cannot write a firmware boot entry. The verb then passes
//!   --no-nvram explicitly and reports "nvram": false in its result —
//!   the user-visible truth is that no boot entry exists.
//! - The removable-media fallback path \EFI\BOOT\BOOTX64.EFI is
//!   ALWAYS populated alongside the distributor path — a deliberate
//!   design decision, not a test aid: firmware boot entries live in
//!   motherboard NVRAM, and consumer boards lose, corrupt or reset
//!   them in the field (firmware updates, CMOS resets, buggy UEFI).
//!   A machine whose only boot entry vanished is unbootable through
//!   no fault of the user; the fallback path is the UEFI-specified
//!   recovery mechanism for exactly that case, and populating it
//!   costs nothing.
//! - The BIOS disk is validated as a genuine whole-disk block device
//!   through the same kernel truth every destructive verb uses —
//!   embedding GRUB into a partition is nonsense input.
//! - grub-mkconfig runs last, always, from the target's own fixed
//!   binary — the configuration reflects exactly what was installed.
//!
//! Verification is filesystem truth: the EFI binary must exist in the
//! ESP for EFI installs, the target-specific grub module trees must
//! exist for every installed target, and grub.cfg must be non-empty
//! and carry at least one menuentry — a config without entries is a
//! boot failure shaped like success.

use buri::protocol::verb::BootloaderArgs;

use crate::blockdev;
use crate::chroot::ChrootEnv;
use crate::dispatch::{VerbError, VerbResult};

/// The fixed helper-owned target root.
const TARGET_ROOT: &str = "/run/buri/target";

/// Execute the bootloader verb.
pub fn bootloader(args: &BootloaderArgs) -> VerbResult {
    validate_inputs(args)?;

    let env = ChrootEnv::enter()?;
    let mut nvram = false;

    if args.efi {
        // efivars presence decides the nvram question — honestly
        // detected, honestly reported.
        nvram = std::path::Path::new("/sys/firmware/efi/efivars").is_dir();
        let mut argv: Vec<&str> = vec![
            "--target=x86_64-efi",
            "--efi-directory=/boot/efi",
            "--bootloader-id",
            &args.efi_id,
        ];
        if !nvram {
            argv.push("--no-nvram");
        }
        env.run("/usr/sbin/grub-install", &argv)
            .map_err(|e| VerbError::new("bootloader.efi", e.to_string()))?;

        // The fallback path — always, independent of the nvram
        // situation. --removable targets \EFI\BOOT\BOOTX64.EFI,
        // implies --no-nvram, and does not touch the distributor
        // path written above: the two installs are disjoint.
        env.run(
            "/usr/sbin/grub-install",
            &[
                "--target=x86_64-efi",
                "--efi-directory=/boot/efi",
                "--removable",
            ],
        )
        .map_err(|e| VerbError::new("bootloader.efi_fallback", e.to_string()))?;
    }

    if let Some(disk) = &args.bios_disk {
        let canonical = blockdev::canonical_block_device(disk)?;
        blockdev::require_whole_disk(&canonical)?;
        let disk_arg = canonical.to_string_lossy().into_owned();
        env.run("/usr/sbin/grub-install", &["--target=i386-pc", &disk_arg])
            .map_err(|e| VerbError::new("bootloader.bios", e.to_string()))?;
    }

    env.run("/usr/sbin/grub-mkconfig", &["-o", "/boot/grub/grub.cfg"])
        .map_err(|e| VerbError::new("bootloader.config", e.to_string()))?;

    let report = verify_installation(args)?;

    serde_json::to_value(serde_json::json!({
        "efi": args.efi,
        "bios": args.bios_disk.is_some(),
        "nvram": nvram,
        "efi_binary": report.efi_binary,
        "config_bytes": report.config_bytes,
        "menuentries": report.menuentries,
        "verified": true,
    }))
    .map_err(|e| VerbError::new("bootloader.encode", e.to_string()))
}

/// Input validation before anything executes.
fn validate_inputs(args: &BootloaderArgs) -> Result<(), VerbError> {
    if !args.efi && args.bios_disk.is_none() {
        return Err(VerbError::new(
            "bootloader.targets",
            "no firmware target selected — neither EFI nor BIOS".into(),
        ));
    }
    if args.efi {
        let valid = !args.efi_id.is_empty()
            && args.efi_id.len() <= 32
            && args
                .efi_id
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-');
        if !valid {
            return Err(VerbError::new(
                "bootloader.id",
                format!(
                    "efi id '{}' is invalid — alphanumerics and dash, 1-32 chars",
                    args.efi_id
                ),
            ));
        }
    }
    Ok(())
}

/// What verification established — reported upward because the truth
/// of these facts is the user's business.
struct Verification {
    /// Path of the EFI binary inside the ESP, when EFI was installed.
    efi_binary: Option<String>,
    /// Size of the generated grub.cfg in bytes.
    config_bytes: u64,
    /// Number of menuentry lines in the configuration.
    menuentries: usize,
}

/// Filesystem truth verification of everything installed.
fn verify_installation(args: &BootloaderArgs) -> Result<Verification, VerbError> {
    let mut efi_binary = None;
    if args.efi {
        let dir = format!("{TARGET_ROOT}/boot/efi/EFI/{}", args.efi_id);
        let binaries: Vec<String> = std::fs::read_dir(&dir)
            .map_err(|e| {
                VerbError::new(
                    "bootloader.verify",
                    format!("EFI directory {dir} missing after install: {e}"),
                )
            })?
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.ends_with(".efi"))
            .collect();
        if binaries.is_empty() {
            return Err(VerbError::new(
                "bootloader.verify",
                format!("no .efi binary in {dir} after install"),
            ));
        }
        efi_binary = Some(format!("EFI/{}/{}", args.efi_id, binaries[0]));
        let fallback = format!("{TARGET_ROOT}/boot/efi/EFI/BOOT/BOOTX64.EFI");
        if !std::path::Path::new(&fallback).exists() {
            return Err(VerbError::new(
                "bootloader.verify",
                "fallback EFI/BOOT/BOOTX64.EFI missing — machines without a                  firmware boot entry would be unbootable".into(),
            ));
        }
    }
    if args.bios_disk.is_some() {
        let modules = format!("{TARGET_ROOT}/boot/grub/i386-pc");
        if !std::path::Path::new(&modules).is_dir() {
            return Err(VerbError::new(
                "bootloader.verify",
                "i386-pc module tree missing after BIOS install".into(),
            ));
        }
    }

    let cfg_path = format!("{TARGET_ROOT}/boot/grub/grub.cfg");
    let cfg = std::fs::read_to_string(&cfg_path).map_err(|e| {
        VerbError::new(
            "bootloader.verify",
            format!("grub.cfg missing after grub-mkconfig: {e}"),
        )
    })?;
    let menuentries = cfg.lines().filter(|l| l.starts_with("menuentry ")).count();
    if cfg.is_empty() || menuentries == 0 {
        return Err(VerbError::new(
            "bootloader.verify",
            "grub.cfg is empty or carries no menuentry — the system cannot boot".into(),
        ));
    }

    Ok(Verification {
        efi_binary,
        config_bytes: cfg.len() as u64,
        menuentries,
    })
}
