// Copyright (C) Jörg Schröder
//! The system-configuration integration test — the detail examination
//! of a fully installed system: fstab, hostname, locale, users,
//! initramfs and bootloader artifacts, verified through independent
//! filesystem truth after the shared pipeline ran. The pipeline
//! itself lives in common::install (written once, used by every test
//! that needs an installed system); THIS test is the one that looks
//! at the result with a magnifying glass.
//!
//! Requires root and (on first run) network for debootstrap:
//! tests/run-root-tests.sh

mod common;

use buri::protocol::verb::{LocaleArgs, UnmountArgs, UsersArgs, Verb};

use common::fixture::ensure_squashfs;
use common::install::install_system;
use common::{expect_error, expect_result, setup_loop, Session};

/// The detail roundtrip — one test, because the fixed target root
/// serves exactly one assembly at a time, exactly as in production.
#[test]
#[ignore = "requires root — tests/run-root-tests.sh"]
fn system_configuration_roundtrip() {
    assert!(unsafe { libc::geteuid() } == 0, "must run as root");
    let _lock = common::TargetLock::acquire();
    let _cleanup = common::TargetCleanup::for_mapping("buri-root");
    let _watch = common::HostMountGuard::watch(concat!(module_path!(), "::", line!()));
    let fixture = ensure_squashfs();
    let disk = setup_loop(4 * 1024 * 1024 * 1024);
    let mut session = Session::spawn();

    // leave_mounted: this test IS the inspection — it unmounts itself
    // at the end, exercising the unmount verbs as part of its duty.
    let outcome = install_system(&mut session, &disk, &fixture, false, true);

    // Pipeline-reported truth.
    assert!(outcome.copied_bytes > 0, "copy reported bytes");
    assert_eq!(outcome.fstab_entries, 2, "bios-boot carrier produces none");
    assert!(outcome.archive_bytes > 0, "locale archive built");
    assert!(outcome.menuentries > 0, "grub config carries entries");
    assert!(!outcome.nvram, "BIOS-booted host: nvram truth is false");

    // fstab — independently re-read.
    let fstab = std::fs::read_to_string("/run/buri/target/etc/fstab").expect("fstab");
    assert!(
        fstab.lines().any(|l| l.contains("ext4")),
        "root line in fstab"
    );
    assert!(
        fstab.lines().any(|l| l.contains("vfat")),
        "esp line in fstab"
    );

    // locale — symlink truth, keyboard truth.
    let tz_link = std::fs::read_link("/run/buri/target/etc/localtime").expect("localtime link");
    assert_eq!(
        tz_link.to_string_lossy(),
        "/usr/share/zoneinfo/Europe/Berlin"
    );
    let kbd = std::fs::read_to_string("/run/buri/target/etc/default/keyboard").expect("kbd");
    assert!(kbd.contains("XKBLAYOUT=\"de\""));

    // users — account and shadow truth inside the target.
    let passwd = std::fs::read_to_string("/run/buri/target/etc/passwd").expect("passwd");
    assert!(passwd.lines().any(|l| l.starts_with("alice:")));
    let shadow = std::fs::read_to_string("/run/buri/target/etc/shadow").expect("shadow");
    let alice_hash = shadow
        .lines()
        .find(|l| l.starts_with("alice:"))
        .and_then(|l| l.split(':').nth(1))
        .unwrap_or("");
    assert!(
        alice_hash.starts_with('$'),
        "real hash, not locked: {alice_hash}"
    );

    // bootloader artifacts — both firmware paths plus the fallback.
    assert!(
        std::path::Path::new("/run/buri/target/boot/efi/EFI/liera-test/grubx64.efi").exists(),
        "EFI binary in the distributor path"
    );
    assert!(
        std::path::Path::new("/run/buri/target/boot/efi/EFI/BOOT/BOOTX64.EFI").exists(),
        "UEFI fallback path populated"
    );
    assert!(
        std::path::Path::new("/run/buri/target/boot/grub/i386-pc").is_dir(),
        "BIOS module tree"
    );

    // Negative matrix — the input refusals that must never degrade.
    let (code, _) = expect_error(session.call(Verb::Locale(LocaleArgs {
        locale: "de_DE.UTF-8".into(),
        timezone: "Middleearth/Shire".into(),
        keyboard: buri::plan::types::KeyboardPlan {
            layout: "de".into(),
            variant: String::new(),
        },
    })));
    assert_eq!(code, "locale.timezone");
    let (code, _) = expect_error(session.call(Verb::Users(UsersArgs {
        users: vec![buri::plan::types::UserPlan {
            name: "mallory".into(),
            full_name: "Evil:x:0:0".into(),
            password: "x".into(),
            sudo: false,
            primary: false,
        }],
        root_password: None,
    })));
    assert_eq!(code, "users.gecos");

    // The unmount pair — exercised here as part of this test's duty.
    expect_result(session.call(Verb::Unmount(UnmountArgs {
        mountpoint: "/boot/efi".into(),
    })));
    expect_result(session.call(Verb::Unmount(UnmountArgs {
        mountpoint: "/".into(),
    })));
}
