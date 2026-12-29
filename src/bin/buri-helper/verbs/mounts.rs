// Copyright (C) Jörg Schröder
//! The mount verbs — assemble the target system tree.
//!
//! Design decisions, documented because they are security-relevant:
//! - The target root is a FIXED helper-owned path under /run. /run is
//!   tmpfs: the assembly vanishes with the boot, no stale half-installed
//!   trees can survive into a next boot, and no caller-controlled path
//!   ever enters a mount invocation — traversal is impossible by
//!   construction, not by filtering.
//! - The verb takes the plan-shaped mountpoint ("/", "/home",
//!   "/boot/efi") and maps it under the target root. Ordering (root
//!   before nested mounts) is the orchestrator's responsibility —
//!   the verb is deliberately primitive.
//! - The filesystem type is not passed: mount detects it through
//!   libblkid, and the format verb already verified what is there.
//!   Detection keeps one less place where intent and reality could
//!   silently diverge.
//! - Verification is kernel truth: after mounting, /proc/mounts must
//!   show exactly this source at exactly this target.

use buri::protocol::verb::{MountArgs, UnmountArgs};

use crate::blockdev;
use crate::dispatch::{VerbError, VerbResult};
use crate::exec::run_capture;
use crate::tools::tool;

/// The fixed helper-owned target root — see module documentation.
pub(crate) const TARGET_ROOT: &str = "/run/buri/target";

/// Execute the mount verb.
pub fn mount(args: &MountArgs) -> VerbResult {
    let target = map_mountpoint(&args.mountpoint)?;
    let canonical = blockdev::canonical_block_device(&args.device)?;
    blockdev::require_format_target(&canonical)?;
    blockdev::require_unused(&canonical)?;

    std::fs::create_dir_all(&target).map_err(|e| {
        VerbError::new("mount.mkdir", format!("cannot create target {target}: {e}"))
    })?;
    let mount_bin = tool("mount")?;
    let source = canonical.to_string_lossy().into_owned();
    run_capture(
        mount_bin.to_str().expect("utf8 tool path"),
        &[&source, &target],
    )
    .map_err(|e| VerbError::new("mount.exec", e.to_string()))?;

    verify_mounted(&source, &target)?;
    serde_json::to_value(serde_json::json!({
        "device": source,
        "target": target,
        "verified": true,
    }))
    .map_err(|e| VerbError::new("mount.encode", e.to_string()))
}

/// Execute the unmount verb.
pub fn unmount(args: &UnmountArgs) -> VerbResult {
    let target = map_mountpoint(&args.mountpoint)?;
    if !is_mounted(&target) {
        return Err(VerbError::new(
            "unmount.absent",
            format!("{target} is not mounted"),
        ));
    }
    let umount_bin = tool("umount")?;
    run_capture(umount_bin.to_str().expect("utf8 tool path"), &[&target])
        .map_err(|e| VerbError::new("unmount.exec", e.to_string()))?;
    if is_mounted(&target) {
        return Err(VerbError::new(
            "unmount.verify",
            format!("{target} still mounted after umount"),
        ));
    }
    serde_json::to_value(serde_json::json!({
        "target": target,
        "unmounted": true,
        "verified": true,
    }))
    .map_err(|e| VerbError::new("unmount.encode", e.to_string()))
}

/// Map the plan-shaped mountpoint onto the target root, rejecting
/// everything that could escape it. "/" maps to the root itself;
/// anything else must be a clean absolute-style relative path without
/// parent references — validated component by component, because
/// string prefix tricks are how traversal bugs are born.
fn map_mountpoint(mountpoint: &str) -> Result<String, VerbError> {
    if mountpoint == "/" {
        return Ok(TARGET_ROOT.to_string());
    }
    let stripped = mountpoint.strip_prefix('/').ok_or_else(|| {
        VerbError::new(
            "mount.path",
            format!("mountpoint '{mountpoint}' must be absolute-shaped"),
        )
    })?;
    if stripped.is_empty()
        || stripped
            .split('/')
            .any(|part| part.is_empty() || part == "." || part == "..")
    {
        return Err(VerbError::new(
            "mount.path",
            format!("mountpoint '{mountpoint}' contains illegal path components"),
        ));
    }
    Ok(format!("{TARGET_ROOT}/{stripped}"))
}

/// Kernel truth: is anything mounted at this exact target?
fn is_mounted(target: &str) -> bool {
    mount_table().any(|(_, mp)| mp == target)
}

/// Kernel truth verification: exactly this source at exactly this target.
fn verify_mounted(source: &str, target: &str) -> Result<(), VerbError> {
    let found = mount_table().any(|(src, mp)| {
        mp == target
            && std::path::Path::new(&src)
                .canonicalize()
                .map(|c| c.to_string_lossy() == source)
                .unwrap_or(false)
    });
    if found {
        Ok(())
    } else {
        Err(VerbError::new(
            "mount.verify",
            format!("{target} not mounted from {source} after mount — kernel truth disagrees"),
        ))
    }
}

/// Iterate (source, mountpoint) pairs from /proc/mounts — kernel
/// truth, unescaped only where the format needs it (spaces and
/// control characters are octal-escaped in the format; mountpoints
/// this installer creates never contain them, but honesty is cheap).
pub(crate) fn mount_table() -> impl Iterator<Item = (String, String)> {
    let content = std::fs::read_to_string("/proc/mounts").unwrap_or_default();
    content
        .lines()
        .filter_map(|line| {
            let mut parts = line.split_whitespace();
            let source = parts.next()?.to_string();
            let target = parts.next()?.replace("\\040", " ");
            Some((source, target))
        })
        .collect::<Vec<_>>()
        .into_iter()
}
