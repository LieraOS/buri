// Copyright (C) Jörg Schröder
//! The LUKS verbs — container creation, open, close.
//!
//! Researched facts (cryptsetup 2.8.8 on the target platform,
//! verified against the real binary):
//! - LUKS2 is the default format; aes-xts-plain64 the default cipher
//!   — both are what distributions ship and what the kernel handles
//!   fastest, so no flags are needed beyond pinning the type;
//! - `--batch-mode` suppresses the interactive overwrite confirmation
//!   — required because there is no terminal here;
//! - `-d -` reads the passphrase from standard input — the only
//!   acceptable channel, because passphrases must never appear on a
//!   command line where /proc would expose them;
//! - `cryptsetup isLuks` is the authoritative container verification;
//! - after luksOpen the kernel publishes /dev/mapper/<name> — its
//!   existence as a block device is the verification, not the exit
//!   code alone.

use buri::protocol::verb::{LuksCloseArgs, LuksFormatArgs, LuksOpenArgs};

use crate::blockdev;
use crate::dispatch::{VerbError, VerbResult};
use crate::exec::{run_capture, run_stdin};
use crate::tools::tool;

/// Execute luks_format: create a LUKS2 container on a partition.
pub fn luks_format(args: &LuksFormatArgs) -> VerbResult {
    if args.passphrase.is_empty() {
        return Err(VerbError::new(
            "luks.passphrase",
            "empty passphrase refused".into(),
        ));
    }
    let canonical = blockdev::canonical_block_device(&args.device)?;
    blockdev::require_partition(&canonical)?;
    blockdev::require_unused(&canonical)?;

    let cryptsetup = tool("cryptsetup")?;
    let bin = cryptsetup.to_str().expect("utf8 tool path");
    let path_str = canonical.to_string_lossy().into_owned();
    run_stdin(
        bin,
        &[
            "luksFormat",
            "--type",
            "luks2",
            "--batch-mode",
            "-d",
            "-",
            &path_str,
        ],
        args.passphrase.as_bytes(),
    )
    .map_err(|e| VerbError::new("luks.format", e.to_string()))?;

    // Verification: the container must answer isLuks — a format that
    // does not verify is a claim, not a result.
    run_capture(bin, &["isLuks", &path_str]).map_err(|e| {
        VerbError::new(
            "luks.verify",
            format!("container failed isLuks verification: {e}"),
        )
    })?;
    serde_json::to_value(serde_json::json!({
        "device": path_str,
        "type": "luks2",
        "verified": true,
    }))
    .map_err(|e| VerbError::new("luks.encode", e.to_string()))
}

/// Execute luks_open: map the container to /dev/mapper/<name>.
pub fn luks_open(args: &LuksOpenArgs) -> VerbResult {
    validate_name(&args.name)?;
    if args.passphrase.is_empty() {
        return Err(VerbError::new(
            "luks.passphrase",
            "empty passphrase refused".into(),
        ));
    }
    let canonical = blockdev::canonical_block_device(&args.device)?;
    blockdev::require_partition(&canonical)?;

    // Opening a non-container produces cryptsetup's cryptic internal
    // error — check honestly first so the user gets the real reason.
    let cryptsetup = tool("cryptsetup")?;
    let bin = cryptsetup.to_str().expect("utf8 tool path");
    let path_str = canonical.to_string_lossy().into_owned();
    if run_capture(bin, &["isLuks", &path_str]).is_err() {
        return Err(VerbError::new(
            "luks.container",
            format!("'{path_str}' does not hold a LUKS container"),
        ));
    }
    let mapper = format!("/dev/mapper/{}", args.name);
    if std::path::Path::new(&mapper).exists() {
        return Err(VerbError::new(
            "luks.name",
            format!("mapping '{}' already exists", args.name),
        ));
    }
    run_stdin(
        bin,
        &["luksOpen", "-d", "-", &path_str, &args.name],
        args.passphrase.as_bytes(),
    )
    .map_err(|e| VerbError::new("luks.open", e.to_string()))?;

    // Verification through kernel truth: the mapping must exist as a
    // block device. A wrong passphrase never gets here — cryptsetup
    // exits non-zero before creating anything.
    let mapper_path = std::path::Path::new(&mapper);
    let is_block = mapper_path
        .metadata()
        .map(|m| std::os::unix::fs::FileTypeExt::is_block_device(&m.file_type()))
        .unwrap_or(false);
    if !is_block {
        return Err(VerbError::new(
            "luks.verify",
            format!("mapping {mapper} did not appear as a block device"),
        ));
    }
    serde_json::to_value(serde_json::json!({
        "device": path_str,
        "mapper": mapper,
        "verified": true,
    }))
    .map_err(|e| VerbError::new("luks.encode", e.to_string()))
}

/// Execute luks_close: remove the mapping. Refuses while in use —
/// closing a mounted mapping is how filesystems get corrupted.
pub fn luks_close(args: &LuksCloseArgs) -> VerbResult {
    validate_name(&args.name)?;
    let mapper = format!("/dev/mapper/{}", args.name);
    let canonical = blockdev::canonical_block_device(&mapper)?;
    blockdev::require_unused(&canonical)?;

    let cryptsetup = tool("cryptsetup")?;
    run_capture(
        cryptsetup.to_str().expect("utf8 tool path"),
        &["luksClose", &args.name],
    )
    .map_err(|e| VerbError::new("luks.close", e.to_string()))?;

    // Verification: the mapping must be gone.
    if std::path::Path::new(&mapper).exists() {
        return Err(VerbError::new(
            "luks.verify",
            format!("mapping {mapper} still exists after luksClose"),
        ));
    }
    serde_json::to_value(serde_json::json!({
        "mapper": mapper,
        "closed": true,
        "verified": true,
    }))
    .map_err(|e| VerbError::new("luks.encode", e.to_string()))
}

/// Mapping names become paths under /dev/mapper — the character set
/// is therefore restricted to what can never mean traversal or
/// trickery: alphanumerics, dash, underscore. cryptsetup itself is
/// lenient here, which is exactly why the helper must not be.
pub(crate) fn validate_name(name: &str) -> Result<(), VerbError> {
    let valid = !name.is_empty()
        && name.len() <= 64
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    if valid {
        Ok(())
    } else {
        Err(VerbError::new(
            "luks.name",
            format!(
                "mapping name '{name}' is invalid — alphanumerics, dash, underscore, 1-64 chars"
            ),
        ))
    }
}
