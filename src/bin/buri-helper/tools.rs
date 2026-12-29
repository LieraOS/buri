// Copyright (C) Jörg Schröder
//! Tool resolution — where the helper finds the system tools.
//!
//! Tools are resolved exclusively in a fixed list of trusted system
//! directories, never through PATH. Reason: the helper runs as root,
//! and PATH is environment — whoever controls the environment would
//! control which binary executes. pkexec already scrubs the
//! environment, but defense in depth is cheap here and the property
//! then holds independent of how the helper was started. A missing
//! tool is a loud error at resolution time, never a surprise mid-run.

use std::path::{Path, PathBuf};

use crate::dispatch::VerbError;

/// Trusted directories in resolution order — merged-/usr layout first
/// because that is where every modern distribution puts these tools.
const TRUSTED_DIRS: &[&str] = &["/usr/sbin", "/sbin", "/usr/bin", "/bin"];

/// Resolve the absolute path of a trusted system tool.
///
/// The name must be a bare file name without slashes — anything else
/// is a programming error in the calling verb, not user input, so it
/// is reported as an internal failure rather than looked up.
pub fn tool(name: &str) -> Result<PathBuf, VerbError> {
    if name.contains('/') {
        return Err(VerbError::new(
            "internal.toolname",
            format!("tool name '{name}' must be a bare file name"),
        ));
    }
    for dir in TRUSTED_DIRS {
        let candidate = Path::new(dir).join(name);
        if candidate.is_file() {
            return Ok(candidate);
        }
    }
    Err(VerbError::new(
        "tool.missing",
        format!("required tool '{name}' not found in trusted system directories"),
    ))
}
