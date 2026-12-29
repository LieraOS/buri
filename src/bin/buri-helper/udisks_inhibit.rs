// Copyright (C) Jörg Schröder
//! udisks2 inhibition — the protection every serious installer owes
//! its users during destructive disk work.
//!
//! Why this exists: udisks2 is a SYSTEM daemon acting outside every
//! isolation the installer can build for itself. The moment a newly
//! formatted filesystem appears, udisks automounts it into the live
//! session's file manager namespace — underneath a running installer
//! that is about to write to or unmount that very partition. This is
//! not theoretical: during buri's own integration testing, udisks
//! repeatedly won the race against test teardowns and left undead
//! mounts. debian-installer and ubiquity inhibit udisks for exactly
//! this reason; buri does the same.
//!
//! Mechanics: org.freedesktop.UDisks2.Manager.Inhibit() suppresses
//! automounting (and related desktop reactions) for as long as the
//! calling D-Bus CONNECTION stays open — the inhibition is tied to
//! the connection lifetime, not to any explicit release call. The
//! helper process lives exactly as long as the install session, so
//! holding one connection for the process lifetime matches the
//! inhibition span to the danger span by construction: when the
//! helper exits — cleanly or by crash — the connection dies and the
//! desktop immediately returns to normal.

use std::collections::HashMap;

/// The active inhibition — dropping it ends the connection and with
/// it the inhibition, whatever the circumstances.
pub struct UdisksInhibit {
    _connection: zbus::blocking::Connection,
}

/// Outcome of the inhibition attempt — reported honestly upward
/// instead of hidden either way.
pub enum InhibitOutcome {
    /// udisks2 is inhibited until this value is dropped.
    Active(UdisksInhibit),
    /// No system bus at all — nothing to inhibit, nothing mounts
    /// automatically on such a system either.
    NoSystemBus,
    /// System bus exists but udisks2 is not running — nothing to
    /// inhibit, same practical consequence.
    UdisksAbsent,
    /// Inhibition was attempted and REFUSED or failed — the install
    /// continues, but the user-visible truth is that the protection
    /// is off; the caller decides how to surface this.
    Refused(String),
}

/// Attempt to inhibit udisks2 for the remainder of this process.
/// Best-effort by deliberate design: absence of the bus or the daemon
/// means absence of the threat, and even a refusal must not kill the
/// installation — but every outcome is reported truthfully so the
/// session can decide what the user deserves to know.
pub fn inhibit() -> InhibitOutcome {
    let connection = match zbus::blocking::Connection::system() {
        Ok(c) => c,
        Err(_) => return InhibitOutcome::NoSystemBus,
    };
    let proxy = match zbus::blocking::Proxy::new(
        &connection,
        "org.freedesktop.UDisks2",
        "/org/freedesktop/UDisks2",
        "org.freedesktop.UDisks2.Manager",
    ) {
        Ok(p) => p,
        Err(e) => {
            // The proxy itself fails when the service name cannot be
            // resolved at all — udisks2 simply is not there.
            tracing::info!("udisks2 absent — no inhibition needed ({e})");
            return InhibitOutcome::UdisksAbsent;
        }
    };
    let mut options: HashMap<&str, &str> = HashMap::new();
    options.insert("message", "installation in progress");
    match proxy.call::<_, _, ()>("Inhibit", &(options,)) {
        Ok(()) => {
            tracing::info!("udisks2 inhibited for the install session");
            InhibitOutcome::Active(UdisksInhibit {
                _connection: connection,
            })
        }
        Err(e) => {
            let text = e.to_string();
            if text.contains("ServiceUnknown") || text.contains("The name") {
                tracing::info!("udisks2 absent — no inhibition needed");
                InhibitOutcome::UdisksAbsent
            } else {
                tracing::warn!("udisks2 inhibition REFUSED — automount protection is OFF: {text}");
                InhibitOutcome::Refused(text)
            }
        }
    }
}
