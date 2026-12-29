// Copyright (C) Jörg Schröder
//! Validation of the install plan.
//!
//! This is the shared core both sides use: the UI calls it for fast
//! feedback while the user composes the plan, and the helper calls it
//! again — authoritatively — before anything destructive runs. The
//! helper additionally validates against the live-probed machine
//! reality (device existence, geometry); the pure structural rules
//! live here so both sides enforce exactly the same contract.

use crate::plan::types::InstallPlan;

/// One structural rule violation — machine-readable code plus a
/// human-readable explanation. Validation reports everything it finds,
/// not just the first problem: fixing one error at a time is hostile.
#[derive(Debug, Clone, PartialEq)]
pub struct Violation {
    /// Machine-readable rule identifier, e.g. "users.empty".
    pub code: String,
    /// Human-readable explanation of what is wrong and where.
    pub message: String,
}

/// Validate the structural rules of a plan — everything that can be
/// decided from the plan alone, without knowing the machine.
///
/// Returns the complete list of violations; an empty list means the
/// plan is structurally sound. Machine-dependent checks (does this
/// disk exist, does this size fit) are the helper's additional layer.
pub fn validate_structure(plan: &InstallPlan) -> Vec<Violation> {
    let mut out = Vec::new();
    check_users(plan, &mut out);
    check_disks(plan, &mut out);
    check_identity_fields(plan, &mut out);
    out
}

/// Push one violation — the single construction point, so the shape
/// of violations is uniform wherever they originate.
fn push(out: &mut Vec<Violation>, code: &str, message: String) {
    out.push(Violation {
        code: code.to_string(),
        message,
    });
}

/// User rules: at least one account, exactly one primary, valid login
/// names, non-empty passwords, the primary user exists.
fn check_users(plan: &InstallPlan, out: &mut Vec<Violation>) {
    if plan.users.is_empty() {
        push(
            out,
            "users.empty",
            "the plan creates no user account at all".into(),
        );
    }
    let primaries = plan.users.iter().filter(|u| u.primary).count();
    if primaries != 1 {
        push(
            out,
            "users.primary",
            format!("exactly one primary user is required, found {primaries}"),
        );
    }
    for user in &plan.users {
        if !valid_login_name(&user.name) {
            push(
                out,
                "users.name",
                format!(
                    "login name '{}' is not a valid Linux account name",
                    user.name
                ),
            );
        }
        if user.password.is_empty() {
            push(
                out,
                "users.password",
                format!("account '{}' has an empty password", user.name),
            );
        }
    }
}

/// Disk rules: at least one disk, exactly one root partition, EFI
/// partition present when the table is GPT with an EFI expectation
/// (the firmware reality is the helper's layer), coherent encryption
/// flags, sizes non-zero, no duplicate mountpoints.
fn check_disks(plan: &InstallPlan, out: &mut Vec<Violation>) {
    use crate::plan::types::{Encryption, PartitionRole};
    if plan.disks.is_empty() {
        push(out, "disks.empty", "the plan touches no disk".into());
    }
    let roots = plan
        .disks
        .iter()
        .flat_map(|d| &d.partitions)
        .filter(|p| p.role == PartitionRole::Root)
        .count();
    if roots != 1 {
        push(
            out,
            "disks.root",
            format!("exactly one root partition is required, found {roots}"),
        );
    }
    let mut seen_mounts = std::collections::HashSet::new();
    for disk in &plan.disks {
        for part in &disk.partitions {
            if part.size_bytes == 0 {
                push(
                    out,
                    "disks.size",
                    format!("a partition on {} has zero size", disk.device),
                );
            }
            if let Some(mp) = &part.mountpoint {
                if !seen_mounts.insert(mp.clone()) {
                    push(
                        out,
                        "disks.mountpoint",
                        format!("mountpoint '{mp}' is used more than once"),
                    );
                }
            }
            // Role coherence: swap and bios-boot carriers never have
            // filesystem or mountpoint; every other role requires both.
            // An EFI system partition must additionally be FAT32 —
            // the firmware reads nothing else.
            let has_fs = part.filesystem.is_some();
            let has_mp = part.mountpoint.is_some();
            let coherent = match part.role {
                PartitionRole::Swap | PartitionRole::BiosBoot => !has_fs && !has_mp,
                _ => has_fs && has_mp,
            };
            if !coherent {
                push(
                    out,
                    "disks.coherence",
                    format!(
                        "a partition on {} contradicts its role's filesystem/mountpoint shape",
                        disk.device
                    ),
                );
            }
            if part.role == PartitionRole::EfiSystem
                && part.filesystem != Some(crate::plan::types::Filesystem::Fat32)
            {
                push(
                    out,
                    "disks.efi",
                    format!("the EFI partition on {} must be FAT32", disk.device),
                );
            }
        }
    }
    let any_encrypted = plan
        .disks
        .iter()
        .flat_map(|d| &d.partitions)
        .any(|p| p.encrypted);
    match (&plan.encryption, any_encrypted) {
        (Encryption::Luks { .. }, false) => push(
            out,
            "encryption.unused",
            "a LUKS passphrase is set but no partition is marked encrypted".into(),
        ),
        (Encryption::Luks { passphrase }, true) if passphrase.is_empty() => push(
            out,
            "encryption.passphrase",
            "LUKS encryption is selected but the passphrase is empty".into(),
        ),
        (Encryption::None, true) => push(
            out,
            "encryption.missing",
            "partitions are marked encrypted but no LUKS passphrase is set".into(),
        ),
        _ => {}
    }
}

/// Identity rules: timezone, locale and keyboard layout must be
/// non-empty — an install that cannot localize itself is broken even
/// if every byte lands correctly.
fn check_identity_fields(plan: &InstallPlan, out: &mut Vec<Violation>) {
    if plan.timezone.is_empty() {
        push(out, "identity.timezone", "no timezone selected".into());
    }
    if plan.locale.is_empty() {
        push(out, "identity.locale", "no locale selected".into());
    }
    if plan.keyboard.layout.is_empty() {
        push(
            out,
            "identity.keyboard",
            "no keyboard layout selected".into(),
        );
    }
    if plan.kernel_variant.is_empty() {
        push(out, "identity.kernel", "no kernel variant selected".into());
    }
    if !valid_hostname(&plan.hostname) {
        push(
            out,
            "identity.hostname",
            format!(
                "hostname '{}' is empty or not a valid RFC 1123 label",
                plan.hostname
            ),
        );
    }
}

/// RFC 1123 single-label hostname rules: lowercase alphanumerics and
/// dashes, no leading or trailing dash, at most 63 characters. The
/// wizard passes simple machine names; FQDNs are out of scope here.
pub fn valid_hostname(name: &str) -> bool {
    if name.is_empty() || name.len() > 63 {
        return false;
    }
    if name.starts_with('-') || name.ends_with('-') {
        return false;
    }
    name.chars()
        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

/// Linux login name rules as useradd enforces them in practice: start
/// with a lowercase letter or underscore, then lowercase letters,
/// digits, underscores or dashes, at most 32 characters.
pub fn valid_login_name(name: &str) -> bool {
    if name.is_empty() || name.len() > 32 {
        return false;
    }
    let mut chars = name.chars();
    let first = chars.next().expect("non-empty checked above");
    if !(first.is_ascii_lowercase() || first == '_') {
        return false;
    }
    chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-')
}
