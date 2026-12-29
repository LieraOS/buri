// Copyright (C) Jörg Schröder
//! NetworkManager backend — Wi-Fi through nmcli, NetworkManager's
//! official CLI. Distributions running the NM stack get the same
//! network page shape as iwd systems; which backend the page uses
//! is distribution configuration, never a compile-time fact.
//!
//! Honest limitation, documented rather than hidden: nmcli takes
//! the passphrase as a command-line argument, visible to other
//! processes for the duration of the call. That is inherent to NM's
//! CLI contract — the iwd backend does not share it, which is one
//! of the reasons LieraOS runs iwd.

use crate::ui::net::WifiNetwork;

/// Whether NetworkManager answers at all.
pub fn available() -> bool {
    std::process::Command::new("nmcli")
        .args(["-t", "-f", "GENERAL.STATE", "general", "status"])
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

/// Scan visible networks — SSIDs deduplicated, strongest first as
/// nmcli orders them. Security is read from the SECURITY column.
pub fn scan() -> Result<Vec<WifiNetwork>, String> {
    let output = std::process::Command::new("nmcli")
        .args(["-t", "-f", "SSID,SECURITY", "device", "wifi", "list"])
        .output()
        .map_err(|e| format!("cannot run nmcli: {e}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("wifi scan failed: {}", stderr.trim()));
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    let mut seen = std::collections::HashSet::new();
    let mut networks = Vec::new();
    for line in stdout.lines() {
        // nmcli -t separates with colons; SSIDs may contain escaped
        // colons, so split at the LAST colon — the security field.
        let Some((ssid, security)) = line.rsplit_once(':') else {
            continue;
        };
        let ssid = ssid.trim();
        if ssid.is_empty() || !seen.insert(ssid.to_string()) {
            continue;
        }
        networks.push(WifiNetwork {
            ssid: ssid.to_string(),
            secured: !security.trim().is_empty() && security.trim() != "--",
        });
    }
    Ok(networks)
}

/// Connect — nmcli activates the connection and stores the profile,
/// which the carry-over verb later copies into the installed system.
pub fn connect(ssid: &str, password: &str) -> Result<(), String> {
    let mut args = vec!["device", "wifi", "connect", ssid];
    if !password.is_empty() {
        args.push("password");
        args.push(password);
    }
    let output = std::process::Command::new("nmcli")
        .args(&args)
        .output()
        .map_err(|e| format!("cannot run nmcli: {e}"))?;
    if output.status.success() {
        Ok(())
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr);
        Err(format!("connection failed: {}", stderr.trim()))
    }
}
