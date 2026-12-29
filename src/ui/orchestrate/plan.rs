// Copyright (C) Jörg Schröder
//! The plan snapshot — every wizard decision read once, every catalog
//! choice resolved into concrete names, before anything destructive
//! runs. Resolution is a plan-time act: the worker that installs must
//! never interpret catalogs, it executes resolutions. An entry the
//! configuration cannot resolve surfaces here, loudly, while the disk
//! is still untouched.

use buri::config::types::DistributionConfig;
use buri::plan::types::{KeyboardPlan, UserPlan};

use crate::ui::state::SharedState;

/// Everything the worker needs, owned and Send-safe.
pub struct PlanSnapshot {
    pub disk: String,
    pub encrypt: bool,
    pub luks_password: String,
    pub users: Vec<UserPlan>,
    pub root_password: Option<String>,
    pub keyboard: KeyboardPlan,
    pub ui_language: String,
    pub timezone: Option<String>,
    /// Absolute path of the squashfs to install — the system exactly
    /// as the user tested it.
    pub squashfs: String,
    /// Everything the subtraction pass removes: the distribution's
    /// live scaffolding, the medium's own removal list, and every
    /// shipped software entry the user deselected.
    pub remove_packages: Vec<String>,
    /// apt packages to install — non-shipped software entries the
    /// user selected, resolved from the distribution's own repos.
    pub apt_install: Vec<String>,
    /// Resolved medium directory of the chosen driver branch.
    pub driver_medium_dir: Option<String>,
    /// Resolved medium directory of the chosen kernel variant.
    pub kernel_medium_dir: Option<String>,
    /// Resolved medium directories of selected non-shipped software.
    pub software_medium_dirs: Vec<String>,
    /// GitHub-release downloads selected for installation —
    /// (repository, asset match, entry id for honest reporting).
    pub github_installs: Vec<(String, String, String)>,
    /// Flathub application ids selected for installation.
    pub flatpak_installs: Vec<String>,
    /// Whether the update pass runs — the user's wish ANDed with the
    /// distribution's offer: a distribution that does not offer the
    /// pass must never run it regardless of state content.
    pub install_updates: bool,
    /// Non-fatal warnings worth surfacing in the final report — a
    /// driver bundle configured but absent on the medium is exactly
    /// the case: the system still boots on open drivers, but silence
    /// would be a lie.
    pub warnings: Vec<String>,
}

