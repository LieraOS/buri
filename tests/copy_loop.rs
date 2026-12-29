// Copyright (C) Jörg Schröder
//! Loop-device integration test for the copy verb — a fixture tree is
//! replicated through the real protocol into a real mounted target
//! and verified independently. Requires root:
//! sudo -E cargo test -- --include-ignored

mod common;

use std::path::PathBuf;

use buri::plan::types::Filesystem;
use buri::protocol::verb::{CopyArgs, FormatArgs, MountArgs, UnmountArgs, Verb};

use common::{
    expect_error, expect_result, partition_node, setup_loop, test_disk_plan, wait_partition_node,
    Session,
};

/// Force-clean mounts under the helper target root, pass or fail.
/// Build a fixture tree resembling a miniature system root.
fn fixture_tree() -> PathBuf {
    let unique = format!(
        "buri-copysrc-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.subsec_nanos())
            .unwrap_or(0)
    );
    let root = std::env::temp_dir().join(unique);
    std::fs::create_dir_all(root.join("etc/ssh")).expect("mkdir");
    std::fs::create_dir_all(root.join("usr/bin")).expect("mkdir");
    std::fs::create_dir_all(root.join("proc")).expect("mkdir — boundary shape");
    std::fs::create_dir_all(root.join("boot/efi")).expect("mkdir — the mountpoint shape");
    std::fs::write(root.join("etc/os-release"), "NAME=buri-test\n").expect("write");
    std::fs::write(root.join("usr/bin/hello"), "#!/bin/sh\necho hello\n").expect("write");
    std::fs::write(root.join("etc/machine-id"), "must-not-cross").expect("write");
    std::fs::write(root.join("etc/ssh/ssh_host_ed25519_key"), "secret").expect("write");
    std::os::unix::fs::symlink("../etc/os-release", root.join("usr/bin/oslink")).expect("symlink");
    root
}

/// Full copy roundtrip plus negatives — one test because the fixed
/// target root cannot serve parallel assemblies.
#[test]
#[ignore = "requires root — sudo -E cargo test -- --include-ignored"]
fn copy_into_mounted_target_and_negatives() {
    assert!(unsafe { libc::geteuid() } == 0, "must run as root");
    let _lock = common::TargetLock::acquire();
    let _cleanup = common::TargetCleanup::for_mapping("buri-root");
    let _watch = common::HostMountGuard::watch(concat!(module_path!(), "::", line!()));
    let disk = setup_loop(3 * 1024 * 1024 * 1024);
    let mut session = Session::spawn();
    let device = disk.path.to_string_lossy().into_owned();

    let plan = test_disk_plan(&device, Filesystem::Ext4);
    expect_result(session.call(Verb::Partition(plan.clone())));
    let root_part = partition_node(&disk, 2);
    wait_partition_node(&root_part);
    expect_result(session.call(Verb::Format(FormatArgs {
        device: root_part.clone(),
        partition: plan.partitions[1].clone(),
    })));

    // The copy verb must refuse before the target is even mounted —
    // copying into the bare tmpfs would be the silent killer.
    let source = fixture_tree();
    let (code, _) = expect_error(session.call(Verb::Copy(CopyArgs {
        source: source.to_string_lossy().into_owned(),
    })));
    assert_eq!(code, "copy.target");

    // Mount, copy, verify — independently of everything the verb says.
    // The ESP is mounted too: this is the exact production assembly
    // shape, and it exercises the engine's foreign-mount discipline —
    // the target's /boot/efi is a vfat mountpoint root that must not
    // be metadata-stamped (vfat cannot carry unix metadata), while the
    // pre-existing /boot parent must simply be tolerated.
    expect_result(session.call(Verb::Mount(MountArgs {
        device: root_part.clone(),
        mountpoint: "/".into(),
    })));
    let esp_part = partition_node(&disk, 1);
    wait_partition_node(&esp_part);
    expect_result(session.call(Verb::Format(FormatArgs {
        device: esp_part.clone(),
        partition: plan.partitions[0].clone(),
    })));
    expect_result(session.call(Verb::Mount(MountArgs {
        device: esp_part,
        mountpoint: "/boot/efi".into(),
    })));
    let result = expect_result(session.call(Verb::Copy(CopyArgs {
        source: source.to_string_lossy().into_owned(),
    })));
    assert!(result["files"].as_u64().expect("files count") >= 2);
    assert!(
        result["verified"].as_u64().expect("verified count")
            >= result["files"].as_u64().expect("files")
    );

    // Independent truth: content exact, symlink real, exclusions held.
    let target = "/run/buri/target";
    assert_eq!(
        std::fs::read_to_string(format!("{target}/etc/os-release")).expect("read"),
        "NAME=buri-test\n"
    );
    let link = std::fs::symlink_metadata(format!("{target}/usr/bin/oslink")).expect("meta");
    assert!(link.file_type().is_symlink(), "symlink survives as symlink");
    assert!(
        !std::path::Path::new(&format!("{target}/etc/machine-id")).exists(),
        "machine-id must not cross"
    );
    assert!(
        !std::path::Path::new(&format!("{target}/etc/ssh/ssh_host_ed25519_key")).exists(),
        "host keys must not cross"
    );

    // A nonexistent source is an honest error.
    let (code, _) = expect_error(session.call(Verb::Copy(CopyArgs {
        source: "/buri-no-such-tree".into(),
    })));
    assert_eq!(code, "copy.source");

    // The vfat mountpoint root is alive and untouched — the copy
    // succeeding at all is the proof, because a metadata stamp on
    // vfat would have failed the run.
    assert!(
        std::path::Path::new("/run/buri/target/boot/efi").is_dir(),
        "mountpoint root intact"
    );

    expect_result(session.call(Verb::Unmount(UnmountArgs {
        mountpoint: "/boot/efi".into(),
    })));
    expect_result(session.call(Verb::Unmount(UnmountArgs {
        mountpoint: "/".into(),
    })));
    let _ = std::fs::remove_dir_all(&source);
}
