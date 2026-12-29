// Copyright (C) Jörg Schröder
//! Loop-device integration test for the mount verbs — assemble a real
//! target tree from formatted partitions, verify kernel truth, tear
//! down. Requires root: sudo -E cargo test -- --include-ignored

mod common;

use buri::plan::types::Filesystem;
use buri::protocol::verb::{FormatArgs, MountArgs, UnmountArgs, Verb};

use common::{
    expect_error, expect_result, partition_node, setup_loop, test_disk_plan, wait_partition_node,
    Session,
};

/// Force-clean anything mounted under the helper's target root when a
/// test ends — pass or fail. Lazy unmount is acceptable here precisely
/// because this is test cleanup, never production logic.
/// Kernel truth independently read: is this exact target mounted?
fn test_is_mounted(target: &str) -> bool {
    std::fs::read_to_string("/proc/mounts")
        .unwrap_or_default()
        .lines()
        .any(|line| line.split_whitespace().nth(1) == Some(target))
}

/// Full assembly roundtrip plus the negative matrix — one test,
/// because the fixed target root cannot serve parallel assemblies.
#[test]
#[ignore = "requires root — sudo -E cargo test -- --include-ignored"]
fn mount_assembly_roundtrip_and_negatives() {
    assert!(unsafe { libc::geteuid() } == 0, "must run as root");
    let _lock = common::TargetLock::acquire();
    let _cleanup = common::TargetCleanup::for_mapping("buri-root");
    let _watch = common::HostMountGuard::watch(concat!(module_path!(), "::", line!()));
    let disk = setup_loop(3 * 1024 * 1024 * 1024);
    let mut session = Session::spawn();
    let device = disk.path.to_string_lossy().into_owned();

    let plan = test_disk_plan(&device, Filesystem::Ext4);
    expect_result(session.call(Verb::Partition(plan.clone())));
    let esp = partition_node(&disk, 1);
    let root = partition_node(&disk, 2);
    wait_partition_node(&esp);
    wait_partition_node(&root);
    for (node, frag) in [
        (esp.clone(), plan.partitions[0].clone()),
        (root.clone(), plan.partitions[1].clone()),
    ] {
        expect_result(session.call(Verb::Format(FormatArgs {
            device: node,
            partition: frag,
        })));
    }

    // Mount root, then the nested ESP — kernel truth verified both
    // inside the verb and independently here.
    expect_result(session.call(Verb::Mount(MountArgs {
        device: root.clone(),
        mountpoint: "/".into(),
    })));
    assert!(test_is_mounted("/run/buri/target"), "root mounted");
    expect_result(session.call(Verb::Mount(MountArgs {
        device: esp.clone(),
        mountpoint: "/boot/efi".into(),
    })));
    assert!(
        test_is_mounted("/run/buri/target/boot/efi"),
        "esp nested-mounted"
    );

    // Content proof: a file written through the assembly lands on the
    // real filesystem, visible after remount-independent inspection.
    std::fs::write("/run/buri/target/buri-probe", "present").expect("write through mount");

    // A traversal-flavored mountpoint never reaches the mount tool.
    let (code, _) = expect_error(session.call(Verb::Mount(MountArgs {
        device: root.clone(),
        mountpoint: "/../etc".into(),
    })));
    assert_eq!(code, "mount.path");

    // Teardown in reverse order — nested first.
    expect_result(session.call(Verb::Unmount(UnmountArgs {
        mountpoint: "/boot/efi".into(),
    })));
    assert!(!test_is_mounted("/run/buri/target/boot/efi"), "esp gone");
    expect_result(session.call(Verb::Unmount(UnmountArgs {
        mountpoint: "/".into(),
    })));
    assert!(!test_is_mounted("/run/buri/target"), "root gone");

    // Unmounting what is not mounted is an honest error, not silence.
    let (code, _) = expect_error(session.call(Verb::Unmount(UnmountArgs {
        mountpoint: "/".into(),
    })));
    assert_eq!(code, "unmount.absent");

    // The written file must have landed on the real filesystem — mount
    // once more and check: proof the mount targeted the real device,
    // not some shadow in the tmpfs.
    expect_result(session.call(Verb::Mount(MountArgs {
        device: root.clone(),
        mountpoint: "/".into(),
    })));
    let content = std::fs::read_to_string("/run/buri/target/buri-probe").expect("probe readable");
    assert_eq!(content, "present");
    expect_result(session.call(Verb::Unmount(UnmountArgs {
        mountpoint: "/".into(),
    })));

    // Mounting a device that is already mounted elsewhere must be
    // refused — the kernel would technically allow it, but an
    // installer that double-mounts assembles lying trees.
    expect_result(session.call(Verb::Mount(MountArgs {
        device: esp.clone(),
        mountpoint: "/boot/efi".into(),
    })));
    let (code, _) = expect_error(session.call(Verb::Mount(MountArgs {
        device: esp.clone(),
        mountpoint: "/home".into(),
    })));
    assert_eq!(code, "device.inuse");
    expect_result(session.call(Verb::Unmount(UnmountArgs {
        mountpoint: "/boot/efi".into(),
    })));
}
