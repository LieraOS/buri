// Copyright (C) Jörg Schröder
//! The walker — one deterministic traversal used by both passes.
//!
//! Rules of the walk, each load-bearing:
//! - never follow symlinks — symlink_metadata only. The live system
//!   contains symlinks into places that must not leak into the copy
//!   semantics; a symlink is copied as a symlink, never as its target;
//! - never cross filesystem boundaries: entries whose device differs
//!   from the root's become Boundary entries — the directory is still
//!   created in the target (an empty /proc /sys /dev /run must exist
//!   in the installed system or nothing works), but never descended.
//!   This one rule excludes the pseudo-filesystems AND the install
//!   target under /run automatically — recursion protection without
//!   a single path comparison;
//! - overlay whiteouts (char device 0:0) are skipped silently — they
//!   are how overlayfs marks deleted files, copying them would
//!   resurrect deleted content as garbage device nodes;
//! - entries are processed in sorted order — deterministic traversal
//!   makes progress truthful and tests reproducible;
//! - sockets are skipped with a log line: they cannot meaningfully
//!   exist outside their runtime and recreate nothing.

use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use super::exclude::is_excluded;

/// What one entry in the source tree is — the classification drives
/// both passes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryKind {
    /// A directory to descend into.
    Dir,
    /// A regular file — the bulk of every copy.
    File,
    /// A symbolic link — copied as link, never followed.
    Symlink,
    /// A named pipe — recreated with mknod.
    Fifo,
    /// A device node other than an overlay whiteout — recreated with
    /// mknod. Rare outside /dev, but faithful copying means faithful.
    Device,
    /// A socket — skipped, reported.
    Socket,
    /// An overlay whiteout — skipped silently by design.
    Whiteout,
    /// A directory on a DIFFERENT filesystem than the copy root —
    /// created empty in the target, never descended.
    Boundary,
}

/// One walked entry with everything both passes need to know.
#[derive(Debug)]
pub struct Entry {
    /// Absolute source path.
    pub source: PathBuf,
    /// Path relative to the copy root — the target path shape.
    pub relative: PathBuf,
    /// Classification.
    pub kind: EntryKind,
    /// File size for regular files, 0 otherwise.
    pub size: u64,
}

/// Walk the whole tree once, invoking `visit` on every entry in
/// deterministic order. The callback receives entries pre-order —
/// parents before their children — which is the order target creation
/// requires.
pub fn walk(root: &Path, visit: &mut dyn FnMut(&Entry)) -> Result<(), String> {
    let root_meta = std::fs::symlink_metadata(root)
        .map_err(|e| format!("cannot stat copy root {}: {e}", root.display()))?;
    let root_dev = root_meta.dev();
    walk_dir(root, Path::new(""), root_dev, visit)
}

/// The recursive core — depth-first, pre-order, sorted.
fn walk_dir(
    dir: &Path,
    relative: &Path,
    root_dev: u64,
    visit: &mut dyn FnMut(&Entry),
) -> Result<(), String> {
    let mut names: Vec<_> = std::fs::read_dir(dir)
        .map_err(|e| format!("cannot read directory {}: {e}", dir.display()))?
        .flatten()
        .map(|entry| entry.file_name())
        .collect();
    names.sort();
    for name in names {
        let source = dir.join(&name);
        let rel = relative.join(&name);
        let meta = match std::fs::symlink_metadata(&source) {
            Ok(meta) => meta,
            Err(e) => return Err(format!("cannot stat {}: {e}", source.display())),
        };
        let rel_string = rel.to_string_lossy().replace('\\', "/");
        if is_excluded(&rel_string) {
            continue;
        }
        let kind = classify(&meta, root_dev);
        let size = if kind == EntryKind::File {
            meta.len()
        } else {
            0
        };
        let entry = Entry {
            source: source.clone(),
            relative: rel.clone(),
            kind,
            size,
        };
        visit(&entry);
        if kind == EntryKind::Dir {
            walk_dir(&source, &rel, root_dev, visit)?;
        }
    }
    Ok(())
}

/// Classify one entry from its metadata — device identity decides the
/// boundary rule, the whiteout signature is exact.
fn classify(meta: &std::fs::Metadata, root_dev: u64) -> EntryKind {
    use std::os::unix::fs::FileTypeExt;
    let file_type = meta.file_type();
    if file_type.is_dir() {
        return if meta.dev() == root_dev {
            EntryKind::Dir
        } else {
            EntryKind::Boundary
        };
    }
    if file_type.is_file() {
        return EntryKind::File;
    }
    if file_type.is_symlink() {
        return EntryKind::Symlink;
    }
    if file_type.is_fifo() {
        return EntryKind::Fifo;
    }
    if file_type.is_socket() {
        return EntryKind::Socket;
    }
    if file_type.is_char_device() || file_type.is_block_device() {
        // The whiteout signature: character device with rdev 0/0 is
        // how overlayfs represents a deleted file in the merged view.
        let rdev = meta.rdev();
        if libc::major(rdev) == 0 && libc::minor(rdev) == 0 {
            return EntryKind::Whiteout;
        }
        return EntryKind::Device;
    }
    EntryKind::Socket
}
