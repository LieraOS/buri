// Copyright (C) Jörg Schröder
//! The `install_github_release` verb — the upstream-download channel:
//! software that exists in no repository the system knows, fetched
//! from the project's own GitHub releases at install time, always the
//! latest release, exactly as the user would fetch it themselves.
//!
//! Truth about trust, written down because this channel deserves
//! honesty rather than decoration: "latest" cannot be pinned, so
//! there is no checksum to verify — the integrity truth is TLS to
//! the project's official release infrastructure, the same model
//! the user's own browser download would have. What this verb DOES
//! verify is everything verification can reach: the asset comes
//! from the exact repository the configuration names, the download
//! is a well-formed .deb (dpkg-deb reads it before anything runs),
//! and the package inside is the package that ends up installed.
//!
//! The network is the live system's own — the download runs on the
//! host, never inside the chroot; the artifact is then installed
//! through the one shared bundle mechanism.

use std::path::Path;

use buri::protocol::verb::InstallGithubReleaseArgs;

use crate::dispatch::{VerbError, VerbResult};
use crate::exec::run_capture;
use crate::tools::tool;
use crate::verbs::deb_bundle::{install_staged_bundle, STAGE_DIR, TARGET_ROOT};

/// Host-side download area — removed after staging, whatever happens.
const DOWNLOAD_DIR: &str = "/tmp/buri-github-download";

/// GitHub repository name shape — "owner/name", both parts letters,
/// digits, dash, dot, underscore. Anything else is not a repository,
/// it is an attack surface or a configuration error.
fn valid_repo_shape(repo: &str) -> bool {
    let Some((owner, name)) = repo.split_once('/') else {
        return false;
    };
    let part_ok = |part: &str| {
        !part.is_empty()
            && part
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '.' || c == '_')
    };
    part_ok(owner) && part_ok(name) && !repo.contains(' ')
}

/// Execute the install_github_release verb.
pub fn install_github_release(args: &InstallGithubReleaseArgs) -> VerbResult {
    if !valid_repo_shape(&args.repo) {
        return Err(VerbError::new(
            "github.repo",
            format!(
                "repository '{}' is not the 'owner/name' shape — refusing to build a URL from it",
                args.repo
            ),
        ));
    }
    if args.asset_match.is_empty() || args.asset_match.contains('/') {
        return Err(VerbError::new(
            "github.asset",
            "asset match must be a non-empty plain substring, never a path".into(),
        ));
    }

    let curl = tool("curl")?;
    let curl = curl.to_str().expect("utf8 tool path");

    // The release resolution — the API answer is data, not code:
    // it is parsed as JSON, never executed, never interpolated into
    // anything but a download URL on github.com-owned infrastructure.
    let api_url = format!("https://api.github.com/repos/{}/releases/latest", args.repo);
    let api_out = run_capture(
        curl,
        &[
            "-fsSL",
            "-H",
            "Accept: application/vnd.github+json",
            &api_url,
        ],
    )
    .map_err(|e| {
        VerbError::new(
            "github.api",
            format!(
                "release query for '{}' failed (network? repository exists?): {e}",
                args.repo
            ),
        )
    })?;
    let json: serde_json::Value = serde_json::from_slice(&api_out.stdout).map_err(|e| {
        VerbError::new("github.apijson", format!("release answer is not JSON: {e}"))
    })?;

    // Pick the asset — exactly one must match, because ambiguity here
    // would mean guessing what the user gets. The filter order is the
    // correctness point: only .deb-shaped names are candidates at all
    // (this channel installs packages, nothing else), and only then
    // does the substring judge — because real releases carry checksum
    // siblings ("x_amd64.deb.sha256") that a naive substring match
    // would count as a second hit, turning a correct configuration
    // into a permanent ambiguity refusal.
    let assets = json["assets"].as_array().ok_or_else(|| {
        VerbError::new(
            "github.apijson",
            "release answer carries no assets array".into(),
        )
    })?;
    let matching: Vec<&serde_json::Value> = assets
        .iter()
        .filter(|a| {
            a["name"]
                .as_str()
                .map(|n| n.ends_with(".deb") && n.contains(&args.asset_match))
                .unwrap_or(false)
        })
        .collect();
    if matching.len() != 1 {
        return Err(VerbError::new(
            "github.assetmatch",
            format!(
                "'{}' matches {} assets in the latest release of '{}' — exactly one is the only honest answer",
                args.asset_match,
                matching.len(),
                args.repo
            ),
        ));
    }
    let asset = &matching[0];
    let name = asset["name"].as_str().unwrap_or("download.deb");
    if !name.ends_with(".deb") {
        return Err(VerbError::new(
            "github.shape",
            format!("asset '{name}' is not a .deb — this channel installs packages, nothing else"),
        ));
    }
    let url = asset["browser_download_url"]
        .as_str()
        .ok_or_else(|| VerbError::new("github.apijson", "asset carries no download url".into()))?;
    if !url.starts_with("https://github.com/")
        && !url.starts_with("https://objects.githubusercontent.com/")
    {
        return Err(VerbError::new(
            "github.url",
            format!("download url does not belong to github infrastructure — refusing: {url}"),
        ));
    }

    // The download — host-side, then handed to the shared bundle
    // mechanism. Cleanup is unconditional on every path out.
    let download_dir = Path::new(DOWNLOAD_DIR);
    let _ = std::fs::remove_dir_all(download_dir);
    std::fs::create_dir_all(download_dir)
        .map_err(|e| VerbError::new("github.stage", format!("cannot create download area: {e}")))?;
    let target_file = download_dir.join(name);
    let download = run_capture(
        curl,
        &["-fsSL", "-o", target_file.to_str().expect("utf8 path"), url],
    );
    let result = download
        .map_err(|e| {
            VerbError::new(
                "github.download",
                format!("download of '{name}' failed: {e}"),
            )
        })
        .and_then(|_| {
            let stage_host = Path::new(TARGET_ROOT).join(STAGE_DIR);
            std::fs::create_dir_all(&stage_host).map_err(|e| {
                VerbError::new("github.stage", format!("cannot create staging: {e}"))
            })?;
            let debs = vec![name.to_string()];
            let outcome = install_staged_bundle(download_dir, &stage_host, &debs);
            let _ = std::fs::remove_dir_all(&stage_host);
            outcome
        });
    let _ = std::fs::remove_dir_all(download_dir);
    let mut value = result?;
    value["github_repo"] = serde_json::json!(args.repo);
    value["asset"] = serde_json::json!(name);
    Ok(value)
}
