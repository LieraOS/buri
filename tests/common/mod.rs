// Copyright (C) Jörg Schröder
//! Shared harness for the root-gated loop-device integration tests —
//! real loop devices, real helper sessions over the real protocol,
//! independent verification through the system tools themselves.
//! Every test using this harness requires root and is `#[ignore]`d by
//! default: sudo -E cargo test -- --include-ignored
//!
//! Each integration test file compiles this module independently, so
//! helpers unused in ONE crate would warn as dead and re-exports unused
//! in one crate as unused imports — the allows below are the standard
//! idiom for shared harness modules, not hidden dead code.
#![allow(dead_code)]
#![allow(unused_imports)]

use buri::plan::types::{DiskPlan, Filesystem, PartitionPlan, PartitionRole, TableType};
use buri::protocol::message::EventKind;

pub mod fixture;
pub mod guards;
pub mod install;
pub mod loopdev;
pub mod probe;
pub mod session;

pub use guards::{HostMountGuard, TargetCleanup, TargetLock};
pub use loopdev::{partition_node, setup_loop, wait_node, wait_partition_node, LoopDevice};
pub use probe::{blkid_type, sfdisk_partitions};
pub use session::Session;

/// Build the standard three-partition test layout: fixed ESP, fixed
/// root, fill swap — exercising both fixed sizing and the fill path.
pub fn test_disk_plan(device: &str, root_fs: Filesystem) -> DiskPlan {
    DiskPlan {
        device: device.to_string(),
        table: TableType::Gpt,
        partitions: vec![
            PartitionPlan {
                size_bytes: 512 * 1024 * 1024,
                role: PartitionRole::EfiSystem,
                filesystem: Some(Filesystem::Fat32),
                mountpoint: Some("/boot/efi".into()),
                encrypted: false,
            },
            PartitionPlan {
                size_bytes: 1024 * 1024 * 1024,
                role: PartitionRole::Root,
                filesystem: Some(root_fs),
                mountpoint: Some("/".into()),
                encrypted: false,
            },
            PartitionPlan {
                size_bytes: 0,
                role: PartitionRole::Swap,
                filesystem: None,
                mountpoint: None,
                encrypted: false,
            },
        ],
    }
}

/// Unwrap a result event or fail the test with the error payload.
pub fn expect_result(kind: EventKind) -> serde_json::Value {
    match kind {
        EventKind::Result { value } => value,
        EventKind::Error { code, message } => panic!("verb failed: {code}: {message}"),
        other => panic!("unexpected event: {other:?}"),
    }
}

/// Unwrap an error event or fail the test with the unexpected result.
pub fn expect_error(kind: EventKind) -> (String, String) {
    match kind {
        EventKind::Error { code, message } => (code, message),
        other => panic!("expected error, got: {other:?}"),
    }
}
