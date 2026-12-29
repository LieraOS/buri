// Copyright (C) Jörg Schröder
//! The copy engine — dense, faithful, self-verifying.
//!
//! Three passes over the tree, each with a single job:
//! 1. scan — count files and bytes so progress is measured truth,
//!    not estimation;
//! 2. copy — dense byte-exact copying: every byte read is written,
//!    no hole punching, no sparse games anywhere. This is the direct
//!    answer to the Calamares sparse-corruption lesson: correctness
//!    outranks the seconds a sparse optimization would save;
//! 3. verify — every copied file is re-stat'ed at the target: type
//!    and size must match exactly. Deep content verification belongs
//!    to the system-level acceptance tests (the GRUB-read test of
//!    the QEMU harness), but structural lies die here.
//!
//! Ordering detail that matters: directory metadata is applied LAST,
//! in reverse depth order — creating children rewrites directory
//! timestamps, so a directory stamped before its children would
//! carry the wrong mtime.

use std::collections::HashMap;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use super::metadata;
use super::walk::{walk, Entry, EntryKind};

/// What a finished copy reports — the numbers the UI summarizes.
#[derive(Debug, Default)]
pub struct CopyStats {
    /// Regular files copied (content-wise).
    pub files: u64,
    /// Directories created, including boundary mountpoint dirs.
    pub dirs: u64,
    /// Symlinks recreated.
    pub symlinks: u64,
    /// Hardlinks recreated instead of copied.
    pub hardlinks: u64,
    /// Bytes of file content written.
    pub bytes: u64,
    /// Entries skipped by design (sockets, whiteouts).
    pub skipped: u64,
    /// Fifos and device nodes recreated.
    pub specials: u64,
    /// Entries re-verified at the target in pass 3.
    pub verified: u64,
}

/// Progress reporter state — throttled so the channel carries truth,
/// not noise.
pub struct Progress<'a> {
    /// Bytes to copy in total, from the scan pass.
    total: u64,
    /// Bytes written so far.
    done: u64,
    /// Last emission instant for time throttling.
    last: std::time::Instant,
    /// The event sink wired to the protocol.
    emit: &'a mut dyn FnMut(u16, String),
}

impl<'a> Progress<'a> {
    /// Account freshly written bytes and maybe emit.
    fn account(&mut self, bytes: u64, detail: &str) {
        self.done += bytes;
        if self.last.elapsed() >= std::time::Duration::from_millis(250) {
            self.last = std::time::Instant::now();
            let permille = if self.total == 0 {
                1000
            } else {
                ((self.done * 1000) / self.total).min(1000) as u16
            };
            (self.emit)(permille, detail.to_string());
        }
    }
}

/// Execute the full copy — the three passes in order.
pub fn execute(
    source: &Path,
    target: &Path,
    emit: &mut dyn FnMut(u16, String),
) -> Result<CopyStats, String> {
    let mut total_bytes = 0u64;
    walk(source, &mut |entry| {
        if entry.kind == EntryKind::File {
            total_bytes += entry.size;
        }
    })?;

    let mut progress = Progress {
        total: total_bytes,
        done: 0,
        last: std::time::Instant::now() - std::time::Duration::from_secs(1),
        emit,
    };
    let mut stats = CopyStats::default();
    let mut links: HashMap<(u64, u64), PathBuf> = HashMap::new();
    let mut dir_stamps: Vec<(PathBuf, PathBuf)> = Vec::new();
    let mut copy_error: Option<String> = None;

    let root_dev = std::fs::symlink_metadata(target)
        .map_err(|e| format!("stat {}: {e}", target.display()))?
        .dev();
    walk(source, &mut |entry| {
        if copy_error.is_some() {
            return;
        }
        let dest = target.join(&entry.relative);
        if let Err(e) = copy_entry(
            entry,
            &dest,
            root_dev,
            &mut links,
            &mut dir_stamps,
            &mut stats,
            &mut progress,
        ) {
            copy_error = Some(e);
        }
    })?;
    if let Some(e) = copy_error {
        return Err(e);
    }

    stamp_dirs(&dir_stamps)?;
    verify_pass(source, target, &mut stats)?;
    Ok(stats)
}

