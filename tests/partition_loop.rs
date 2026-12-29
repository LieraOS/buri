// Copyright (C) Jörg Schröder
//! Loop-device integration test for the partition and format verbs —
//! the real helper partitions and formats a real (loop-backed) block
//! device, verified INDEPENDENTLY of what the verb itself reported.
//! Requires root: sudo -E cargo test -- --include-ignored

mod common;

use buri::plan::types::Filesystem;
use buri::protocol::verb::{FormatArgs, Verb};

use common::{
    blkid_type, expect_error, expect_result, partition_node, setup_loop, sfdisk_partitions,
    test_disk_plan, wait_partition_node, Session,
};

/// Full roundtrip: partition a 3 GiB loop device GPT-style, verify
/// against the kernel independently, format all three partitions,
/// verify each through blkid — then repartition with a different
/// filesystem mix and redo it, proving the overwrite path.
#[test]
#[ignore = "requires root — sudo -E cargo test -- --include-ignored"]
fn gpt_partition_format_roundtrip() {
    assert!(unsafe { libc::geteuid() } == 0, "must run as root");
    let disk = setup_loop(3 * 1024 * 1024 * 1024);
    let mut session = Session::spawn();
    let device = disk.path.to_string_lossy().into_owned();

    // Round one: ext4 root.
    let plan = test_disk_plan(&device, Filesystem::Ext4);
    let result = expect_result(session.call(Verb::Partition(plan.clone())));
    assert_eq!(result["verified"], true);

    // Independent verification — geometry and type GUIDs as the
    // kernel reports them, not as the verb claims them.
    let parts = sfdisk_partitions(&device);
    assert_eq!(parts.len(), 3);
    assert_eq!(parts[0].0, 2048, "first partition at 1 MiB");
    assert_eq!(parts[0].1, 512 * 1024 * 1024 / 512, "ESP size exact");
    assert_eq!(parts[0].2, "C12A7328-F81F-11D2-BA4B-00A0C93EC93B");
    assert_eq!(parts[1].2, "4F68BCE3-E8CD-4DB1-96E7-FBCAF984B709");
    assert_eq!(parts[2].2, "0657FD6D-A4AB-43C4-84E5-0933C84B4F4F");
    assert_eq!(parts[1].0 % 2048, 0, "root start aligned");

    // Format all three and verify each independently.
    for (index, expected) in [(1, "vfat"), (2, "ext4"), (3, "swap")] {
        let node = partition_node(&disk, index);
        wait_partition_node(&node);
        let args = FormatArgs {
            device: node.clone(),
            partition: plan.partitions[(index - 1) as usize].clone(),
        };
        expect_result(session.call(Verb::Format(args)));
        assert_eq!(blkid_type(&node), expected, "blkid truth for {node}");
    }

    // Round two: repartition the same device with btrfs + xfs mix —
    // proves wipefs clears the previous life completely.
    let mut plan2 = test_disk_plan(&device, Filesystem::Btrfs);
    plan2.partitions[1].filesystem = Some(Filesystem::Xfs);
    expect_result(session.call(Verb::Partition(plan2.clone())));
    for (index, expected) in [(1, "vfat"), (2, "xfs"), (3, "swap")] {
        let node = partition_node(&disk, index);
        wait_partition_node(&node);
        let args = FormatArgs {
            device: node.clone(),
            partition: plan2.partitions[(index - 1) as usize].clone(),
        };
        expect_result(session.call(Verb::Format(args)));
        assert_eq!(
            blkid_type(&node),
            expected,
            "round two blkid truth for {node}"
        );
    }
}

/// Negative coverage: the validation layer must refuse what must not
/// happen — formatting a whole disk, partitioning a partition,
/// encrypted direct formatting, ghost devices.
#[test]
#[ignore = "requires root — sudo -E cargo test -- --include-ignored"]
fn validation_rejects_the_forbidden() {
    assert!(unsafe { libc::geteuid() } == 0, "must run as root");
    // 3 GiB like the roundtrip — the standard plan needs 1.5 GiB+
    // and the layout engine rightly refuses it on anything smaller.
    let disk = setup_loop(3 * 1024 * 1024 * 1024);
    let mut session = Session::spawn();
    let device = disk.path.to_string_lossy().into_owned();

    let plan = test_disk_plan(&device, Filesystem::Ext4);
    expect_result(session.call(Verb::Partition(plan.clone())));
    let part1 = partition_node(&disk, 1);
    wait_partition_node(&part1);

    // Formatting the whole disk must be refused.
    let (code, _) = expect_error(session.call(Verb::Format(FormatArgs {
        device: device.clone(),
        partition: plan.partitions[1].clone(),
    })));
    assert_eq!(code, "device.partition");

    // Partitioning a partition must be refused.
    let mut nested = plan.clone();
    nested.device = part1.clone();
    let (code, _) = expect_error(session.call(Verb::Partition(nested)));
    assert_eq!(code, "device.whole");

    // Direct formatting of an encrypted partition must be refused.
    let mut encrypted = plan.partitions[1].clone();
    encrypted.encrypted = true;
    let (code, _) = expect_error(session.call(Verb::Format(FormatArgs {
        device: part1.clone(),
        partition: encrypted,
    })));
    assert_eq!(code, "format.encrypted");

    // A ghost device must be refused at resolution.
    let mut ghost = plan.clone();
    ghost.device = "/dev/buri-nonexistent".into();
    let (code, _) = expect_error(session.call(Verb::Partition(ghost)));
    assert_eq!(code, "device.missing");
}
