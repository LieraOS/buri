// Copyright (C) Jörg Schröder
//! The shared debootstrap fixture — a REAL Debian system tree built
//! once and cached across runs, used by every test that needs genuine
//! target-system content. No mocks, no hand-crafted trees: either the
//! verbs work against real Debian tooling or they do not.
//!
//! First build takes several minutes and needs network; the marker
//! file carries the exact parameter set, so a change in suite or
//! include list rebuilds rather than trusting a stale tree.

use std::path::{Path, PathBuf};

/// The fixture cache location — /var/tmp survives reboots by
/// convention, and the fixture is expensive enough to deserve it.
const FIXTURE_DIR: &str = "/var/tmp/buri-fixture";

/// The exact debootstrap parameter set — recorded in the marker so a
/// stale fixture from different parameters is rebuilt, never trusted.
///
/// systemd-sysv is load-bearing: without it the tree has no /sbin/init
/// and nothing can ever boot — minbase alone does not pull it in.
/// The rest is the minimum the verb family genuinely needs: kernel
/// and initramfs tooling for the initramfs/bootloader verbs, both
/// GRUB variants for the firmware matrix, locales/tzdata for the
/// locale verb, sudo for the user-verb semantics. cryptsetup pair
/// for the encrypted boot shapes; flatpak because the distribution
/// model carries it — the flatpak channel's production precondition
/// is a shipped flatpak, so the miniature distribution ships one.
/// ca-certificates likewise: the live system carries them, the copy
/// therefore does too — TLS inside the target chroot depends on it.
const FIXTURE_SUITE: &str = "trixie";
const FIXTURE_INCLUDE: &str =
    "locales,tzdata,linux-image-amd64,grub-efi-amd64,grub-pc,initramfs-tools,sudo,systemd-sysv,     cryptsetup,cryptsetup-initramfs,flatpak,ca-certificates";

/// Ensure the fixture rootfs exists — build it with real debootstrap
/// when missing or stale. The marker file carries the parameter set;
/// a mismatch rebuilds rather than trusting whatever is there.
pub fn ensure_fixture() -> PathBuf {
    let root = Path::new(FIXTURE_DIR);
    let marker = root.join(".buri-fixture-complete");
    let params = format!("{FIXTURE_SUITE}|{FIXTURE_INCLUDE}");
    if let Ok(content) = std::fs::read_to_string(&marker) {
        if content.trim() == params {
            return root.to_path_buf();
        }
    }
    if root.exists() {
        std::fs::remove_dir_all(root).expect("stale fixture removable");
    }
    std::fs::create_dir_all(root).expect("fixture dir creatable");
    eprintln!("building debootstrap fixture — one-time, several minutes...");
    let out = std::process::Command::new("/usr/sbin/debootstrap")
        .args([
            "--variant=minbase",
            &format!("--include={FIXTURE_INCLUDE}"),
            FIXTURE_SUITE,
            &FIXTURE_DIR.to_string(),
        ])
        .output()
        .expect("debootstrap executable");
    assert!(
        out.status.success(),
        "debootstrap failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    // Boot-relevant sanity truth, checked once at fixture birth rather
    // than mysteriously inside QEMU hours later: init must exist, and
    // a kernel must be present.
    assert!(
        root.join("sbin/init").exists(),
        "fixture has no /sbin/init — systemd-sysv missing, the tree can never boot"
    );
    assert!(
        std::fs::read_dir(root.join("boot"))
            .map(|rd| rd
                .filter_map(|e| e.ok())
                .any(|e| e.file_name().to_string_lossy().starts_with("vmlinuz-")))
            .unwrap_or(false),
        "fixture has no kernel in /boot — linux-image missing"
    );
    std::fs::write(&marker, format!("{params}\n")).expect("marker writable");
    root.to_path_buf()
}

/// The squashfs packaging of the fixture — the installation source
/// in production shape. Tests must exercise the exact production
/// path: a squashfs mounted read-only and copied out of, not a
/// convenience directory that production never sees. Built once and
/// cached next to the fixture; the fixture marker governs freshness
/// because the squashfs is derived truth.
pub fn ensure_squashfs() -> PathBuf {
    let fixture = ensure_fixture();
    let squashfs = PathBuf::from("/var/tmp/buri-fixture.squashfs");
    let marker = PathBuf::from("/var/tmp/buri-fixture.squashfs.complete");
    // The squashfs is fresh when its own marker is younger than the
    // fixture marker — derived artifacts declare their provenance.
    let mtime = |p: &std::path::Path| {
        p.metadata()
            .and_then(|m| m.modified())
            .unwrap_or(std::time::SystemTime::UNIX_EPOCH)
    };
    let fresh =
        mtime(&marker) >= mtime(&fixture.join(".buri-fixture-complete")) && squashfs.exists();
    if fresh && squashfs.exists() {
        return squashfs;
    }
    let _ = std::fs::remove_file(&squashfs);
    let _ = std::fs::remove_file(&marker);
    eprintln!("packing fixture into squashfs — one-time, a minute...");
    let out = std::process::Command::new("mksquashfs")
        .args([
            &fixture.to_string_lossy().into_owned(),
            &squashfs.to_string_lossy().into_owned(),
            "-noappend",
            "-comp",
            "zstd",
        ])
        .output()
        .expect("mksquashfs executable — squashfs-tools must be installed");
    assert!(
        out.status.success(),
        "mksquashfs failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    std::fs::write(&marker, "complete\n").expect("squashfs marker writable");
    squashfs
}