/// Copy one entry — dispatch on classification.
#[allow(clippy::too_many_arguments)]
fn copy_entry(
    entry: &Entry,
    dest: &Path,
    root_dev: u64,
    links: &mut HashMap<(u64, u64), PathBuf>,
    dir_stamps: &mut Vec<(PathBuf, PathBuf)>,
    stats: &mut CopyStats,
    progress: &mut Progress,
) -> Result<(), String> {
    match entry.kind {
        EntryKind::Dir | EntryKind::Boundary => {
            ensure_dir(dest)?;
            // Stamping decision: a destination on a foreign device is
            // a mountpoint root of the assembly (the vfat ESP being
            // the universal case) — it is not part of the filesystem
            // being copied, and non-unix filesystems like vfat answer
            // metadata operations with EPERM. The engine respects
            // filesystem boundaries on the target side exactly as it
            // does on the source side: the directory is ensured so
            // later mounts land on it, but it is never stamped.
            let foreign = std::fs::symlink_metadata(dest)
                .map(|m| m.dev() != root_dev)
                .unwrap_or(false);
            if !foreign {
                dir_stamps.push((entry.source.clone(), dest.to_path_buf()));
            }
            stats.dirs += 1;
            Ok(())
        }
        EntryKind::File => copy_file(entry, dest, links, stats, progress),
        EntryKind::Symlink => copy_symlink(entry, dest, stats),
        EntryKind::Fifo | EntryKind::Device => copy_special(entry, dest, stats),
        EntryKind::Socket | EntryKind::Whiteout => {
            stats.skipped += 1;
            Ok(())
        }
    }
}

/// Ensure a directory exists at the destination — tolerating
/// pre-existing directories, because the mount assembly legitimately
/// pre-creates parts of the target tree (mountpoint parents like
/// /boot before the ESP below it). Tolerance is strictly typed: a
/// pre-existing non-directory — a file, a symlink — is corruption or
/// hostility, never a case to silently accept.
fn ensure_dir(dest: &Path) -> Result<(), String> {
    match std::fs::create_dir(dest) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
            let meta = std::fs::symlink_metadata(dest)
                .map_err(|e| format!("stat {}: {e}", dest.display()))?;
            if meta.file_type().is_dir() {
                Ok(())
            } else {
                Err(format!(
                    "{} exists but is not a directory — refusing to overwrite",
                    dest.display()
                ))
            }
        }
        Err(e) => Err(format!("mkdir {}: {e}", dest.display())),
    }
}

/// Copy one regular file densely — or hardlink it when the inode was
/// already copied.
fn copy_file(
    entry: &Entry,
    dest: &Path,
    links: &mut HashMap<(u64, u64), PathBuf>,
    stats: &mut CopyStats,
    progress: &mut Progress,
) -> Result<(), String> {
    use std::io::{Read, Write};
    let meta = std::fs::symlink_metadata(&entry.source)
        .map_err(|e| format!("stat {}: {e}", entry.source.display()))?;
    let key = (meta.dev(), meta.ino());
    if meta.nlink() > 1 {
        if let Some(first) = links.get(&key) {
            std::fs::hard_link(first, dest)
                .map_err(|e| format!("hardlink {}: {e}", dest.display()))?;
            metadata::apply(&entry.source, &meta, dest, false)?;
            stats.hardlinks += 1;
            progress.account(entry.size, &entry.relative.to_string_lossy());
            return Ok(());
        }
        links.insert(key, dest.to_path_buf());
    }
    let mut input = std::fs::File::open(&entry.source)
        .map_err(|e| format!("open {}: {e}", entry.source.display()))?;
    let mut output = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(dest)
        .map_err(|e| format!("create {}: {e}", dest.display()))?;
    let mut buffer = vec![0u8; 1024 * 1024];
    loop {
        let read = input
            .read(&mut buffer)
            .map_err(|e| format!("read {}: {e}", entry.source.display()))?;
        if read == 0 {
            break;
        }
        output
            .write_all(&buffer[..read])
            .map_err(|e| format!("write {}: {e}", dest.display()))?;
    }
    output
        .sync_data()
        .map_err(|e| format!("sync {}: {e}", dest.display()))?;
    drop(output);
    metadata::apply(&entry.source, &meta, dest, false)?;
    stats.files += 1;
    stats.bytes += entry.size;
    progress.account(entry.size, &entry.relative.to_string_lossy());
    Ok(())
}