/// Read the wizard state into the owned snapshot.
pub fn build_plan_snapshot(
    state: &SharedState,
    config: &DistributionConfig,
) -> Result<PlanSnapshot, String> {
    let st = state.borrow();
    let disk = st.target_disk.clone().ok_or("no target disk chosen")?;
    let encrypt = st.encrypt;
    let luks_password = if encrypt {
        st.luks_password
            .clone()
            .ok_or("encryption without passphrase")?
    } else {
        String::new()
    };
    if st.users.is_empty() {
        return Err("no user account specified".into());
    }
    let keyboard = st.keyboard.clone().ok_or("no keyboard layout chosen")?;

    let medium = config.install.medium.trim_end_matches('/');
    let squashfs = format!("{medium}/{}", config.install.squashfs);

    let mut remove_packages: Vec<String> = config.install.live_remove.clone();
    let mut warnings: Vec<String> = Vec::new();

    // The medium's own removal list — written by the image build,
    // sitting next to the squashfs. Missing is not an error: a build
    // without live-only extras writes no list.
    if config.install.honor_medium_remove_list {
        let squashfs_dir = std::path::Path::new(&squashfs)
            .parent()
            .map(|p| p.to_path_buf())
            .unwrap_or_default();
        let list_path = squashfs_dir.join("filesystem.packages-remove");
        if let Ok(content) = std::fs::read_to_string(&list_path) {
            for line in content.lines() {
                let name = line.trim();
                if !name.is_empty() {
                    remove_packages.push(name.to_string());
                }
            }
        }
    }

    // Software resolution — the subtraction semantics in concrete
    // form: shipped and NOT selected means remove; shipped and
    // selected means it simply stays; non-shipped and selected means
    // install through whatever channel the entry declares.
    let mut apt_install: Vec<String> = Vec::new();
    let mut software_medium_dirs: Vec<String> = Vec::new();
    let mut github_installs: Vec<(String, String, String)> = Vec::new();
    let mut flatpak_installs: Vec<String> = Vec::new();
    for category in &config.software_categories {
        for entry in &category.entries {
            let selected = st
                .software_selection
                .as_ref()
                .is_some_and(|sel| sel.contains(&(category.id.clone(), entry.id.clone())));
            if entry.shipped {
                if !selected {
                    remove_packages.extend(entry.remove_packages.iter().cloned());
                }
            } else if selected {
                apt_install.extend(entry.packages.iter().cloned());
                match (&entry.github_repo, &entry.github_asset_match) {
                    (Some(repo), Some(asset_match)) => github_installs.push((
                        repo.clone(),
                        asset_match.clone(),
                        entry.id.clone(),
                    )),
                    (None, None) => {}
                    _ => warnings.push(format!(
                        "software '{}' declares github_repo and github_asset_match only half —                          the download channel needs both, entry ignored",
                        entry.id
                    )),
                }
                if let Some(app_id) = &entry.flatpak {
                    flatpak_installs.push(app_id.clone());
                }
                if let Some(pattern) = &entry.medium_debs {
                    match resolve_medium_pattern(medium, pattern) {
                        Some(dir) => software_medium_dirs.push(dir),
                        None => warnings.push(format!(
                            "software '{}' declares medium debs '{}' but nothing matches on the medium",
                            entry.id, pattern
                        )),
                    }
                }
            }
        }
    }

    // Driver resolution — the branch the page decided, its medium
    // directory resolved while there is still time to say so.
    let mut driver_medium_dir = None;
    if let Some(branch_id) = &st.driver_branch {
        let branch = config
            .drivers
            .iter()
            .find(|b| &b.id == branch_id)
            .ok_or_else(|| format!("driver branch '{branch_id}' not in configuration"))?;
        apt_install.extend(branch.packages.iter().cloned());
        if let Some(pattern) = &branch.medium_debs {
            match resolve_medium_pattern(medium, pattern) {
                Some(dir) => driver_medium_dir = Some(dir),
                None => warnings.push(format!(
                    "driver branch '{branch_id}' declares medium debs '{pattern}' but nothing matches on the medium — \
                     the system will boot on the open driver stack"
                )),
            }
        }
    }

    // Kernel resolution — None means the image kernel stays, which is
    // the common case today. Repository packages of a variant fold
    // into the one apt channel — there is no second way to install.
    let mut kernel_medium_dir = None;
    if let Some(variant_id) = &st.kernel_variant {
        let variant = config
            .kernels
            .iter()
            .find(|k| &k.id == variant_id)
            .ok_or_else(|| format!("kernel variant '{variant_id}' not in configuration"))?;
        apt_install.extend(variant.packages.iter().cloned());
        if let Some(pattern) = &variant.medium_debs {
            match resolve_medium_pattern(medium, pattern) {
                Some(dir) => kernel_medium_dir = Some(dir),
                None => warnings.push(format!(
                    "kernel variant '{variant_id}' declares medium debs '{pattern}' but nothing matches on the medium — \
                     the standard kernel stays"
                )),
            }
        }
    }

    remove_packages.sort();
    remove_packages.dedup();
    apt_install.sort();
    apt_install.dedup();

    Ok(PlanSnapshot {
        disk,
        encrypt,
        luks_password,
        users: st.users.clone(),
        root_password: st.root_password.clone(),
        keyboard,
        ui_language: st.ui_language.clone().unwrap_or_else(|| "en".into()),
        timezone: st.timezone.clone(),
        squashfs,
        remove_packages,
        apt_install,
        driver_medium_dir,
        kernel_medium_dir,
        software_medium_dirs,
        github_installs,
        flatpak_installs,
        install_updates: st.install_updates && config.install.offer_updates,
        warnings,
    })
}

/// Resolve a medium glob pattern — the trailing-star shape the
/// distribution configuration uses ("liera-drivers/nvidia/580*"):
/// the newest matching directory wins, version-sorted numerically
/// exactly as the proven production mechanism does it. Anything
/// fancier than one trailing star is a configuration error answered
/// with absence, not with guesswork.
fn resolve_medium_pattern(medium: &str, pattern: &str) -> Option<String> {
    let (dir_part, prefix) = pattern.rsplit_once('/')?;
    if !prefix.ends_with('*') || prefix[..prefix.len() - 1].contains('*') {
        return None;
    }
    let prefix = &prefix[..prefix.len() - 1];
    let dir = format!("{medium}/{dir_part}");
    let entries = std::fs::read_dir(&dir).ok()?;
    let mut matches: Vec<String> = entries
        .flatten()
        .filter(|e| e.file_type().map(|t| t.is_dir()).unwrap_or(false))
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|name| name.starts_with(prefix))
        .collect();
    matches.sort_by_key(version_key);
    matches.last().map(|name| format!("{dir}/{name}"))
}

/// Numeric version sort key — "580.196.11" becomes [580, 196, 11],
/// so 620 sorts after 580 regardless of string shape.
fn version_key(name: &String) -> Vec<u64> {
    name.split(|c: char| !c.is_ascii_digit())
        .filter(|part| !part.is_empty())
        .filter_map(|part| part.parse::<u64>().ok())
        .collect()
}
