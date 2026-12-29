// Copyright (C) Jörg Schröder
//! The closed verb set of the buri-helper.
//!
//! Every variant is one privileged capability the UI may request.
//! Serde decodes the `verb` tag first and the arguments second, so a
//! command naming an unknown verb — or carrying arguments of the wrong
//! shape for a known one — fails deserialization and never reaches the
//! dispatcher. Adding a capability means adding a variant here, which
//! is a deliberate, review-visible act.

use serde::{Deserialize, Serialize};

use crate::plan::types::DiskPlan;
use crate::plan::types::KeyboardPlan;
use crate::plan::types::PartitionPlan;
use crate::plan::types::UserPlan;

/// One command from the UI to the helper.
///
/// Serialized adjacently tagged: `{"verb": "probe", "args": {...}}`.
/// Verbs that take no arguments still carry an (empty) `args` object
/// so the wire shape is uniform across the whole set.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "verb", content = "args", rename_all = "snake_case")]
pub enum Verb {
    /// Liveness check — the helper answers with a `pong` event
    /// carrying its protocol version. The UI uses this right after
    /// spawn to prove the channel and the peer's shape.
    Ping,

    /// Inventory of the block devices of this machine: disks,
    /// partitions, filesystems, sizes, mountpoints. Read-only, but
    /// routed through the helper so the UI never executes tools of
    /// its own — a uniform single-executor architecture.
    Probe,

    /// Write one disk's partition table — destructive, validated, and
    /// verified by kernel readback. The arguments ARE the disk's plan
    /// fragment: the verb speaks plan language so nothing needs
    /// translation between what the user confirmed and what executes.
    Partition(DiskPlan),

    /// Create a filesystem (or swap signature) on one partition —
    /// destructive, validated, and verified through blkid.
    Format(FormatArgs),

    /// Create a LUKS2 container on one partition — destructive.
    LuksFormat(LuksFormatArgs),

    /// Open a LUKS container into a device-mapper mapping.
    LuksOpen(LuksOpenArgs),

    /// Close a device-mapper mapping.
    LuksClose(LuksCloseArgs),

    /// Reset the installation stage to a clean slate — the first act
    /// of every installation, before a single partition is written.
    /// Unmounts everything the target assembly and the source mount
    /// ever put under the helper-owned tree and closes the stale
    /// mapping if one exists. Why this verb exists: an installation
    /// that fails or dies mid-run leaves its corpse behind, and the
    /// retry in the same live session would otherwise collide with
    /// it — the mount table, the device-mapper and the partitioner
    /// all refuse on occupied ground. Strict by design: ground that
    /// cannot be cleared fails here loudly, because proceeding would
    /// only fail deeper with worse errors. A no-op on first use,
    /// which is exactly what makes it safe to run unconditionally.
    ResetTarget(ResetTargetArgs),

    /// Mount one filesystem under the helper-owned target tree.
    Mount(MountArgs),

    /// Unmount one mountpoint of the target tree.
    Unmount(UnmountArgs),

    /// Replicate a source tree into the assembled target — the dense,
    /// self-verifying copy engine. Long-running: emits progress.
    Copy(CopyArgs),
    /// Mount the distribution's squashfs read-only at the helper-owned
    /// source mountpoint — the system the user tested becomes the copy
    /// source. Loop-mounted read-only: nothing about this can write.
    SourceMount(SourceMountArgs),
    /// Release the source mountpoint again.
    SourceUnmount,
    /// Remove packages inside the target — the subtraction half of the
    /// installation: what the user deselected and what the live
    /// scaffolding no longer needs leaves the copied system here.
    /// Runs without networking: removal is local truth.
    RemovePackages(RemovePackagesArgs),
    /// Refresh and upgrade every package inside the target from the
    /// repositories the system itself carries — the optional freshness
    /// pass the user opts into. Best-effort by orchestrator decision:
    /// the tested versions remain a working system when this fails.
    SystemUpdate,
    /// Install .deb bundles carried on the installation medium itself —
    /// the distribution's own driver, kernel and software packages that
    /// exist precisely because the base distribution's repositories are
    /// not the source of anything here.
    InstallMediumDebs(InstallMediumDebsArgs),
    /// Download the latest release .deb of a GitHub repository and
    /// install it — the upstream channel for software no repository
    /// carries. TLS to the project's official infrastructure is the
    /// integrity truth; "latest" cannot be pinned, and the verb says
    /// so in its own documentation rather than pretending otherwise.
    InstallGithubRelease(InstallGithubReleaseArgs),
    /// Install one Flathub application through flatpak inside the
    /// target — the channel for software the distribution keeps out
    /// of the base distribution's package flow deliberately.
    InstallFlatpak(InstallFlatpakArgs),

