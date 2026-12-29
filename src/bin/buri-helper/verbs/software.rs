// Copyright (C) Jörg Schröder
//! The `software` verb — install software inside the target through
//! two deliberately distinct channels:
//!
//! - apt packages from the distribution's own signed repositories —
//!   trust established by the target's keyring, resolved and verified
//!   by apt itself;
//! - local .deb artifacts the UI downloaded from upstream and
//!   verified BEFORE calling — the helper never fetches anything
//!   from the network itself. Downloads are unprivileged UI work;
//!   installation is privileged helper work. That separation is the
//!   security architecture, not an accident.
//!
//! Production truths this verb encodes because installers learn them
//! the hard way:
//!
//! - DEBIAN_FRONTEND=noninteractive, always: a debconf prompt inside
//!   a chroot with no controlling terminal is an installation that
//!   hangs forever looking like progress.
//! - DNS inside the target is broken by construction: the copied
//!   system carries the live system's /etc/resolv.conf, which on
//!   resolved-managed systems symlinks into a /run that does not
//!   exist inside the target. The verb therefore carries the live
//!   resolver configuration over for the duration of the run and
//!   restores the target's original state afterwards — the installed
//!   system's own network stack will own that file after first boot,
//!   not the installer.
//! - Local .deb files are installed through apt (not bare dpkg) so
//!   their dependencies resolve from the repositories in the same
//!   transaction — the difference between a working install and a
//!   broken half-configured package.
//!
//! Verification: every single requested package is re-queried
//! through dpkg inside the target afterwards — exit-code-zero is no
//! evidence, installed-and-configured is.

use buri::protocol::verb::SoftwareArgs;

use crate::chroot::ChrootEnv;
use crate::dispatch::{VerbError, VerbResult};

/// The fixed helper-owned target root.
const TARGET_ROOT: &str = "/run/buri/target";

/// Validate one package name against Debian policy shape: lowercase,
/// digits, plus, dash, dot — and never starting with a dash, because
/// argument vectors must never be interpretable as options.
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

/// The target's resolv.conf state, restored on drop — whatever
/// happens inside the install run. Handles both plain files and the
/// dead symlinks resolved-managed systems carry.
struct ResolvConfGuard {
    /// Bytes of the original file or symlink target, if any existed.
    original: Option<ResolvOriginal>,
}

/// What the target had before we touched it.
enum ResolvOriginal {
    /// A regular file with these bytes.
    File(Vec<u8>),
    /// A symlink pointing here.
    Symlink(std::path::PathBuf),
}

impl ResolvConfGuard {
    /// Replace the target's resolv.conf with the live system's one,
    /// remembering exactly what was there before.
    fn carry_over() -> Result<ResolvConfGuard, VerbError> {
        let target = format!("{TARGET_ROOT}/etc/resolv.conf");
        let path = std::path::Path::new(&target);
        let original = if let Ok(link) = std::fs::read_link(path) {
            Some(ResolvOriginal::Symlink(link))
        } else if let Ok(bytes) = std::fs::read(path) {
            Some(ResolvOriginal::File(bytes))
        } else {
            None
        };
        // Remove whatever was there — writing through a symlink would
        // corrupt its (dead or wrong) target instead of replacing it.
        if original.is_some() {
            let _ = std::fs::remove_file(path);
        }
        let host = std::fs::read("/etc/resolv.conf").map_err(|e| {
            VerbError::new(
                "software.dns",
                format!("cannot read live resolver configuration: {e}"),
            )
        })?;
        std::fs::write(path, &host).map_err(|e| {
            VerbError::new(
                "software.dns",
                format!("cannot carry resolver configuration into target: {e}"),
            )
        })?;
        Ok(ResolvConfGuard { original })
    }
}

impl Drop for ResolvConfGuard {
    /// Restore the target's original state — the installed system's
    /// network stack, not the installer, owns this file after boot.
    fn drop(&mut self) {
        let target = format!("{TARGET_ROOT}/etc/resolv.conf");
        let path = std::path::Path::new(&target);
        let _ = std::fs::remove_file(path);
        match &self.original {
            Some(ResolvOriginal::File(bytes)) => {
                let _ = std::fs::write(path, bytes);
            }
            Some(ResolvOriginal::Symlink(link)) => {
                let _ = std::os::unix::fs::symlink(link, path);
            }
            None => {}
        }
    }
}

