# TODO — Buri

## Specification

- [x] Partitioning specification — dictated (VISION.md section 3)
- [x] Software selection — subtraction-first model dictated 2026-12-28:
      the live system is installed exactly as tested; deselection
      REMOVES software, medium/repo sources only for what the live
      system does not carry
- [x] Network step — dictated; position after keyboard decided
      (masked passphrases typed with the wrong layout silently break)
- [x] Flow completion — dictated (summary, always-reachable action
      buttons, progress, finish/reboot)
- [x] Execution requirements — dictated (EFI AND BIOS, driver/kernel
      coherence, 100% correctness)
- [x] Project name, privilege architecture — decided 2026-12-27/28
- [x] Kernel model decided 2026-12-28: the squashfs kernel is the
      standard; variants come later as medium/repo packages, config-
      driven; when no variant exists the page says so honestly
- [x] Installer translations — compile-time struct tables in all
      four languages (en/es/fr/de), language switch rebuilds the
      flow live (lossless-rebuild verification still open)
- [ ] Open details: installer language prefill mechanics

## Done and proven

- [x] Helper core — session loop, closed serde-enforced verb set,
      single audited exec point, NDJSON wire protocol
- [x] Verbs: ping, probe, partition, format, luks_*, mount/unmount,
      copy (own dense engine), fstab, hostname, locale, users,
      initramfs, bootloader, software, network carry-over (both
      backends), source_mount/source_unmount (squashfs),
      remove_packages, install_medium_debs (multiarch/dkms aware)
- [x] udisks2 inhibition — connection-bound, crash-safe
- [x] Test harness — slave-propagation mount namespace, flock,
      host-mount self-watch, udisks-resilient teardown
- [x] QEMU end-to-end boot proof 2026-12-28 — BIOS and UEFI both
      boot to login prompt
- [x] squashfs installation path proven 2026-12-28 — fixture packed
      as squashfs, installed through the exact production verbs;
      removal pass and medium-deb path (incl. i386 multiarch) verified
- [x] GTK4 wizard — full flow implemented and smoke-tested:
      welcome/location/keyboard (real xkb registry + variants)/
      network (iwd + NM backends, worker threads)/users (live
      validation)/drivers/kernel/software/partitioning/summary/
      progress/done
- [x] Graphics generation detection — NVIDIA device-id thresholds
      (production-proven lieragpu mechanism); GTX 1060 correctly
      lands in legacy, verified live on real hardware
- [x] Distribution configuration — types, validation, documented
      reference config, install section, shipped/remove software
      semantics
- [x] Software page — categorized sidebar (games/office/internet),
      shipped entries preselected, subtraction semantics
- [x] Kernel page — honest nothing-to-choose state when no variants
- [x] Encrypted end-to-end boot proof 2026-12-29 — the exact
      wizard whole-disk LUKS shape (unencrypted /boot partition,
      argon2id-strength container, passphrase asked once in the
      initramfs) installs and boots in BIOS AND UEFI through QEMU,
      passphrase answered on the serial wire; unencrypted shape
      green alongside. Found and fixed on the way: mount ordering
      by component depth (slash counting sorts "/" and "/boot"
      equal — the root mount shadowed /boot completely)
- [x] Stage-reset architecture 2026-12-29 — reset_target verb
      (measured reconciliation of mounts and the device-mapper
      mapping), wizard failure-path cleanup, host-namespace
      pre-clean in the test runner; the desktop-automounter
      corpse-eating problem class is closed at every layer.
      Extended the same day: the pre-clean now also sweeps
      loop-device corpses (backing path in sysfs names the suite
      even after the file is deleted; automounter mounts of corpse
      partitions are unmounted first, stubborn corpses warn instead
      of aborting)
- [x] Role-based layout derivation — format/mount/fstab derivation
      lives in the plan library as pure functions shared by wizard
      and tests; no hardcoded partition indices anywhere
- [x] System update pass — offer_updates config switch, UI checkbox
      with offline honesty, SystemUpdate verb, best-effort with
      honest warning; UI-proven live
- [x] Upstream download channels — InstallGithubRelease (release
      API resolution, exactly-one asset matching) and InstallFlatpak
      verbs; software page separates shipped vs additional entries
      honestly; offline deactivation of download entries
