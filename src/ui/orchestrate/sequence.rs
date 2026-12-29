// Copyright (C) Jörg Schröder
//! The installation sequence — the heart of the installer. Every
//! step's output is the next step's input, and the order encodes
//! production truths:
//!
//! - the squashfs is the copy source, because the user installs what
//!   they tested — never a repository;
//! - removal runs BEFORE the medium-deb installations, because the
//!   subtraction pass must never rip out a dependency a driver
//!   bundle just pulled in;
//! - the optional update pass runs AFTER removal (no package is
//!   updated on its way out) and BEFORE every addition (everything
//!   built afterwards, DKMS modules most of all, compiles against
//!   the final updated environment);
//! - everything package-shaped runs BEFORE initramfs and bootloader,
//!   because kernels and drivers only exist in the target after
//!   their installation, and both boot-critical steps must see the
//!   final environment;
//! - driver/kernel/software bundle failures are warnings, not fatal
//!   — the system boots on the open stack or the standard kernel,
//!   and the final report names exactly what did not land. This is
//!   the behavior the distribution's production installer has always
//!   had, kept deliberately.
//!
//! What IS fatal: everything that shapes the disk and the boot chain
//! itself — partitioning, copy, fstab, initramfs, bootloader. A
//! system that cannot boot is worse than no system.

use buri::client::client::HelperClient;
use buri::protocol::message::EventKind;
use buri::protocol::verb::{
    BootloaderArgs, CopyArgs, FormatArgs, FstabArgs, FstabEntry, HostnameArgs, LocaleArgs,
    LuksFormatArgs, LuksOpenArgs, MountArgs, ResetTargetArgs, SourceMountArgs, UnmountArgs,
    UsersArgs, Verb,
};

use super::additions;
use super::disk_layout::{partition_node, wait_for_nodes, whole_disk_plan};
use super::plan::PlanSnapshot;
use super::{UiMessage, UiSender};

/// The fixed mapping name for an encrypted root — one name, no
/// variation, because the fstab/crypttab pair must reference it
/// exactly.
const ROOT_MAPPING: &str = "buri-root";

/// Where the helper mounts the squashfs — the constant is the
/// helper's own; the orchestrator mirrors it because the copy verb
/// speaks paths, not abstractions.
const SOURCE_ROOT: &str = "/run/buri/source";

/// One verb call with UI reporting — progress events stream into the
/// channel, and a helper error becomes the honest failure text.
fn call(
    client: &mut HelperClient,
    verb: Verb,
    sender: &UiSender,
) -> Result<serde_json::Value, String> {
    client
        .call_with_events(&verb, &mut |event| {
            if let EventKind::Progress { permille, detail } = event {
                let _ = sender.send(UiMessage::CopyProgress {
                    permille: *permille,
                    detail: detail.clone(),
                });
            }
        })
        .map(|answer| answer.result)
        .map_err(|e| format!("{e}"))
}

