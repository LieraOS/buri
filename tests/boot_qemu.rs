// Copyright (C) Jörg Schröder
//! The QEMU end-to-end boot proof — the hardest test this project
//! has: not "files were copied and GRUB was written", but THE
//! INSTALLED SYSTEM ACTUALLY BOOTS, in both firmware modes the
//! installer promises: BIOS embedding and UEFI through the
//! \EFI\BOOT\BOOTX64.EFI fallback path.
//!
//! The proof channel is the serial console: QEMU runs display-less,
//! the kernel command line carries console=ttyS0 (written into the
//! target's grub defaults by the install pipeline for exactly this
//! purpose), systemd consequently spawns serial-getty automatically,
//! and the login prompt appearing on the wire is the end-to-end
//! fact: firmware → GRUB → kernel → initramfs → root mount →
//! systemd → multi-user. Anything less than the prompt is a failure
//! with the complete boot transcript in the panic message — facts,
//! never riddles.
//!
//! Requires root for the installation phase; QEMU itself needs none.
//! tests/run-root-tests.sh

mod common;

use std::io::Read;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use common::fixture::ensure_squashfs;
use common::install::install_system;
use common::{setup_loop, Session};

/// Generous per-boot timeout — first boots run ldconfig and initial
/// housekeeping; KVM makes this seconds, but TCG fallback must not
/// flake either.
const BOOT_TIMEOUT: Duration = Duration::from_secs(240);

/// The end-to-end proof marker: the login prompt means every layer
/// of the boot chain worked.
const PROOF_MARKER: &str = "login:";

/// Spawn QEMU for one boot attempt, collecting the serial transcript
/// in the background. The transcript carries both streams but labels
/// them — qemu's own diagnostics must never be indistinguishable from
/// the guest's serial output when a boot goes wrong.
fn spawn_qemu(args: &[String]) -> (Child, Arc<Mutex<String>>) {
    let mut cmd = Command::new("/usr/bin/qemu-system-x86_64");
    cmd.args(args)
        // stdin stays piped because the serial console is
        // bidirectional: encrypted boots ask their passphrase on
        // this wire, and a measurement that cannot answer is not a
        // measurement of the encrypted boot, it is a timeout.
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = cmd.spawn().expect("qemu spawnable");
    let transcript = Arc::new(Mutex::new(String::new()));
    let writer = Arc::clone(&transcript);
    let mut stdout = child.stdout.take().expect("stdout piped");
    let mut stderr = child.stderr.take().expect("stderr piped");
    let t2 = Arc::clone(&transcript);
    std::thread::spawn(move || {
        let mut buf = [0u8; 4096];
        loop {
            match stdout.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    if let Ok(mut t) = writer.lock() {
                        t.push_str(&String::from_utf8_lossy(&buf[..n]));
                    }
                }
            }
        }
    });
    std::thread::spawn(move || {
        let mut buf = [0u8; 4096];
        loop {
            match stderr.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    if let Ok(mut t) = t2.lock() {
                        t.push_str("\n[stderr] ");
                        t.push_str(&String::from_utf8_lossy(&buf[..n]));
                    }
                }
            }
        }
    });
    (child, transcript)
}

/// Boot the image once and demand the proof marker within the
/// timeout. On any failure the panic carries the full transcript —
/// the boot log IS the diagnosis.
fn boot_and_prove(label: &str, args: &[String]) {
    boot_and_prove_encrypted(label, args, false);
}

