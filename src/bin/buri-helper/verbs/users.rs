// Copyright (C) Jörg Schröder
//! The `users` verb — create the accounts of the install inside the
//! target system.
//!
//! Security contract, documented because passwords flow here:
//! - Passwords never touch a command line — they are piped to
//!   chpasswd's stdin inside the chroot, the same discipline the
//!   LUKS verbs keep with cryptsetup. /proc of any process never
//!   shows them.
//! - The full input batch is validated BEFORE the first useradd:
//!   login names against the account rules the plan validation
//!   already states (re-proven, never trusted), display names
//!   against gecos injection — a colon or newline in a gecos field
//!   is a passwd-file format attack, not a display name.
//! - useradd itself is the account-collision oracle: it fails loudly
//!   on existing names, and the failure is reported with the exact
//!   account it concerns. Creation is per-user sequential; a
//!   mid-batch failure surfaces precisely instead of hiding.
//! - Sudo membership is the only group decision: on a logind-managed
//!   desktop system device access comes from session ACLs, not from
//!   legacy group memberships — cargo-culting cdrom/floppy/dip
//!   memberships into a modern system is superstition, not security.
//!
//! Verification is readback truth: after everything, /etc/passwd must
//! carry each account with its shell, and /etc/shadow must carry a
//! real hash (neither locked "!" nor empty) for every account that
//! received a password.

use buri::plan::types::UserPlan;
use buri::plan::validate::valid_login_name;
use buri::protocol::verb::UsersArgs;

use crate::chroot::ChrootEnv;
use crate::dispatch::{VerbError, VerbResult};

/// The fixed helper-owned target root.
const TARGET_ROOT: &str = "/run/buri/target";

/// Execute the users verb.
pub fn users(args: &UsersArgs) -> VerbResult {
    validate_batch(args)?;

    let env = ChrootEnv::enter()?;

    // Create accounts — each useradd is a fixed argv with the account
    // fields as data arguments.
    for user in &args.users {
        let mut argv: Vec<&str> = vec!["-m", "-s", "/bin/bash", "-c", &user.full_name];
        if user.sudo {
            argv.extend(["-G", "sudo"]);
        }
        argv.push(&user.name);
        env.run("/usr/sbin/useradd", &argv).map_err(|e| {
            VerbError::new(
                "users.create",
                format!("useradd failed for '{}': {e}", user.name),
            )
        })?;
    }

    // Passwords in one piped batch — the chpasswd line format is
    // "name:password" per line, read from stdin by design.
    let mut batch = String::new();
    for user in &args.users {
        batch.push_str(&format!("{}:{}\n", user.name, user.password));
    }
    if let Some(root_pw) = &args.root_password {
        batch.push_str(&format!("root:{root_pw}\n"));
    }
    env.run_stdin("/usr/sbin/chpasswd", &[], batch.as_bytes())
        .map_err(|e| VerbError::new("users.password", e.to_string()))?;

    // Readback verification — passwd shape and shadow hashes.
    verify_accounts(&args.users, args.root_password.is_some())?;

    serde_json::to_value(serde_json::json!({
        "created": args.users.len(),
        "root_account": args.root_password.is_some(),
        "verified": true,
    }))
    .map_err(|e| VerbError::new("users.encode", e.to_string()))
}

/// Validate the entire batch before anything is created.
fn validate_batch(args: &UsersArgs) -> Result<(), VerbError> {
    if args.users.is_empty() {
        return Err(VerbError::new(
            "users.empty",
            "no accounts given — an install without a login is broken".into(),
        ));
    }
    let mut seen: Vec<&str> = Vec::new();
    for user in &args.users {
        if !valid_login_name(&user.name) {
            return Err(VerbError::new(
                "users.name",
                format!("login name '{}' violates the account rules", user.name),
            ));
        }
        if seen.contains(&user.name.as_str()) || user.name == "root" {
            return Err(VerbError::new(
                "users.duplicate",
                format!(
                    "account '{}' is duplicated or collides with a system account",
                    user.name
                ),
            ));
        }
        seen.push(&user.name);
        if user.full_name.contains(':') || user.full_name.contains('\n') {
            return Err(VerbError::new(
                "users.gecos",
                format!(
                    "display name of '{}' contains gecos-hostile characters",
                    user.name
                ),
            ));
        }
        if user.password.is_empty() {
            return Err(VerbError::new(
                "users.password",
                format!("account '{}' has an empty password", user.name),
            ));
        }
        if user.password.contains('\n') || user.password.contains(':') {
            return Err(VerbError::new(
                "users.password",
                format!(
                    "password of '{}' contains characters hostile to the chpasswd format",
                    user.name
                ),
            ));
        }
    }
    if let Some(root_pw) = &args.root_password {
        if root_pw.is_empty() || root_pw.contains('\n') || root_pw.contains(':') {
            return Err(VerbError::new(
                "users.password",
                "root password is empty or format-hostile".into(),
            ));
        }
    }
    Ok(())
}

/// Readback truth: passwd lines and shadow hashes as written.
fn verify_accounts(users: &[UserPlan], root_expected: bool) -> Result<(), VerbError> {
    let passwd = std::fs::read_to_string(format!("{TARGET_ROOT}/etc/passwd"))
        .map_err(|e| VerbError::new("users.verify", format!("passwd unreadable: {e}")))?;
    let shadow = std::fs::read_to_string(format!("{TARGET_ROOT}/etc/shadow"))
        .map_err(|e| VerbError::new("users.verify", format!("shadow unreadable: {e}")))?;

    let check = |name: &str| -> Result<(), VerbError> {
        let passwd_line = passwd
            .lines()
            .find(|l| l.starts_with(&format!("{name}:")))
            .ok_or_else(|| VerbError::new("users.verify", format!("{name} missing from passwd")))?;
        if !passwd_line.ends_with(":/bin/bash") && !passwd_line.contains(":/bin/bash") {
            return Err(VerbError::new(
                "users.verify",
                format!("{name} does not carry /bin/bash in passwd"),
            ));
        }
        let hash = shadow
            .lines()
            .find(|l| l.starts_with(&format!("{name}:")))
            .and_then(|l| l.split(':').nth(1))
            .unwrap_or("");
        if hash.is_empty() || hash == "!" || hash == "*" {
            return Err(VerbError::new(
                "users.verify",
                format!("{name} carries no real password hash in shadow"),
            ));
        }
        Ok(())
    };

    for user in users {
        check(&user.name)?;
    }
    if root_expected {
        check("root")?;
    }
    Ok(())
}
