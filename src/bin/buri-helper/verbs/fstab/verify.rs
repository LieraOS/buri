// Copyright (C) Jörg Schröder
//! Verification of fstab entries against kernel and blkid truth.
//!
//! The design contract: the generated fstab describes the machine as
//! it observably IS, never as the client claims it to be. Every entry
//! must pass four independent proofs before its line is written:
//!
//! 1. device truth — the partition exists as a block device;
//! 2. filesystem truth — blkid on the filesystem carrier (the mapping
//!    for encrypted partitions, the partition itself otherwise)
//!    reports exactly the type the plan declares;
//! 3. assembly truth — mounted roles are mounted at exactly their
//!    plan mountpoint under the target root in /proc/mounts, sourced
//!    from exactly this carrier. An entry that fails this is not part
//!    of this install, and a fstab describing foreign disks is a
//!    boot-breaking lie;
//! 4. container truth — for encrypted entries, the device-mapper
//!    slaves in sysfs prove the mapping really sits on the claimed
//!    partition (no tool output parsing: pure kernel truth), and
//!    blkid reads the outer container UUID for crypttab.
//!
//! UUIDs are resolved here, never accepted from input — the client
//! has no channel to influence what the files reference.

use std::path::Path;

use buri::plan::types::PartitionRole;
use buri::protocol::verb::FstabEntry;

use crate::blockdev;
use crate::dispatch::VerbError;
use crate::exec::run_capture;
use crate::tools::tool;

use super::render::{blkid_type_of, CrypttabLine};

/// Everything proven about one entry — the input material for line
/// construction.
pub struct Proven {
    /// UUID of the filesystem as blkid reports it on the carrier.
    pub fs_uuid: String,
    /// crypttab material when the partition is encrypted.
    pub crypt: Option<CrypttabLine>,
}

/// Prove one entry completely or fail loudly with a precise code.
pub fn prove_entry(entry: &FstabEntry) -> Result<Proven, VerbError> {
    prove_shape_coherence(entry)?;
    let partition = blockdev::canonical_block_device(&entry.device)?;
    blockdev::require_partition(&partition)?;

    // Coherence of the encryption claim in both directions — a plan
    // fragment contradicting its mapping field is nonsense input.
    match (entry.partition.encrypted, &entry.mapping) {
        (true, None) => {
            return Err(VerbError::new(
                "fstab.coherence",
                format!(
                    "{} is marked encrypted but carries no mapping name",
                    entry.device
                ),
            ));
        }
        (false, Some(_)) => {
            return Err(VerbError::new(
                "fstab.coherence",
                format!(
                    "{} carries a mapping name but is not marked encrypted",
                    entry.device
                ),
            ));
        }
        _ => {}
    }

    // The filesystem carrier: the mapping for encrypted partitions,
    // the partition itself otherwise.
    let (carrier, crypt) = if entry.partition.encrypted {
        let name = entry.mapping.as_ref().expect("coherence checked above");
        crate::verbs::luks::validate_name(name)?;
        let mapper = format!("/dev/mapper/{name}");
        let dm = blockdev::canonical_block_device(&mapper)?;
        prove_container_chain(&dm, &partition, name)?;
        let outer_uuid = blkid_value(&partition, "UUID").ok_or_else(|| {
            VerbError::new(
                "fstab.uuid",
                format!(
                    "{} carries no container UUID — is it really LUKS?",
                    entry.device
                ),
            )
        })?;
        (
            dm,
            Some(CrypttabLine {
                mapping: name.clone(),
                uuid: outer_uuid,
            }),
        )
    } else {
        (partition.clone(), None)
    };

    // Filesystem truth — blkid on the carrier must agree with the
    // declared type. Swap partitions carry no mountable filesystem;
    // their truth is the swap signature itself.
    let expected = match entry.partition.role {
        PartitionRole::Swap => "swap",
        _ => blkid_type_of(entry.partition.filesystem.ok_or_else(|| {
            VerbError::new(
                "fstab.coherence",
                format!(
                    "{} declares a mountable role without a filesystem",
                    entry.device
                ),
            )
        })?),
    };
    let actual = blkid_value(&carrier, "TYPE").ok_or_else(|| {
        VerbError::new(
            "fstab.type",
            format!(
                "{} carries no filesystem signature at all",
                carrier.display()
            ),
        )
    })?;
    if actual != expected {
        return Err(VerbError::new(
            "fstab.type",
            format!(
                "{}: plan declares {expected} but blkid sees {actual}",
                carrier.display()
            ),
        ));
    }

    // Assembly truth for mounted roles — the carrier must be mounted
    // at exactly the plan mountpoint under the target root.
    if entry.partition.role != PartitionRole::Swap {
        let mountpoint = entry.partition.mountpoint.as_ref().ok_or_else(|| {
            VerbError::new(
                "fstab.coherence",
                format!(
                    "{} declares a mountable role without a mountpoint",
                    entry.device
                ),
            )
        })?;
        prove_mounted(&carrier, mountpoint)?;
    }

    let fs_uuid = blkid_value(&carrier, "UUID").ok_or_else(|| {
        VerbError::new(
            "fstab.uuid",
            format!("{} exposes no filesystem UUID", carrier.display()),
        )
    })?;

    Ok(Proven { fs_uuid, crypt })
}

