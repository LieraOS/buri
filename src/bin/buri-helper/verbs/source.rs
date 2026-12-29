// Copyright (C) Jörg Schröder
//! The `source_mount` / `source_unmount` verbs — the squashfs of the
//! installation medium becomes the copy source. Everything about this
//! is read-only by construction: the image mounts loop + ro, the
//! kernel itself enforces that no write path exists. The one hostile
//! shape this must defend is a confused helper state: mounting over
//! an already-mounted source, or unmounting something that was never
//! the helper's own mount.

use buri::protocol::verb::SourceMountArgs;

use crate::dispatch::{VerbError, VerbResult};
use crate::exec::run_capture;

/// The fixed helper-owned source mountpoint — deliberately separate
/// from the target tree: source and target of an installation must
/// never share a namespace position where one could shadow the other.
pub(crate) const SOURCE_ROOT: &str = "/run/buri/source";

/// Kernel truth: is this exact path a mountpoint?
fn is_mounted(path: &str) -> bool {
    std::fs::read_to_string("/proc/mounts")
        .unwrap_or_default()
        .lines()
        .any(|line| line.split_whitespace().nth(1) == Some(path))
}

/// Execute the source_mount verb.
pub fn source_mount(args: &SourceMountArgs) -> VerbResult {
    let path = std::path::Path::new(&args.squashfs);
    if !path.is_absolute() {
        return Err(VerbError::new(
            "source.path",
            "squashfs path must be absolute".into(),
        ));
    }
    let meta = std::fs::metadata(path).map_err(|e| {
        VerbError::new(
            "source.path",
            format!("squashfs '{}' cannot be stat'd: {e}", args.squashfs),
        )
    })?;
    if !meta.is_file() {
        return Err(VerbError::new(
            "source.path",
            "squashfs path is not a regular file".into(),
        ));
    }
    // The first bytes of a squashfs are its magic — check it before
    // involving the kernel at all. Not a security boundary (the image
    // is read-only either way), but an honest early answer instead of
    // a kernel mount error nobody can read.
    let mut magic = [0u8; 4];
    {
        use std::io::Read;
        let mut file = std::fs::File::open(path)
            .map_err(|e| VerbError::new("source.path", format!("cannot open image: {e}")))?;
        if file.read_exact(&mut magic).is_err() || magic != [0x68, 0x73, 0x71, 0x73] {
            return Err(VerbError::new(
                "source.magic",
                "file does not start with the squashfs magic — not a squashfs image".into(),
            ));
        }
    }
    if is_mounted(SOURCE_ROOT) {
        return Err(VerbError::new(
            "source.state",
            format!("{SOURCE_ROOT} is already mounted — unmount before remounting"),
        ));
    }
    std::fs::create_dir_all(SOURCE_ROOT)
        .map_err(|e| VerbError::new("source.mkdir", format!("cannot create mountpoint: {e}")))?;

    // ro + loop: read-only enforced by the kernel, loop resolved by
    // mount itself. No nodev/nosuid needed — squashfs carries no
    // device nodes the kernel would honor read-only, and nothing ever
    // executes from the source tree.
    let outcome = run_capture(
        "mount",
        &[
            "-t",
            "squashfs",
            "-o",
            "ro,loop",
            &args.squashfs,
            SOURCE_ROOT,
        ],
    );
    if let Err(e) = outcome {
        return Err(VerbError::new("source.mount", format!("mount failed: {e}")));
    }
    if !is_mounted(SOURCE_ROOT) {
        return Err(VerbError::new(
            "source.verify",
            "mount exited successfully but the source is not mounted — kernel truth disagrees"
                .into(),
        ));
    }
    serde_json::to_value(serde_json::json!({ "mountpoint": SOURCE_ROOT }))
        .map_err(|e| VerbError::new("source.encode", e.to_string()))
}

/// Execute the source_unmount verb.
pub fn source_unmount() -> VerbResult {
    if !is_mounted(SOURCE_ROOT) {
        // Not mounted is the desired end state — idempotent, because
        // cleanup paths must never fail on an already-clean world.
        return serde_json::to_value(serde_json::json!({ "unmounted": false }))
            .map_err(|e| VerbError::new("source.encode", e.to_string()));
    }
    run_capture("umount", &[SOURCE_ROOT])
        .map_err(|e| VerbError::new("source.unmount", format!("umount failed: {e}")))?;
    serde_json::to_value(serde_json::json!({ "unmounted": true }))
        .map_err(|e| VerbError::new("source.encode", e.to_string()))
}
