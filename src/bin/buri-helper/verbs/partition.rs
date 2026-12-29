// Copyright (C) Jörg Schröder
//! The `partition` verb — write one disk's partition table.
//!
//! Sequence, each step verified before the next runs:
//! 1. validate: the device exists, is a whole disk, and nothing on it
//!    is in use — the safety contract of blockdev.rs;
//! 2. validate the request itself: roles legal for the table type;
//! 3. compute the aligned layout from kernel-reported geometry;
//! 4. wipefs the disk — stale table/signature fragments of a previous
//!    life must not confuse anything that inspects the disk between
//!    repartitioning and formatting (the live session's own
//!    automounter being the practical example);
//! 5. write the new table through exactly one sfdisk invocation fed
//!    the generated script on stdin — sfdisk triggers the kernel
//!    re-read itself;
//! 6. read the table BACK with sfdisk --json and compare it against
//!    the intent — the kernel's view is the truth that counts, and
//!    anything less than exact agreement is a loud error, because a
//!    partitioning step that lies about its result is how silent
//!    corruption enters an install.

use serde::Deserialize;

use buri::plan::types::{DiskPlan, PartitionPlan, PartitionRole, TableType};

use super::gpt_guid::{gpt_type, mbr_type};
use super::layout::{compute, LayoutError, LayoutInput};
use crate::blockdev;
use crate::dispatch::{VerbError, VerbResult};
use crate::exec::{run_capture, run_stdin};
use crate::tools::tool;

/// Execute the partition verb — the arguments are the disk's plan
/// fragment, already decoded by the protocol layer.
pub fn partition(args: &DiskPlan) -> VerbResult {
    run(args)
}

/// The validated execution — separated so validation order is explicit.
fn run(args: &DiskPlan) -> VerbResult {
    if args.partitions.is_empty() {
        return Err(VerbError::new(
            "partition.empty",
            "no partitions requested".into(),
        ));
    }
    let canonical = blockdev::canonical_block_device(&args.device)?;
    let name = blockdev::require_whole_disk(&canonical)?;
    blockdev::require_unused(&canonical)?;
    validate_roles(args)?;

    let sector_size = blockdev::logical_sector_size(&name)?;
    let size_512 = blockdev::size_sectors(&name)?;
    let sizes: Vec<u64> = args.partitions.iter().map(|p| p.size_bytes).collect();
    let extents = compute(&LayoutInput {
        sector_size,
        size_512,
        table: args.table,
        sizes_bytes: &sizes,
    })
    .map_err(layout_error)?;

    let script = build_script(args.table, &args.partitions, &extents);
    write_table(&canonical, &name, &script)?;
    readback_verify(&canonical, &extents)
}

/// Roles must be legal for the table type — currently the single hard
/// rule that BIOS boot has no meaning on MBR, plus the cap that MBR
/// supports at most four primary partitions in this implementation
/// (extended partitions are deliberately not modeled yet; the wizard
/// designs around it and the honest error beats silent re-layout).
fn validate_roles(args: &DiskPlan) -> Result<(), VerbError> {
    for part in &args.partitions {
        if args.table == TableType::Mbr && part.role == PartitionRole::BiosBoot {
            return Err(VerbError::new(
                "partition.role",
                "BIOS boot partitions do not exist on MBR tables".into(),
            ));
        }
    }
    if args.table == TableType::Mbr && args.partitions.len() > 4 {
        return Err(VerbError::new(
            "partition.count",
            "MBR tables support at most 4 primary partitions".into(),
        ));
    }
    Ok(())
}

