#!/bin/sh
# Copyright (C) Jörg Schröder
# Root integration test runner — executes the test suite inside a
# dedicated mount namespace whose propagation is slaved.
#
# Why this exists — read this before ever bypassing it:
#
# Integration tests mount filesystems, bind host trees into chroot
# environments, and tear all of it down again. Every one of those
# operations happens here inside a private mount namespace created
# by unshare(1) with slave propagation. That is a KERNEL-LEVEL
# guarantee, independent of the correctness of any test or helper
# code: nothing inside this namespace can ever propagate a mount or
# unmount event out to the host system. Even a hypothetical total
# failure of every other protection layer — rslave discipline, the
# flock, the host-mount self-watch — cannot damage the host's mount
# table, because the kernel does not let the events cross.
#
# Additional properties that come for free:
# - mounts the tests forget to clean up die with the namespace —
#   automatic teardown correctness even on panics;
# - udisks outside the namespace never sees the assemblies, so it
#   cannot automount or probe them.
#
# Loop devices themselves are global kernel objects (there is no
# device namespace), so the per-device cleanup in the test harness
# remains necessary and unchanged.
#
# Usage:  tests/run-root-tests.sh [additional cargo test args]

set -eu

cd "$(dirname "$0")/.."

# udisks2 automounts any recognized filesystem the moment a loop
# device publishes it — in the HOST namespace, outside every
# isolation the tests build for themselves, because udisks is a
# system daemon, not a process inside the namespace. A partition it
# wins against the test teardown cannot be detached (EBUSY), and the
# user's file manager fills with undead test disks. This is exactly
# why debian-installer and ubiquity inhibit udisks during
# partitioning.
#
# Why mask, not stop: udisks2 is D-Bus-activated — ANY client of the
# system bus API (the desktop shell polls it constantly) reactivates
# the daemon seconds after a plain stop. Only masking prevents every
# activation path, the manual one and the bus one alike. Restoration
# is guaranteed through the EXIT trap even when the run dies — and
# for the one case the trap cannot cover (kill -9 of this script)
# the mask unit is a documented, visible system state the user can
# undo with one command, never hidden damage:
#   sudo systemctl unmask udisks2.service && sudo systemctl start udisks2.service
# The correct trigger condition is not "is it running" — udisks is
# D-Bus-activated, so even a fully stopped daemon is one desktop
# client call away from life. The condition is "is it unmasked":
# only then does an activation path exist at all. A pre-masked
# udisks is someone else's deliberate state and is left untouched.
UDISKS_MASKED_BY_US=no
udisks_state="$(systemctl is-enabled udisks2.service 2>/dev/null || echo unknown)"
if [ "$udisks_state" != masked ]; then
    UDISKS_MASKED_BY_US=yes
    sudo systemctl stop udisks2.service 2>/dev/null || true
    sudo systemctl mask udisks2.service
fi
restore_udisks() {
    if [ "$UDISKS_MASKED_BY_US" = yes ]; then
        sudo systemctl unmask udisks2.service || true
        sudo systemctl start udisks2.service || true
    fi
}
trap restore_udisks EXIT

# Host-namespace corpse reconciliation — BEFORE the namespace is
# entered, because once inside, the kernel makes host mounts
# unreachable: a device-mapper corpse pinned by a host automount
# (the desktop grabs leftover unlocked mappings exactly like freshly
# plugged drives) can never be released from within a child
# namespace. This is not a second implementation of the cleanup
# truth: the helper binary carries the exact reset verb installs
# and tests use, driven here in its one-shot mode. Both mapping
# names the suite uses are reconciled; a name without a corpse is
# a cheap no-op. Strict by design: if the stage cannot be cleared,
# every test would fail on occupied ground anyway — saying so
# before the compile is cheaper than after it.
sudo -E cargo build --bin buri-helper
for mapping in buri-root buri-cfg-test; do
    if ! sudo ./target/debug/buri-helper reset-target "$mapping"; then
        echo "host corpse of '$mapping' could not be cleared — close whatever holds it (file manager windows, shells into it) or reboot, then retry" >&2
        exit 1
    fi
done

# Loop-device corpses get the same reconciliation, strictly after
# the dm sweep because mappings sit on top of loop devices. Loop
# devices are global kernel objects — no mount namespace covers
# them — and a corpse pinned by a host automount (backing file long
# deleted, ext4 partition automounted by the desktop) survives
# every in-test teardown forever: the mount pins the device, the
# device pins the inode. The sysfs backing path names the suite
# even for deleted files, so identification is exact and cannot
# touch foreign loop devices. Unlike the dm mappings a loop corpse
# occupies nothing the suite needs — fresh devices simply number
# around it — so a stubborn corpse warns instead of aborting.
for sys in /sys/block/loop*/loop/backing_file; do
    [ -e "$sys" ] || continue
    backing="$(cat "$sys" 2>/dev/null || true)"
    case "$backing" in
        *buri-test*) ;;
        *) continue ;;
    esac
    loopdev="/dev/$(echo "$sys" | cut -d/ -f4)"
    awk -v dev="$loopdev" '$1 ~ ("^" dev) {print $2}' /proc/mounts | while read -r mp; do
        sudo umount "$mp" 2>/dev/null || true
    done
    if ! sudo losetup -d "$loopdev" 2>/dev/null; then
        echo "warn: loop corpse $loopdev ($backing) could not be detached — harmless for the tests, annoying in the file manager" >&2
    fi
done

# sudo first (unshare needs CAP_SYS_ADMIN), then the namespace.
# -E preserves the user's PATH so cargo resolves exactly as it does
# in the established sudo -E cargo test workflow; unshare itself is
# a system binary. Inside the namespace the mount propagation is
# slaved: host events may flow in, nothing ever flows out.
# Caller args (e.g. --test boot_qemu) belong BEFORE the `--`
# separator — after it they would be swallowed by the test-name
# filter and silently select nothing.
#
# Deliberately NOT exec'ed: exec would replace this shell with the
# test process, and the EXIT trap restoring udisks would never run
# — the restoration depends on this shell still existing when the
# tests end. The exit status propagates explicitly instead.
sudo -E unshare --mount --propagation slave \
    cargo test --no-fail-fast "$@" -- --include-ignored
status=$?
exit $status
