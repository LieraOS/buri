// Copyright (C) Jörg Schröder
//! The shared .deb-bundle installation mechanism — used by every
//! channel whose artifacts end up as .deb files: the distribution's
//! medium bundles exactly like upstream downloads. One mechanism,
//! one verification discipline, one place where the production
//! ordering lives — copied implementations of dpkg/apt sequences
//! are how installers diverge into unreproducible failures.
//!
//! The mechanism, in the shape LieraOS proved in production:
//!
//! 1. the .debs are staged into the target — the outside world is
//!    not reachable from inside the chroot and must not be;
//! 2. if any artifact is a 32-bit (i386) package, the i386
//!    architecture is added first;
//! 3. dpkg installs everything in one invocation;
//! 4. apt-get -f install resolves whatever the artifacts depend on;
//! 5. dkms autoinstall retries any module build postinst skipped;
//! 6. verification reads the package names out of the artifacts
//!    themselves — file names are not package names — and proves
//!    every one installed through dpkg-query;
//! 7. the staging area is removed by the caller whatever the outcome.

use crate::chroot::ChrootEnv;
use crate::dispatch::{VerbError, VerbResult};

/// The fixed helper-owned target root.
pub const TARGET_ROOT: &str = "/run/buri/target";

/// Staging directory inside the target — under /var/cache where
/// package material conventionally lives.
pub const STAGE_DIR: &str = "var/cache/buri-medium-debs";

/// Debian package file name shape — ends in .deb, no dashes up front,
/// no path separators by construction (read from a directory listing).
pub fn valid_deb_name(name: &str) -> bool {
    name.ends_with(".deb") && !name.starts_with('-') && !name.contains('/')
}

/// Install a host-side directory of .deb files into the target.
/// The caller owns staging cleanup so it is structurally
/// unavoidable there; this function owns everything from the copy
/// into the chroot up to verification.
pub fn install_staged_bundle(
    source_dir: &std::path::Path,
    stage_host: &std::path::Path,
    debs: &[String],
) -> VerbResult {
    for name in debs {
        std::fs::copy(source_dir.join(name), stage_host.join(name))
            .map_err(|e| VerbError::new("debbundle.copy", format!("cannot stage {name}: {e}")))?;
    }
    let staged: Vec<String> = debs
        .iter()
        .map(|name| format!("/{STAGE_DIR}/{name}"))
        .collect();

    let chroot = ChrootEnv::enter()?;

    // Multiarch when a 32-bit artifact is present — detectable from
    // the file names, no guessing.
    if debs.iter().any(|name| name.ends_with("_i386.deb")) {
        chroot
            .run("dpkg", &["--add-architecture", "i386"])
            .map_err(|e| {
                VerbError::new("debbundle.multiarch", format!("adding i386 failed: {e}"))
            })?;
    }

    let mut dpkg_args: Vec<&str> = vec!["-i"];
    dpkg_args.extend(staged.iter().map(|s| s.as_str()));
    let dpkg_result = chroot.run_env("dpkg", &dpkg_args, &[("DEBIAN_FRONTEND", "noninteractive")]);

    // apt -f install resolves the dependencies — best effort shape
    // exactly as the proven production mechanism: dpkg failing on
    // first pass is normal when dependencies configure afterwards.
    let fix_result = chroot.run_env(
        "apt-get",
        &["-f", "install", "-y"],
        &[("DEBIAN_FRONTEND", "noninteractive")],
    );

    if dpkg_result.is_err() {
        // One more chance in the exact production order: configure
        // everything half-configured before judging.
        let _ = chroot.run_env(
            "dpkg",
            &["--configure", "-a"],
            &[("DEBIAN_FRONTEND", "noninteractive")],
        );
    }

    // dkms retry — presence of dkms decides, absence is a no-op.
    let dkms_ran = chroot.run("sh", &["-c", "command -v dkms"]).is_ok();
    if dkms_ran {
        let _ = chroot.run("dkms", &["autoinstall"]);
    }

    // Verification: every staged artifact's package must now report
    // installed — dpkg-deb reads the package name out of the artifact
    // itself, dpkg-query proves the target state. The artifact file
    // names are NOT trustworthy as package names.
    let mut failed: Vec<String> = Vec::new();
    for (name, staged_path) in debs.iter().zip(staged.iter()) {
        let package = chroot
            .run("dpkg-deb", &["-f", staged_path, "Package"])
            .ok()
            .map(|out| String::from_utf8_lossy(&out.stdout).trim().to_string());
        let Some(package) = package.filter(|p| !p.is_empty()) else {
            failed.push(format!("{name} (package name unreadable)"));
            continue;
        };
        let installed = chroot
            .run("dpkg-query", &["-W", "-f=${db:Status-Status}", &package])
            .map(|out| String::from_utf8_lossy(&out.stdout).trim() == "installed")
            .unwrap_or(false);
        if !installed {
            failed.push(package);
        }
    }

    if !failed.is_empty() {
        return Err(VerbError::new(
            "debbundle.verify",
            format!(
                "packages not installed after medium-deb installation: {} \
                 (dpkg pass: {}, apt -f pass: {})",
                failed.join(", "),
                if dpkg_result.is_ok() { "ok" } else { "failed" },
                if fix_result.is_ok() { "ok" } else { "failed" },
            ),
        ));
    }

    serde_json::to_value(serde_json::json!({
        "installed": debs,
        "dpkg_first_pass_ok": dpkg_result.is_ok(),
        "apt_fix_ok": fix_result.is_ok(),
        "dkms_ran": dkms_ran,
    }))
    .map_err(|e| VerbError::new("debbundle.encode", e.to_string()))
}