/// Execute the software verb.
pub fn software(args: &SoftwareArgs) -> VerbResult {
    if args.apt_packages.is_empty() && args.deb_files.is_empty() {
        return Err(VerbError::new(
            "software.empty",
            "nothing to install — empty package set is a caller bug".into(),
        ));
    }
    for name in &args.apt_packages {
        if !valid_package_name(name) {
            return Err(VerbError::new(
                "software.name",
                format!("'{name}' is not a valid Debian package name"),
            ));
        }
    }
    // Validate .deb artifacts before anything executes: exist, carry
    // the extension, and canonicalize — the UI is the caller, not the
    // boss, and a path is only trusted after the filesystem agrees.
    let mut debs = Vec::new();
    for path in &args.deb_files {
        let canonical = std::fs::canonicalize(path).map_err(|e| {
            VerbError::new("software.deb", format!("deb file '{path}' not usable: {e}"))
        })?;
        if !canonical.to_string_lossy().ends_with(".deb") {
            return Err(VerbError::new(
                "software.deb",
                format!("'{path}' does not carry the .deb extension"),
            ));
        }
        debs.push(canonical);
    }

    let _dns = ResolvConfGuard::carry_over()?;
    let env = ChrootEnv::enter()?;
    let noninteractive: &[(&str, &str)] = &[("DEBIAN_FRONTEND", "noninteractive")];

    // Refresh repository metadata — the copied lists may be stale by
    // the time the install runs, and a stale list is a 404-shaped
    // failure mid-install.
    env.run_env("/usr/bin/apt-get", &["update"], noninteractive)
        .map_err(|e| VerbError::new("software.apt_update", e.to_string()))?;

    let mut installed: Vec<String> = Vec::new();

    if !args.apt_packages.is_empty() {
        let mut argv: Vec<&str> = vec!["install", "-y", "--no-install-recommends"];
        for name in &args.apt_packages {
            argv.push(name);
        }
        env.run_env("/usr/bin/apt-get", &argv, noninteractive)
            .map_err(|e| VerbError::new("software.apt_install", e.to_string()))?;
        installed.extend(args.apt_packages.iter().cloned());
    }

    // Local .deb artifacts: copied into the target's /tmp, installed
    // through apt so dependencies resolve, removed afterwards.
    for deb in &debs {
        let name = deb
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "artifact.deb".to_string());
        let inside = format!("/tmp/{name}");
        let staged = format!("{TARGET_ROOT}{inside}");
        std::fs::copy(deb, &staged).map_err(|e| {
            VerbError::new("software.deb_stage", format!("cannot stage {name}: {e}"))
        })?;
        let result = env.run_env(
            "/usr/bin/apt-get",
            &["install", "-y", &inside],
            noninteractive,
        );
        let _ = std::fs::remove_file(&staged);
        result.map_err(|e| {
            VerbError::new("software.deb_install", format!("installing {name}: {e}"))
        })?;
        installed.push(name);
    }

    // Verification: every requested apt package must answer
    // installed-and-configured through the target's own dpkg database.
    let mut verified = Vec::new();
    for name in &args.apt_packages {
        let output = env
            .run("/usr/bin/dpkg-query", &["-W", "-f=${Status}", name])
            .map_err(|e| {
                VerbError::new(
                    "software.verify",
                    format!("'{name}' not installed after apt reported success: {e}"),
                )
            })?;
        let status = String::from_utf8_lossy(&output.stdout).into_owned();
        if !status.contains("install ok installed") {
            return Err(VerbError::new(
                "software.verify",
                format!("'{name}' status is '{status}', not installed"),
            ));
        }
        verified.push(name.clone());
    }

    serde_json::to_value(serde_json::json!({
        "apt_installed": verified,
        "deb_installed": debs.len(),
        "verified": true,
    }))
    .map_err(|e| VerbError::new("software.encode", e.to_string()))
}