/// Generate the sfdisk script for the layout — pure string building,
/// the single place the script format exists.
fn build_script(
    table: TableType,
    parts: &[PartitionPlan],
    extents: &[super::layout::Extent],
) -> String {
    let mut script = String::new();
    script.push_str(match table {
        TableType::Gpt => "label: gpt\n",
        TableType::Mbr => "label: dos\n",
    });
    for (part, extent) in parts.iter().zip(extents) {
        let type_field = match table {
            TableType::Gpt => gpt_type(part.role, part.encrypted).to_string(),
            TableType::Mbr => mbr_type(part.role)
                .expect("roles validated before script generation")
                .to_string(),
        };
        // MBR tables mark the root partition bootable: a class of BIOS
        // firmware refuses to boot disks without any active flag, and
        // the flag is meaningless-but-harmless everywhere else. GPT has
        // no such concept — UEFI finds the ESP by type GUID instead.
        let bootable = if table == TableType::Mbr && part.role == PartitionRole::Root {
            ", bootable"
        } else {
            ""
        };
        script.push_str(&format!(
            "start={}, size={}, type={}{bootable}\n",
            extent.start, extent.size, type_field
        ));
    }
    script
}

/// The destructive core, kept deliberately small and linear.
fn write_table(device: &std::path::Path, disk_name: &str, script: &str) -> Result<(), VerbError> {
    let path_str = device.to_string_lossy().into_owned();
    let wipefs = tool("wipefs")?;
    run_capture(wipefs.to_str().expect("utf8 tool path"), &["-a", &path_str])
        .map_err(|e| VerbError::new("partition.wipefs", e.to_string()))?;
    let sfdisk = tool("sfdisk")?;
    run_stdin(
        sfdisk.to_str().expect("utf8 tool path"),
        &[&path_str],
        script.as_bytes(),
    )
    .map_err(|e| VerbError::new("partition.sfdisk", e.to_string()))?;
    // Wipe every fresh partition: old filesystem signatures survive
    // inside whatever bytes happen to fall within the new boundaries,
    // and without this step a repartitioned disk can present stale
    // ext4/btrfs signatures to anything probing it in the window
    // before formatting — the live session's own automounter being
    // the practical example. wipefs on a partition is signature-level
    // only, it never touches the table itself.
    for part_name in wait_partitions(disk_name) {
        let node = format!("/dev/{part_name}");
        run_capture(wipefs.to_str().expect("utf8 tool path"), &["-a", &node])
            .map_err(|e| VerbError::new("partition.wipefs", e.to_string()))?;
    }
    Ok(())
}

