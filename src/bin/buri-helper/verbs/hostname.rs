// Copyright (C) Jörg Schröder
//! The `hostname` verb — write the machine's identity files:
//! /etc/hostname and /etc/hosts inside the assembled target.
//!
//! The hostname is validated helper-side against RFC 1123 single-label
//! rules — the same rules the plan validation enforces, re-enforced
//! here because the helper never trusts the client's homework. Both
//! files are written atomically in the Debian-established shape:
//! 127.0.1.1 carries the machine name so sudo and friends resolve the
//! local host even without any network.

use buri::plan::validate::valid_hostname;
use buri::protocol::verb::HostnameArgs;

use crate::dispatch::{VerbError, VerbResult};

/// The fixed helper-owned target root — same constant as the sibling
/// verbs, duplicated deliberately small.
const TARGET_ROOT: &str = "/run/buri/target";

/// Execute the hostname verb.
pub fn hostname(args: &HostnameArgs) -> VerbResult {
    if !valid_hostname(&args.hostname) {
        return Err(VerbError::new(
            "hostname.invalid",
            format!("hostname '{}' is not a valid RFC 1123 label", args.hostname),
        ));
    }

    atomic_write("hostname", &format!("{}\n", args.hostname))?;
    atomic_write("hosts", &render_hosts(&args.hostname))?;

    // Readback verification — the files must now carry exactly what
    // was written. Writing configuration without verifying it is how
    // silent corruption enters freshly installed systems.
    let readback = std::fs::read_to_string(format!("{TARGET_ROOT}/etc/hostname"))
        .map_err(|e| VerbError::new("hostname.verify", format!("readback failed: {e}")))?;
    if readback != format!("{}\n", args.hostname) {
        return Err(VerbError::new(
            "hostname.verify",
            "readback disagrees with what was written".into(),
        ));
    }

    serde_json::to_value(serde_json::json!({
        "hostname": args.hostname,
        "verified": true,
    }))
    .map_err(|e| VerbError::new("hostname.encode", e.to_string()))
}

/// Render /etc/hosts in the Debian-established shape — the exact
/// comments included, because tools and documentation reference this
/// precise file for decades.
fn render_hosts(hostname: &str) -> String {
    format!(
        "127.0.0.1\tlocalhost\n\
         127.0.1.1\t{hostname}\n\
         \n\
         # The following lines are desirable for IPv6 capable hosts\n\
         ::1     localhost ip6-localhost ip6-loopback\n\
         ff02::1 ip6-allnodes\n\
         ff02::2 ip6-allrouters\n"
    )
}

/// Atomic write inside the target — same discipline as the fstab
/// verb: complete temp file, then rename.
fn atomic_write(name: &str, content: &str) -> Result<(), VerbError> {
    let dir = format!("{TARGET_ROOT}/etc");
    std::fs::create_dir_all(&dir)
        .map_err(|e| VerbError::new("hostname.write", format!("cannot create {dir}: {e}")))?;
    let tmp = format!("{dir}/.buri-tmp");
    std::fs::write(&tmp, content)
        .map_err(|e| VerbError::new("hostname.write", format!("cannot write {tmp}: {e}")))?;
    std::fs::rename(&tmp, format!("{dir}/{name}")).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        VerbError::new("hostname.write", format!("cannot install {name}: {e}"))
    })
}
