// Copyright (C) Jörg Schröder
//! Metadata application — the half of faithful copying that cp -a
//! gets right and naive copies silently lose.
//!
//! Everything here uses the no-follow syscall variants deliberately:
//! the tree is untrusted in the sense that symlinks in it point
//! anywhere, and metadata must land on the entry itself, never on
//! some target it references. Direct libc calls because the exact
//! syscall semantics matter and wrapper crates cannot be audited for
//! which variant they choose.
//!
//! xattrs deserve a special note: POSIX ACLs ARE xattrs
//! (system.posix_acl_access), so copying all xattrs covers ACLs
//! without any separate machinery — but security.capability is the
//! one that truly matters: without it every setcap binary in the
//! installed system loses its capabilities silently.

use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::path::Path;

/// Apply the complete metadata of `source_meta` onto `target` —
/// xattrs first (they can influence later security-relevant state),
/// then ownership, permissions, timestamps.
///
/// `is_symlink` selects the tolerant path: the kernel forbids most
/// xattr writes on symlinks, so failure there is expected and skipped
/// — everything else failing is a loud copy error, because silent
/// metadata loss is exactly the corruption class this engine exists
/// to prevent.
pub fn apply(
    source: &Path,
    source_meta: &std::fs::Metadata,
    target: &Path,
    is_symlink: bool,
) -> Result<(), String> {
    copy_xattrs_between(source, target, is_symlink)?;
    copy_ownership(source_meta, target)?;
    if !is_symlink {
        copy_mode(source_meta, target)?;
    }
    copy_times(source_meta, target)?;
    Ok(())
}

/// Copy all extended attributes between two explicit paths with the
/// l-variant syscalls. SELinux labels included — they are xattrs too,
/// and on systems using them they are correctness-critical.
pub fn copy_xattrs_between(source: &Path, target: &Path, is_symlink: bool) -> Result<(), String> {
    let src = path_bytes(source);
    let size = unsafe { libc::llistxattr(src.as_ptr().cast(), std::ptr::null_mut(), 0) };
    if size <= 0 {
        return Ok(());
    }
    let mut names = vec![0u8; size as usize];
    let read = unsafe {
        libc::llistxattr(
            src.as_ptr().cast(),
            names.as_mut_ptr().cast(),
            size as usize,
        )
    };
    if read < 0 {
        return Err(format!(
            "cannot list xattrs of {}: {}",
            source.display(),
            err()
        ));
    }
    names.truncate(read as usize);
    for name in names.split(|&b| b == 0).filter(|n| !n.is_empty()) {
        if let Err(e) = copy_one_xattr(&src, target, name) {
            if is_symlink {
                continue;
            }
            return Err(format!(
                "xattr {} of {}: {e}",
                String::from_utf8_lossy(name),
                source.display()
            ));
        }
    }
    Ok(())
}

/// Copy one xattr by name — sized in two steps because xattr values
/// have no fixed size.
fn copy_one_xattr(src_c: &[u8], target: &Path, name: &[u8]) -> Result<(), String> {
    let size = unsafe {
        libc::lgetxattr(
            src_c.as_ptr().cast(),
            name.as_ptr().cast(),
            std::ptr::null_mut(),
            0,
        )
    };
    if size < 0 {
        return Err(err());
    }
    let mut value = vec![0u8; size as usize];
    let read = unsafe {
        libc::lgetxattr(
            src_c.as_ptr().cast(),
            name.as_ptr().cast(),
            value.as_mut_ptr().cast(),
            size as usize,
        )
    };
    if read < 0 {
        return Err(err());
    }
    let tgt = path_bytes(target);
    let written = unsafe {
        libc::lsetxattr(
            tgt.as_ptr().cast(),
            name.as_ptr().cast(),
            value.as_ptr().cast(),
            read as usize,
            0,
        )
    };
    if written != 0 {
        return Err(err());
    }
    Ok(())
}

/// Ownership via lchown — the no-follow variant, always.
fn copy_ownership(meta: &std::fs::Metadata, target: &Path) -> Result<(), String> {
    let c = path_bytes(target);
    let rc = unsafe { libc::lchown(c.as_ptr().cast(), meta.uid(), meta.gid()) };
    if rc != 0 {
        return Err(format!("lchown {}: {}", target.display(), err()));
    }
    Ok(())
}

/// Permission bits — regular files and directories only; symlink
/// modes do not exist meaningfully on Linux.
fn copy_mode(meta: &std::fs::Metadata, target: &Path) -> Result<(), String> {
    let c = path_bytes(target);
    let rc = unsafe { libc::chmod(c.as_ptr().cast(), meta.mode() & 0o7777) };
    if rc != 0 {
        return Err(format!("chmod {}: {}", target.display(), err()));
    }
    Ok(())
}

/// Timestamps via utimensat with AT_SYMLINK_NOFOLLOW — nanosecond
/// exact, because make-style tooling downstream can depend on them.
fn copy_times(meta: &std::fs::Metadata, target: &Path) -> Result<(), String> {
    let c = path_bytes(target);
    let times = [
        libc::timespec {
            tv_sec: meta.atime(),
            tv_nsec: meta.atime_nsec(),
        },
        libc::timespec {
            tv_sec: meta.mtime(),
            tv_nsec: meta.mtime_nsec(),
        },
    ];
    let rc = unsafe {
        libc::utimensat(
            libc::AT_FDCWD,
            c.as_ptr().cast(),
            times.as_ptr(),
            libc::AT_SYMLINK_NOFOLLOW,
        )
    };
    if rc != 0 {
        return Err(format!("utimens {}: {}", target.display(), err()));
    }
    Ok(())
}

/// Bytes of a path as a NUL-terminated vector for syscall use.
fn path_bytes(path: &Path) -> Vec<u8> {
    let mut bytes = path.as_os_str().as_bytes().to_vec();
    bytes.push(0);
    bytes
}

/// The current errno as a displayable string.
fn err() -> String {
    std::io::Error::last_os_error().to_string()
}
