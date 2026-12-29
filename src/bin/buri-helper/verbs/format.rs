// Copyright (C) Jörg Schröder
//! The `format` verb — create a filesystem on one partition.
//!
//! Correctness contract, in sequence:
//! 1. the target exists, is a PARTITION or an opened device-mapper
//!    mapping (never a whole disk), and is not in use — blockdev's
//!    authoritative checks;
//! 2. what to create derives from the partition's plan fragment:
//!    role Swap formats as swap regardless of the filesystem field,
//!    filesystem-carriers use their filesystem field, which must be
//!    present — the verb speaks plan language so the orchestrator
//!    passes plan fragments through untranslated;
//! 3. encrypted partitions are rejected for now: formatting happens
//!    on the OPENED LUKS mapping, and the encrypt verb does not exist
//!    yet — honest refusal beats pretending;
//! 4. mkfs runs with the type-appropriate force flags — researched
//!    per filesystem, because mkfs tools differ in what makes them
//!    refuse existing signatures;
//! 5. verification: blkid must report exactly the type expected.
//!    A format that does not verify is a claim, not a result.

use buri::plan::types::{Filesystem, PartitionRole};
use buri::protocol::verb::FormatArgs;

use crate::blockdev;
use crate::dispatch::{VerbError, VerbResult};
use crate::exec::run_capture;
use crate::tools::tool;

/// Execute the format verb.
pub fn format(args: &FormatArgs) -> VerbResult {
    run(args)
}

/// The validated execution sequence.
fn run(args: &FormatArgs) -> VerbResult {
    let canonical = blockdev::canonical_block_device(&args.device)?;
    let name = blockdev::require_format_target(&canonical)?;
    // The encryption guard is device-shaped, not fragment-shaped:
    // formatting a raw PARTITION that the plan marks encrypted is the
    // forbidden path — the filesystem belongs on the opened mapping.
    // Once the target IS the device-mapper mapping, the encrypted
    // fragment is exactly right and passes.
    if args.partition.encrypted && blockdev::is_partition(&name) {
        return Err(VerbError::new(
            "format.encrypted",
            "encrypted partitions are formatted on their opened LUKS mapping, not directly".into(),
        ));
    }
    blockdev::require_unused(&canonical)?;

    let (binary, mut mkfs_args) = mkfs_invocation(args)?;
    let mkfs_path = tool(binary)?;
    mkfs_args.push(canonical.to_string_lossy().into_owned());
    run_capture(
        mkfs_path.to_str().expect("utf8 tool path"),
        &mkfs_args.iter().map(String::as_str).collect::<Vec<_>>(),
    )
    .map_err(|e| VerbError::new("format.mkfs", e.to_string()))?;

    verify(&canonical, expected_type(args)?)
}

/// What this partition becomes, as blkid will report it.
fn expected_type(args: &FormatArgs) -> Result<&'static str, VerbError> {
    if args.partition.role == PartitionRole::Swap {
        return Ok("swap");
    }
    match args.partition.filesystem {
        Some(Filesystem::Ext4) => Ok("ext4"),
        Some(Filesystem::Btrfs) => Ok("btrfs"),
        Some(Filesystem::Xfs) => Ok("xfs"),
        Some(Filesystem::Fat32) => Ok("vfat"),
        None => Err(VerbError::new(
            "format.filesystem",
            format!(
                "role {:?} requires a filesystem in the plan",
                args.partition.role
            ),
        )),
    }
}

/// The mkfs command line per target — the researched knowledge of
/// this verb, in one place:
/// - mkfs.ext4 needs -F to overwrite existing signatures without
///   prompting (and would prompt on terminals otherwise);
/// - mkfs.btrfs and mkfs.xfs need -f likewise;
/// - mkfs.vfat needs -F 32 — FAT32 is the only sensible size class
///   for the EFI system partitions this installer creates;
/// - mkswap never prompts and needs no force flag.
fn mkfs_invocation(args: &FormatArgs) -> Result<(&'static str, Vec<String>), VerbError> {
    if args.partition.role == PartitionRole::Swap {
        return Ok(("mkswap", Vec::new()));
    }
    let pair = match args.partition.filesystem {
        Some(Filesystem::Ext4) => ("mkfs.ext4", vec!["-F".to_string()]),
        Some(Filesystem::Btrfs) => ("mkfs.btrfs", vec!["-f".to_string()]),
        Some(Filesystem::Xfs) => ("mkfs.xfs", vec!["-f".to_string()]),
        Some(Filesystem::Fat32) => ("mkfs.vfat", vec!["-F".to_string(), "32".to_string()]),
        None => {
            return Err(VerbError::new(
                "format.filesystem",
                format!(
                    "role {:?} requires a filesystem in the plan",
                    args.partition.role
                ),
            ))
        }
    };
    Ok(pair)
}

/// Verification: blkid must report exactly the type expected — the
/// formatted truth, not the hope.
fn verify(device: &std::path::Path, expected: &str) -> VerbResult {
    let blkid = tool("blkid")?;
    let path_str = device.to_string_lossy().into_owned();
    let out = run_capture(
        blkid.to_str().expect("utf8 tool path"),
        &["-o", "value", "-s", "TYPE", &path_str],
    )
    .map_err(|e| VerbError::new("format.verify", e.to_string()))?;
    let actual = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if actual != expected {
        return Err(VerbError::new(
            "format.verify",
            format!("blkid reports '{actual}', expected '{expected}' — filesystem creation failed verification"),
        ));
    }
    serde_json::to_value(serde_json::json!({
        "device": path_str,
        "filesystem": actual,
        "verified": true,
    }))
    .map_err(|e| VerbError::new("format.encode", e.to_string()))
}
