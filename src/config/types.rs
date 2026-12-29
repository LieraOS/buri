// Copyright (C) Jörg Schröder
//! The distribution configuration types — everything the installer
//! core must NOT hardcode. Branding, driver branches, kernel
//! variants, and the software catalog are data owned by the
//! adopting distribution, shipped as configuration files.

use serde::Deserialize;

/// Which network backend the distribution's systems run — decides
/// both how the network page scans and connects and which connection
/// profiles the carry-over copies into the installed system.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NetworkBackend {
    /// iwd + systemd-networkd — the Ragnar/Heimdall stack: Wi-Fi
    /// profiles live in /var/lib/iwd, links are networkd's business.
    Iwd,
    /// NetworkManager — profiles live in
    /// /etc/NetworkManager/system-connections.
    NetworkManager,
}

/// The complete distribution configuration.
#[derive(Debug, Clone, Deserialize)]
pub struct DistributionConfig {
    /// Branding — the distribution's own face.
    pub branding: Branding,
    /// The network backend of the distribution's systems.
    pub network_backend: NetworkBackend,
    /// How the installation itself works — where the system comes
    /// from and what the live scaffolding leaves behind.
    #[serde(default)]
    pub install: Install,
    /// Graphics driver branches offered on the driver page.
    #[serde(default)]
    pub drivers: Vec<DriverBranch>,
    /// Kernel variants offered on the kernel page.
    #[serde(default)]
    pub kernels: Vec<KernelVariant>,
    /// Software categories offered on the software page.
    #[serde(default)]
    pub software_categories: Vec<SoftwareCategory>,
}

/// The distribution's visible identity.
#[derive(Debug, Clone, Deserialize)]
pub struct Branding {
    /// Human-facing distribution name, e.g. "LieraOS".
    pub distribution_name: String,
}

/// How the installation itself is sourced. Buri installs the live
/// medium — never a distribution's online repositories: the squashed
/// filesystem the user tested is exactly what lands on the disk,
/// minus what the user deselects and what the live scaffolding no
/// longer needs.
#[derive(Debug, Clone, Deserialize)]
pub struct Install {
    /// Where the installation medium is mounted in the live system —
    /// the live-boot convention, overridable for unusual media.
    #[serde(default = "default_medium")]
    pub medium: String,
    /// The squashfs carrying the installable system, relative to the
    /// medium root.
    #[serde(default = "default_squashfs")]
    pub squashfs: String,
    /// Packages removed from every installation — the live-only
    /// scaffolding (live-boot, live-config and friends) that a
    /// booted installed system must never carry. The distribution
    /// knows its own scaffolding; this list is its statement.
    #[serde(default)]
    pub live_remove: Vec<String>,
    /// Whether the medium's own filesystem.packages-remove — written
    /// by the image build next to the squashfs — is honored on top.
    /// True is the honest default: the build knows what it added for
    /// live-only reasons.
    #[serde(default = "default_true")]
    pub honor_medium_remove_list: bool,
    /// Whether the installer offers the user the update pass — the
    /// checkbox pulling every repository update into the installed
    /// system during installation. Honest default is OFF: a
    /// distribution that has frozen its system into its own
    /// repositories gains nothing from it. Opt in while the medium
    /// is younger than the package flow it is built from.
    #[serde(default)]
    pub offer_updates: bool,
}

fn default_medium() -> String {
    "/run/live/medium".into()
}

fn default_squashfs() -> String {
    "live/filesystem.squashfs".into()
}

fn default_true() -> bool {
    true
}

impl Default for Install {
    fn default() -> Self {
        Install {
            medium: default_medium(),
            squashfs: default_squashfs(),
            live_remove: vec![],
            honor_medium_remove_list: true,
            offer_updates: false,
        }
    }
}

/// One selectable graphics driver branch.
#[derive(Debug, Clone, Deserialize)]
pub struct DriverBranch {
    /// Machine identifier, e.g. "nvidia-current".
    pub id: String,
    /// Human-facing label.
    pub label: String,
    /// PCI vendor IDs (lowercase hex, no 0x) whose presence makes
    /// auto-detection consider this branch — read from sysfs.
    #[serde(default)]
    pub detect_pci_vendors: Vec<String>,
    /// Lower device-id bound (hex string, inclusive) for generation
    /// detection inside one vendor. NVIDIA assigns device ids in
    /// ascending order per architecture generation — a numeric range
    /// separates a GTX 1060 from an RTX 4090 without any external
    /// database, which is the mechanism LieraOS has proven in
    /// production. Absent means unbounded below.
    #[serde(default)]
    pub detect_device_min: Option<String>,
    /// Upper device-id bound (hex string, inclusive). Absent means
    /// unbounded above — correct for the current branch, because an
    /// unrecognized device is always NEWER than the installer and
    /// new hardware needs the current driver.
    #[serde(default)]
    pub detect_device_max: Option<String>,
    /// apt packages installed when this branch is chosen — for
    /// distributions shipping drivers through package repositories.
    #[serde(default)]
    pub packages: Vec<String>,
    /// Glob pattern for driver .deb bundles on the installation
    /// medium, relative to the medium root — for distributions
    /// shipping own driver packages on the ISO itself, as LieraOS
    /// does (liera-drivers/nvidia/<version>/). All .debs in the
    /// first matching directory are installed into the target.
    #[serde(default)]
    pub medium_debs: Option<String>,
}

