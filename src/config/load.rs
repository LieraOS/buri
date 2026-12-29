// Copyright (C) Jörg Schröder
//! Loading the distribution configuration — the search order is the
//! honest override chain: an explicit environment path wins (tests,
//! development), then the distributor override in /etc, then the
//! shipped default in /usr/share. Nothing is silently invented: if
//! no file exists at all, the installer fails loudly at startup
//! rather than presenting an empty shell of itself.

use std::path::PathBuf;

use super::types::DistributionConfig;

/// The environment variable pointing at a configuration file —
/// development and test harnesses use this, production never needs it.
pub const ENV_CONFIG_PATH: &str = "BURI_DISTRIBUTION_CONFIG";

/// The fixed system locations, in override order.
const SYSTEM_PATHS: &[&str] = &[
    "/etc/buri/distribution.toml",
    "/usr/share/buri/distribution.toml",
];

/// Load the effective configuration — the first existing file in
/// the search order wins, parsed strictly.
pub fn load() -> Result<DistributionConfig, String> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Ok(explicit) = std::env::var(ENV_CONFIG_PATH) {
        candidates.push(PathBuf::from(explicit));
    }
    candidates.extend(SYSTEM_PATHS.iter().map(PathBuf::from));

    for path in &candidates {
        if path.is_file() {
            let text = std::fs::read_to_string(path)
                .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
            let config: DistributionConfig = toml::from_str(&text)
                .map_err(|e| format!("invalid configuration {}: {e}", path.display()))?;
            validate(&config).map_err(|e| format!("{}: {e}", path.display()))?;
            tracing::info!(path = %path.display(), "distribution configuration loaded");
            return Ok(config);
        }
    }
    Err(format!(
        "no distribution configuration found — looked at: {}",
        candidates
            .iter()
            .map(|p| p.display().to_string())
            .collect::<Vec<_>>()
            .join(", ")
    ))
}

/// Structural validation — the rules a broken configuration would
/// silently violate otherwise.
fn validate(config: &DistributionConfig) -> Result<(), String> {
    if config.branding.distribution_name.trim().is_empty() {
        return Err("branding.distribution_name must not be empty".into());
    }
    let default_kernels = config.kernels.iter().filter(|k| k.default).count();
    if default_kernels > 1 {
        return Err("at most one kernel variant may be the default".into());
    }
    for kernel in &config.kernels {
        if kernel.packages.is_empty() && kernel.medium_debs.is_none() {
            return Err(format!(
                "kernel variant '{}' carries neither packages nor medium debs — \
                 a kernel without a source would be a promise nothing keeps",
                kernel.id
            ));
        }
    }
    for category in &config.software_categories {
        for entry in &category.entries {
            if entry.shipped {
                if entry.remove_packages.is_empty() {
                    return Err(format!(
                        "software entry '{}.{}' is shipped but names no remove packages — \
                         deselecting it would silently keep everything, a lying checkbox",
                        category.id, entry.id
                    ));
                }
            } else {
                let has_channel = !entry.packages.is_empty()
                    || entry.medium_debs.is_some()
                    || (entry.github_repo.is_some() && entry.github_asset_match.is_some())
                    || entry.flatpak.is_some();
                if !has_channel {
                    return Err(format!(
                        "software entry '{}.{}' is not shipped and declares no install \
                         channel at all — selecting it would install nothing",
                        category.id, entry.id
                    ));
                }
                // The github channel is invalid when only half declared —
                // a repo without an asset match is an unresolvable
                // download, an asset match without a repo is meaningless.
                if entry.github_repo.is_some() != entry.github_asset_match.is_some() {
                    return Err(format!(
                        "software entry '{}.{}' declares github_repo and github_asset_match \
                         only half — the download channel needs both",
                        category.id, entry.id
                    ));
                }
            }
        }
    }
    Ok(())
}
