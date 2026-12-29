// Copyright (C) Jörg Schröder
//! Exclusion rules of the copy engine — what never crosses into the
//! installed system, and why.
//!
//! Two mechanisms work together here, and it matters not to confuse
//! them:
//! - the one-filesystem rule (in the walker) keeps pseudo-filesystems
//!   out automatically: /proc, /sys, devtmpfs-/dev, tmpfs-/run — and
//!   with it the install target itself, which lives under /run —
//!   are all different devices and are never descended into;
//! - THIS list covers what the device rule cannot: files that live on
//!   the root filesystem but belong to the live session's identity,
//!   not to the machine being born. Each entry carries its reason.

/// Exact paths (relative to the copy source root) that are skipped
/// entirely — neither copied nor recreated. Keep this list short and
/// honest: everything here must have a concrete correctness reason.
pub const EXCLUDED_PATHS: &[&str] = &[
    // The live session's machine identity must not replicate into
    // every installed machine — systemd generates a fresh one on
    // first boot when the file is absent.
    "etc/machine-id",
    // The dbus copy of the same identity.
    "var/lib/dbus/machine-id",
];

/// Path prefixes that are skipped with their whole subtree, for the
/// same class of reason: session-generated secrets and state that a
/// new machine must generate for itself.
pub const EXCLUDED_PREFIXES: &[&str] = &[
    // SSH host keys generated inside the live session. Sharing them
    // across installs would be a real security bug; openssh-server
    // regenerates missing host keys on first boot of the installed
    // system.
    "etc/ssh/ssh_host_",
];

/// Decide whether a source-root-relative path is excluded.
///
/// The path is relative and normalized by the walker (no leading
/// slash, no trailing slashes) — matching here is deliberately simple
/// and exact, because clever matching is where exclusion bugs live.
pub fn is_excluded(relative: &str) -> bool {
    if EXCLUDED_PATHS.contains(&relative) {
        return true;
    }
    EXCLUDED_PREFIXES
        .iter()
        .any(|prefix| relative.starts_with(prefix))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The identity files must never cross — pinned because removing
    /// them from the list is the kind of "simplification" that ships
    /// clones of one machine's identity to thousands.
    #[test]
    fn machine_identity_excluded() {
        assert!(is_excluded("etc/machine-id"));
        assert!(is_excluded("var/lib/dbus/machine-id"));
    }

    /// Host keys are prefix-matched — every key type covered at once.
    #[test]
    fn host_keys_excluded() {
        assert!(is_excluded("etc/ssh/ssh_host_rsa_key"));
        assert!(is_excluded("etc/ssh/ssh_host_ed25519_key.pub"));
    }

    /// Ordinary system content passes — the list must stay narrow.
    #[test]
    fn normal_paths_pass() {
        assert!(!is_excluded("etc/passwd"));
        assert!(!is_excluded("usr/bin/bash"));
        assert!(!is_excluded("etc/ssh/sshd_config"));
    }
}
