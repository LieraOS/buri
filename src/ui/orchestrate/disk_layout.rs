// Copyright (C) Jörg Schröder
//! The disk-layout knowledge of the installation sequence — the
//! partition shape buri writes onto a whole-disk target and the
//! device-node arithmetic every step after partitioning depends on.
//! Separated from the sequence itself because this is reference
//! knowledge, not orchestration flow: the sequence reads it, it
//! never changes it.

pub use buri::plan::types::{partition_node, whole_disk_plan};

/// Wait briefly for the kernel to publish fresh partition nodes —
/// after writing a partition table there is a small window where the
/// device nodes do not exist yet.
pub fn wait_for_nodes(device: &str) {
    for _ in 0..50 {
        if std::path::Path::new(&partition_node(device, 1)).exists() {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
}
