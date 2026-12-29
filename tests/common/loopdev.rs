// Copyright (C) Jörg Schröder
//! Loop-device lifecycle for the root-gated tests — allocation,
//! node waiting and guaranteed teardown, so no test failure can
//! leak devices into the host system.
#![allow(dead_code)]

use std::path::PathBuf;
use std::process::Command as ProcCommand;

/// One allocated loop device — detaches and removes its backing file
/// on drop, so no test failure can leak devices into the system.
pub struct LoopDevice {
    /// Device path, e.g. /dev/loop7.
    pub path: PathBuf,
    /// Backing sparse file.
    pub backing: PathBuf,
}

impl Drop for LoopDevice {
    /// Teardown order matters because of an outside actor: udisks2
    /// automounts any recognized filesystem the moment it appears —
    /// including freshly formatted test partitions. Detaching a loop
    /// device whose partitions are mounted fails or, worse, detaches
    /// under a live mount. So: first unmount everything the kernel
    /// reports as mounted from this device, then detach, then drop
    /// the backing file.
    fn drop(&mut self) {
        teardown_loop(&self.path);
        let _ = std::fs::remove_file(&self.backing);
    }
}

impl LoopDevice {
    /// Detach the loop device but KEEP the backing file — for callers
    /// that boot the image directly in QEMU afterwards. Same careful
    /// teardown as Drop; the caller owns the file from here on.
    pub fn detach_keep_backing(self) -> PathBuf {
        teardown_loop(&self.path);
        let backing = self.backing.clone();
        // Drop would re-run the teardown and delete the file —
        // forget the value instead, the work above is done.
        std::mem::forget(self);
        backing
    }
}

/// Unmount everything mounted from the device and detach it, with
/// retries: udisks races teardown from OUTSIDE any namespace the
/// tests control (it is a system daemon, not a process inside the
/// isolation), so a single-shot attempt can lose the race even when
/// perfectly ordered. Twenty attempts over two seconds cover the
/// automount latency window without slowing a clean teardown.
fn teardown_loop(device_path: &std::path::Path) {
    let device = device_path.to_string_lossy().into_owned();
    for _ in 0..20 {
        if let Ok(mounts) = std::fs::read_to_string("/proc/mounts") {
            for line in mounts.lines() {
                let mut parts = line.split_whitespace();
                let source = parts.next().unwrap_or("");
                let target = parts.next().unwrap_or("");
                if source.starts_with(&device) {
                    let _ = ProcCommand::new("/usr/bin/umount")
                        .args(["-l", target])
                        .stdout(std::process::Stdio::null())
                        .stderr(std::process::Stdio::null())
                        .status();
                }
            }
        }
        let detached = ProcCommand::new("/sbin/losetup")
            .args(["-d", &device])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        if detached || !std::path::Path::new(&device).exists() {
            return;
        }
        // Whether the blocker was a visible mount or an invisible
        // outside actor mid-automount: wait briefly and retry — the
        // race window is short, and twenty attempts close it.
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
}

/// Create a sparse backing file of the given size and attach it as a
/// loop device with partition scanning enabled. The backing name is
/// unique per call — parallel tests must never share a file.
pub fn setup_loop(size_bytes: u64) -> LoopDevice {
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let unique = COUNTER.fetch_add(1, Ordering::SeqCst);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.subsec_nanos())
        .unwrap_or(0);
    let backing = std::env::temp_dir().join(format!(
        "buri-test-{}-{unique}-{nanos}.img",
        std::process::id()
    ));
    let file = std::fs::File::create(&backing).expect("backing file creatable");
    file.set_len(size_bytes).expect("backing size settable");
    drop(file);
    let out = ProcCommand::new("/sbin/losetup")
        .args(["--find", "--show", "--partscan", &backing.to_string_lossy()])
        .output()
        .expect("losetup executable");
    assert!(
        out.status.success(),
        "losetup failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let path = PathBuf::from(String::from_utf8_lossy(&out.stdout).trim().to_string());
    LoopDevice { path, backing }
}

/// Partition node path for a loop device — loop uses the "p" suffix.
pub fn partition_node(disk: &LoopDevice, index: u32) -> String {
    format!("{}p{}", disk.path.display(), index)
}

/// Wait for the kernel/devtmpfs to publish the partition node — the
/// table re-read is synchronous in sfdisk, but node creation races it.
pub fn wait_partition_node(path: &str) {
    wait_node(path);
}

/// Wait for any device node to appear — partition nodes after table
/// writes as well as /dev/mapper entries after luksOpen.
pub fn wait_node(path: &str) {
    for _ in 0..50 {
        if std::path::Path::new(path).exists() {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    panic!("node {path} never appeared");
}
