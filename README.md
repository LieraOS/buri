# Buri

**A Linux installer that installs exactly the system you just tested —
no mirrors, no surprises, no reinstall-of-a-different-system.**
Written in Rust with GTK4/libadwaita. Designed for LieraOS first,
adoptable by any Debian-family distribution through a single
configuration file. GPLv3-or-later.

> The name: in Norse mythology Búri is the first god, the origin of
> everything — the installer is the first thing that runs on a machine,
> and everything on the installed system descends from it.

---

## Status: the correctness core is boot-proven

The installed system **boots** — not in theory but measured: encrypted
and unencrypted installations, in **both BIOS and UEFI modes**, to the
login prompt, with the LUKS passphrase answered in initramfs on the
serial wire. The complete software semantics — copy, subtract, add,
update — run green end-to-end against real infrastructure (live
mirrors, github.com, flathub.org), no mocks anywhere.

Current focus: partitioning depth beyond erase-disk, then the final
rehearsal on a real distribution ISO. Open tasks live in
[TODO.md](TODO.md) (German: [TODO_de.md](TODO_de.md)).

## The installation model — what makes Buri different

Buri never downloads the base system. It installs the live system
**exactly as the user tested it** — bit for bit:

1. **Copy** — the medium's squashfs is loop-mounted read-only and
   copied onto the target disk by buri's own dense copy engine
   (truthful byte progress, faithful xattr/ACL/hardlink handling).
2. **Subtract** — the removal pass takes out what does not belong:
   the live scaffolding, the medium's `filesystem.packages-remove`
   list, and every shipped software entry the user *deselected* in
   the wizard. The summary page names the victims before they die.
3. **Add** — driver branches and kernel variants ship on the medium
   itself as .deb bundles; downloads happen only for entries the
   distribution explicitly declares as download channels (verified
   GitHub-release assets, Flatpak with explicit distribution
   preconditions).
4. **Update** — optionally, and only against the distribution's own
   repositories, best-effort with honest reporting.

## Architecture

| Layer | Truth |
|---|---|
| **Wizard** | Unprivileged GTK4/libadwaita — collects *intent* only: welcome → location → keyboard → network → users → driver → kernel → software → partitioning → summary → progress. Keyboard precedes network because masked Wi-Fi passphrases typed with the wrong layout silently become wrong passphrases. |
| **Helper** | `buri-helper` — deliberately outside PATH, spawned through pkexec/polkit. A closed, serde-enforced verb set over a versioned NDJSON wire protocol; whitelisted standard system tools underneath (sfdisk, mkfs, cryptsetup, …); results verified against kernel truth, not exit codes. |
| **Configuration** | `/usr/share/buri/distribution.toml` — everything distribution-specific is *data*: branding, network backend, driver branches with PCI generation detection, kernel variants, software catalog, installation source. |

## Distribution independence — honest state

Everything distribution-specific is configuration data; the functional
code carries **zero** hardcoded LieraOS dependencies. Adopting Buri
means writing one `distribution.toml` — see `data/distribution.toml`
for the documented reference.

Two honest boundaries:

- **Debian family only**, by design: apt/dpkg/deb bundles are the
  package mechanics underneath.
- **Proven with one configuration so far** — the LieraOS reference.
  Distribution-agnostic *by construction* is the architecture;
  distribution-agnostic *proven* wants its first real adoption.

## What is proven, not claimed

- **Hybrid boot correctness** — QEMU boots the installed system in
  BIOS *and* UEFI mode to the login prompt, encrypted (LUKS2,
  passphrase answered in initramfs) and unencrypted.
- **Software end-to-end** — apt install/removal against live mirrors,
  system update pass, multiarch medium .debs (i386 included), real
  GitHub-release download, real Flatpak install pulling the GNOME
  runtime from Flathub. This test suite has caught *real production
  bugs* on the way (a flatpak-id validation stricter than reality,
  missing CA-certificates surfacing as cryptic curl errors).
- **Network carry-over** — both backends (NetworkManager keyfiles,
  iwd profiles), byte-exact, 0600 enforced — credentials never leak.
- **Driver auto-detection** — NVIDIA PCI ids ascend per generation;
  production-proven on real hardware: a GTX 1060 lands in the legacy
  branch, never in current.
- **Wizard state integrity** — language switching mid-wizard is
  loss-free (audited; four silent state-loss bugs of one family found
  and fixed), the summary page renders every decision auditable in
  wizard order, the progress display pulses honestly through
  indeterminate phases instead of freezing.
- **Host safety** — integration tests run inside a slave-propagation
  mount namespace; udisks2 inhibition is connection-bound and
  crash-safe; corpse reconciliation sweeps what failure eras leave.

## Testing — you can reproduce everything

User-level tests: `cargo test` — **74 green**.

Root integration tests (run by the user): slave-propagation mount
namespace, loop devices, a debootstrap fixture modeling the
distribution — first run takes several minutes once (network needed):

```
tests/run-root-tests.sh                                # full suite
tests/run-root-tests.sh --test boot_qemu               # the boot proof
tests/run-root-tests.sh --test software_network_loop   # software/network end-to-end
```

## Building

```
./build-deb.sh     # → target/debian/buri_<version>_amd64.deb
```

Requirements: Rust stable, GTK4/libadwaita system libraries,
util-linux ≥ 2.37, squashfs-tools (tests), cargo-deb (packaging).

## Principles

- The UI collects intent; the helper executes it; nothing else is privileged.
- No fake data, no silent fallbacks — every deviation is reported in the user's language.
- Correctness outranks features. Everything must be 100% correct — measured, not believed.

## License

GNU General Public License v3.0 or later — see [LICENSE](LICENSE).