    /// Generate /etc/fstab and /etc/crypttab in the target — the
    /// storage identity of the install. Every entry is re-proven
    /// against kernel truth (blkid, device-mapper slaves, the mount
    /// table) before a single line is written: the files describe
    /// the machine as it observably is, never as the client claims.
    Fstab(FstabArgs),

    /// Write the hostname configuration (/etc/hostname, /etc/hosts)
    /// of the installed system.
    Hostname(HostnameArgs),

    /// Write the localization configuration — locale.gen, default
    /// locale, timezone, keyboard — and regenerate the locale data
    /// inside the target through the chroot environment.
    Locale(LocaleArgs),

    /// Create the user accounts of the install inside the target —
    /// useradd through the chroot environment, passwords piped to
    /// chpasswd's stdin, never on any command line.
    Users(UsersArgs),

    /// Regenerate the initramfs inside the target — mandatory after
    /// crypttab/fstab changed, because the cryptsetup unlock hooks
    /// live in the initramfs. Takes no arguments: the command is
    /// fixed, anything else would be variation for its own sake.
    Initramfs,

    /// Install the bootloader inside the target — grub-install for
    /// the requested firmware targets plus grub-mkconfig.
    Bootloader(BootloaderArgs),

    /// Install software inside the target — distribution packages
    /// through apt plus local .deb artifacts the UI downloaded and
    /// verified beforehand. Runs with networking carried over from
    /// the live system.
    Software(SoftwareArgs),

    /// Carry the live system's network configuration over into the
    /// target — NetworkManager system connections, so a Wi-Fi the
    /// user configured during install just works after reboot.
    NetworkCarryover,
}

/// The arguments of the locale verb — the plan's localization
/// fragment, untranslated.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SourceMountArgs {
    /// Absolute path of the squashfs image — on the mounted medium in
    /// production, anywhere in tests. Must exist and be a regular file.
    pub squashfs: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RemovePackagesArgs {
    /// Package names to remove — validated helper-side against Debian
    /// package-name shape, never interpretable as options.
    pub packages: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InstallMediumDebsArgs {
    /// Absolute path of the medium directory carrying the .deb files —
    /// glob resolution is the client's homework, the helper installs
    /// exactly what it is shown and verifies the shape itself.
    pub directory: String,
}

/// Arguments for the github-release download installation.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct InstallGithubReleaseArgs {
    /// The repository in "owner/name" shape.
    pub repo: String,
    /// Substring exactly one asset of the latest release must carry —
    /// ambiguity is a refusal, not a guess.
    pub asset_match: String,
}

/// Arguments for the flatpak installation.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct InstallFlatpakArgs {
    /// The Flathub application id, reverse-DNS shape.
    pub app_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LocaleArgs {
    /// POSIX locale name, e.g. "de_DE.UTF-8" — must be UTF-8, anything
    /// else is a legacy encoding this installer does not produce.
    pub locale: String,
    /// IANA timezone, e.g. "Europe/Berlin" — verified helper-side
    /// against the zoneinfo data of the TARGET system.
    pub timezone: String,
    /// Keyboard selection — the plan fragment.
    pub keyboard: KeyboardPlan,
}

/// The arguments of the users verb — the plan's account fragments.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UsersArgs {
    /// Accounts to create — the plan fragments, validated again
    /// helper-side because the helper never trusts the client's
    /// homework.
    pub users: Vec<UserPlan>,
    /// Root password when the install has a root account — piped to
    /// chpasswd's stdin together with the user passwords.
    pub root_password: Option<String>,
}

/// The arguments of the bootloader verb.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BootloaderArgs {
    /// Install for EFI boot — requires the ESP assembled at
    /// /boot/efi. When the live system lacks efivars (BIOS-booted),
    /// the verb degrades honestly: grub-install runs with --no-nvram
    /// and the result reports that no firmware boot entry exists.
    pub efi: bool,
    /// Whole disk for the BIOS embedding install, e.g. "/dev/sda" —
    /// validated as a genuine whole-disk block device helper-side.
    pub bios_disk: Option<String>,
    /// EFI bootloader id — the name in the firmware boot menu.
    /// Strictly validated: alphanumerics and dash, because it becomes
    /// a directory name inside the ESP.
    pub efi_id: String,
}

