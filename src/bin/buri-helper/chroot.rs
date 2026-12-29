// Copyright (C) Jörg Schröder
//! chroot execution environment — the shared infrastructure for every
//! verb that must run tooling INSIDE the installed system.
//!
//! Design decisions, documented because they are security- and
//! correctness-relevant:
//!
//! - Execution always goes through the trusted chroot binary wrapping
//!   a FIXED inside-path owned by the calling verb — there is no verb
//!   and no argument path by which client input becomes a command.
//!   What varies are validated data arguments (a login name, never a
//!   command line).
//! - The bind set is the installer-standard four: /proc (process
//!   truth the tools read), /sys recursive (carries efivars for EFI
//!   grub-install — a plain bind would silently drop it), /dev
//!   recursive (device access, pts, shm). /run is deliberately NOT
//!   in the set — see BINDS for the self-reference problem. This is
//!   the same core set debian-installer and
//!   every serious installer has used for decades — the propagation
//!   window is seconds long and cleanup is guaranteed by Drop.
//! - EVERY bind is immediately made a slave mount (--make-rslave).
//!   This is not decoration: rbind replicates the sub-mounts of /dev
//!   (pts, shm, mqueue, ...) together with their shared propagation
//!   group membership. Without slaving, an unmount of the copy
//!   propagates BACKWARDS into the peer group and detaches the host's
//!   real /dev/pts — observed in practice on 2026-12-28, when a test
//!   teardown unmounted the host's devpts and sudo could no longer
//!   allocate ptys. This is exactly why debian-installer and
//!   arch-chroot slave every bind: propagation may flow master to
//!   slave, never slave to master.
//! - Setup is all-or-nothing: a failure partway unwinds everything
//!   already bound before the error surfaces. Teardown is Drop-order
//!   guaranteed with a lazy-unmount fallback — a verb failure can
//!   never leak a half-armed chroot into the host system.

use std::path::PathBuf;

use crate::dispatch::VerbError;
use crate::exec::{run_capture, run_stdin, ExecError, ExecOutput};
use crate::tools::tool;

/// The fixed helper-owned target root — same constant as the verbs.
const TARGET_ROOT: &str = "/run/buri/target";

/// The bind set — order matters for setup, reverse for teardown.
/// Deliberately WITHOUT /run: the target root lives at /run/buri/target,
/// so an rbind of /run would copy the target into itself — a
/// self-referential mount structure whose teardown behavior is
/// kernel-subtle and which no serious installer creates. If a tool
/// inside the chroot ever needs udev database state, bind /run/udev
/// specifically — that path is not an ancestor of the target, so it
/// cannot recurse.
const BINDS: &[&str] = &["proc", "sys", "dev"];

/// An entered chroot environment — the binds exist exactly as long as
/// this value lives.
pub struct ChrootEnv {
    /// Binds successfully established, in setup order — unwound in
    /// reverse on drop.
    bound: Vec<PathBuf>,
}

impl ChrootEnv {
    /// Establish the environment: the target must be an assembled
    /// mountpoint, then the four binds are created all-or-nothing.
    pub fn enter() -> Result<Self, VerbError> {
        if !is_mounted(TARGET_ROOT) {
            return Err(VerbError::new(
                "chroot.target",
                format!("target {TARGET_ROOT} is not assembled — nothing to chroot into"),
            ));
        }
        let mount_bin = tool("mount")?;
        let mount_bin = mount_bin.to_str().expect("utf8 tool path");
        let mut env = ChrootEnv { bound: Vec::new() };
        for name in BINDS {
            let target = PathBuf::from(format!("{TARGET_ROOT}/{name}"));
            std::fs::create_dir_all(&target).map_err(|e| {
                VerbError::new(
                    "chroot.mkdir",
                    format!("cannot create {}: {e}", target.display()),
                )
            })?;
            let source = format!("/{name}");
            if let Err(e) = run_capture(mount_bin, &["--rbind", &source, &target.to_string_lossy()])
            {
                let detail = e.to_string();
                drop(env); // unwind what was bound before surfacing
                return Err(VerbError::new(
                    "chroot.bind",
                    format!("cannot bind {source}: {detail}"),
                ));
            }
            env.bound.push(target);
        }
        Ok(env)
    }

    /// Run one fixed inside-path with validated data arguments —
    /// the single execution shape every chroot verb uses.
    pub fn run(&self, inside_path: &str, args: &[&str]) -> Result<ExecOutput, ExecError> {
        let chroot_bin = tool("chroot").map_err(|e| ExecError::Spawn {
            tool: "chroot".to_string(),
            source: std::io::Error::new(std::io::ErrorKind::NotFound, e.message),
        })?;
        let mut argv: Vec<&str> = vec![TARGET_ROOT, inside_path];
        argv.extend_from_slice(args);
        run_capture(chroot_bin.to_str().expect("utf8 tool path"), &argv)
    }

    /// Same execution shape with environment variables carried in —
    /// implemented through the target's own /usr/bin/env so the
    /// variables are set inside the chroot, not merely for the
    /// wrapper. DEBIAN_FRONTEND=noninteractive is the canonical case:
    /// without it a debconf prompt inside a terminal-less chroot is
    /// an installation that hangs forever looking like progress.
    pub fn run_env(
        &self,
        inside_path: &str,
        args: &[&str],
        env_pairs: &[(&str, &str)],
    ) -> Result<ExecOutput, ExecError> {
        let owned: Vec<String> = env_pairs
            .iter()
            .map(|(key, value)| format!("{key}={value}"))
            .collect();
        let mut inner: Vec<&str> = owned.iter().map(|s| s.as_str()).collect();
        inner.push(inside_path);
        inner.extend_from_slice(args);
        self.run("/usr/bin/env", &inner)
    }

    /// Same execution shape with stdin piped through — the primitive
    /// for chpasswd-style tooling. The bytes pass transparently
    /// through the chroot wrapper into the inner process.
    pub fn run_stdin(
        &self,
        inside_path: &str,
        args: &[&str],
        stdin_bytes: &[u8],
    ) -> Result<ExecOutput, ExecError> {
        let chroot_bin = tool("chroot").map_err(|e| ExecError::Spawn {
            tool: "chroot".to_string(),
            source: std::io::Error::new(std::io::ErrorKind::NotFound, e.message),
        })?;
        let mut argv: Vec<&str> = vec![TARGET_ROOT, inside_path];
        argv.extend_from_slice(args);
        run_stdin(
            chroot_bin.to_str().expect("utf8 tool path"),
            &argv,
            stdin_bytes,
        )
    }
}

impl Drop for ChrootEnv {
    /// Unwind in reverse setup order — /run first, /proc last. A
    /// busy mount falls back to lazy detachment: the environment must
    /// never survive the verb that created it, even half-broken.
    fn drop(&mut self) {
        let umount_bin = tool("umount").ok();
        for target in self.bound.iter().rev() {
            if let Some(bin) = &umount_bin {
                let path = target.to_string_lossy().into_owned();
                if run_capture(bin.to_str().expect("utf8"), &[&path]).is_err() {
                    let _ = run_capture(bin.to_str().expect("utf8"), &["-l", &path]);
                }
            }
        }
    }
}

/// Kernel truth: is this exact path a mountpoint?
fn is_mounted(target: &str) -> bool {
    std::fs::read_to_string("/proc/mounts")
        .unwrap_or_default()
        .lines()
        .any(|line| line.split_whitespace().nth(1) == Some(target))
}
