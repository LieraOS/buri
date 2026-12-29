// Copyright (C) Jörg Schröder
//! iwd backend — Wi-Fi through iwd's D-Bus API, the same mechanism
//! Ragnar's Heimdall uses in production on LieraOS. iwd performs
//! scan + connect as one atomic operation and persists profiles in
//! /var/lib/iwd itself after a successful join; DHCP stays with
//! systemd-networkd. Passphrases travel through a registered agent
//! callback — never through a command line, where they would leak
//! into every process listing on the machine.

mod agent;
mod ops;

pub use ops::{available, connect, scan};

use std::collections::HashMap;

use anyhow::{Context, Result};
use zbus::blocking::{Connection, Proxy};
use zbus::zvariant::OwnedObjectPath;

/// D-Bus service and object layout of iwd.
pub(crate) const SERVICE: &str = "net.connman.iwd";
pub(crate) const ROOT_PATH: &str = "/net/connman/iwd";
pub(crate) const AGENT_MGR_IFACE: &str = "net.connman.iwd.AgentManager";
pub(crate) const DEVICE_IFACE: &str = "net.connman.iwd.Device";
pub(crate) const STATION_IFACE: &str = "net.connman.iwd.Station";
pub(crate) const NETWORK_IFACE: &str = "net.connman.iwd.Network";

/// Object path the installer's passphrase agent is exported on.
pub(crate) const AGENT_PATH: &str = "/org/buri/installer/agent";

/// `GetManagedObjects` reply shape: path → interface → property map.
type ManagedObjects =
    HashMap<OwnedObjectPath, HashMap<String, HashMap<String, zbus::zvariant::OwnedValue>>>;

/// Connect to the system bus.
fn system_conn() -> Result<Connection> {
    Connection::system().context("connect to system bus")
}

/// All objects iwd exposes via `GetManagedObjects`.
fn managed_objects(conn: &Connection) -> Result<ManagedObjects> {
    let mgr = Proxy::new(conn, SERVICE, "/", "org.freedesktop.DBus.ObjectManager")
        .context("iwd object manager proxy")?;
    mgr.call("GetManagedObjects", &())
        .context("list iwd managed objects")
}

/// Find the first device iwd manages in station mode — the installer
/// connects through whatever wireless hardware exists, and a machine
/// with several wireless interfaces is a corner case the explicit
/// Heimdall control center serves; the installer needs the one.
fn first_station(conn: &Connection) -> Result<OwnedObjectPath> {
    let objects = managed_objects(conn)?;
    for (path, ifaces) in objects {
        if ifaces.contains_key(STATION_IFACE) && ifaces.contains_key(DEVICE_IFACE) {
            return Ok(path);
        }
    }
    anyhow::bail!("no wireless interface is managed by iwd");
}

/// Station proxy on a device object path.
fn station_proxy<'a>(conn: &'a Connection, path: &'a str) -> Result<Proxy<'a>> {
    Proxy::new(conn, SERVICE, path, STATION_IFACE).context("iwd station proxy")
}

/// Power the device on when it is off — an unpowered device answers
/// scan and connect alike with NotReady.
fn ensure_powered(conn: &Connection, dev_path: &str) -> Result<()> {
    let dev = Proxy::new(conn, SERVICE, dev_path, DEVICE_IFACE).context("iwd device proxy")?;
    let powered: bool = dev.get_property("Powered").unwrap_or(false);
    if !powered {
        dev.call::<_, _, ()>(
            "SetProperty",
            &("Powered", zbus::zvariant::Value::from(true)),
        )
        .context("power on wireless device")?;
    }
    Ok(())
}

/// `GetOrderedNetworks` returns (object, signal) pairs; the signal
/// width differs across iwd versions — both wire types are tried.
fn ordered_networks(station: &Proxy<'_>) -> Result<Vec<(OwnedObjectPath, i64)>> {
    let msg = station
        .call_method("GetOrderedNetworks", &())
        .context("list ordered iwd networks")?;
    let body = msg.body();
    if let Ok(pairs) = body.deserialize::<Vec<(OwnedObjectPath, i16)>>() {
        return Ok(pairs.into_iter().map(|(p, s)| (p, i64::from(s))).collect());
    }
    let pairs: Vec<(OwnedObjectPath, i32)> =
        body.deserialize().context("decode ordered iwd networks")?;
    Ok(pairs.into_iter().map(|(p, s)| (p, i64::from(s))).collect())
}

/// Whether a wireless interface is rfkill-blocked — a blocked radio
/// can never transmit, association included, and the user deserves
/// that truth instead of a mysterious timeout.
fn rfkill_blocked() -> bool {
    let Ok(entries) = std::fs::read_dir("/sys/class/rfkill") else {
        return false;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let kind = std::fs::read_to_string(path.join("type"))
            .map(|t| t.trim().to_string())
            .unwrap_or_default();
        if kind != "wlan" {
            continue;
        }
        let blocked = |name: &str| {
            std::fs::read_to_string(path.join(name))
                .map(|v| v.trim() == "1")
                .unwrap_or(false)
        };
        if blocked("soft") || blocked("hard") {
            return true;
        }
    }
    false
}

/// Map an anyhow error chain into the string shape the UI sends
/// across its worker channel.
pub(crate) fn err_string(err: anyhow::Error) -> String {
    format!("{err:#}")
}
