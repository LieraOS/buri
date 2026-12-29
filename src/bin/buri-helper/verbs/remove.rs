// Copyright (C) Jörg Schröder
//! The `remove_packages` verb — the subtraction half of the install.
//! The copied system carries everything the live system carried;
//! whatever the user deselected and whatever the live scaffolding no
//! longer needs leaves the system here. Removal is local truth —
//! apt needs no network to remove, so this verb deliberately does
//! NOT carry resolver configuration over: fewer moving parts, fewer
//! things to restore, fewer ways to leave the target inconsistent.
//!
//! The removal runs in two passes because that is how Debian package
//! truth works: the explicit remove takes the named packages and
//! their reverse dependencies, the autoremove afterwards collects
//! the orphaned leaves. One without the other either leaves the
//! system full of orphans (no autoremove) or cannot express what
//! the user meant (autoremove alone removes nothing).

use buri::protocol::verb::RemovePackagesArgs;

use crate::chroot::ChrootEnv;
use crate::dispatch::{VerbError, VerbResult};

/// The fixed helper-owned target root.
const TARGET_ROOT: &str = "/run/buri/target";

/// Debian package-name shape — the same validation the software verb
/// applies, duplicated small rather than exported across module trees:
/// lowercase, digits, plus, dash, dot, never starting with a dash,
/// because argument vectors must never read as options.
fn valid_package_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('-')
        && name.chars().all(|c| {
            c.is_ascii_lowercase() || c.is_ascii_digit() || c == '+' || c == '-' || c == '.'
        })
        && name
            .chars()
            .next()
            .map(|c| c.is_ascii_alphanumeric())
            .unwrap_or(false)
}

/// Execute the remove_packages verb.
pub fn remove_packages(args: &RemovePackagesArgs) -> VerbResult {
    if args.packages.is_empty() {
        return Err(VerbError::new(
            "remove.empty",
            "empty package list — a removal that removes nothing must never be run".into(),
        ));
    }
    for name in &args.packages {
        if !valid_package_name(name) {
            return Err(VerbError::new(
                "remove.name",
                format!("invalid package name '{name}' — Debian shape is lowercase/digit/+/-/."),
            ));
        }
    }
    let target = std::path::Path::new(TARGET_ROOT);
    if !target.join("usr/bin/dpkg").exists() && !target.join("bin/dpkg").exists() {
        return Err(VerbError::new(
            "remove.target",
            format!("{TARGET_ROOT} carries no dpkg — not an assembled system tree"),
        ));
    }

    let chroot = ChrootEnv::enter()?;

    // Only packages that actually exist in the target are passed to
    // apt — removal lists name what the live system MIGHT carry, and
    // apt-get remove fails hard on unknown names, which would make a
    // correct deselection impossible just because the build changed.
    let present: Vec<&str> = args
        .packages
        .iter()
        .filter(|name| package_installed(&chroot, name))
        .map(|name| name.as_str())
        .collect();
    let skipped: Vec<&str> = args
        .packages
        .iter()
        .filter(|name| !package_installed(&chroot, name))
        .map(|name| name.as_str())
        .collect();

    let mut removed: Vec<String> = Vec::new();
    if !present.is_empty() {
        let mut remove_args: Vec<&str> = vec!["remove", "-y"];
        remove_args.extend(present.iter().copied());
        chroot
            .run_env(
                "apt-get",
                &remove_args,
                &[("DEBIAN_FRONTEND", "noninteractive")],
            )
            .map_err(|e| VerbError::new("remove.apt", format!("apt-get remove failed: {e}")))?;
        removed.extend(present.iter().map(|s| s.to_string()));
    }

    // The orphan sweep — autoremove collects what the explicit removal
    // orphaned. Its failure is not fatal to the removal itself, but a
    // failure here is reported honestly rather than swallowed: the
    // difference between a clean system and a explained one.
    let autoremove_ok = chroot
        .run_env(
            "apt-get",
            &["autoremove", "-y", "--purge"],
            &[("DEBIAN_FRONTEND", "noninteractive")],
        )
        .is_ok();

    // Verification, same discipline as everywhere in this codebase:
    // exit codes are claims, dpkg state is truth. Every removed
    // package must now query as absent-or-deconfigured.
    let mut still_present: Vec<String> = Vec::new();
    for name in &removed {
        if package_installed(&chroot, name) {
            still_present.push(name.clone());
        }
    }
    if !still_present.is_empty() {
        return Err(VerbError::new(
            "remove.verify",
            format!(
                "packages still installed after removal: {}",
                still_present.join(", ")
            ),
        ));
    }

    serde_json::to_value(serde_json::json!({
        "removed": removed,
        "skipped_not_installed": skipped,
        "autoremove_ok": autoremove_ok,
    }))
    .map_err(|e| VerbError::new("remove.encode", e.to_string()))
}

/// dpkg truth inside the target: is this package installed and
/// configured? dpkg-query exits nonzero for absent AND for
/// config-files-only leftovers — both count as removed here.
fn package_installed(chroot: &ChrootEnv, name: &str) -> bool {
    chroot
        .run("dpkg-query", &["-W", "-f=${db:Status-Status}", name])
        .map(|out| String::from_utf8_lossy(&out.stdout).trim() == "installed")
        .unwrap_or(false)
}
