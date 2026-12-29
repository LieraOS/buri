// Copyright (C) Jörg Schröder
//! Independent measurement — the harness never trusts verb exit
//! codes alone but re-reads the world through the system tools
//! themselves. A probe returning the unexpected shape is a failed
//! test, never a tolerated surprise.
#![allow(dead_code)]

use std::process::Command as ProcCommand;

/// Independent verification: ask sfdisk directly what the kernel sees.
pub fn sfdisk_partitions(device: &str) -> Vec<(u64, u64, String)> {
    let out = ProcCommand::new("/sbin/sfdisk")
        .args(["--json", device])
        .output()
        .expect("sfdisk executable");
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).expect("sfdisk json decodes");
    json["partitiontable"]["partitions"]
        .as_array()
        .expect("partitions array")
        .iter()
        .map(|p| {
            (
                p["start"].as_u64().expect("start"),
                p["size"].as_u64().expect("size"),
                p["type"].as_str().expect("type").to_string(),
            )
        })
        .collect()
}

/// Independent verification: ask blkid directly what type a node carries.
pub fn blkid_type(device: &str) -> String {
    let out = ProcCommand::new("/sbin/blkid")
        .args(["-o", "value", "-s", "TYPE", device])
        .output()
        .expect("blkid executable");
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}
