// Copyright (C) Jörg Schröder
//! The additions chapter of the installation sequence — everything
//! package-shaped that lands in the copied system after the
//! subtraction pass and before initramfs and bootloader. The
//! ordering truths documented on the sequence module bind here:
//! removal first (nothing is updated on its way out), then the
//! optional update pass, then every addition — repository software,
//! medium bundles, upstream downloads, flatpaks — because everything
//! built afterwards compiles against the final environment.
//!
//! Failure law of this chapter, uniform on purpose: the subtraction
//! pass is FATAL (a system carrying software the user deselected is
//! a lie), every addition is best-effort with an honest warning
//! (the tested system without one addition is a working system,
//! and a flaky network or a missing bundle must never destroy a
//! finished installation). The report names exactly what did not
//! land.

use buri::client::client::HelperClient;
use buri::protocol::verb::{InstallMediumDebsArgs, RemovePackagesArgs, SoftwareArgs, Verb};

use super::plan::PlanSnapshot;
use super::{call, UiMessage, UiSender};

/// Run the whole additions chapter.
pub fn run_additions(
    plan: &PlanSnapshot,
    client: &mut HelperClient,
    sender: &UiSender,
) -> Result<(), String> {
    let s = crate::ui::i18n::for_lang(&plan.ui_language);
    let step = |text: &str| {
        let _ = sender.send(UiMessage::Step(text.to_string()));
        let _ = sender.send(UiMessage::Log(format!("→ {text}")));
    };
    let warn = |text: &str| {
        let _ = sender.send(UiMessage::Log(format!("⚠ {text}")));
    };

    // The subtraction pass — before any addition, so the removal can
    // never eat a dependency an addition just installed.
    if !plan.remove_packages.is_empty() {
        step(s.step_remove);
        match call(
            client,
            Verb::RemovePackages(RemovePackagesArgs {
                packages: plan.remove_packages.clone(),
            }),
            sender,
        ) {
            Ok(result) => {
                let removed = result["removed"].as_array().map(|a| a.len()).unwrap_or(0);
                let _ = sender.send(UiMessage::Log(format!("  {removed} packages removed")));
            }
            Err(e) => return Err(format!("removal pass failed: {e}")),
        }
    }

    // The update pass — opted into by the user, offered by the
    // distribution. Best-effort exactly as the medium bundles below:
    // a system carrying the tested versions is a working system, and
    // a flaky network must never destroy a finished installation.
    // The warning names the consequence honestly — the first boot
    // will offer the same updates again.
    if plan.install_updates {
        step(s.step_updates);
        match call(client, Verb::SystemUpdate, sender) {
            Ok(result) => {
                let upgraded = result["upgraded"].as_u64().unwrap_or(0);
                let remaining = result["upgradable_after"].as_u64().unwrap_or(0);
                let _ = sender.send(UiMessage::Log(format!(
                    "  {upgraded} packages updated, {remaining} held back or remaining"
                )));
            }
            Err(e) => warn(&format!(
                "system update pass failed: {e} — the installed system carries the tested versions; the update manager will offer the same updates after first boot"
            )),
        }
    }

    // Repository software — rare in practice: most distributions ship
    // everything in the image. When nothing is selected, the verb
    // never runs.
    if !plan.apt_install.is_empty() {
        step(s.step_software_additional);
        call(
            client,
            Verb::Software(SoftwareArgs {
                apt_packages: plan.apt_install.clone(),
                deb_files: vec![],
            }),
            sender,
        )?;
    }

    // The medium bundles — driver, kernel, software. Their failure
    // degrades the system, it does not destroy it: reported loudly,
    // installation continues, final report carries the truth.
    if let Some(dir) = &plan.driver_medium_dir {
        step(s.step_drivers);
        if let Err(e) = call(
            client,
            Verb::InstallMediumDebs(InstallMediumDebsArgs {
                directory: dir.clone(),
            }),
            sender,
        ) {
            warn(&format!(
                "graphics driver installation failed: {e} — the system will use the open driver stack"
            ));
        }
    }
    if let Some(dir) = &plan.kernel_medium_dir {
        step(s.step_kernel);
        if let Err(e) = call(
            client,
            Verb::InstallMediumDebs(InstallMediumDebsArgs {
                directory: dir.clone(),
            }),
            sender,
        ) {
            warn(&format!(
                "kernel variant installation failed: {e} — the standard kernel stays"
            ));
        }
    }
    for dir in &plan.software_medium_dirs {
        step(s.step_software_medium);
        if let Err(e) = call(
            client,
            Verb::InstallMediumDebs(InstallMediumDebsArgs {
                directory: dir.clone(),
            }),
            sender,
        ) {
            warn(&format!("software bundle installation failed: {e}"));
        }
    }

    // The upstream downloads — GitHub releases and flatpaks. Same
    // best-effort truth as the medium bundles: the system is complete
    // without them, the report names what did not land, and a flaky
    // network must never destroy a finished installation.
    for (repo, asset_match, entry_id) in &plan.github_installs {
        step(s.step_software_download);
        if let Err(e) = call(
            client,
            Verb::InstallGithubRelease(buri::protocol::verb::InstallGithubReleaseArgs {
                repo: repo.clone(),
                asset_match: asset_match.clone(),
            }),
            sender,
        ) {
            warn(&format!(
                "download of '{entry_id}' from github '{repo}' failed: {e} — install it after first boot"
            ));
        }
    }
    for app_id in &plan.flatpak_installs {
        step(s.step_software_flatpak);
        if let Err(e) = call(
            client,
            Verb::InstallFlatpak(buri::protocol::verb::InstallFlatpakArgs {
                app_id: app_id.clone(),
            }),
            sender,
        ) {
            warn(&format!(
                "flatpak installation of '{app_id}' failed: {e} — install it after first boot"
            ));
        }
    }

    Ok(())
}
