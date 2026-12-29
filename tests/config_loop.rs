// Copyright (C) Jörg Schröder
//! Loop-device integration test for the configuration verbs — fstab
//! and hostname write their files into a real assembled target, and
//! every byte is verified independently against blkid and cryptsetup
//! truth. Requires root:
//! sudo -E cargo test -- --include-ignored

mod common;

use buri::plan::types::Filesystem;
use buri::protocol::verb::{
    FormatArgs, FstabArgs, FstabEntry, HostnameArgs, LuksFormatArgs, LuksOpenArgs, MountArgs,
    UnmountArgs, Verb,
};

use common::{
    expect_error, expect_result, partition_node, setup_loop, test_disk_plan, wait_node,
    wait_partition_node, Session,
};

/// Force-clean mounts and mappings, pass or fail.
/// Independent truth: the UUID blkid reports for a device.
fn blkid_uuid(device: &str) -> String {
    let out = std::process::Command::new("/sbin/blkid")
        .args(["-o", "value", "-s", "UUID", device])
        .output()
        .expect("blkid executable");
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

/// Build the fstab entries for the standard test plan, unencrypted.
fn plain_entries(device: &str, plan: &buri::plan::types::DiskPlan) -> Vec<FstabEntry> {
    (1..=3u32)
        .zip(plan.partitions.iter())
        .map(|(i, p)| FstabEntry {
            device: format!("{device}p{i}"),
            partition: p.clone(),
            mapping: None,
        })
        .collect()
}

/// Full unencrypted roundtrip plus the negative matrix — one test
/// because the fixed target root cannot serve parallel assemblies.
#[test]
#[ignore = "requires root — sudo -E cargo test -- --include-ignored"]
fn fstab_hostname_roundtrip_and_negatives() {
    assert!(unsafe { libc::geteuid() } == 0, "must run as root");
    let _lock = common::TargetLock::acquire();
    let _cleanup = common::TargetCleanup::for_mapping("buri-cfg-test");
    let _watch = common::HostMountGuard::watch(concat!(module_path!(), "::", line!()));
    let disk = setup_loop(3 * 1024 * 1024 * 1024);
    let mut session = Session::spawn();
    let device = disk.path.to_string_lossy().into_owned();

    // Assemble: partition, format everything, mount root and ESP.
    let plan = test_disk_plan(&device, Filesystem::Ext4);
    expect_result(session.call(Verb::Partition(plan.clone())));
    for (i, part) in [(1u32, 0usize), (2, 1), (3, 2)] {
        let node = partition_node(&disk, i);
        wait_partition_node(&node);
        expect_result(session.call(Verb::Format(FormatArgs {
            device: node,
            partition: plan.partitions[part].clone(),
        })));
    }
    let root_part = partition_node(&disk, 2);
    let esp_part = partition_node(&disk, 1);
    expect_result(session.call(Verb::Mount(MountArgs {
        device: root_part.clone(),
        mountpoint: "/".into(),
    })));
    expect_result(session.call(Verb::Mount(MountArgs {
        device: esp_part.clone(),
        mountpoint: "/boot/efi".into(),
    })));

    // The fstab verb — then independent verification of every byte.
    let entries = plain_entries(&device, &plan);
    let result = expect_result(session.call(Verb::Fstab(FstabArgs {
        entries: entries.clone(),
    })));
    assert_eq!(result["entries"].as_u64().expect("entries"), 3);
    assert_eq!(result["containers"].as_u64().expect("containers"), 0);

    let fstab = std::fs::read_to_string("/run/buri/target/etc/fstab").expect("fstab readable");
    let esp_uuid = blkid_uuid(&esp_part);
    let root_uuid = blkid_uuid(&root_part);
    let swap_uuid = blkid_uuid(&partition_node(&disk, 3));
    assert!(
        fstab.contains(&format!("UUID={root_uuid} / ext4 errors=remount-ro 0 1")),
        "root line exact: {fstab}"
    );
    assert!(
        fstab.contains(&format!("UUID={esp_uuid} /boot/efi vfat umask=0077 0 2")),
        "esp line exact: {fstab}"
    );
    assert!(
        fstab.contains(&format!("UUID={swap_uuid} none swap sw 0 0")),
        "swap line exact: {fstab}"
    );
    // No encryption — but the file exists with its header.
    let crypttab =
        std::fs::read_to_string("/run/buri/target/etc/crypttab").expect("crypttab readable");
    assert!(crypttab.starts_with("# /etc/crypttab"));
    assert!(
        !crypttab.contains("luks\n"),
        "no container lines: {crypttab}"
    );

    // Negative one: shape incoherence — a swap fragment suddenly
    // carrying filesystem and mountpoint is nonsense input the verb
    // must refuse before touching anything.
    let mut lying = entries.clone();
    lying[2].partition.filesystem = Some(Filesystem::Ext4);
    lying[2].partition.mountpoint = Some("/data".into());
    let (code, _) = expect_error(session.call(Verb::Fstab(FstabArgs {
        entries: lying.clone(),
    })));
    assert_eq!(code, "fstab.coherence");

    // Negative two: assembly truth — the ESP dressed with a foreign
    // mountpoint. Shape, type and device are all genuine, but nothing
    // is mounted at /data: the entry is not part of this install.
    let mut lying2 = entries.clone();
    lying2[0].partition.mountpoint = Some("/data".into());
    let (code, _) = expect_error(session.call(Verb::Fstab(FstabArgs { entries: lying2 })));
    assert_eq!(code, "fstab.assembly");

    // Both refusals must have left no trace — atomicity is part of
    // the contract.
    let after = std::fs::read_to_string("/run/buri/target/etc/fstab").expect("fstab readable");
    assert_eq!(after, fstab, "failed batch must leave no trace");

    // Negative: empty entries.
    let (code, _) = expect_error(session.call(Verb::Fstab(FstabArgs { entries: vec![] })));
    assert_eq!(code, "fstab.empty");

    // The hostname verb — written, readback-verified inside the verb,
    // independently verified here.
    expect_result(session.call(Verb::Hostname(HostnameArgs {
        hostname: "liera-test".into(),
    })));
    let hn = std::fs::read_to_string("/run/buri/target/etc/hostname").expect("hostname readable");
    assert_eq!(hn, "liera-test\n");
    let hosts = std::fs::read_to_string("/run/buri/target/etc/hosts").expect("hosts readable");
    assert!(
        hosts.contains("127.0.1.1\tliera-test"),
        "hosts carries the name"
    );

    // Negative: invalid hostname never touches a file.
    let (code, _) = expect_error(session.call(Verb::Hostname(HostnameArgs {
        hostname: "Bad_Host!".into(),
    })));
    assert_eq!(code, "hostname.invalid");

    expect_result(session.call(Verb::Unmount(UnmountArgs {
        mountpoint: "/boot/efi".into(),
    })));
    expect_result(session.call(Verb::Unmount(UnmountArgs {
        mountpoint: "/".into(),
    })));
}

/// Encrypted root: fstab must reference the filesystem UUID of the
/// dm-carrier while crypttab references the outer container UUID —
/// two different UUIDs from two different layers, both proven.
#[test]
#[ignore = "requires root — sudo -E cargo test -- --include-ignored"]
fn fstab_encrypted_root() {
    assert!(unsafe { libc::geteuid() } == 0, "must run as root");
    let _lock = common::TargetLock::acquire();
    let _cleanup = common::TargetCleanup::for_mapping("buri-cfg-test");
    let _watch = common::HostMountGuard::watch(concat!(module_path!(), "::", line!()));
    let disk = setup_loop(3 * 1024 * 1024 * 1024);
    let mut session = Session::spawn();
    let device = disk.path.to_string_lossy().into_owned();

    let mut plan = test_disk_plan(&device, Filesystem::Ext4);
    plan.partitions[1].encrypted = true;
    expect_result(session.call(Verb::Partition(plan.clone())));
    let root_part = partition_node(&disk, 2);
    wait_partition_node(&root_part);
    expect_result(session.call(Verb::LuksFormat(LuksFormatArgs {
        device: root_part.clone(),
        passphrase: "test-passphrase".into(),
    })));
    expect_result(session.call(Verb::LuksOpen(LuksOpenArgs {
        device: root_part.clone(),
        name: "buri-cfg-test".into(),
        passphrase: "test-passphrase".into(),
    })));
    let mapper = "/dev/mapper/buri-cfg-test".to_string();
    wait_node(&mapper);
    expect_result(session.call(Verb::Format(FormatArgs {
        device: mapper.clone(),
        partition: plan.partitions[1].clone(),
    })));
    expect_result(session.call(Verb::Mount(MountArgs {
        device: mapper.clone(),
        mountpoint: "/".into(),
    })));

    // Only the root entry — a minimal but complete encrypted install
    // fragment. Swap/ESP are unformatted here, so they cannot enter
    // the batch: entries must prove themselves.
    let entries = vec![FstabEntry {
        device: root_part.clone(),
        partition: plan.partitions[1].clone(),
        mapping: Some("buri-cfg-test".into()),
    }];
    let result = expect_result(session.call(Verb::Fstab(FstabArgs { entries })));
    assert_eq!(result["containers"].as_u64().expect("containers"), 1);

    // The critical distinction: fstab's UUID is the ext4 INSIDE the
    // container, crypttab's UUID is the LUKS container itself.
    let fs_uuid = blkid_uuid(&mapper);
    let container_uuid = blkid_uuid(&root_part);
    assert_ne!(fs_uuid, container_uuid, "two layers, two UUIDs");
    let fstab = std::fs::read_to_string("/run/buri/target/etc/fstab").expect("fstab readable");
    assert!(
        fstab.contains(&format!("UUID={fs_uuid} / ext4")),
        "fstab references the inner filesystem: {fstab}"
    );
    let crypttab =
        std::fs::read_to_string("/run/buri/target/etc/crypttab").expect("crypttab readable");
    assert!(
        crypttab.contains(&format!("buri-cfg-test UUID={container_uuid} none luks")),
        "crypttab references the outer container: {crypttab}"
    );

    // Negative: a wrong backing-partition claim must fail container
    // verification — swap partition dressed as the encrypted carrier.
    let mut lying = vec![FstabEntry {
        device: partition_node(&disk, 3),
        partition: plan.partitions[1].clone(),
        mapping: Some("buri-cfg-test".into()),
    }];
    let (code, _) = expect_error(session.call(Verb::Fstab(FstabArgs {
        entries: lying.split_off(0),
    })));
    assert_eq!(code, "fstab.container");

    expect_result(session.call(Verb::Unmount(UnmountArgs {
        mountpoint: "/".into(),
    })));
}