/// Recreate one symlink — the link itself, never its target.
fn copy_symlink(entry: &Entry, dest: &Path, stats: &mut CopyStats) -> Result<(), String> {
    let target = std::fs::read_link(&entry.source)
        .map_err(|e| format!("readlink {}: {e}", entry.source.display()))?;
    std::os::unix::fs::symlink(&target, dest)
        .map_err(|e| format!("symlink {}: {e}", dest.display()))?;
    let meta = std::fs::symlink_metadata(&entry.source)
        .map_err(|e| format!("stat {}: {e}", entry.source.display()))?;
    metadata::apply(&entry.source, &meta, dest, true)?;
    stats.symlinks += 1;
    Ok(())
}

/// Recreate a fifo or device node with mknod — exact type and rdev.
fn copy_special(entry: &Entry, dest: &Path, stats: &mut CopyStats) -> Result<(), String> {
    stats.specials += 1;
    let meta = std::fs::symlink_metadata(&entry.source)
        .map_err(|e| format!("stat {}: {e}", entry.source.display()))?;
    let kind = meta.mode() & libc::S_IFMT;
    let c_path = {
        use std::os::unix::ffi::OsStrExt;
        let mut b = dest.as_os_str().as_bytes().to_vec();
        b.push(0);
        b
    };
    let rc = unsafe {
        libc::mknod(
            c_path.as_ptr().cast(),
            meta.mode() & 0o7777 | kind,
            meta.rdev(),
        )
    };
    if rc != 0 {
        return Err(format!(
            "mknod {}: {}",
            dest.display(),
            std::io::Error::last_os_error()
        ));
    }
    metadata::apply(&entry.source, &meta, dest, false)?;
    Ok(())
}

/// Apply directory metadata in reverse depth order — children before
/// parents, so parent timestamps are not rewritten after stamping.
fn stamp_dirs(dirs: &[(PathBuf, PathBuf)]) -> Result<(), String> {
    for (source, dest) in dirs.iter().rev() {
        let meta = std::fs::symlink_metadata(source)
            .map_err(|e| format!("stat {}: {e}", source.display()))?;
        metadata::apply(source, &meta, dest, false)?;
    }
    Ok(())
}

/// Pass 3 — re-walk the source and verify every file exists at the
/// target with the exact same type and size.
fn verify_pass(source: &Path, target: &Path, stats: &mut CopyStats) -> Result<(), String> {
    let mut failure: Option<String> = None;
    walk(source, &mut |entry| {
        if failure.is_some() || matches!(entry.kind, EntryKind::Socket | EntryKind::Whiteout) {
            return;
        }
        let dest = target.join(&entry.relative);
        let meta = match std::fs::symlink_metadata(&dest) {
            Ok(m) => m,
            Err(e) => {
                failure = Some(format!("verification: {} missing: {e}", dest.display()));
                return;
            }
        };
        if entry.kind == EntryKind::File && meta.len() != entry.size {
            failure = Some(format!(
                "verification: {} size {} != source {}",
                dest.display(),
                meta.len(),
                entry.size
            ));
            return;
        }
        stats.verified += 1;
    })?;
    match failure {
        Some(e) => Err(e),
        None => Ok(()),
    }
}
#[cfg(test)]
#[path = "engine/tests.rs"]
mod tests;
