// Copyright (C) Jörg Schröder
//! Scan and connect operations on iwd — the installer-sized core of
//! what Heimdall does in production: one scan round plus iwd's own
//! knowledge for the list, agent-fed connect with state polling for
//! the join. The atomicity argument from Heimdall applies unchanged:
//! iwd runs scan, associate, authenticate and the 4-way handshake as
//! one operation, so no stale-scan window can starve the connect.

use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use zbus::blocking::Proxy;
use zbus::zvariant::OwnedObjectPath;

use super::{
    agent, ensure_powered, err_string, first_station, ordered_networks, rfkill_blocked,
    station_proxy, system_conn, NETWORK_IFACE, SERVICE,
};
use crate::ui::net::WifiNetwork;

/// Maximum wait for iwd to finish associating after Network.Connect.
/// Wrong passphrases end as connecting → disconnected well inside.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(30);

/// Maximum time one scan round may take — dual-band scans need
/// around 11 seconds in practice, passive channels want headroom.
const SCAN_TIMEOUT: Duration = Duration::from_secs(30);

/// Whether iwd answers on the system bus at all.
pub fn available() -> bool {
    system_conn()
        .and_then(|conn| super::managed_objects(&conn))
        .map(|objects| {
            objects
                .values()
                .any(|ifaces| ifaces.contains_key(super::STATION_IFACE))
        })
        .unwrap_or(false)
}

/// Scan visible networks — the union of iwd's prior knowledge and
/// what one scan round surfaces, deduplicated per SSID, strongest
/// first. Blocks the calling thread for several seconds.
pub fn scan() -> Result<Vec<WifiNetwork>, String> {
    scan_inner().map_err(err_string)
}

fn scan_inner() -> Result<Vec<WifiNetwork>> {
    if rfkill_blocked() {
        anyhow::bail!("the wireless radio is switched off (rfkill)");
    }
    let conn = system_conn()?;
    let dev_path = first_station(&conn)?;
    ensure_powered(&conn, dev_path.as_str())?;
    let station = station_proxy(&conn, dev_path.as_str())?;

    // Trigger a scan, then read the union — a scan that cannot start
    // is only fatal when iwd knows nothing at all.
    if let Err(err) = scan_round(&station) {
        let baseline = read_visible(&conn, &dev_path)?;
        if baseline.is_empty() {
            return Err(err);
        }
        return Ok(baseline);
    }
    read_visible(&conn, &dev_path)
}

/// Trigger one scan and wait for it to finish — the station's
/// Scanning property flips false when iwd is done.
fn scan_round(station: &Proxy<'_>) -> Result<()> {
    station
        .call_method("Scan", &())
        .context("trigger wifi scan")?;
    let deadline = Instant::now() + SCAN_TIMEOUT;
    loop {
        let scanning: bool = station.get_property("Scanning").unwrap_or(false);
        if !scanning {
            return Ok(());
        }
        anyhow::ensure!(Instant::now() < deadline, "wifi scan timed out");
        std::thread::sleep(Duration::from_millis(250));
    }
}

/// Read the visible networks iwd currently knows, deduplicated per
/// SSID with the strongest signal winning.
fn read_visible(
    conn: &zbus::blocking::Connection,
    dev_path: &OwnedObjectPath,
) -> Result<Vec<WifiNetwork>> {
    let station = station_proxy(conn, dev_path.as_str())?;
    let ordered = ordered_networks(&station)?;
    let mut by_ssid: std::collections::HashMap<String, (i64, bool)> =
        std::collections::HashMap::new();
    for (path, signal) in ordered {
        let proxy = Proxy::new(conn, SERVICE, path.as_str(), NETWORK_IFACE);
        let Ok(proxy) = proxy else {
            continue;
        };
        let name: Option<String> = proxy.get_property("Name").ok();
        let net_type: Option<String> = proxy.get_property("Type").ok();
        let Some(ssid) = name else {
            continue;
        };
        if ssid.is_empty() {
            continue;
        }
        let secured = net_type.as_deref() != Some("open");
        by_ssid
            .entry(ssid)
            .and_modify(|(s, sec)| {
                if signal > *s {
                    *s = signal;
                    *sec = secured;
                }
            })
            .or_insert((signal, secured));
    }
    let mut networks: Vec<(String, i64, bool)> = by_ssid
        .into_iter()
        .map(|(ssid, (signal, secured))| (ssid, signal, secured))
        .collect();
    networks.sort_by(|a, b| b.1.cmp(&a.1));
    Ok(networks
        .into_iter()
        .map(|(ssid, _, secured)| WifiNetwork { ssid, secured })
        .collect())
}

