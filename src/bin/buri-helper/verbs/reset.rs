// Copyright (C) Jörg Schröder
//! The reset_target verb — reconcile the installation stage to a
//! clean slate before a single destructive step runs.
//!
//! Why this verb exists, stated honestly: an installation is a long
//! chain of destructive steps, and any of them can fail — or the
//! wizard can die outright. Everything the chain assembled up to that
//! point stays behind in the live session: mounts under the target
//! tree, the loop-mounted source, the device-mapper mapping of an
//! encrypted root. A retry in the same session would then collide
//! with that corpse — the partitioner refuses occupied ground,
//! luksOpen refuses an existing name, the source mount refuses a
//! second mount. The user experiencing this sees a installer that
//! failed once and then fails differently forever, which is the
//! worst shape a failure can take.
//!
//! The reconciliation is measured, not assumed: /proc/mounts is
//! kernel truth, so the verb unwinds exactly what is mounted —
//! deepest first, because a parent cannot leave before its children —
//! and closes the named mapping only if it exists. On a first-ever
//! installation nothing is stale and the verb is a cheap no-op,
//! which is precisely what makes running it unconditionally correct.
//!
//! Strictness is deliberate: a mount or mapping that cannot be
//! released fails the verb loudly. Proceeding over occupied ground
//! would only fail deeper in the chain with errors that no longer
//! name the real cause — something in the live session is holding
//! the stage busy, and the user deserves to hear exactly that.

use buri::protocol::verb::ResetTargetArgs;

use crate::dispatch::{VerbError, VerbResult};
use crate::exec::run_capture;
use crate::tools::tool;

use super::luks;
use super::mounts::{mount_table, TARGET_ROOT};
use super::source::SOURCE_ROOT;

/// Execute reset_target: unwind every stale mount of the stage and
/// close the stale mapping, reporting exactly what was cleared.
pub fn reset_target(args: &ResetTargetArgs) -> VerbResult {
    luks::validate_name(&args.mapping_name)?;

    // Two mount categories belong to the corpse, and only two:
    //
    // 1. Everything inside the stage itself — the target tree and
    //    the source mount, whatever their backing device is.
    // 2. Everything mounted FROM our mapping, wherever it hangs.
    //    This category exists because of a real observed behavior:
    //    a leftover mapping looks like a freshly plugged removable
    //    drive to the desktop's automounter, which mounts it under
    //    /run/media/<user>/ — outside the stage, but indisputably
    //    ours, because the mapping name is our namespace and nobody
    //    else can legitimately hold a mount of it. The source in
    //    /proc/mounts may spell the device through any of its
    //    aliases, so both sides are canonicalized before comparing.
    //
    // What deliberately does NOT belong here: partitions of the
    // target disk mounted elsewhere. Those are the user's own
    // mounts, and the destructive verbs refuse them on their own
    // — yanking the user's data out from under them is not the
    // installer's right.
    let stage_prefixes = [TARGET_ROOT, SOURCE_ROOT];
    let mapper = format!("/dev/mapper/{}", args.mapping_name);
    let mapping_canonical = std::path::Path::new(&mapper)
        .canonicalize()
        .map(|p| p.to_string_lossy().into_owned());
    let mut stale: Vec<String> = mount_table()
        .filter(|(src, mp)| {
            let in_stage = stage_prefixes
                .iter()
                .any(|p| mp == *p || mp.starts_with(&format!("{p}/")));
            let from_mapping = mapping_canonical.as_ref().is_ok_and(|mc| {
                std::path::Path::new(src)
                    .canonicalize()
                    .map(|c| c.to_string_lossy() == *mc)
                    .unwrap_or(false)
            });
            in_stage || from_mapping
        })
        .map(|(_, mp)| mp)
        .collect();
    stale.sort_by_key(|mp| std::cmp::Reverse(mp.matches('/').count()));
    stale.dedup();

    // The unwinding loop — iterative because the reality of mount
    // tables is neither static nor always path-shaped:
    //
    // - A scanned entry can vanish before its umount runs (another
    //   actor cleaned it, or it never was reachable — a mount
    //   shadowed by a later mount over its parent still shows in
    //   the table but cannot be unmounted by path). Vanished is the
    //   goal state, not a failure: the re-scan at the top of every
    //   pass drops what is already gone.
    // - A shadowed entry becomes reachable only after its covering
    //   mount is gone — one pass cannot express that, so passes
    //   repeat: what fails in one pass may succeed in the next.
    // - Strictness keeps its meaning where it belongs: a pass in
    //   which NOTHING moved — no unmount succeeded, no entry
    //   vanished — means the remaining mounts are genuinely held.
    //   That is the loud failure, naming exactly what is stuck.
    let umount_bin = tool("umount")?;
    let umount_bin = umount_bin.to_str().expect("utf8 tool path");
    let mut unmounted = 0u32;
    loop {
        let still: std::collections::HashSet<String> = mount_table().map(|(_, mp)| mp).collect();
        let before = stale.len();
        stale.retain(|mp| still.contains(mp));
        if stale.is_empty() {
            break;
        }
        let mut progress = stale.len() != before;
        let mut remaining = Vec::new();
        for mp in &stale {
            match run_capture(umount_bin, &[mp]) {
                Ok(_) => {
                    unmounted += 1;
                    progress = true;
                }
                Err(_) => remaining.push(mp.clone()),
            }
        }
        stale = remaining;
        if stale.is_empty() {
            break;
        }
        if !progress {
            return Err(VerbError::new(
                "reset.unmount",
                format!(
                    "cannot release stale mounts [{}] — something is holding them open; close whatever it is or reboot the session",
                    stale.join(", ")
                ),
            ));
        }
    }

    // The mapping comes after the mounts, never before: closing a
    // mapped device its filesystems still sit on is how corruption
    // starts. luks_close itself re-verifies the device is unused and
    // the mapping is gone afterwards — the discipline is reused, not
    // duplicated.
    let mut mapping_closed = false;
    if std::path::Path::new(&mapper).exists() {
        luks::luks_close(&buri::protocol::verb::LuksCloseArgs {
            name: args.mapping_name.clone(),
        })
        .map_err(|e| {
            VerbError::new(
                "reset.mapping",
                format!(
                    "cannot close stale mapping {}: {} — something is still using it; close it or reboot the session",
                    args.mapping_name, e.message
                ),
            )
        })?;
        mapping_closed = true;
    }

    serde_json::to_value(serde_json::json!({
        "unmounted": unmounted,
        "mapping_closed": mapping_closed,
        "cleared": unmounted > 0 || mapping_closed,
    }))
    .map_err(|e| VerbError::new("reset.encode", e.to_string()))
}
