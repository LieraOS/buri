// Copyright (C) Jörg Schröder
//! The shared installation pipeline — the complete verb sequence of
//! a real install, shared by every test that needs an installed
//! system rather than testing one verb in isolation. Centralizing it
//! is the copy-paste rule applied honestly: the sequence is the same
//! in production, so it is written once here.
//!
//! The sequence: partition → format → mount → copy → fstab →
//! hostname → locale → users → serial-console customization →
//! initramfs → bootloader → unmount. Every step goes over the real
//! protocol to the real helper; the results are returned for the
//! calling test's own assertions.

use std::path::Path;

use buri::protocol::verb::{
    BootloaderArgs, CopyArgs, FormatArgs, FstabArgs, FstabEntry, HostnameArgs, LocaleArgs,
    MountArgs, UnmountArgs, UsersArgs, Verb,
};

use super::{expect_result, partition_node, wait_partition_node, LoopDevice, Session};

/// What the pipeline established — handed back so callers assert on
/// facts instead of re-running steps.
pub struct InstallOutcome {
    /// Bytes the copy engine reported.
    pub copied_bytes: u64,
    /// fstab entries written.
    pub fstab_entries: u64,
    /// locale archive size reported by the locale verb.
    pub archive_bytes: u64,
    /// menuentry count reported by the bootloader verb.
    pub menuentries: u64,
    /// nvram truth reported by the bootloader verb.
    pub nvram: bool,
}

/// The disk layout every full-install test uses — the wizard's own
/// whole-disk truth out of the library, never a copy: whatever the
/// installer would write onto a user's disk is exactly what the
/// tests install and boot. `encrypt` selects the LUKS carrier shape
/// exactly as the wizard's encryption checkbox does.
/// The passphrase every encrypted test install uses — fixed so the
/// boot proofs can answer the passphrase prompts on the serial wire.
pub const TEST_LUKS_PASSPHRASE: &str = "buri-test-luks-passphrase";

pub fn install_disk_plan(device: &str) -> buri::plan::types::DiskPlan {
    install_disk_plan_encrypted(device, false)
}

/// The same truth with the encryption decision explicit — the LUKS
/// boot tests need the encrypted shape.
pub fn install_disk_plan_encrypted(device: &str, encrypt: bool) -> buri::plan::types::DiskPlan {
    buri::plan::types::whole_disk_plan(device, encrypt)
}

/// Write the serial measurement channel into the target's grub
/// defaults. Test-design customization, stated plainly — production
/// installs neither need nor get any of this:
///
/// - console=ttyS0 on the kernel command line: the kernel log and
///   systemd's automatic serial-getty become visible on the wire.
/// - GRUB_TERMINAL=serial: GRUB ITSELF speaks on the serial line —
///   menu, errors, file-not-found, everything. Without this the
///   pre-kernel phase is a black box in a headless harness, and a
///   black box is not a measurement instrument.
/// - GRUB_SERIAL_COMMAND: explicit serial parameters so the terminal
///   setup never depends on compile-time defaults.
fn enable_serial_console() {
    let path = "/run/buri/target/etc/default/grub";
    let current = std::fs::read_to_string(path).unwrap_or_default();
    let mut replaced = false;
    let mut out = String::new();
    for line in current.lines() {
        if line.starts_with("GRUB_CMDLINE_LINUX_DEFAULT=") {
            out.push_str("GRUB_CMDLINE_LINUX_DEFAULT=\"console=ttyS0\"\n");
            replaced = true;
        } else {
            out.push_str(line);
            out.push('\n');
        }
    }
    if !replaced {
        out.push_str("GRUB_CMDLINE_LINUX_DEFAULT=\"console=ttyS0\"\n");
    }
    out.push_str("GRUB_TERMINAL=serial\n");
    out.push_str("GRUB_SERIAL_COMMAND=\"serial --speed=115200 --unit=0\"\n");
    std::fs::write(path, out).expect("grub defaults writable");
}