/// Execute the full sequence — see the module documentation for the
/// ordering truths this encodes.
pub fn run_installation(plan: &PlanSnapshot, sender: &UiSender) -> Result<(), String> {
    // One installation per machine, ever — enforced, not assumed.
    // The target root and the mapping name are machine-global
    // resources, and a second concurrent installer would not just
    // collide with the first: its stage reset would actively yank
    // the running installation apart. The lock is the same file the
    // integration tests serialize on, because the resource it guards
    // is the same — even a test run and a wizard install on one
    // machine must never interleave. Non-blocking: a machine with an
    // installation already in flight gets the honest sentence
    // immediately instead of a frozen wizard.
    let lock_file = std::fs::File::create("/tmp/buri-target.lock")
        .map_err(|e| format!("cannot create the installation lock: {e}"))?;
    use std::os::unix::io::AsRawFd;
    let locked = unsafe { libc::flock(lock_file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } == 0;
    if !locked {
        return Err(
            "another installation is already running on this machine — finish or close it first"
                .to_string(),
        );
    }

    let mut client = HelperClient::spawn().map_err(|e| format!("helper session failed: {e}"))?;

    // The sequence itself runs in its own function so its result can
    // be inspected here: a FAILED installation must not leave its
    // corpse behind. Within seconds of a failure the live session's
    // automounter would grab the open mapping like a freshly plugged
    // drive, the half-assembled target would stare at the user from
    // the file manager, and the next attempt would start on occupied
    // ground. Resetting here is prevention — the reset at the start
    // of the next attempt remains the defense for everything this
    // process cannot clean up itself (kill -9, power loss, crashes).
    // Best-effort with the same client: the original error is the
    // truth that matters, a cleanup failure is only logged.
    let outcome = execute_installation(plan, sender, &mut client);
    if outcome.is_err() {
        let _ = call(
            &mut client,
            Verb::ResetTarget(ResetTargetArgs {
                mapping_name: ROOT_MAPPING.into(),
            }),
            sender,
        );
    }
    outcome
}

/// The installation sequence proper — every step after the helper
/// session exists, before the lock and the failure accounting of
/// the public entry. All client references here are plain reborrows:
/// the session is owned by the caller for exactly the lifetime of
/// one installation attempt.
fn execute_installation(
    plan: &PlanSnapshot,
    sender: &UiSender,
    client: &mut HelperClient,
) -> Result<(), String> {
    let s = crate::ui::i18n::for_lang(&plan.ui_language);
    let step = |text: &str| {
        let _ = sender.send(UiMessage::Step(text.to_string()));
        let _ = sender.send(UiMessage::Log(format!("→ {text}")));
    };
    let warn = |text: &str| {
        let _ = sender.send(UiMessage::Log(format!("⚠ {text}")));
    };
    for warning in &plan.warnings {
        warn(warning);
    }

    let disk_plan = whole_disk_plan(&plan.disk, plan.encrypt);

    // The first act of every installation: reset the stage. A corpse
    // from a failed or killed previous attempt — stale mounts, the
    // source loop mount, the device-mapper mapping — would otherwise
    // collide with every step of this run. Silent no-op when clean,
    // an honest log line when it actually cleared something.
    let reset = call(
        client,
        Verb::ResetTarget(ResetTargetArgs {
            mapping_name: ROOT_MAPPING.into(),
        }),
        sender,
    )?;
    if reset["cleared"].as_bool().unwrap_or(false) {
        let _ = sender.send(UiMessage::Log(
            "  cleared the remains of a previous installation attempt".to_string(),
        ));
    }

    step(s.step_partition);
    call(client, Verb::Partition(disk_plan.clone()), sender)?;
    wait_for_nodes(&plan.disk);

    // Partition indices are never hardcoded here — the plan's own
    // order is the truth, because the shape differs between the plain
    // and the encrypted layout (the encrypted one carries the extra
    // /boot partition). The helper resolves a role to its device node
    // through the plan, so the layout can grow without this sequence
    // ever learning new numbers.
    let node_of = |role: buri::plan::types::PartitionRole| -> (String, usize) {
        let idx = disk_plan
            .partitions
            .iter()
            .position(|p| p.role == role)
            .unwrap_or_else(|| panic!("plan carries no {role:?} partition — layout truth broken"));
        (partition_node(&plan.disk, (idx + 1) as u32), idx)
    };
    let (root_carrier, _) = node_of(buri::plan::types::PartitionRole::Root);

    let root_device = if plan.encrypt {
        step(s.step_encryption);
        call(
            client,
            Verb::LuksFormat(LuksFormatArgs {
                device: root_carrier.clone(),
                passphrase: plan.luks_password.clone(),
            }),
            sender,
        )?;
        call(
            client,
            Verb::LuksOpen(LuksOpenArgs {
                device: root_carrier.clone(),
                name: ROOT_MAPPING.into(),
                passphrase: plan.luks_password.clone(),
            }),
            sender,
        )?;
        format!("/dev/mapper/{ROOT_MAPPING}")
    } else {
        root_carrier.clone()
    };

    step(s.step_filesystems);
    // The format derivation is the library's, shared with the tests:
    // every filesystem-carrying partition in plan order, the encrypted
    // root on the opened mapping instead of its carrier.
    for (device, part) in buri::plan::types::format_steps(&disk_plan, &root_device) {
        call(
            client,
            Verb::Format(FormatArgs {
                device,
                partition: part,
            }),
            sender,
        )?;
    }

    step(s.step_mount_target);
    // Mount derivation equally from the library — parents before
    // children, unmount at the end is its exact reverse.
    let mounts = buri::plan::types::mount_steps(&disk_plan, &root_device);
    for (mountpoint, device) in &mounts {
        call(
            client,
            Verb::Mount(MountArgs {
                device: device.clone(),
                mountpoint: mountpoint.clone(),
            }),
            sender,
        )?;
    }

    // The copy source is the squashfs — mounted for exactly the
    // duration of the copy, unmounted afterwards whatever the copy
    // outcome was: a failed installation must not leave loop mounts
    // pinned behind it.
    step(s.step_mount_source);
    call(
        client,
        Verb::SourceMount(SourceMountArgs {
            squashfs: plan.squashfs.clone(),
        }),
        sender,
    )?;
    step(s.step_copy);
    let copy_outcome = call(
        client,
        Verb::Copy(CopyArgs {
            source: SOURCE_ROOT.into(),
        }),
        sender,
    );
    let unmount_outcome = call(client, Verb::SourceUnmount, sender);
    copy_outcome?;
    unmount_outcome?;

    step(s.step_storage);
    let entries: Vec<FstabEntry> = disk_plan
        .partitions
        .iter()
        .enumerate()
        .map(|(i, p)| FstabEntry {
            device: partition_node(&plan.disk, (i + 1) as u32),
            partition: p.clone(),
            mapping: if p.encrypted {
                Some(ROOT_MAPPING.into())
            } else {
                None
            },
        })
        .collect();
    call(client, Verb::Fstab(FstabArgs { entries }), sender)?;

    step(s.step_configure);
    let hostname = format!("{}-pc", plan.users[0].name);
    call(client, Verb::Hostname(HostnameArgs { hostname }), sender)?;
    let timezone = plan.timezone.clone().unwrap_or_else(detect_live_timezone);
    let locale = locale_for_language(&plan.ui_language);
    call(
        client,
        Verb::Locale(LocaleArgs {
            locale,
            timezone,
            keyboard: plan.keyboard.clone(),
        }),
        sender,
    )?;

    step(s.step_users);
    call(
        client,
        Verb::Users(UsersArgs {
            users: plan.users.clone(),
            root_password: plan.root_password.clone(),
        }),
        sender,
    )?;

    step(s.step_network);
    call(client, Verb::NetworkCarryover, sender)?;

    additions::run_additions(plan, client, sender)?;

    step(s.step_initramfs);
    call(client, Verb::Initramfs, sender)?;

    step(s.step_bootloader);
    call(
        client,
        Verb::Bootloader(BootloaderArgs {
            efi: true,
            bios_disk: Some(plan.disk.clone()),
            efi_id: "buri".into(),
        }),
        sender,
    )?;

    step(s.step_finish);
    // Unmount in exact reverse mount order — children before parents,
    // whatever shape the layout carried.
    for (mountpoint, _) in mounts.iter().rev() {
        call(
            client,
            Verb::Unmount(UnmountArgs {
                mountpoint: mountpoint.clone(),
            }),
            sender,
        )?;
    }
    if plan.encrypt {
        use buri::protocol::verb::LuksCloseArgs;
        let _ = call(
            client,
            Verb::LuksClose(LuksCloseArgs {
                name: ROOT_MAPPING.into(),
            }),
            sender,
        );
    }
    let _ = sender.send(UiMessage::Log("installation complete".into()));
    Ok(())
}

/// The live session's own timezone — the honest fallback when the
/// location page never ran.
fn detect_live_timezone() -> String {
    std::fs::read_to_string("/etc/timezone")
        .map(|s| s.trim().to_string())
        .ok()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "Etc/UTC".into())
}

/// Map the UI language onto the locale the target generates — the
/// small truthful table of languages the welcome page offers.
fn locale_for_language(lang: &str) -> String {
    match lang {
        "de" => "de_DE.UTF-8".into(),
        _ => "en_US.UTF-8".into(),
    }
}