/// One selectable kernel variant beyond the one baked into the
/// squashfs. The base kernel always exists — it booted the live
/// system; variants are alternatives the distribution ships as .deb
/// bundles on the medium or through its own repository. When no
/// variant is configured, there is honestly nothing to choose and
/// the kernel page says exactly that.
#[derive(Debug, Clone, Deserialize)]
pub struct KernelVariant {
    /// Machine identifier.
    pub id: String,
    /// Human-facing label.
    pub label: String,
    /// apt packages installing this kernel — for distributions
    /// running their own package repository.
    #[serde(default)]
    pub packages: Vec<String>,
    /// Glob pattern for kernel .deb bundles on the installation
    /// medium, relative to the medium root — same mechanism as the
    /// driver branches.
    #[serde(default)]
    pub medium_debs: Option<String>,
    /// Whether this is the preselected default.
    #[serde(default)]
    pub default: bool,
}

/// How selections inside one category behave.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CategoryMode {
    /// At most one entry — radio semantics; none is a valid choice.
    Exclusive,
    /// Any combination — checkbox semantics.
    Multiple,
}

/// One software category on the software page.
#[derive(Debug, Clone, Deserialize)]
pub struct SoftwareCategory {
    /// Machine identifier.
    pub id: String,
    /// Human-facing label.
    pub label: String,
    /// Selection semantics inside the category.
    pub mode: CategoryMode,
    /// The offered entries.
    #[serde(default)]
    pub entries: Vec<SoftwareEntry>,
}

/// One software entry. The installation copies the live system as
/// tested — selection here is subtraction-first: a shipped entry the
/// user deselects is REMOVED from the copied system. Entries the
/// live system does not carry invert the direction: selecting them
/// installs from the medium or the distribution's own repository.
#[derive(Debug, Clone, Deserialize)]
pub struct SoftwareEntry {
    /// Machine identifier.
    pub id: String,
    /// Human-facing label.
    pub label: String,
    /// Whether the live system already carries this software — the
    /// common case, because the live system exists so the user can
    /// test exactly this software before installing it.
    #[serde(default = "default_true")]
    pub shipped: bool,
    /// Packages removed when a shipped entry is deselected. Name the
    /// metapackage or the leaf packages — apt removal plus the
    /// subsequent autoremove pass cleans the rest; the distribution
    /// knows its own package lists and states them here.
    #[serde(default)]
    pub remove_packages: Vec<String>,
    /// Packages installed when a non-shipped entry is selected —
    /// resolved from the distribution's own repository, never from
    /// the base distribution's public mirrors.
    #[serde(default)]
    pub packages: Vec<String>,
    /// Glob pattern for .deb bundles on the medium for a non-shipped
    /// entry — same mechanism as drivers and kernels.
    #[serde(default)]
    pub medium_debs: Option<String>,
    /// GitHub repository ("owner/name") whose latest release carries
    /// the .deb for this entry — the upstream-download channel for
    /// software that exists in no repository the system knows.
    /// Requires `github_asset_match` to pick the right asset.
    #[serde(default)]
    pub github_repo: Option<String>,
    /// Substring an asset name of the latest release must carry to be
    /// the download — e.g. "amd64.deb". Deliberately a plain substring,
    /// not a glob: the distribution states what it knows, and a release
    /// that carries no matching asset surfaces as an honest failure,
    /// never as a silently wrong download.
    #[serde(default)]
    pub github_asset_match: Option<String>,
    /// Flathub application id installed through flatpak — for software
    /// the distribution deliberately keeps away from the base
    /// distribution's package flow (the documented case: an apt
    /// package that would drag in foreign base-distribution kernels
    /// or desktop-stack ballast the distribution does not want).
    #[serde(default)]
    pub flatpak: Option<String>,
    /// Whether the entry starts selected. Shipped entries honestly
    /// default to selected — they are what the user just tested.
    #[serde(default)]
    pub default: bool,
}