/// Dump the boot-relevant lines of the generated grub.cfg to stderr —
/// the facts a boot failure will be diagnosed from, captured while
/// the target is still mounted. Facts, never riddles.
fn dump_grub_cfg_facts() {
    let path = "/run/buri/target/boot/grub/grub.cfg";
    let cfg = match std::fs::read_to_string(path) {
        Ok(cfg) => cfg,
        Err(e) => {
            eprintln!("GRUBCFG: unreadable: {e}");
            return;
        }
    };
    for line in cfg.lines() {
        let t = line.trim();
        if t.starts_with("linux ")
            || t.starts_with("initrd ")
            || t.starts_with("search ")
            || t.starts_with("set root")
            || t.starts_with("serial ")
            || t.starts_with("terminal")
            || t.starts_with("menuentry ")
            || t.starts_with("set timeout")
        {
            eprintln!("GRUBCFG: {t}");
        }
    }
}

/// Run the full installation sequence against a prepared loop disk.
/// `serial_console` enables the measurement channel boot proofs need;
/// pure verb tests pass false and get an untainted production shape.
/// `leave_mounted` skips the final unmount pair for callers that
/// inspect the installed tree afterwards (and then unmount exactly
/// as production would); boot tests pass false.
pub fn install_system(
    session: &mut Session,
    disk: &LoopDevice,
    source_image: &Path,
    serial_console: bool,
    leave_mounted: bool,
) -> InstallOutcome {
    install_system_encrypted(
        session,
        disk,
        source_image,
        serial_console,
        leave_mounted,
        false,
    )
}

