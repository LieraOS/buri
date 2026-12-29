// Copyright (C) Jörg Schröder
//! Loop-device integration test for the LUKS verbs — container
//! creation, open, format on the mapping, close, plus the negative
//! matrix. Requires root: sudo -E cargo test -- --include-ignored

mod common;

use buri::plan::types::Filesystem;
use buri::protocol::verb::{FormatArgs, LuksCloseArgs, LuksFormatArgs, LuksOpenArgs, Verb};

use common::{
    blkid_type, expect_error, expect_result, partition_node, setup_loop, test_disk_plan, wait_node,
    wait_partition_node, Session,
};

/// The passphrase used throughout — a test value, never a real secret.
const PASS: &str = "buri-test-passphrase";

/// Full encrypted roundtrip: partition with an encrypted root, create
/// the container, open it, format the MAPPING (the dm-acceptance path
/// of the format verb), verify through blkid, close.
#[test]
#[ignore = "requires root — sudo -E cargo test -- --include-ignored"]
fn luks_roundtrip_format_on_mapping() {
    assert!(unsafe { libc::geteuid() } == 0, "must run as root");
    let disk = setup_loop(3 * 1024 * 1024 * 1024);
    let mut session = Session::spawn();
    let device = disk.path.to_string_lossy().into_owned();

    // The plan marks the root encrypted — and the partition verb must
    // still write the ROLE guid, per the DPS-researched rule.
    let mut plan = test_disk_plan(&device, Filesystem::Btrfs);
    plan.partitions[1].encrypted = true;
    expect_result(session.call(Verb::Partition(plan.clone())));
    let root = partition_node(&disk, 2);
    wait_partition_node(&root);

    // Create the container — verification is built into the verb.
    let result = expect_result(session.call(Verb::LuksFormat(LuksFormatArgs {
        device: root.clone(),
        passphrase: PASS.into(),
    })));
    assert_eq!(result["verified"], true);

    // Open it — the mapper must appear.
    let result = expect_result(session.call(Verb::LuksOpen(LuksOpenArgs {
        device: root.clone(),
        name: "buri-test-crypt".into(),
        passphrase: PASS.into(),
    })));
    assert_eq!(result["verified"], true);
    let mapper = "/dev/mapper/buri-test-crypt".to_string();
    wait_node(&mapper);

    // Format the mapping — the encrypted fragment passes exactly
    // because the target is the device-mapper device now.
    expect_result(session.call(Verb::Format(FormatArgs {
        device: mapper.clone(),
        partition: plan.partitions[1].clone(),
    })));
    assert_eq!(blkid_type(&mapper), "btrfs", "blkid truth on the mapping");

    // Close — the mapping must vanish.
    let result = expect_result(session.call(Verb::LuksClose(LuksCloseArgs {
        name: "buri-test-crypt".into(),
    })));
    assert_eq!(result["verified"], true);
    assert!(
        !std::path::Path::new(&mapper).exists(),
        "mapping really gone"
    );
}

/// Negative coverage: wrong passphrase, invalid names, container-less
/// open, luks on a whole disk — all must be refused with exact codes.
#[test]
#[ignore = "requires root — sudo -E cargo test -- --include-ignored"]
fn luks_negative_matrix() {
    assert!(unsafe { libc::geteuid() } == 0, "must run as root");
    let disk = setup_loop(3 * 1024 * 1024 * 1024);
    let mut session = Session::spawn();
    let device = disk.path.to_string_lossy().into_owned();

    let mut plan = test_disk_plan(&device, Filesystem::Ext4);
    plan.partitions[1].encrypted = true;
    expect_result(session.call(Verb::Partition(plan.clone())));
    let root = partition_node(&disk, 2);
    wait_partition_node(&root);

    // luksFormat on the whole disk must be refused — with the code
    // naming what is missing: the device is not a partition.
    let (code, _) = expect_error(session.call(Verb::LuksFormat(LuksFormatArgs {
        device: device.clone(),
        passphrase: PASS.into(),
    })));
    assert_eq!(code, "device.partition");

    // luksOpen on a partition without a container must name the cause.
    let (code, _) = expect_error(session.call(Verb::LuksOpen(LuksOpenArgs {
        device: root.clone(),
        name: "buri-test-x".into(),
        passphrase: PASS.into(),
    })));
    assert_eq!(code, "luks.container");

    // Create the real container, then the wrong passphrase must fail.
    expect_result(session.call(Verb::LuksFormat(LuksFormatArgs {
        device: root.clone(),
        passphrase: PASS.into(),
    })));
    let (code, _) = expect_error(session.call(Verb::LuksOpen(LuksOpenArgs {
        device: root.clone(),
        name: "buri-test-y".into(),
        passphrase: "wrong-passphrase".into(),
    })));
    assert_eq!(code, "luks.open");

    // A traversal-flavored mapping name never reaches cryptsetup.
    let (code, _) = expect_error(session.call(Verb::LuksOpen(LuksOpenArgs {
        device: root.clone(),
        name: "../evil".into(),
        passphrase: PASS.into(),
    })));
    assert_eq!(code, "luks.name");

    // An empty passphrase never reaches cryptsetup either.
    let (code, _) = expect_error(session.call(Verb::LuksFormat(LuksFormatArgs {
        device: root.clone(),
        passphrase: String::new(),
    })));
    assert_eq!(code, "luks.passphrase");
}