/// Connect to a Wi-Fi network — iwd performs scan, associate and
/// handshake atomically; the agent hands over the passphrase when
/// iwd asks. On success iwd persists the profile in /var/lib/iwd
/// itself, which is exactly what the carry-over verb later copies.
pub fn connect(ssid: &str, password: &str) -> Result<(), String> {
    connect_inner(ssid, password).map_err(err_string)
}

fn connect_inner(ssid: &str, password: &str) -> Result<()> {
    if rfkill_blocked() {
        anyhow::bail!("the wireless radio is switched off (rfkill)");
    }
    let conn = system_conn()?;
    let dev_path = first_station(&conn)?;
    ensure_powered(&conn, dev_path.as_str())?;
    let station = station_proxy(&conn, dev_path.as_str())?;

    // Resolve the network object — scanning once if iwd does not
    // already know the network from the page's own scan moments ago.
    let net_path = resolve_network(&conn, &station, ssid)?;
    let net_proxy = Proxy::new(&conn, SERVICE, net_path.as_str(), NETWORK_IFACE)
        .context("iwd network proxy")?;

    let passphrase = if password.is_empty() {
        None
    } else {
        Some(password.to_string())
    };
    agent::register_agent(&conn, passphrase)?;
    let result = do_connect(&station, &net_proxy, ssid);
    agent::unregister_agent(&conn);
    result
}

/// Issue Network.Connect and poll Station.State until iwd reaches
/// connected — or fails, which after a connecting phase means the
/// AP rejected us: almost always a wrong passphrase.
fn do_connect(station: &Proxy<'_>, net_proxy: &Proxy<'_>, ssid: &str) -> Result<()> {
    net_proxy
        .call_method("Connect", &())
        .context("start wifi connect")?;

    let deadline = Instant::now() + CONNECT_TIMEOUT;
    let mut saw_connecting = false;
    loop {
        let state: String = station.get_property("State").unwrap_or_default();
        match state.as_str() {
            "connected" => return Ok(()),
            "disconnected" if saw_connecting => {
                anyhow::bail!("authentication to '{ssid}' failed — check the password")
            }
            "connecting" | "roaming" => saw_connecting = true,
            _ => {}
        }
        anyhow::ensure!(
            Instant::now() < deadline,
            "wifi connect to '{ssid}' timed out"
        );
        std::thread::sleep(Duration::from_millis(300));
    }
}

/// Resolve the Network object path for ssid — iwd's existing
/// knowledge first, one scan round as the fallback.
fn resolve_network(
    conn: &zbus::blocking::Connection,
    station: &Proxy<'_>,
    ssid: &str,
) -> Result<OwnedObjectPath> {
    if let Some(path) = find_network(conn, station, ssid) {
        return Ok(path);
    }
    scan_round(station)?;
    find_network(conn, station, ssid)
        .with_context(|| format!("network '{ssid}' not reachable — not seen even after scanning"))
}

/// Locate the Network object for ssid in the station's ordered list.
fn find_network(
    conn: &zbus::blocking::Connection,
    station: &Proxy<'_>,
    ssid: &str,
) -> Option<OwnedObjectPath> {
    let ordered = ordered_networks(station).ok()?;
    for (path, _signal) in ordered {
        let proxy = Proxy::new(conn, SERVICE, path.as_str(), NETWORK_IFACE);
        let name: Option<String> = proxy.ok().and_then(|p| p.get_property("Name").ok());
        if name.as_deref() == Some(ssid) {
            return Some(path);
        }
    }
    None
}
