// Copyright (C) Jörg Schröder
//! Types of the install plan.
//!
//! Every type here is plain serializable data — the plan crosses the
//! privilege boundary exactly once, as one document, after the user
//! confirmed the summary. The schema deliberately models intent, not
//! tool invocations: the helper translates intent into commands, never
//! the UI. That is what keeps the root side honest — there is no way
//! to smuggle a command through a plan, because plans do not contain
//! commands at all.

use serde::{Deserialize, Serialize};

/// The complete install plan produced by the wizard.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InstallPlan {
    /// Target disk layouts — what each disk looks like after the
    /// install. Covers every partitioning mode; the modes differ only
    /// in how the wizard arrives at this layout, not in the layout.
    pub disks: Vec<DiskPlan>,
    /// Filesystem choice for the root filesystem.
    pub root_filesystem: Filesystem,
    /// Encryption decision for the root filesystem.
    pub encryption: Encryption,
    /// Swap decision.
    pub swap: Swap,
    /// Hostname of the installed system — part of its identity,
    /// validated against RFC 1123 single-label rules helper-side.
    pub hostname: String,
    /// Accounts to create — the primary user plus any additional ones,
    /// each with its own sudo decision. Never empty: an install
    /// without a usable login is a broken install.
    pub users: Vec<UserPlan>,
    /// Whether a root account exists at all, and its password if so.
    /// Owner-decided installer feature: root is optional.
    pub root_password: Option<String>,
    /// Timezone as an IANA name, e.g. "Europe/Berlin".
    pub timezone: String,
    /// Locale as a POSIX locale name, e.g. "de_DE.UTF-8".
    pub locale: String,
    /// Keyboard layout as an xkb layout/variant pair, e.g. ("de", "").
    pub keyboard: KeyboardPlan,
    /// Kernel variant name from the distribution configuration.
    pub kernel_variant: String,
    /// Graphics driver branch from the distribution configuration,
    /// or auto-detection.
    pub driver_choice: DriverChoice,
    /// Software selections: entries of the distributor catalog the
    /// user wants, explicit removals of default-on entries the user
    /// deselected, and upstream-download entries resolved at install
    /// time.
    pub software: SoftwarePlan,
    /// Whether the live network configuration is carried over.
    pub carry_network: bool,
}

/// The intended final layout of one disk.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DiskPlan {
    /// Stable device path of the disk, e.g. "/dev/sda". Validated
    /// helper-side against the live inventory — the plan never
    /// guesses, it states, and the helper checks.
    pub device: String,
    /// Partition table type to write.
    pub table: TableType,
    /// Partitions in order. Gaps are free space; the wizard's
    /// drag-editor produces exactly this ordered list.
    pub partitions: Vec<PartitionPlan>,
}

/// Partition table type.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TableType {
    /// GUID partition table — required for EFI, sane default overall.
    Gpt,
    /// Legacy MBR — only where BIOS constraints demand it.
    Mbr,
}

/// One partition inside a disk layout.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PartitionPlan {
    /// Size in bytes. The UI shows human units; the plan speaks bytes.
    pub size_bytes: u64,
    /// What this partition becomes.
    pub role: PartitionRole,
    /// Filesystem to format it with, where the role carries one.
    /// None for roles that are not filesystem-carriers (e.g. raw swap).
    pub filesystem: Option<Filesystem>,
    /// Mountpoint inside the installed system — "/" for root,
    /// "/home" for a separate home, "/boot/efi" for the ESP, None
    /// where the role is not mounted (swap, raw bios boot partition).
    pub mountpoint: Option<String>,
    /// Whether this partition is LUKS-encrypted.
    pub encrypted: bool,
}

/// What a partition is for — drives bootloader and fstab decisions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PartitionRole {
    /// The root filesystem of the installed system.
    Root,
    /// A separate home filesystem.
    Home,
    /// EFI system partition — FAT32, mounted at /boot/efi.
    EfiSystem,
    /// BIOS boot partition — the raw GRUB embedding area on GPT+BIOS.
    BiosBoot,
    /// Linux swap partition.
    Swap,
    /// A separate unencrypted /boot partition — exists exactly in the
    /// encrypted whole-disk shape, for the reasons documented on
    /// [whole_disk_plan].
    Boot,
    /// Additional data partition with a user-chosen mountpoint.
    Data,
}

