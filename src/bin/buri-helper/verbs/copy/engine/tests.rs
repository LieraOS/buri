// Copyright (C) Jörg Schröder
//! Engine tests — fixture trees exercising every hard case, runnable
//! as an unprivileged user because the engine itself is path-agnostic.

use super::*;
use std::os::unix::fs::MetadataExt;

/// Build a fixture tree exercising every hard case: content files,
/// permissions, symlinks, hardlinks, exclusions, empty dirs,
/// nested structure.
fn fixture() -> (PathBuf, PathBuf) {
    let unique = format!(
        "buri-copytest-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.subsec_nanos())
            .unwrap_or(0)
    );
    let base = std::env::temp_dir().join(unique);
    let source = base.join("source");
    let target = base.join("target");
    std::fs::create_dir_all(source.join("etc/ssh")).expect("mkdir");
    std::fs::create_dir_all(source.join("usr/bin")).expect("mkdir");
    std::fs::create_dir_all(source.join("var/empty")).expect("mkdir");
    std::fs::create_dir_all(&target).expect("mkdir");

    std::fs::write(source.join("etc/config"), "content-data").expect("write");
    std::fs::write(source.join("usr/bin/tool"), "#!/bin/sh\necho hi\n").expect("write");
    std::fs::write(source.join("etc/machine-id"), "live-identity").expect("write");
    std::fs::write(source.join("etc/ssh/ssh_host_rsa_key"), "key").expect("write");
    std::os::unix::fs::symlink("../etc/config", source.join("usr/bin/link")).expect("symlink");
    std::fs::hard_link(source.join("etc/config"), source.join("etc/config-copy"))
        .expect("hardlink");

    let mut perms = std::fs::metadata(source.join("usr/bin/tool"))
        .expect("meta")
        .permissions();
    std::os::unix::fs::PermissionsExt::set_mode(&mut perms, 0o755);
    std::fs::set_permissions(source.join("usr/bin/tool"), perms).expect("chmod");
    (source, target)
}

/// Run the engine over the fixture, returning stats and paths.
fn run_copy() -> (CopyStats, PathBuf, PathBuf, Vec<(u16, String)>) {
    let (source, target) = fixture();
    let mut events = Vec::new();
    let stats = execute(&source, &target, &mut |permille, detail| {
        events.push((permille, detail));
    })
    .expect("copy succeeds");
    (stats, source, target, events)
}

/// Content arrives byte-exact, permissions survive.
#[test]
fn content_and_permissions_exact() {
    let (stats, _s, target, _e) = run_copy();
    assert_eq!(
        std::fs::read_to_string(target.join("etc/config")).expect("read"),
        "content-data"
    );
    let mode = std::fs::metadata(target.join("usr/bin/tool"))
        .expect("meta")
        .mode();
    assert_eq!(mode & 0o777, 0o755, "exec bit survives");
    assert!(stats.files >= 2);
}

/// Symlinks are recreated as symlinks with exact targets — never
/// followed, never materialized.
#[test]
fn symlinks_recreated_not_followed() {
    let (_s, _src, target, _e) = run_copy();
    let meta = std::fs::symlink_metadata(target.join("usr/bin/link")).expect("meta");
    assert!(meta.file_type().is_symlink(), "still a symlink");
    assert_eq!(
        std::fs::read_link(target.join("usr/bin/link")).expect("readlink"),
        PathBuf::from("../etc/config")
    );
}

/// Hardlinked inodes stay hardlinked in the target — copying them
/// as two files would silently double space and break identity.
#[test]
fn hardlinks_preserve_inode_identity() {
    let (stats, _s, target, _e) = run_copy();
    let a = std::fs::metadata(target.join("etc/config")).expect("meta");
    let b = std::fs::metadata(target.join("etc/config-copy")).expect("meta");
    assert_eq!(a.ino(), b.ino(), "same inode in target");
    assert!(stats.hardlinks >= 1);
}