/// The same installation with the encryption decision explicit —
/// the sequence branches exactly as production does: LUKS format
/// and open before the filesystem, the mapper node as the root
/// device, the fstab mapping written so the boot chain knows its
/// container, and a close at the end. `leave_mounted` callers
/// inherit the open mapping exactly like they inherit the mounts.
#[allow(clippy::too_many_arguments)]
pub fn install_system_encrypted(
    session: &mut Session,
    disk: &LoopDevice,
    source_image: &Path,
    serial_console: bool,
    leave_mounted: bool,
    encrypt: bool,
) -> InstallOutcome {
    let device = disk.path.to_string_lossy().into_owned();
    let plan = install_disk_plan_encrypted(&device, encrypt);

    // First act, exactly like production: reset the stage. Tests can
    // panic mid-install, and the corpse of a dead run — stale mounts,
    // an open mapping — must never poison the next one.
    expect_result(
        session.call(Verb::ResetTarget(buri::protocol::verb::ResetTargetArgs {
            mapping_name: "buri-root".into(),
        })),
    );

    expect_result(session.call(Verb::Partition(plan.clone())));

    // The root carrier — encrypted shape formats the MAPPING, never
    // the carrier, exactly like production: the filesystem lives
    // inside the opened container.
    // The root carrier resolves by ROLE from the plan itself — the
    // encrypted shape carries the extra /boot partition, so any
    // hardcoded number would address the wrong partition there.
    let root_carrier =
        buri::plan::types::node_of_role(&plan, buri::plan::types::PartitionRole::Root)
            .expect("the whole-disk plan always carries a root partition");
    let root_node = if encrypt {
        let carrier = root_carrier.clone();
        wait_partition_node(&carrier);
        expect_result(
            session.call(Verb::LuksFormat(buri::protocol::verb::LuksFormatArgs {
                device: carrier.clone(),
                passphrase: TEST_LUKS_PASSPHRASE.into(),
            })),
        );
        expect_result(
            session.call(Verb::LuksOpen(buri::protocol::verb::LuksOpenArgs {
                device: carrier,
                name: "buri-root".into(),
                passphrase: TEST_LUKS_PASSPHRASE.into(),
            })),
        );
        "/dev/mapper/buri-root".to_string()
    } else {
        wait_partition_node(&root_carrier);
        root_carrier.clone()
    };

    // Format and mount derivations are the library's own — the exact
    // functions the production sequence uses, because a test that
    // derives its own order proves its own order.
    // Freshly written partition nodes need a breath before the
    // kernel publishes them — every carrier in the plan, never the
    // mapping (which cryptsetup itself created synchronously).
    for idx in 0..plan.partitions.len() {
        wait_partition_node(&partition_node(disk, (idx + 1) as u32));
    }
    for (device, partition) in buri::plan::types::format_steps(&plan, &root_node) {
        expect_result(session.call(Verb::Format(FormatArgs { device, partition })));
    }
    let mount_steps = buri::plan::types::mount_steps(&plan, &root_node);
    for (mountpoint, device) in &mount_steps {
        expect_result(session.call(Verb::Mount(MountArgs {
            device: device.clone(),
            mountpoint: mountpoint.clone(),
        })));
    }
    // The copy source arrives exactly as production mounts it:
    // the squashfs loop-mounted read-only, copied out of, released
    // afterwards — the test must never exercise a convenience path
    // production does not have.
    expect_result(
        session.call(Verb::SourceMount(buri::protocol::verb::SourceMountArgs {
            squashfs: source_image.to_string_lossy().into_owned(),
        })),
    );
    let copy_result = expect_result(session.call(Verb::Copy(CopyArgs {
        source: "/run/buri/source".into(),
    })));
    expect_result(session.call(Verb::SourceUnmount));

    // Fstab entries derive from the plan itself — index arithmetic
    // is the plan's own order, because the encrypted shape carries
    // the extra /boot partition and hardcoded numbers would write
    // the past instead of the layout.
    let entries: Vec<FstabEntry> = plan
        .partitions
        .iter()
        .enumerate()
        .map(|(idx, part)| FstabEntry {
            device: partition_node(disk, (idx + 1) as u32),
            partition: part.clone(),
            mapping: if part.encrypted {
                Some("buri-root".into())
            } else {
                None
            },
        })
        .collect();
    let fstab_result = expect_result(session.call(Verb::Fstab(FstabArgs { entries })));

    expect_result(session.call(Verb::Hostname(HostnameArgs {
        hostname: "buri-testbox".into(),
    })));
    let locale_result = expect_result(session.call(Verb::Locale(LocaleArgs {
        locale: "de_DE.UTF-8".into(),
        timezone: "Europe/Berlin".into(),
        keyboard: buri::plan::types::KeyboardPlan {
            layout: "de".into(),
            variant: String::new(),
        },
    })));
    expect_result(session.call(Verb::Users(UsersArgs {
        users: vec![buri::plan::types::UserPlan {
            name: "alice".into(),
            full_name: "Alice Test".into(),
            password: "test-password".into(),
            sudo: true,
            primary: true,
        }],
        root_password: Some("root-test-password".into()),
    })));
    if serial_console {
        enable_serial_console();
    }
    expect_result(session.call(Verb::Initramfs));
    let boot_result = expect_result(session.call(Verb::Bootloader(BootloaderArgs {
        efi: true,
        bios_disk: Some(device),
        efi_id: "liera-test".into(),
    })));
    if serial_console {
        dump_grub_cfg_facts();
    }

    if !leave_mounted {
        for (mountpoint, _) in mount_steps.iter().rev() {
            expect_result(session.call(Verb::Unmount(UnmountArgs {
                mountpoint: mountpoint.clone(),
            })));
        }
        if encrypt {
            // Exactly as production: the container closes once the
            // tree it carried is unmounted — a boot proof must never
            // inherit a half-open mapping.
            expect_result(
                session.call(Verb::LuksClose(buri::protocol::verb::LuksCloseArgs {
                    name: "buri-root".into(),
                })),
            );
        }
    }

    InstallOutcome {
        copied_bytes: copy_result["bytes"].as_u64().expect("copy bytes"),
        fstab_entries: fstab_result["entries"].as_u64().expect("fstab entries"),
        archive_bytes: locale_result["archive_bytes"]
            .as_u64()
            .expect("archive bytes"),
        menuentries: boot_result["menuentries"].as_u64().expect("menuentries"),
        nvram: boot_result["nvram"].as_bool().expect("nvram truth"),
    }
}