/// Offered/verified filesystems — the enum is the capability ceiling;
/// the distributor configuration narrows it, never widens it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Filesystem {
    /// ext4 — the verified baseline.
    Ext4,
    /// btrfs — hard requirement of the vision; admitted to the
    /// offering only through the verification gate.
    Btrfs,
    /// xfs — established server-grade filesystem.
    Xfs,
    /// FAT32 — ESP-only in practice, listed because the type is
    /// needed to express the EFI partition.
    Fat32,
}

/// Encryption decision for the install.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Encryption {
    /// No encryption.
    None,
    /// LUKS full-disk encryption with the given passphrase. The plan
    /// carries the passphrase because the install is unattended once
    /// started — it is scrubbed from memory after use and never
    /// written to any journal.
    Luks { passphrase: String },
}

/// Swap decision.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Swap {
    /// No swap at all.
    None,
    /// A swap file of the given size in bytes on the root filesystem.
    File { size_bytes: u64 },
    /// A dedicated swap partition — expressed as a partition with the
    /// swap role in the disk layout.
    Partition,
}

/// One user account to create.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UserPlan {
    /// Login name — validated against account rules helper-side.
    pub name: String,
    /// Display name for the account.
    pub full_name: String,
    /// Password as typed — scrubbed after use, never journaled.
    pub password: String,
    /// Whether the account receives sudo rights.
    pub sudo: bool,
    /// Whether this is the primary login user.
    pub primary: bool,
}

/// Keyboard selection.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct KeyboardPlan {
    /// xkb layout, e.g. "de".
    pub layout: String,
    /// xkb variant, e.g. "nodeadkeys" — empty string for none.
    pub variant: String,
}

/// Graphics driver choice.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum DriverChoice {
    /// Detect the hardware and pick the configured branch.
    Auto,
    /// Use the named branch from the distribution configuration.
    Manual { branch: String },
}

/// Software selection.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct SoftwarePlan {
    /// Catalog entry ids to install.
    pub install: Vec<String>,
    /// Default-on catalog entry ids the user deselected — these are
    /// removed during the software phase.
    pub remove: Vec<String>,
    /// Upstream-download entry ids (the Heroic pattern) — resolved to
    /// their latest version at install time.
    pub download: Vec<String>,
}

/// The whole-disk layout buri installs when the user hands over a
/// disk — the single source of truth for the shape, used by the
/// wizard's orchestration AND by the end-to-end tests, because a
/// copied plan in the test harness would prove the past instead of
/// the product.
///
/// The shape, decided 2026-12-29 after the boot proof showed the
/// naive alternative unbootable:
///
/// - BIOS-boot carrier first, so the same disk boots on legacy
///   firmware;
/// - ESP second, so it boots on UEFI;
/// - in the ENCRYPTED shape only: a separate unencrypted `/boot`
///   partition. This is not optional decoration — GRUB in Debian
///   cannot unlock an argon2id LUKS2 container, and weakening the
///   KDF to pbkdf2 for GRUB's sake would mean weaker encryption AND
///   a doubled passphrase prompt AND a slower boot. The separate
///   boot partition is what Debian, Ubuntu, Fedora and the previous
///   production installer all write for exactly these reasons;
///   kernel and initramfs are unsigned anyway, so their readability
///   discloses nothing an attacker could not already know;
/// - root filling the rest — the LUKS carrier in the encrypted
///   shape, a plain partition otherwise. Unencrypted installs get
///   no boot partition: it would cost a partition slot and buy
///   nothing.
pub fn whole_disk_plan(device: &str, encrypt: bool) -> DiskPlan {
    let bios_boot = PartitionPlan {
        size_bytes: 1024 * 1024,
        role: PartitionRole::BiosBoot,
        filesystem: None,
        mountpoint: None,
        encrypted: false,
    };
    let esp = PartitionPlan {
        size_bytes: 512 * 1024 * 1024,
        role: PartitionRole::EfiSystem,
        filesystem: Some(Filesystem::Fat32),
        mountpoint: Some("/boot/efi".into()),
        encrypted: false,
    };
    let root = PartitionPlan {
        size_bytes: 0,
        role: PartitionRole::Root,
        filesystem: Some(Filesystem::Ext4),
        mountpoint: Some("/".into()),
        encrypted: encrypt,
    };
    let mut partitions = vec![bios_boot, esp];
    if encrypt {
        // 2 GiB — generous for firmware-heavy initramfs images times
        // several parallel kernels, still negligible against any disk
        // encryption is meaningful on.
        partitions.push(PartitionPlan {
            size_bytes: 2 * 1024 * 1024 * 1024,
            role: PartitionRole::Boot,
            filesystem: Some(Filesystem::Ext4),
            mountpoint: Some("/boot".into()),
            encrypted: false,
        });
    }
    partitions.push(root);
    DiskPlan {
        device: device.to_string(),
        table: TableType::Gpt,
        partitions,
    }
}

