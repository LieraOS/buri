// Copyright (C) Jörg Schröder
//! The `system_update` verb — the optional freshness pass: when the
//! user asked for it, the installed system receives every update the
//! configured repositories carry, so the first boot does not greet
//! the user with a stale system and an update manager full of noise.
//!
//! Ordering truths this verb relies on, documented because they are
//! the reason it is safe:
//!
//! - It runs AFTER the subtraction pass: updating packages that are
//!   about to be removed would be wasted work, and removal lists are
//!   cheaper to apply to old versions than to new ones.
//! - It runs BEFORE drivers, kernel variants and software bundles:
//!   everything built afterwards (DKMS modules most of all) compiles
//!   against the final, updated environment, and no addition ever
//!   lands on a stale base.
//! - It runs BEFORE initramfs and bootloader: both boot-critical
//!   steps must see the system exactly as it will boot.
//!
//! What it deliberately does NOT do:
//!
//! - No autoremove afterwards. The copied system is the tested live
//!   system; its packages were put there deliberately, and an
//!   orphan-sweep against a system the user never managed is not
//!   this verb's truth to enforce. The subtraction pass runs its own
//!   autoremove for exactly the removals it performed.
//! - No pinning, no holds, no filtering. The repositories configured
//!   inside the system decide what updates exist — the distribution's
//!   own packages carry names the base distribution does not know,
//!   so they are unreachable for replacement BY CONSTRUCTION, not by
//!   protection. A package that must never update must not be
//!   visible to the configured repositories, and that is the
//!   distribution's packaging decision, not the installer's.
//!
//! Failure semantics: apt failure IS the verb's failure, but the
//! orchestrator treats the whole pass as best-effort — a system
//! carrying the tested versions is a working system, and a flaky
//! network must never destroy a finished installation.
//!
//! Verification honesty: there is no parseable "fully updated" state
//! — phased updates hold packages back deliberately, so zero
//! remaining upgrades is not a claim apt will always fulfill. What
//! this verb reports is the measured truth: how many packages the
//! dist-upgrade actually moved (before/after simulation difference)
//! and how many remain — both computed with LC_ALL=C so the parse
//! target is the stable apt format, never a localization.

use crate::chroot::ChrootEnv;
use crate::dispatch::{VerbError, VerbResult};

/// The fixed helper-owned target root — same constant as everywhere.
const TARGET_ROOT: &str = "/run/buri/target";

/// The environment every apt invocation here runs under: noninteractive
/// is the installer default, LC_ALL=C makes the simulation output the
/// stable machine-parseable format regardless of the target's locale.
const APT_ENV: &[(&str, &str)] = &[("DEBIAN_FRONTEND", "noninteractive"), ("LC_ALL", "C")];

/// Execute the system_update verb.
pub fn system_update() -> VerbResult {
    let target = std::path::Path::new(TARGET_ROOT);
    if !target.join("usr/bin/dpkg").exists() && !target.join("bin/dpkg").exists() {
        return Err(VerbError::new(
            "update.target",
            format!("{TARGET_ROOT} carries no dpkg — not an assembled system tree"),
        ));
    }

    let chroot = ChrootEnv::enter()?;

    // Refresh the repository metadata first — everything else measures
    // against this. Its failure IS the verb's failure: without fresh
    // metadata a dist-upgrade is a no-op pretending to be an update,
    // and silent staleness is exactly the lie this feature exists to
    // prevent. Offline, this is where the honest failure surfaces.
    chroot
        .run_env("apt-get", &["update"], APT_ENV)
        .map_err(|e| {
            VerbError::new(
                "update.refresh",
                format!("apt-get update failed (no network? repository unreachable?): {e}"),
            )
        })?;

    let before = simulated_upgrades(&chroot);

    // The upgrade itself — full dist-upgrade semantics, because a mere
    // upgrade that refuses to install new dependencies is the half
    // truth that leaves systems half-updated. Debian's conffile
    // questions are answered by DEBIAN_FRONTEND=noninteractive with
    // the default, which on a system the user has not customized yet
    // is the correct answer.
    chroot
        .run_env("apt-get", &["dist-upgrade", "-y"], APT_ENV)
        .map_err(|e| {
            VerbError::new(
                "update.upgrade",
                format!("apt-get dist-upgrade failed: {e}"),
            )
        })?;

    let after = simulated_upgrades(&chroot);

    serde_json::to_value(serde_json::json!({
        "upgradable_before": before,
        "upgradable_after": after,
        "upgraded": before.saturating_sub(after),
    }))
    .map_err(|e| VerbError::new("update.encode", e.to_string()))
}

/// Count the packages a simulated dist-upgrade would move — the
/// measurable form of "how stale is this system". apt prints
/// "N upgraded, M newly installed, ..." as its summary line; with
/// LC_ALL=C that shape is a stable interface. Both numbers count:
/// an update that needs a new dependency moves the system too.
fn simulated_upgrades(chroot: &ChrootEnv) -> u64 {
    let output = match chroot.run_env("apt-get", &["-s", "dist-upgrade"], APT_ENV) {
        Ok(out) => out,
        Err(_) => return 0,
    };
    let text = String::from_utf8_lossy(&output.stdout);
    for line in text.lines() {
        let mut total: u64 = 0;
        let mut matched = false;
        for part in line.split(',') {
            let part = part.trim();
            if let Some(num) = part.strip_suffix("upgraded").map(str::trim) {
                if let Ok(n) = num.parse::<u64>() {
                    total += n;
                    matched = true;
                }
            } else if let Some(num) = part.strip_suffix("newly installed").map(str::trim) {
                if let Ok(n) = num.parse::<u64>() {
                    total += n;
                    matched = true;
                }
            }
        }
        if matched {
            return total;
        }
    }
    0
}
