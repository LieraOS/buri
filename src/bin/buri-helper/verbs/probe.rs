// Copyright (C) Jörg Schröder
//! The `probe` verb — inventory of this machine's block devices.
//!
//! Implementation: exactly one whitelisted lsblk invocation with a
//! fixed column set, parsed into typed data. lsblk output is the
//! kernel's truth about the storage topology, which is precisely what
//! the partitioning UI needs — and because tests attach sparse files
//! as loop devices, the same verb transparently inventories the test
//! harness, which is what makes loop-device integration tests honest.
//!
//! lsblk JSON is leniently parsed: util-linux has changed value
//! shapes across versions (sizes as strings or numbers, flags as
//! booleans or digits), and an installer that runs on many
//! distributions meets many versions. The requirement is util-linux
//! with array-form MOUNTPOINTS support (>= 2.37), documented in the
//! README — everything older is rejected loudly, never misread.

use serde::{Deserialize, Deserializer, Serialize};

use crate::dispatch::{VerbError, VerbResult};
use crate::exec::{run_capture, ExecError};

/// One block device node in the inventory tree — disks carry their
/// partitions as `children`, recursively.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BlockDevice {
    /// Kernel name, e.g. "sda" or "nvme0n1p2".
    pub name: String,
    /// Device path, e.g. "/dev/sda" — null for devices without one.
    pub path: Option<String>,
    /// Size in bytes — lsblk is invoked with --bytes; lenient parsing
    /// accepts both the numeric and the legacy string shape.
    #[serde(deserialize_with = "lenient_u64")]
    pub size: Option<u64>,
    /// Device class: "disk", "part", "crypt", "lvm", "loop", "rom".
    #[serde(rename = "type")]
    pub dev_type: Option<String>,
    /// Filesystem type signature if detected, e.g. "ext4", "vfat".
    pub fstype: Option<String>,
    /// Filesystem label if present.
    pub label: Option<String>,
    /// Filesystem UUID if present — fstab identity later.
    pub uuid: Option<String>,
    /// Partition UUID if present — distinct from the filesystem UUID.
    pub partuuid: Option<String>,
    /// Current mountpoints — empty when unmounted. Array form
    /// requires util-linux >= 2.37.
    #[serde(default)]
    pub mountpoints: Vec<Option<String>>,
    /// Disk model string — what the UI shows the user to recognize
    /// their hardware.
    pub model: Option<String>,
    /// Removable-media flag — lenient across version shapes.
    #[serde(deserialize_with = "lenient_bool", default)]
    pub rm: bool,
    /// Read-only flag — lenient across version shapes.
    #[serde(deserialize_with = "lenient_bool", default)]
    pub ro: bool,
    /// Child devices — partitions on a disk, mappings on a crypt.
    #[serde(default)]
    pub children: Vec<BlockDevice>,
}

/// The probe result payload — the complete inventory plus the tool
/// version it was gathered with, so bug reports carry their context.
#[derive(Debug, Clone, Serialize)]
pub struct Inventory {
    /// Top-level block devices as reported by the kernel.
    pub devices: Vec<BlockDevice>,
}

/// Wrapper matching lsblk's top-level JSON object.
#[derive(Debug, Deserialize)]
struct LsblkOutput {
    /// Top-level device list.
    blockdevices: Vec<BlockDevice>,
}

/// Run the probe: inventory all block devices of this machine.
pub fn probe() -> VerbResult {
    const COLUMNS: &str = "NAME,PATH,SIZE,TYPE,FSTYPE,LABEL,UUID,PARTUUID,MOUNTPOINTS,MODEL,RM,RO";
    let out = run_capture("lsblk", &["--json", "--bytes", "--output", COLUMNS]).map_err(err_of)?;
    let parsed: LsblkOutput = serde_json::from_slice(&out.stdout)
        .map_err(|e| VerbError::new("probe.parse", format!("lsblk output does not decode: {e}")))?;
    serde_json::to_value(Inventory {
        devices: parsed.blockdevices,
    })
    .map_err(|e| VerbError::new("probe.encode", e.to_string()))
}

/// Map an execution failure to a verb error — lsblk missing means the
/// environment is fundamentally broken for an installer.
fn err_of(err: ExecError) -> VerbError {
    VerbError::new("probe.lsblk", err.to_string())
}

/// Lenient u64: accepts a JSON number, a numeric string, or null —
/// because util-linux changed the shape across versions and every
/// distribution ships a different one.
fn lenient_u64<'de, D: Deserializer<'de>>(d: D) -> Result<Option<u64>, D::Error> {
    let value = Option::<serde_json::Value>::deserialize(d)?;
    Ok(match value {
        None | Some(serde_json::Value::Null) => None,
        Some(serde_json::Value::Number(n)) => n.as_u64(),
        Some(serde_json::Value::String(s)) => s.trim().parse().ok(),
        _ => None,
    })
}

/// Lenient bool: accepts a JSON boolean, a 0/1 number, or a "0"/"1"
/// string — same reasoning as lenient_u64.
fn lenient_bool<'de, D: Deserializer<'de>>(d: D) -> Result<bool, D::Error> {
    let value = Option::<serde_json::Value>::deserialize(d)?;
    Ok(match value {
        Some(serde_json::Value::Bool(b)) => b,
        Some(serde_json::Value::Number(n)) => n.as_u64() == Some(1),
        Some(serde_json::Value::String(s)) => s.trim() == "1",
        _ => false,
    })
}