/// Derive the format steps of a disk plan — every partition carrying
/// a filesystem, in plan order, paired with the device node it must
/// be written to. `root_device` is the opened-mapping node in the
/// encrypted shape and the plain carrier otherwise; the plan itself
/// never knows device names, because naming is execution truth, so
/// the one exceptional substitution arrives as a parameter. The
/// carrier substitution rule is the single encryption exception:
/// an encrypted partition's filesystem is written inside the opened
/// container, never onto the carrier.
pub fn format_steps(plan: &DiskPlan, root_device: &str) -> Vec<(String, PartitionPlan)> {
    plan.partitions
        .iter()
        .enumerate()
        .filter(|(_, part)| part.filesystem.is_some())
        .map(|(idx, part)| {
            let device = if part.encrypted {
                root_device.to_string()
            } else {
                partition_node(&plan.device, (idx + 1) as u32)
            };
            (device, part.clone())
        })
        .collect()
}

/// Derive the mount steps of a disk plan — (mountpoint, device)
/// pairs ordered for mounting: parents strictly before children,
/// because "/boot/efi" cannot mount into a "/boot" that does not
/// exist yet. Unmounting is the exact reverse iteration of the
/// result — one derivation carries both directions, so the two can
/// never drift apart.
pub fn mount_steps(plan: &DiskPlan, root_device: &str) -> Vec<(String, String)> {
    let mut steps: Vec<(String, String)> = plan
        .partitions
        .iter()
        .enumerate()
        .filter_map(|(idx, part)| {
            part.mountpoint.as_ref().map(|mp| {
                let device = if part.encrypted {
                    root_device.to_string()
                } else {
                    partition_node(&plan.device, (idx + 1) as u32)
                };
                (mp.clone(), device)
            })
        })
        .collect();
    // Depth is the count of path COMPONENTS, never the count of
    // slashes: "/" and "/boot" both carry exactly one slash, so a
    // slash count sorts them as equals — and the stable order then
    // mounted /boot BEFORE "/", letting the root mount shadow it
    // completely. A shadowed mount is invisible inside the chroot
    // (grub-install then honestly reports /boot/grub as living on
    // the encrypted root) and unreachable for path-based unmounting
    // — both failure shapes were observed before this comment
    // existed. Component depth has no such ambiguity: "/" is zero,
    // "/boot" one, "/boot/efi" two — parents strictly before
    // children.
    steps.sort_by_key(|(mp, _)| {
        mp.trim_start_matches('/')
            .split('/')
            .filter(|c| !c.is_empty())
            .count()
    });
    steps
}

/// Partition device node — SATA/NVMe naming difference handled in
/// one place: nvme and mmc devices use the "p" infix, plain sd/vd
/// do not.
pub fn partition_node(device: &str, index: u32) -> String {
    let needs_p = device.contains("nvme") || device.contains("mmcblk") || device.contains("loop");
    if needs_p {
        format!("{device}p{index}")
    } else {
        format!("{device}{index}")
    }
}

/// The device node of the partition carrying a role — pure plan
/// arithmetic, no IO. Roles are unique within one disk's plan by
/// construction, so the first hit is the only hit; a plan without
/// the role yields None and the caller's layout assumption is broken,
/// which it must say rather than guess a fallback.
pub fn node_of_role(plan: &DiskPlan, role: PartitionRole) -> Option<String> {
    plan.partitions
        .iter()
        .position(|p| p.role == role)
        .map(|idx| partition_node(&plan.device, (idx + 1) as u32))
}

#[cfg(test)]
#[path = "types_tests.rs"]
mod tests;
