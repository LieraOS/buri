// Copyright (C) Jörg Schröder
//! Network backends for the installer's network page — one per
//! network stack a distribution may run. The distribution
//! configuration picks the backend; this module dispatches.
//!
//! Blocking contract: every function here blocks the calling thread
//! for as long as the operation takes — scans take seconds, connects
//! up to half a minute. The UI runs them on worker threads and
//! collects results through the main-context poll; nothing here may
//! ever run on the GTK thread.

pub mod iwd;
pub mod nm;

use buri::config::types::NetworkBackend;

/// One visible Wi-Fi network — the backend-independent truth.
#[derive(Debug, Clone)]
pub struct WifiNetwork {
    /// The network name.
    pub ssid: String,
    /// Whether joining requires credentials.
    pub secured: bool,
}

/// Connectivity truth of the machine right now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Connectivity {
    /// No usable internet connection.
    Offline,
    /// A usable connection exists.
    Online,
}

/// Is the machine online right now? Interface-independent truth:
/// a non-loopback, non-link-local IPv4 on any interface plus a
/// default route means connectivity — no backend involvement needed,
/// because the kernel already knows.
pub fn connectivity() -> Connectivity {
    let output = std::process::Command::new("ip")
        .args(["-o", "-4", "addr", "show", "scope", "global"])
        .output();
    let has_address = output
        .as_ref()
        .map(|o| o.status.success() && !o.stdout.is_empty())
        .unwrap_or(false);
    if !has_address {
        return Connectivity::Offline;
    }
    let route = std::process::Command::new("ip")
        .args(["route", "show", "default"])
        .output();
    let has_route = route
        .as_ref()
        .map(|o| o.status.success() && !o.stdout.is_empty())
        .unwrap_or(false);
    if has_route {
        Connectivity::Online
    } else {
        Connectivity::Offline
    }
}

/// Whether the configured backend's daemon is answering at all.
pub fn backend_available(backend: NetworkBackend) -> bool {
    match backend {
        NetworkBackend::Iwd => iwd::available(),
        NetworkBackend::NetworkManager => nm::available(),
    }
}

/// Scan visible Wi-Fi networks through the configured backend.
pub fn scan(backend: NetworkBackend) -> Result<Vec<WifiNetwork>, String> {
    match backend {
        NetworkBackend::Iwd => iwd::scan(),
        NetworkBackend::NetworkManager => nm::scan(),
    }
}

/// Connect to a Wi-Fi network through the configured backend. The
/// backend persists the profile itself — iwd writes /var/lib/iwd,
/// NetworkManager its system-connections — and the carry-over verb
/// later copies exactly those into the installed system.
pub fn connect(backend: NetworkBackend, ssid: &str, password: &str) -> Result<(), String> {
    match backend {
        NetworkBackend::Iwd => iwd::connect(ssid, password),
        NetworkBackend::NetworkManager => nm::connect(ssid, password),
    }
}
