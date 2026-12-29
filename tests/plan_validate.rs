// Copyright (C) Jörg Schröder
//! Structural validation tests for the install plan — the shared
//! contract the UI checks for feedback and the helper enforces
//! authoritatively before anything destructive runs.

use buri::plan::types::*;
use buri::plan::validate::{valid_login_name, validate_structure};

/// Build a minimal structurally valid plan — the baseline each test
/// mutates exactly one aspect of, so a failing assertion names its
/// cause precisely.
fn valid_plan() -> InstallPlan {
    InstallPlan {
        disks: vec![DiskPlan {
            device: "/dev/sda".into(),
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
                    size_bytes: 100 * 1024 * 1024 * 1024,
                    role: PartitionRole::Root,
                    filesystem: Some(Filesystem::Ext4),
                    mountpoint: Some("/".into()),
                    encrypted: false,
                },
            ],
        }],
        root_filesystem: Filesystem::Ext4,
        encryption: Encryption::None,
        swap: Swap::None,
        hostname: "liera-test".into(),
        users: vec![UserPlan {
            name: "alice".into(),
            full_name: "Alice".into(),
            password: "secret".into(),
            sudo: true,
            primary: true,
        }],
        root_password: None,
        timezone: "Europe/Berlin".into(),
        locale: "de_DE.UTF-8".into(),
        keyboard: KeyboardPlan {
            layout: "de".into(),
            variant: String::new(),
        },
        kernel_variant: "gaming".into(),
        driver_choice: DriverChoice::Auto,
        software: SoftwarePlan::default(),
        carry_network: true,
    }
}

/// The baseline must be clean — if this fails, every other test here
/// is measuring noise.
#[test]
fn valid_plan_passes() {
    assert!(validate_structure(&valid_plan()).is_empty());
}

/// An install without any user is structurally broken.
#[test]
fn empty_users_violated() {
    let mut plan = valid_plan();
    plan.users.clear();
    let violations = validate_structure(&plan);
    assert!(violations.iter().any(|v| v.code == "users.empty"));
}

/// Exactly one primary user is required — zero or two are equally wrong.
#[test]
fn primary_count_enforced() {
    let mut plan = valid_plan();
    plan.users[0].primary = false;
    assert!(validate_structure(&plan)
        .iter()
        .any(|v| v.code == "users.primary"));
    let mut plan = valid_plan();
    plan.users.push(plan.users[0].clone());
    assert!(validate_structure(&plan)
        .iter()
        .any(|v| v.code == "users.primary"));
}

/// Two root partitions cannot produce a bootable layout.
#[test]
fn single_root_enforced() {
    let mut plan = valid_plan();
    let extra = plan.disks[0].partitions[1].clone();
    plan.disks[0].partitions.push(extra);
    assert!(validate_structure(&plan)
        .iter()
        .any(|v| v.code == "disks.root"));
}

/// Encryption flags and passphrase must agree in both directions.
#[test]
fn encryption_coherence_enforced() {
    let mut plan = valid_plan();
    plan.disks[0].partitions[1].encrypted = true;
    assert!(validate_structure(&plan)
        .iter()
        .any(|v| v.code == "encryption.missing"));

    let mut plan = valid_plan();
    plan.encryption = Encryption::Luks {
        passphrase: "x".into(),
    };
    assert!(validate_structure(&plan)
        .iter()
        .any(|v| v.code == "encryption.unused"));
}

/// Role/filesystem/mountpoint coherence in both directions, plus
/// the EFI-must-be-FAT32 rule.
#[test]
fn role_coherence_enforced() {
    // Swap carrying a filesystem is nonsense input.
    let mut plan = valid_plan();
    plan.disks[0].partitions.push(PartitionPlan {
        size_bytes: 1024 * 1024 * 1024,
        role: PartitionRole::Swap,
        filesystem: Some(Filesystem::Ext4),
        mountpoint: None,
        encrypted: false,
    });
    assert!(validate_structure(&plan)
        .iter()
        .any(|v| v.code == "disks.coherence"));

    // A mounted role missing its filesystem is equally broken.
    let mut plan = valid_plan();
    plan.disks[0].partitions[1].filesystem = None;
    assert!(validate_structure(&plan)
        .iter()
        .any(|v| v.code == "disks.coherence"));

    // The ESP must be FAT32 — the firmware reads nothing else.
    let mut plan = valid_plan();
    plan.disks[0].partitions[0].filesystem = Some(Filesystem::Ext4);
    assert!(validate_structure(&plan)
        .iter()
        .any(|v| v.code == "disks.efi"));
}

/// Hostname rules — empty or malformed names are broken identity.
#[test]
fn hostname_enforced() {
    let mut plan = valid_plan();
    plan.hostname = String::new();
    assert!(validate_structure(&plan)
        .iter()
        .any(|v| v.code == "identity.hostname"));
    let mut plan = valid_plan();
    plan.hostname = "Bad_Host!".into();
    assert!(validate_structure(&plan)
        .iter()
        .any(|v| v.code == "identity.hostname"));
    let mut plan = valid_plan();
    plan.hostname = "good-host-2".into();
    assert!(validate_structure(&plan).is_empty());
}

/// Login name rules as useradd enforces them in practice.
#[test]
fn login_name_rules() {
    assert!(valid_login_name("alice"));
    assert!(valid_login_name("alice-2"));
    assert!(valid_login_name("_svc"));
    assert!(!valid_login_name("2alice"));
    assert!(!valid_login_name("Alice"));
    assert!(!valid_login_name(""));
    assert!(!valid_login_name("a".repeat(33).as_str()));
}