- [x] software_network_loop root test GREEN (2026) — the full e2e
      proof in one measured run against real infrastructure: apt
      install/removal (hello) and the system update pass against live
      mirrors, medium-debs multiarch artifacts, the GitHub-download
      channel (real bat release: API resolution, asset matching,
      download, staged install), the flatpak channel (real Flatseal
      incl. GNOME runtime pulled from Flathub), network carry-over —
      plus three production bugs it caught and killed on the way:
      reverse-DNS validation rejecting uppercase (would have refused
      com.obsproject.Studio in production), missing ca-certificates
      precondition judgment, honest target-disk sizing

- [x] Packaging — build-deb.sh produces a complete .deb: helper
      outside PATH, polkit policy, desktop entry, distribution.toml,
      auto-resolved dependencies

- [x] Summary page completeness audit — CLOSED: the summary now
      renders every decision area in wizard order — timezone, network
      carryover, drivers (label resolved through config, auto badge
      only when autodetected), kernel (silent when the distribution
      offers no choice), software in the subtraction truth (REMOVED
      because deselected / additionally installed, labels resolved
      through the same config the orchestration uses), the update
      pass under the exact production conjunction — proven by five
      embedded tests rendering against the real reference config


- [x] Progress page honesty — the bar now tells the truth in both
      modes: measurable copy phases carry byte-exact progress,
      indeterminate phases pulse CONTINUOUSLY (a frozen bar is not
      information), step transitions reset position and mode instead
      of leaking the copy phase's 100% into the next phase, a failure
      stops the bar pretending work lives, and the hardcoded English
      "done" is gone. Navigation truth (page enum, flow, name
      mapping) extracted into its own module — window.rs back inside
      the house size

- [x] i18n language-switch losslessness — AUDITED, four real
      data-loss bugs of one family found and killed. The family:
      construction-time writes destroying state a rebuild carries.
      (1) Keyboard variant silently wiped — the variant dropdown had
      no restoration at all, and two cascades (initial commit,
      refill selection) destroyed the truth before any restore could
      read it; fixed with a build-time snapshot plus a commit that
      preserves the variant of an unchanged layout. (2) Software
      re-seed: "first visit" was detected as an EMPTY selection, so
      the legitimate everything-deselected decision was re-seeded
      into oblivion; fixed with the honest Option model — None means
      never visited, Some(empty) means deliberately nothing.
      (3) Drivers: the "default decision" write ran unconditionally
      at every build, silently reverting a manual branch choice to
      autodetect on rebuild. (4) Kernel: a distribution default
      variant overrode a deliberate standard-kernel choice because
      None conflated never-visited with chose-standard; fixed with
      the kernel_decided visit truth. Location, users, partitioning
      verified correct by close reading (snapshot-first pattern);
      network is runtime truth and loses nothing by design

## Open — before the first real ISO integration

- [ ] Full end-to-end rehearsal on a real LieraOS live medium:
      boot the ISO, run the wizard against a spare disk/VM,
      verify the installed system (drivers land, software removals
      applied, network carried over)
- [ ] LUKS forward-validation in the wizard — partitioning page with
      encryption checked must not advance on empty/mismatched
      passphrases; smoke test was inconclusive
- [ ] Driver installation verification on real NVIDIA hardware —
      the medium-deb path is test-proven, but the real 580/620
      bundles with their dependency chains need one real rehearsal
- [ ] Kernel-headers coherence: dkms needs the headers of the
      installed kernel present in the image — verify on the real ISO
      (liera-kernel packaging)
- [ ] Progress page: honest step display incl. removal/driver phases
      and the warnings channel (driver failure must surface in the
      final report, currently log-only)
- [ ] Partitioning page: manual layout editor (mouse-draggable,
      Partition Magic style) — currently whole-disk only
- [ ] Swap decision UI and implementation
- [ ] Separate /home option
- [ ] Dual-boot detection and honest presentation
- [ ] NetworkManager backend runtime test (host runs iwd — the NM
      path is implemented but never executed against a live NM)
- [ ] Real Wi-Fi connect test in a live session (never on the
      development host — it would alter host network state)
- [ ] plymouth/boot-splash coherence in the installed system
- [ ] Remove the installer itself from the installed system?
      (distribution decision — live_remove list entry, documented
      in the reference config)
- [ ] Translation infrastructure for the wizard UI
