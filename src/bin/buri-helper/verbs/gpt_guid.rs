// Copyright (C) Jörg Schröder
//! Partition type identifiers — GPT GUIDs and MBR type bytes.
//!
//! Research basis (verified 2026-12-27 against the UAPI Discoverable
//! Partitions Specification, the systemd-gpt-auto-generator manual
//! and the util-linux type table):
//!
//! - Role partitions keep their ROLE GUID even when encrypted. The
//!   DPS models LUKS as a container INSIDE the partition ("any
//!   native, optionally in LUKS"); systemd-gpt-auto-generator then
//!   still discovers the root/home/swap roles. The historical LUKS
//!   type GUID exists but marking a root partition with it would
//!   defeat automatic discovery — a subtle wrongness only visible
//!   when discovery matters.
//! - The root GUID is architecture-scoped. x86-64 is implemented;
//!   other architectures fall back to the generic Linux filesystem
//!   GUID rather than pretending — correct behavior beats broad
//!   claims (this installer targets x86-64 distributions in practice).
//! - MBR types are the long-established single bytes; the BIOS boot
//!   role has no MBR meaning because GRUB embeds in the post-MBR gap
//!   there — the validator rejects the combination instead of
//!   silently writing something undefined.

use buri::plan::types::PartitionRole;

/// GPT: EFI system partition (UEFI specification).
pub const GPT_ESP: &str = "C12A7328-F81F-11D2-BA4B-00A0C93EC93B";
/// GPT: root partition x86-64 (DPS).
pub const GPT_ROOT_X86_64: &str = "4F68BCE3-E8CD-4DB1-96E7-FBCAF984B709";
/// GPT: home partition (DPS).
pub const GPT_HOME: &str = "933AC7E1-2EB4-4F13-B844-0E14E2AEF915";
/// GPT: Linux swap (predates DPS).
pub const GPT_SWAP: &str = "0657FD6D-A4AB-43C4-84E5-0933C84B4F4F";
/// GPT: generic Linux filesystem data.
pub const GPT_LINUX_FS: &str = "0FC63DAF-8483-4772-8E79-3D69D8477DE4";
/// GPT: BIOS boot partition — GRUB's embedding area on GPT+BIOS.
/// (The GUID is ASCII art: "Hah!IdontneedEFI".)
pub const GPT_BIOS_BOOT: &str = "21686148-6449-6E6F-744E-656564454649";

/// Derive the GPT type GUID for a partition role.
///
/// The encrypted flag is accepted but intentionally does not change
/// the result — see the module documentation for the researched why.
pub fn gpt_type(role: PartitionRole, encrypted: bool) -> &'static str {
    let _ = encrypted;
    match role {
        PartitionRole::EfiSystem => GPT_ESP,
        PartitionRole::BiosBoot => GPT_BIOS_BOOT,
        PartitionRole::Root => {
            if cfg!(target_arch = "x86_64") {
                GPT_ROOT_X86_64
            } else {
                GPT_LINUX_FS
            }
        }
        PartitionRole::Home => GPT_HOME,
        PartitionRole::Swap => GPT_SWAP,
        // The discoverable partitions spec defines no dedicated /boot
        // type — a boot partition is a plain Linux filesystem partition,
        // exactly like a data partition.
        PartitionRole::Boot | PartitionRole::Data => GPT_LINUX_FS,
    }
}

/// Derive the MBR type byte (two hex digits) for a partition role,
/// or None where the role has no defined MBR meaning.
pub fn mbr_type(role: PartitionRole) -> Option<&'static str> {
    match role {
        PartitionRole::EfiSystem => Some("ef"),
        PartitionRole::Swap => Some("82"),
        PartitionRole::Root | PartitionRole::Home | PartitionRole::Boot | PartitionRole::Data => {
            Some("83")
        }
        // BIOS boot embeds in the post-MBR gap on MBR disks — the role
        // itself is meaningless there and must be rejected upstream.
        PartitionRole::BiosBoot => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The role GUID is stable regardless of encryption — this pins
    /// the researched DPS behavior so nobody "helpfully" reintroduces
    /// LUKS-GUID marking for role partitions later.
    #[test]
    fn encryption_never_changes_role_guid() {
        for role in [
            PartitionRole::Root,
            PartitionRole::Home,
            PartitionRole::Swap,
            PartitionRole::Data,
        ] {
            assert_eq!(gpt_type(role, false), gpt_type(role, true));
        }
    }

    /// BIOS boot is meaningless on MBR — absence of a type is the
    /// contract the validator relies on.
    #[test]
    fn bios_boot_has_no_mbr_type() {
        assert_eq!(mbr_type(PartitionRole::BiosBoot), None);
    }
}