/// Wait for the kernel to publish the partition entries of a disk in
/// sysfs — synchronous in practice because the table re-read creates
/// them inside the scan, but devtmpfs node creation races it by
/// milliseconds, so a bounded retry beats a brittle assumption.
fn wait_partitions(disk_name: &str) -> Vec<String> {
    for _ in 0..50 {
        let parts = blockdev::partitions_of(disk_name);
        let nodes_ready = parts
            .iter()
            .all(|name| std::path::Path::new(&format!("/dev/{name}")).exists());
        if !parts.is_empty() && nodes_ready {
            return parts;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    blockdev::partitions_of(disk_name)
}

/// sfdisk --json readback shape — only the fields verification needs.
#[derive(Debug, Deserialize)]
struct SfdiskDump {
    /// The partition table object.
    partitiontable: SfdiskTable,
}

/// The table object of the sfdisk json dump.
#[derive(Debug, Deserialize)]
struct SfdiskTable {
    /// Partitions as the kernel currently sees them.
    partitions: Vec<SfdiskPart>,
}

/// One partition entry of the sfdisk json dump.
#[derive(Debug, Deserialize)]
struct SfdiskPart {
    /// Start sector.
    start: u64,
    /// Size in sectors.
    size: u64,
}

/// Read the table back and compare it exactly against the intent.
fn readback_verify(device: &std::path::Path, extents: &[super::layout::Extent]) -> VerbResult {
    let path_str = device.to_string_lossy().into_owned();
    let sfdisk = tool("sfdisk")?;
    let out = run_capture(
        sfdisk.to_str().expect("utf8 tool path"),
        &["--json", &path_str],
    )
    .map_err(|e| VerbError::new("partition.readback", e.to_string()))?;
    let dump: SfdiskDump = serde_json::from_slice(&out.stdout).map_err(|e| {
        VerbError::new(
            "partition.readback",
            format!("sfdisk json does not decode: {e}"),
        )
    })?;
    let actual = &dump.partitiontable.partitions;
    if actual.len() != extents.len() {
        return Err(VerbError::new(
            "partition.verify",
            format!(
                "kernel reports {} partitions, expected {}",
                actual.len(),
                extents.len()
            ),
        ));
    }
    for (index, (part, extent)) in actual.iter().zip(extents).enumerate() {
        if part.start != extent.start || part.size != extent.size {
            return Err(VerbError::new(
                "partition.verify",
                format!(
                    "partition {} mismatch: kernel start={} size={}, expected start={} size={}",
                    index + 1,
                    part.start,
                    part.size,
                    extent.start,
                    extent.size
                ),
            ));
        }
    }
    serde_json::to_value(serde_json::json!({
        "device": device.to_string_lossy(),
        "partitions_written": actual.len(),
        "verified": true,
    }))
    .map_err(|e| VerbError::new("partition.encode", e.to_string()))
}

/// Translate layout failures into verb errors with precise numbers.
fn layout_error(err: LayoutError) -> VerbError {
    let message = match err {
        LayoutError::Empty => "no partition sizes requested".to_string(),
        LayoutError::BadSectorSize => "unsupported sector size for 1 MiB alignment".to_string(),
        LayoutError::MisplacedFill => {
            "fill-size is legal only for the single last partition".into()
        }
        LayoutError::DiskTooSmall => "device too small for partition table overheads".into(),
        LayoutError::DoesNotFit {
            required_bytes,
            available_bytes,
        } => {
            format!("partitions need {required_bytes} bytes but only {available_bytes} are usable")
        }
    };
    VerbError::new("partition.layout", message)
}
#[cfg(test)]
mod tests {
    use super::*;
    use buri::plan::types::PartitionRole;

    /// The generated script must carry exact sector positions and the
    /// researched type GUIDs — this is the contract sfdisk consumes.
    #[test]
    fn script_carries_guid_and_positions() {
        let parts = vec![
            PartitionPlan {
                size_bytes: 512 * 1024 * 1024,
                role: PartitionRole::EfiSystem,
                filesystem: None,
                mountpoint: None,
                encrypted: false,
            },
            PartitionPlan {
                size_bytes: 0,
                role: PartitionRole::Root,
                filesystem: None,
                mountpoint: None,
                encrypted: true,
            },
        ];
        let extents = [
            super::super::layout::Extent {
                start: 2048,
                size: 1048576,
            },
            super::super::layout::Extent {
                start: 1050624,
                size: 4096000,
            },
        ];
        let script = build_script(TableType::Gpt, &parts, &extents);
        assert!(script.starts_with("label: gpt\n"));
        assert!(
            script.contains("start=2048, size=1048576, type=C12A7328-F81F-11D2-BA4B-00A0C93EC93B")
        );
        // Encrypted root keeps the ROLE guid — the DPS-researched rule.
        assert!(script.contains("type=4F68BCE3-E8CD-4DB1-96E7-FBCAF984B709"));
    }

    /// MBR scripts mark the root bootable and use the legacy type
    /// bytes — the firmware-visible contract of the legacy path.
    #[test]
    fn mbr_script_marks_root_bootable() {
        let parts = vec![
            PartitionPlan {
                size_bytes: 512 * 1024 * 1024,
                role: PartitionRole::Root,
                filesystem: None,
                mountpoint: None,
                encrypted: false,
            },
            PartitionPlan {
                size_bytes: 512 * 1024 * 1024,
                role: PartitionRole::Swap,
                filesystem: None,
                mountpoint: None,
                encrypted: false,
            },
        ];
        let extents = [
            super::super::layout::Extent {
                start: 2048,
                size: 1048576,
            },
            super::super::layout::Extent {
                start: 1050624,
                size: 1048576,
            },
        ];
        let script = build_script(TableType::Mbr, &parts, &extents);
        assert!(script.starts_with("label: dos\n"));
        assert!(
            script.contains("type=83, bootable"),
            "root bootable: {script}"
        );
        assert!(script.contains("type=82\n"), "swap not bootable: {script}");
    }
}
