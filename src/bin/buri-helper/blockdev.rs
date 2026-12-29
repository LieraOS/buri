// Copyright (C) Jörg Schröder
//! Block device validation primitives — the safety layer every
//! destructive verb passes through before touching anything.
//!
//! These checks are the helper-side authoritative enforcement: the UI
//! may compute whatever it wants, the helper re-proves reality here.
//! The rules are deliberately strict in one direction — false
//! rejection annoys once, false acceptance destroys data once per
//! lifetime. Everything reads kernel truth from sysfs and /proc,
//! never cached state.

use std::os::unix::fs::FileTypeExt;
use std::path::{Path, PathBuf};

use crate::dispatch::VerbError;

/// Canonicalize a device path and verify it is genuinely a block
/// device. Canonicalizing first matters because /dev/disk/by-* links
/// are legitimate input, but the checks must run on the real node.
pub fn canonical_block_device(input: &str) -> Result<PathBuf, VerbError> {
    let path = Path::new(input);
    let canonical = path.canonicalize().map_err(|e| {
        VerbError::new(
            "device.missing",
            format!("device '{input}' cannot be resolved: {e}"),
        )
    })?;
    let meta = std::fs::metadata(&canonical).map_err(|e| {
        VerbError::new(
            "device.missing",
            format!("device '{input}' cannot be stat'd: {e}"),
        )
    })?;
    if !meta.file_type().is_block_device() {
        return Err(VerbError::new(
            "device.type",
            format!("'{input}' is not a block device"),
        ));
    }
    if !canonical.starts_with("/dev/") {
        return Err(VerbError::new(
            "device.path",
            format!("'{input}' resolves outside /dev — refusing"),
        ));
    }
    Ok(canonical)
}

/// The kernel name of a block device — basename of its canonical path.
pub fn kernel_name(canonical: &Path) -> Result<String, VerbError> {
    canonical
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .ok_or_else(|| VerbError::new("device.name", "device path has no basename".into()))
}

/// True when the device is a partition, decided by the kernel: a
/// partition has a `partition` file in its sysfs entry. Whole disks
/// do not, regardless of naming scheme — this works for sdX/nvme/loop
/// uniformly, unlike string guessing.
pub fn is_partition(name: &str) -> bool {
    Path::new("/sys/class/block")
        .join(name)
        .join("partition")
        .exists()
}

/// Require a whole disk — partitions are rejected, because writing a
/// partition table onto a partition is nonsense input.
pub fn require_whole_disk(canonical: &Path) -> Result<String, VerbError> {
    let name = kernel_name(canonical)?;
    if is_partition(&name) {
        return Err(VerbError::new(
            "device.whole",
            format!("'{}' is a partition, not a whole disk", canonical.display()),
        ));
    }
    Ok(name)
}

/// Require a partition — whole disks are rejected, because formatting
/// or otherwise filesystem-touching a whole disk is not an operation
/// this installer ever performs deliberately.
pub fn require_partition(canonical: &Path) -> Result<String, VerbError> {
    let name = kernel_name(canonical)?;
    if !is_partition(&name) {
        return Err(VerbError::new(
            "device.partition",
            format!("'{}' is not a partition", canonical.display()),
        ));
    }
    Ok(name)
}

/// Logical sector size of the device in bytes, from kernel truth.
pub fn logical_sector_size(name: &str) -> Result<u64, VerbError> {
    read_sysfs_u64(name, "queue/logical_block_size")
}

/// Device size in 512-byte units as the kernel reports it — sysfs
/// `size` is always counted in 512-byte units regardless of the
/// logical sector size (documented kernel behavior).
pub fn size_sectors(name: &str) -> Result<u64, VerbError> {
    read_sysfs_u64(name, "size")
}

/// Read one unsigned integer from a sysfs attribute of the device.
fn read_sysfs_u64(name: &str, attribute: &str) -> Result<u64, VerbError> {
    let path = Path::new("/sys/class/block").join(name).join(attribute);
    let text = std::fs::read_to_string(&path).map_err(|e| {
        VerbError::new(
            "device.sysfs",
            format!("cannot read {}: {e}", path.display()),
        )
    })?;
    text.trim().parse().map_err(|_| {
        VerbError::new(
            "device.sysfs",
            format!("{} does not parse as a number", path.display()),
        )
    })
}