/// The arguments of the fstab verb — the storage-carrying partitions
/// in plan language. The orchestrator passes every partition of every
/// disk; the verb itself decides which roles produce lines (bios boot
/// carriers never do), and it proves every line against reality before
/// writing. Entries for partitions that are not part of the assembled
/// target fail verification — a fstab describing foreign disks is a
/// boot-breaking lie.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FstabArgs {
    /// One entry per storage-carrying partition of the install.
    pub entries: Vec<FstabEntry>,
}

/// One partition's storage identity as the plan states it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FstabEntry {
    /// Partition device path as partitioned, e.g. "/dev/sda2" — the
    /// OUTER device. For encrypted partitions this is the LUKS
    /// container carrier; the filesystem lives on the mapping.
    pub device: String,
    /// The partition's plan fragment — role, filesystem, mountpoint,
    /// encryption flag travel untranslated.
    pub partition: PartitionPlan,
    /// The device-mapper mapping name when the partition is encrypted.
    /// Required iff `partition.encrypted` — coherence is enforced
    /// helper-side in both directions.
    pub mapping: Option<String>,
}

/// The arguments of the hostname verb.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HostnameArgs {
    /// The machine name — validated helper-side against RFC 1123
    /// single-label rules before it touches any file.
    pub hostname: String,
}

/// The arguments of the copy verb.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CopyArgs {
    /// Absolute path of the source tree — the live system's root in
    /// production, a fixture tree in tests.
    pub source: String,
}

/// The arguments of the mount verb.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MountArgs {
    /// Device path — partition or opened mapping, validated helper-side.
    pub device: String,
    /// The mountpoint inside the installed system as the plan states
    /// it — "/", "/home", "/boot/efi". The helper maps it under its
    /// own fixed target root; it never accepts absolute host paths.
    pub mountpoint: String,
}

/// The arguments of the unmount verb.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UnmountArgs {
    /// The plan-shaped mountpoint to unmount.
    pub mountpoint: String,
}

/// The arguments of the luks_format verb.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LuksFormatArgs {
    /// Partition device path — validated helper-side as a real,
    /// unused partition before anything touches it.
    pub device: String,
    /// The passphrase — travels the private pipe in the plan's
    /// plaintext form because the install is unattended once started.
    /// It never reaches a journal, a file, or a command line: it is
    /// piped to cryptsetup's stdin directly.
    pub passphrase: String,
}

/// The arguments of the luks_open verb.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LuksOpenArgs {
    /// Partition device path holding the container.
    pub device: String,
    /// Mapping name — becomes /dev/mapper/<name>. Strictly validated
    /// helper-side: alphanumerics, dash, underscore only.
    pub name: String,
    /// The passphrase, piped to cryptsetup's stdin.
    pub passphrase: String,
}

/// The arguments of the luks_close verb.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LuksCloseArgs {
    /// Mapping name to close.
    pub name: String,
}

/// The arguments of the reset_target verb.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ResetTargetArgs {
    /// The LUKS mapping name this installation would open — the one
    /// name a corpse can occupy. Passed even when the current plan is
    /// unencrypted: the corpse does not care what the retry intends.
    pub mapping_name: String,
}

/// The arguments of the format verb — device plus the partition's
/// plan fragment. Role and filesystem in the fragment decide what is
/// created; the fragment travels untranslated from the confirmed plan.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FormatArgs {
    /// Partition device path, e.g. "/dev/sda2" — validated helper-side
    /// as a real, unused partition before anything touches it.
    pub device: String,
    /// The partition's plan fragment.
    pub partition: PartitionPlan,
}

/// The arguments of the software verb.
///
/// Two deliberately distinct channels, because their trust chains
/// differ completely: apt packages come from the distribution's own
/// signed repositories (trust established by the target's keyring),
/// while .deb artifacts arrive as local files the UI downloaded from
/// upstream and verified itself — the helper never fetches anything.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SoftwareArgs {
    /// Package names installable from the target's configured apt
    /// repositories. Validated against Debian policy package-name
    /// shape before anything executes.
    pub apt_packages: Vec<String>,
    /// Absolute host paths to .deb files the UI downloaded and
    /// verified. Installed through apt (not bare dpkg) so their
    /// dependencies resolve from the repositories in the same run.
    pub deb_files: Vec<String>,
}
