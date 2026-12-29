// Copyright (C) Jörg Schröder
//! Unit tests for the pure plan derivations of types.rs — kept in a
//! sibling file because the module itself carries the truth and the
//! truth stays readable under the house size limit.

use super::*;

/// The mount ordering regression test — the exact shape that once
/// shadowed /boot under / because slash counting sorts both as
/// depth one. Component depth must place parents strictly before
/// children in every shape.
#[test]
fn mount_steps_order_parents_before_children() {
    for encrypt in [false, true] {
        let plan = whole_disk_plan("/dev/testdisk", encrypt);
        let steps = mount_steps(&plan, "/dev/testdisk-root");
        let order: Vec<&str> = steps.iter().map(|(mp, _)| mp.as_str()).collect();
        let pos = |mp: &str| order.iter().position(|m| *m == mp).unwrap();
        assert!(
            pos("/") < pos("/boot/efi"),
            "root before esp in every shape: {order:?}"
        );
        if encrypt {
            assert!(
                pos("/") < pos("/boot"),
                "root before /boot in the encrypted shape: {order:?}"
            );
            assert!(
                pos("/boot") < pos("/boot/efi"),
                "/boot before the esp nested inside it: {order:?}"
            );
        }
    }
}

/// The node resolution by role must land on the partition the
/// layout actually carries — the encrypted shape shifts the root
/// by the /boot partition, index arithmetic is not a constant.
#[test]
fn node_of_role_follows_the_layout() {
    let plain = whole_disk_plan("/dev/sda", false);
    assert_eq!(
        node_of_role(&plain, PartitionRole::Root).as_deref(),
        Some("/dev/sda3")
    );
    let encrypted = whole_disk_plan("/dev/sda", true);
    assert_eq!(
        node_of_role(&encrypted, PartitionRole::Root).as_deref(),
        Some("/dev/sda4")
    );
}
