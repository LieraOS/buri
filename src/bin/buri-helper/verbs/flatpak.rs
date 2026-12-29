// Copyright (C) Jörg Schröder
//! The `install_flatpak` verb — the channel for software the
//! distribution deliberately keeps out of the base distribution's
//! package flow. The documented case: an application whose apt
//! package would drag in foreign base-distribution kernels or a
//! desktop stack the distribution does not want on its systems.
//! Flatpak carries its own runtime and never touches the host
//! package graph — that separation is exactly why the distribution
//! chose this channel.
//!
//! Production truth behind the mechanism: installing flatpaks inside
//! a chroot is what image builders do — elementary OS builds its
//! pre-installed flatpaks exactly this way. As root, `--system`
//! installs run in-process without the system helper daemon, and
//! current flatpak versions tolerate the absence of a system bus
//! for the checks that do not apply here. What can still fail is
//! the network or the remote — which is why this verb verifies
//! rather than assumes, and why the orchestrator treats the channel
//! as best-effort exactly like the other addition channels.
//!
//! The remote truth: the flathub remote is expected to exist in the
//! target because the distribution configured it in the live system
//! — the copied system inherits it. If it is absent anyway, the verb
//! adds it idempotently rather than failing a user choice over an
//! infrastructure detail.

use buri::protocol::verb::InstallFlatpakArgs;

use crate::chroot::ChrootEnv;
use crate::dispatch::{VerbError, VerbResult};

/// Flathub application id shape — reverse-DNS, at least three
/// components, the character law of the D-Bus names flatpak ids
/// follow: letters of BOTH cases, digits, dash, underscore — and
/// no leading digit in any component. Uppercase is not sloppy
/// tolerance but ecosystem reality: com.github.tchx84.Flatseal and
/// com.visualstudio.Code are real upstream ids, and refusing them
/// would refuse the channel's actual content. Anything outside
/// this shape is not an application id; flatpak itself would
/// refuse it, but a verb never passes input downstream it has not
/// judged.
fn valid_app_id(id: &str) -> bool {
    let parts: Vec<&str> = id.split('.').collect();
    parts.len() >= 3
        && parts.iter().all(|part| {
            !part.is_empty()
                && !part.chars().next().expect("nonempty").is_ascii_digit()
                && part
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        })
}

/// Execute the install_flatpak verb.
pub fn install_flatpak(args: &InstallFlatpakArgs) -> VerbResult {
    if !valid_app_id(&args.app_id) {
        return Err(VerbError::new(
            "flatpak.appid",
            format!(
                "'{}' is not a reverse-DNS application id shape",
                args.app_id
            ),
        ));
    }

    let chroot = ChrootEnv::enter()?;

    // flatpak must exist inside the target — the distribution either
    // ships it or this channel cannot exist. Absence is a
    // configuration truth, not a runtime failure.
    chroot
        .run("sh", &["-c", "command -v flatpak"])
        .map_err(|_| {
            VerbError::new(
                "flatpak.missing",
                "flatpak is not installed in the target — the distribution must ship it to use this channel".into(),
            )
        })?;

    // TLS ground truth: flatpak fetches over https from inside the
    // target. Without the CA bundle that fetch dies in curl's
    // cryptic vocabulary — judged here instead, because absence is
    // again a distribution truth, not a runtime failure.
    chroot
        .run("sh", &["-c", "test -s /etc/ssl/certs/ca-certificates.crt"])
        .map_err(|_| {
            VerbError::new(
                "flatpak.cacerts",
                "no CA certificate bundle in the target — the distribution must ship ca-certificates to use this channel".into(),
            )
        })?;

    // The flathub remote — expected from the copied system, ensured
    // idempotently because a missing remote is infrastructure, not
    // a user-facing failure.
    let remotes = chroot
        .run("flatpak", &["remotes", "--system", "--columns=name"])
        .map(|out| String::from_utf8_lossy(&out.stdout).to_string())
        .unwrap_or_default();
    if !remotes.lines().any(|line| line.trim() == "flathub") {
        chroot
            .run(
                "flatpak",
                &[
                    "remote-add",
                    "--if-not-exists",
                    "--system",
                    "flathub",
                    "https://flathub.org/repo/flathub.flatpakrepo",
                ],
            )
            .map_err(|e| {
                VerbError::new(
                    "flatpak.remote",
                    format!("cannot add the flathub remote: {e}"),
                )
            })?;
    }

    // The installation — noninteractive, system-wide, exactly the
    // shape image builders use.
    chroot
        .run_env(
            "flatpak",
            &[
                "install",
                "-y",
                "--noninteractive",
                "--system",
                "flathub",
                &args.app_id,
            ],
            &[("LC_ALL", "C")],
        )
        .map_err(|e| {
            VerbError::new(
                "flatpak.install",
                format!(
                    "flatpak install of '{}' failed (network? app id exists?): {e}",
                    args.app_id
                ),
            )
        })?;

    // Verification — exit codes are claims, the installation
    // database is truth.
    chroot
        .run("flatpak", &["info", "--system", &args.app_id])
        .map_err(|e| {
            VerbError::new(
                "flatpak.verify",
                format!(
                    "'{}' not installed after the install pass reported success: {e}",
                    args.app_id
                ),
            )
        })?;

    serde_json::to_value(serde_json::json!({
        "installed": args.app_id,
    }))
    .map_err(|e| VerbError::new("flatpak.encode", e.to_string()))
}