/// Boot once and demand the proof marker — with `answer_passphrase`
/// the serial wire is watched for passphrase prompts (GRUB's own
/// askpass shape exactly like systemd's initramfs agent) and the
/// test passphrase is typed in, as often as the boot asks: a full
/// disk encryption shape can ask twice, and pretending it asks zero
/// times is how encrypted-boot regressions hide.
fn boot_and_prove_encrypted(label: &str, args: &[String], answer_passphrase: bool) {
    let (mut child, transcript) = spawn_qemu(args);
    let start = Instant::now();
    let mut answered: usize = 0;
    loop {
        let text = transcript.lock().map(|t| t.clone()).unwrap_or_default();
        if text.contains(PROOF_MARKER) {
            eprintln!(
                "{label}: proof marker reached after {:?} (passphrases answered: {answered})",
                start.elapsed()
            );
            break;
        }
        if answer_passphrase {
            // Count the prompts the transcript shows so far — every
            // newly appeared one gets one answer. The prompt shapes
            // are the production realities, verified against the
            // cryptsetup-initramfs scripts of the target system itself
            // rather than assumed: Debian's initramfs-tools path prints
            // "Please unlock disk <name>:" (lib/cryptsetup/functions,
            // the askpass argument — no occurrence of the word
            // "passphrase" at all), while cryptsetup's native and
            // systemd's agents print their "passphrase" shapes. Both
            // families count as prompt events; retries reprint the
            // prompt, which the counting turns into a re-answer, so a
            // mistyped or lost line heals itself.
            let prompts =
                text.matches("passphrase").count() + text.matches("Please unlock disk").count();
            if prompts > answered {
                if let Some(stdin) = child.stdin.as_mut() {
                    use std::io::Write;
                    let _ = writeln!(stdin, "{}", common::install::TEST_LUKS_PASSPHRASE);
                    let _ = stdin.flush();
                    answered += 1;
                    eprintln!("{label}: passphrase answer {answered} typed");
                }
            }
        }
        if start.elapsed() > BOOT_TIMEOUT {
            let _ = child.kill();
            panic!(
                "{label}: no proof marker within {:?} — boot transcript follows:\n{}",
                BOOT_TIMEOUT, text
            );
        }
        // A dead qemu before the marker is a failure with its log.
        if let Ok(Some(status)) = child.try_wait() {
            panic!("{label}: qemu exited early ({status}) — transcript follows:\n{text}");
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    let _ = child.kill();
    let _ = child.wait();
}

/// The shared machine arguments: KVM with TCG fallback, no display,
/// serial on stdout, no monitor, reboot disabled so a crash loop
/// surfaces instead of hiding.
fn machine_args(image: &str) -> Vec<String> {
    [
        "-machine",
        "accel=kvm:tcg",
        "-m",
        "1024",
        "-drive",
        &format!("file={image},format=raw,if=ide"),
        // The measurement never mutates the evidence: snapshot mode
        // gives every boot a pristine image, so the UEFI boot does not
        // inherit a half-booted journal from the BIOS boot — and a
        // failed boot leaves the artifact exactly inspectable.
        "-snapshot",
        "-display",
        "none",
        "-serial",
        "stdio",
        "-monitor",
        "none",
        "-no-reboot",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect()
}

/// The full roundtrip: install once, then boot the same image in
/// both firmware modes. One test, because the assembly is serial by
/// design and the second boot profits from the first one's cost.
#[test]
#[ignore = "requires root — tests/run-root-tests.sh"]
fn installed_system_boots_bios_and_uefi() {
    assert!(unsafe { libc::geteuid() } == 0, "must run as root");
    let _lock = common::TargetLock::acquire();
    let _cleanup = common::TargetCleanup::for_mapping("buri-root");
    let _watch = common::HostMountGuard::watch(concat!(module_path!(), "::", line!()));
    let fixture = ensure_squashfs();
    let disk = setup_loop(4 * 1024 * 1024 * 1024);
    let mut session = Session::spawn();
    let outcome = install_system(&mut session, &disk, &fixture, true, false);
    eprintln!(
        "installed: {} bytes copied, {} menuentries — now the boots",
        outcome.copied_bytes, outcome.menuentries
    );
    drop(session);
    let image = disk.detach_keep_backing();
    let image_str = image.to_string_lossy().into_owned();

    // Phase 1 — BIOS boot through the i386-pc embedding.
    boot_and_prove("BIOS boot", &machine_args(&image_str));

    // Phase 2 — UEFI boot through the removable fallback path. OVMF
    // needs its VARS flash writable: a throwaway copy, deleted after.
    assert!(
        Path::new("/usr/share/OVMF/OVMF_CODE_4M.fd").exists(),
        "OVMF firmware missing — install the ovmf package"
    );
    let vars = std::env::temp_dir().join(format!("buri-ovmf-vars-{}.fd", std::process::id()));
    std::fs::copy("/usr/share/OVMF/OVMF_VARS_4M.fd", &vars).expect("OVMF VARS copyable");
    let mut uefi_args = machine_args(&image_str);
    uefi_args.extend([
        "-drive".into(),
        "if=pflash,format=raw,readonly=on,file=/usr/share/OVMF/OVMF_CODE_4M.fd".into(),
        "-drive".into(),
        format!("if=pflash,format=raw,file={}", vars.to_string_lossy()),
    ]);
    boot_and_prove("UEFI boot", &uefi_args);

    let _ = std::fs::remove_file(&vars);
    let _ = std::fs::remove_file(&image);
}

/// The encrypted full roundtrip — the strongest boot proof this
/// project can make: the exact wizard whole-disk LUKS shape,
/// formatted, opened, installed, closed, then booted in both
/// firmware modes with the passphrase answered on the serial wire
/// exactly as a user would type it. If GRUB or the initramfs cannot
/// unlock the container, the transcript says so verbatim — this is
/// the test that must never silently pass.
#[test]
#[ignore = "requires root — tests/run-root-tests.sh"]
fn encrypted_system_boots_bios_and_uefi() {
    assert!(unsafe { libc::geteuid() } == 0, "must run as root");
    let _lock = common::TargetLock::acquire();
    let _cleanup = common::TargetCleanup::for_mapping("buri-root");
    let _watch = common::HostMountGuard::watch(concat!(module_path!(), "::", line!()));
    let fixture = ensure_squashfs();
    let disk = setup_loop(4 * 1024 * 1024 * 1024);
    let mut session = Session::spawn();
    let outcome =
        common::install::install_system_encrypted(&mut session, &disk, &fixture, true, false, true);
    eprintln!(
        "encrypted install: {} bytes copied — now the boots",
        outcome.copied_bytes
    );
    drop(session);
    let image = disk.detach_keep_backing();
    let image_str = image.to_string_lossy().into_owned();

    boot_and_prove_encrypted("encrypted BIOS boot", &machine_args(&image_str), true);

    assert!(
        Path::new("/usr/share/OVMF/OVMF_CODE_4M.fd").exists(),
        "OVMF firmware missing — install the ovmf package"
    );
    let vars = std::env::temp_dir().join(format!("buri-ovmf-vars-luks-{}.fd", std::process::id()));
    std::fs::copy("/usr/share/OVMF/OVMF_VARS_4M.fd", &vars).expect("OVMF VARS copyable");
    let mut uefi_args = machine_args(&image_str);
    uefi_args.extend([
        "-drive".into(),
        "if=pflash,format=raw,readonly=on,file=/usr/share/OVMF/OVMF_CODE_4M.fd".into(),
        "-drive".into(),
        format!("if=pflash,format=raw,file={}", vars.to_string_lossy()),
    ]);
    boot_and_prove_encrypted("encrypted UEFI boot", &uefi_args, true);

    let _ = std::fs::remove_file(&vars);
    let _ = std::fs::remove_file(&image);
}