/// Verify nothing of this device — neither itself nor any partition
/// on it — is currently mounted or active as swap.
///
/// This is the single most important safety check in the installer:
/// repartitioning or formatting a device in use is how installers
/// destroy the system they run on. The check reads /proc/mounts and
/// /proc/swaps — kernel truth, not udev cache — and compares
/// canonicalized mount sources, because mounts may name the device
/// through any of its /dev aliases.
pub fn require_unused(canonical: &Path) -> Result<(), VerbError> {
    let name = kernel_name(canonical)?;
    for source in mount_sources().into_iter().chain(swap_sources()) {
        let Ok(resolved) = Path::new(&source).canonicalize() else {
            continue;
        };
        if resolved == *canonical || is_partition_of(&resolved, canonical) {
            return Err(VerbError::new(
                "device.inuse",
                format!(
                    "'{}' is in use (mounted or active swap) — refusing destructive operation",
                    resolved.display()
                ),
            ));
        }
    }
    let _ = name;
    Ok(())
}

/// True when `candidate` is a partition of the disk `disk`, decided
/// through sysfs: a partition's sysfs entry is nested inside its
/// disk's entry.
fn is_partition_of(candidate: &Path, disk: &Path) -> bool {
    let (Some(cname), Some(dname)) = (candidate.file_name(), disk.file_name()) else {
        return false;
    };
    let sys_partition = Path::new("/sys/class/block")
        .join(dname.to_string_lossy().into_owned())
        .join(cname.to_string_lossy().into_owned());
    sys_partition.exists()
}

/// All mount source device paths from /proc/mounts.
fn mount_sources() -> Vec<String> {
    let Ok(content) = std::fs::read_to_string("/proc/mounts") else {
        return Vec::new();
    };
    content
        .lines()
        .filter_map(|line| line.split_whitespace().next())
        .filter(|src| src.starts_with("/dev/"))
        .map(str::to_string)
        .collect()
}

/// All active swap device paths from /proc/swaps.
fn swap_sources() -> Vec<String> {
    let Ok(content) = std::fs::read_to_string("/proc/swaps") else {
        return Vec::new();
    };
    content
        .lines()
        .skip(1)
        .filter_map(|line| line.split_whitespace().next())
        .filter(|src| src.starts_with("/dev/"))
        .map(str::to_string)
        .collect()
}

/// Enumerate the partition kernel-names of a disk, sorted by partition
/// number — read from sysfs, the kernel's own truth, rather than
/// string-computed from naming conventions. After a partition table
/// re-read the entries exist synchronously, because the kernel creates
/// them inside the scan itself.
pub fn partitions_of(disk_name: &str) -> Vec<String> {
    let dir = Path::new("/sys/class/block").join(disk_name);
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut numbered: Vec<(u64, String)> = entries
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            let part_file = entry.path().join("partition");
            if !part_file.exists() {
                return None;
            }
            let number = std::fs::read_to_string(part_file)
                .ok()?
                .trim()
                .parse()
                .ok()?;
            Some((number, name))
        })
        .collect();
    numbered.sort();
    numbered.into_iter().map(|(_, name)| name).collect()
}

/// True when the device is a device-mapper device — decided by the
/// presence of the dm control directory in its sysfs entry. dm-crypt
/// mappings (opened LUKS containers) are the dm devices this installer
/// formats; LVM volumes would pass the same test, which is honest:
/// they are legitimate format targets too, even if this installer
/// never creates them.
pub fn is_device_mapper(name: &str) -> bool {
    Path::new("/sys/class/block").join(name).join("dm").exists()
}

/// Require a valid format target — a partition or a device-mapper
/// device, never a whole disk. This is the acceptance rule of the
/// format verb after LUKS enters the picture: filesystems are created
/// either directly on partitions or on opened encrypted mappings.
pub fn require_format_target(canonical: &Path) -> Result<String, VerbError> {
    let name = kernel_name(canonical)?;
    if is_partition(&name) || is_device_mapper(&name) {
        return Ok(name);
    }
    Err(VerbError::new(
        "device.partition",
        format!(
            "'{}' is neither a partition nor a device-mapper device",
            canonical.display()
        ),
    ))
}
