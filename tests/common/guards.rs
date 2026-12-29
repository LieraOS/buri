// Copyright (C) Jörg Schröder
//! The three RAII guards of the harness — host-mount integrity,
//! target-stage cleanup and cross-test serialization. Each one is
//! a Drop-carried truth: whatever happens inside a test, the guard
//! restores or verifies the world it borrowed.
#![allow(dead_code)]

use buri::protocol::verb::Verb;

use crate::Session;

/// Host-system self-watch — the guard that makes any residual risk
/// to the running system LOUD IMMEDIATELY instead of letting it creep.
///
/// Background: on 2026-12-28 a mount-propagation mistake (rbind
/// without rslave) detached host filesystems — devpts, cgroup2,
/// shm — and the damage surfaced only later, far from its cause.
/// This guard checks the critical host mountpoints when created and
/// when dropped: if a test ever again interferes with the host's
/// mount table, the failure names the test run and the exact moment,
/// at most seconds after the cause.
pub struct HostMountGuard {
    label: &'static str,
}

/// The host mountpoints that must never move — the exact victims of
/// the 2026-12-28 propagation incident.
const HOST_CRITICAL_MOUNTS: &[&str] = &["/dev/pts", "/sys/fs/cgroup", "/dev/shm"];

impl HostMountGuard {
    /// Create the guard and verify the host is sane at test start.
    pub fn watch(label: &'static str) -> HostMountGuard {
        check_host_mounts(label, "at test start");
        HostMountGuard { label }
    }
}

impl Drop for HostMountGuard {
    fn drop(&mut self) {
        check_host_mounts(self.label, "at test end");
    }
}

/// Verify every critical host mountpoint — panic with a precise
/// diagnosis naming the test and the moment if any is missing.
fn check_host_mounts(label: &str, when: &str) {
    let mounts = std::fs::read_to_string("/proc/mounts").unwrap_or_default();
    for mp in HOST_CRITICAL_MOUNTS {
        let present = mounts
            .lines()
            .any(|line| line.split_whitespace().nth(1) == Some(*mp));
        assert!(
            present,
            "HOST SYSTEM INTERFERENCE: {mp} is not mounted ({when}, {label}) —              a test has damaged the host mount table; investigate before continuing"
        );
    }
}

/// Force-clean the shared target mounts, pass or fail — constructed
/// at test start, runs on drop. Inside the slave-propagation
/// namespace this is belt-and-suspenders (mounts die with the
/// namespace anyway), but the harness must stay correct for anyone
/// running a test binary directly.
///
/// DECLARATION ORDER IS SEMANTICS: Rust drops locals in reverse
/// declaration order, so a test must declare the TargetLock FIRST
/// and this cleanup SECOND — then the cleanup runs while the lock
/// is still held. The other way round the reset fires into a window
/// where the next test may already be assembling its stage, tearing
/// a live installation apart instead of a dead one.
pub struct TargetCleanup {
    mapping_name: &'static str,
}

impl TargetCleanup {
    /// The cleanup truth of one test — the mapping name the test
    /// itself opened, because reset_target needs the one name the
    /// corpse can occupy. Tests that never encrypt pass the shared
    /// production name: closing a mapping that never existed is a
    /// correct no-op.
    pub fn for_mapping(mapping_name: &'static str) -> TargetCleanup {
        TargetCleanup { mapping_name }
    }
}

impl Drop for TargetCleanup {
    fn drop(&mut self) {
        // The same truth as production, not a parallel copy of it:
        // the helper's reset_target verb measures what is mounted
        // and closes the mapping — a hardcoded mount list here would
        // rot with every layout change, and indeed already had: the
        // encrypted shape's /boot mount and the device-mapper mapping
        // itself were never in it, which is exactly how a stale
        // mapping once survived into the host's automounter.
        // catch_unwind because cleanup must never escalate: a helper
        // that cannot spawn here is reconciled by the next run's
        // reset instead.
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let mut session = Session::spawn();
            session.call(Verb::ResetTarget(buri::protocol::verb::ResetTargetArgs {
                mapping_name: self.mapping_name.into(),
            }));
        }));
    }
}

/// An exclusive, process-spanning lock on the shared target root.
///
/// /run/buri/target is a single machine-global resource — unlike the
/// loop devices, which each test allocates privately. cargo runs the
/// integration test BINARIES in parallel, so two tests assembling or
/// tearing down the same target root sabotage each other: one test's
/// unmount yanks the tree out from under another's file writes. That
/// is not a test artifact but production truth — there is never more
/// than one install running on a machine — so the honest modeling is
/// an exclusive lock, not parallel isolation. Implemented as flock on
/// a shared file: blocking acquisition, automatic release on close.
pub struct TargetLock {
    file: std::fs::File,
}

impl TargetLock {
    /// Acquire the exclusive lock — blocks until every other holder
    /// (in any process) has released it.
    pub fn acquire() -> TargetLock {
        let file = std::fs::File::create("/tmp/buri-target.lock").expect("lock file creatable");
        use std::os::unix::io::AsRawFd;
        let rc = unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX) };
        assert!(rc == 0, "flock acquisition failed");
        TargetLock { file }
    }
}

impl Drop for TargetLock {
    fn drop(&mut self) {
        use std::os::unix::io::AsRawFd;
        unsafe {
            libc::flock(self.file.as_raw_fd(), libc::LOCK_UN);
        }
    }
}