/// Session identity never crosses — the exclusion contract.
#[test]
fn session_identity_excluded() {
    let (_s, _src, target, _e) = run_copy();
    assert!(
        !target.join("etc/machine-id").exists(),
        "machine-id must not cross"
    );
    assert!(
        !target.join("etc/ssh/ssh_host_rsa_key").exists(),
        "host keys must not cross"
    );
}

/// Empty directories are recreated — structure is content too.
#[test]
fn empty_dirs_recreated() {
    let (_s, _src, target, _e) = run_copy();
    assert!(target.join("var/empty").is_dir());
}

/// Progress events flow with honest permille values.
#[test]
fn progress_events_emitted() {
    let (_s, _src, _t, events) = run_copy();
    assert!(!events.is_empty(), "progress emitted");
    assert!(events.iter().all(|(p, _)| *p <= 1000));
}

/// The verification pass counts every copied entry.
#[test]
fn verification_covers_everything() {
    let (stats, _s, _t, _e) = run_copy();
    assert!(stats.verified >= stats.files + stats.dirs + stats.symlinks);
}

/// Pre-existing directories in the target are tolerated — the mount
/// assembly legitimately pre-creates mountpoint parents before the
/// copy runs, and refusing them would make every real install fail.
#[test]
fn preexisting_dirs_tolerated() {
    let (source, target) = fixture();
    // The assembly simulation: etc and etc/ssh already exist before
    // the copy — exactly what mountpoint parents look like.
    std::fs::create_dir_all(target.join("etc/ssh")).expect("pre-create");
    let stats = execute(&source, &target, &mut |_, _| {}).expect("copy succeeds");
    assert!(
        std::fs::read_to_string(target.join("etc/config")).is_ok(),
        "content lands inside pre-existing trees"
    );
    assert!(stats.verified > 0);
}

/// A pre-existing FILE where the source has a directory is corruption,
/// never a case for tolerance — the engine must refuse loudly.
#[test]
fn preexisting_file_conflicts_loudly() {
    let (source, target) = fixture();
    std::fs::create_dir_all(&target).expect("target");
    std::fs::write(target.join("etc"), "impostor").expect("conflicting file");
    let result = execute(&source, &target, &mut |_, _| {});
    assert!(result.is_err(), "the conflict must fail the copy");
    assert!(
        result.err().expect("error").contains("not a directory"),
        "the error names the cause"
    );
}

/// Absolute symlinks survive the copy as symlinks and can be
/// replaced afterwards — the exact production sequence of the
/// localtime replacement in the locale verb.
#[test]
fn absolute_symlinks_copy_and_replace() {
    let unique = format!(
        "buri-diag-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.subsec_nanos())
            .unwrap_or(0)
    );
    let base = std::env::temp_dir().join(unique);
    let source = base.join("source");
    let target = base.join("target");
    std::fs::create_dir_all(source.join("etc")).expect("mkdir");
    std::fs::create_dir_all(&target).expect("mkdir");
    std::fs::write(source.join("etc/config"), "x").expect("write");
    std::os::unix::fs::symlink("/usr/share/zoneinfo/Etc/UTC", source.join("etc/localtime"))
        .expect("symlink");
    execute(&source, &target, &mut |_, _| {}).expect("copy succeeds");

    // Did the symlink cross as a symlink?
    let meta = std::fs::symlink_metadata(target.join("etc/localtime"));
    assert!(meta.is_ok(), "copied symlink exists at all: {meta:?}");
    assert!(
        meta.expect("meta").file_type().is_symlink(),
        "copied entry is a symlink"
    );

    // Can it be replaced the verb way?
    let link = target.join("etc/localtime");
    let _ = std::fs::remove_file(&link);
    std::os::unix::fs::symlink("/usr/share/zoneinfo/Europe/Berlin", &link).expect("relink");
    assert_eq!(
        std::fs::read_link(&link).expect("readlink"),
        PathBuf::from("/usr/share/zoneinfo/Europe/Berlin")
    );
}