/// Role/filesystem/mountpoint coherence — re-proven helper-side for
/// every entry, because the helper never trusts the client's homework:
/// a swap or bios-boot fragment carrying a filesystem or a mountpoint
/// is nonsense input, as is a mounted role missing either. Without
/// this check a contradictory fragment would be silently classified
/// by whichever field the logic looks at first — the exact shape of
/// lie a fstab writer must refuse.
fn prove_shape_coherence(entry: &FstabEntry) -> Result<(), VerbError> {
    let has_fs = entry.partition.filesystem.is_some();
    let has_mp = entry.partition.mountpoint.is_some();
    let coherent = match entry.partition.role {
        PartitionRole::Swap | PartitionRole::BiosBoot => !has_fs && !has_mp,
        _ => has_fs && has_mp,
    };
    if coherent {
        Ok(())
    } else {
        Err(VerbError::new(
            "fstab.coherence",
            format!(
                "{}: role {:?} contradicts filesystem/mountpoint presence",
                entry.device, entry.partition.role
            ),
        ))
    }
}

/// Read one blkid value for a device — the thin trusted-tool wrapper,
/// returning None when blkid finds nothing rather than erroring, so
/// callers phrase absence in their own error vocabulary.
fn blkid_value(device: &Path, tag: &str) -> Option<String> {
    let blkid = tool("blkid").ok()?;
    let out = run_capture(
        blkid.to_str().expect("utf8 tool path"),
        &["-o", "value", "-s", tag, &device.to_string_lossy()],
    )
    .ok()?;
    let value = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if value.is_empty() {
        None
    } else {
        Some(value)
    }
}

/// Container truth: the dm device's sysfs slaves must contain exactly
/// the claimed partition. This is kernel truth with zero parsing —
/// /sys/class/block/dm-N/slaves/ holds kernel names of the real
/// backing devices, and a LUKS2-on-partition mapping has exactly one.
fn prove_container_chain(dm: &Path, partition: &Path, name: &str) -> Result<(), VerbError> {
    let dm_name = blockdev::kernel_name(dm)?;
    let part_name = blockdev::kernel_name(partition)?;
    let slaves_dir = Path::new("/sys/class/block").join(&dm_name).join("slaves");
    let slaves: Vec<String> = std::fs::read_dir(&slaves_dir)
        .map_err(|e| {
            VerbError::new(
                "fstab.container",
                format!("cannot read {}: {e}", slaves_dir.display()),
            )
        })?
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    if slaves.len() == 1 && slaves[0] == part_name {
        Ok(())
    } else {
        Err(VerbError::new(
            "fstab.container",
            format!(
                "mapping {name} sits on {:?} — not on the claimed partition {part_name}",
                slaves
            ),
        ))
    }
}

/// Assembly truth: exactly this carrier mounted at exactly the
/// target-rooted mountpoint, read from /proc/mounts. The same mapping
/// rules as the mount verbs apply — no caller-controlled absolute
/// paths, ever. Validation is strip-then-split, component by
/// component: string prefix tricks are how traversal bugs are born.
fn prove_mounted(carrier: &Path, mountpoint: &str) -> Result<(), VerbError> {
    let target = map_target(mountpoint)?;
    let mounts = std::fs::read_to_string("/proc/mounts").unwrap_or_default();
    let found = mounts.lines().any(|line| {
        let mut parts = line.split_whitespace();
        let source = parts.next().unwrap_or("");
        let mp = parts.next().unwrap_or("");
        mp == target
            && Path::new(source)
                .canonicalize()
                .map(|c| c == carrier)
                .unwrap_or(false)
    });
    if found {
        Ok(())
    } else {
        Err(VerbError::new(
            "fstab.assembly",
            format!(
                "{} is not mounted at {target} — the entry is not part of this install",
                carrier.display()
            ),
        ))
    }
}

/// Map the plan-shaped mountpoint onto the target root — the same
/// rules the mount verbs enforce, duplicated deliberately small
/// rather than coupled across module trees.
fn map_target(mountpoint: &str) -> Result<String, VerbError> {
    if mountpoint == "/" {
        return Ok(super::TARGET_ROOT.to_string());
    }
    let stripped = mountpoint.strip_prefix('/').ok_or_else(|| {
        VerbError::new(
            "fstab.path",
            format!("mountpoint '{mountpoint}' must be absolute-shaped"),
        )
    })?;
    if stripped.is_empty()
        || stripped
            .split('/')
            .any(|part| part.is_empty() || part == "." || part == "..")
    {
        return Err(VerbError::new(
            "fstab.path",
            format!("mountpoint '{mountpoint}' contains illegal path components"),
        ));
    }
    Ok(format!("{}/{stripped}", super::TARGET_ROOT))
}
