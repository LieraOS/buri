// Copyright (C) Jörg Schröder
//! The wizard state — the growing install plan as the user walks the
//! pages. Every page reads what earlier pages decided and writes its
//! own fragment; nothing here is hidden global state, it is the plan
//! being assembled in the open, exactly as the summary page will
//! present it back for confirmation.

use std::cell::RefCell;
use std::rc::Rc;

use buri::plan::types::{KeyboardPlan, UserPlan};

/// Everything the wizard knows so far — the in-progress plan.
pub struct WizardState {
    /// Installer UI language (iso code) — chosen on the welcome page.
    pub ui_language: Option<String>,
    /// Keyboard layout decision — precedes every typing step that
    /// follows, most importantly the Wi-Fi passphrase.
    pub keyboard: Option<KeyboardPlan>,
    /// The user accounts to create — primary first.
    pub users: Vec<UserPlan>,
    /// Optional root password — the user decides whether root exists.
    pub root_password: Option<String>,
    /// The chosen target disk device path, e.g. /dev/sda.
    pub target_disk: Option<String>,
    /// Whether the install encrypts the root partition.
    pub encrypt: bool,
    /// The LUKS passphrase — entered on the partitioning page when
    /// encryption is chosen. Lives here exactly as long as the wizard
    /// needs it and nowhere else.
    pub luks_password: Option<String>,
    /// Timezone selection — the location page writes region/city.
    pub timezone: Option<String>,
    /// Whether the network page ran — connectivity itself is runtime
    /// truth, not plan data; this only records the step happened.
    pub network_configured: bool,
    /// The chosen driver branch id — none means auto-detect decided
    /// nothing proprietary is needed.
    pub driver_branch: Option<String>,
    /// Whether the driver decision came from auto-detection.
    pub driver_autodetect: bool,
    /// The chosen kernel variant id — None means the kernel baked
    /// into the image stays, which is the honest default: it booted
    /// the live system the user just tested.
    pub kernel_variant: Option<String>,
    /// Whether the kernel page ran at all — None-as-decision cannot
    /// say this: the standard kernel IS None, so an untouched page
    /// and a deliberate standard choice share one shape. The visit
    /// truth decides whether a distribution's default variant may be
    /// preselected; without it a rebuild would silently override the
    /// user's deliberate standard choice with that default.
    pub kernel_decided: bool,
    /// Selected software as (category, entry) pairs — resolved into
    /// package names at orchestration time through the configuration.
    /// None means the software page never ran — deliberately distinct
    /// from Some(empty), which is the user's own complete deselection:
    /// the two are different decisions, and only the first one may
    /// ever trigger the default seeding.
    pub software_selection: Option<std::collections::HashSet<(String, String)>>,
    /// Whether the installation pulls repository updates into the
    /// target — the user's wish, not a guarantee: without a network
    /// connection at install time the pass honestly cannot run.
    /// Defaults to true because a freshly installed system that
    /// immediately reports staleness is the exact noise this
    /// decision exists to prevent; the distribution still decides
    /// whether the checkbox exists at all.
    pub install_updates: bool,
}

impl Default for WizardState {
    fn default() -> Self {
        Self {
            ui_language: None,
            keyboard: None,
            users: Vec::new(),
            root_password: None,
            target_disk: None,
            encrypt: false,
            luks_password: None,
            timezone: None,
            network_configured: false,
            driver_branch: None,
            driver_autodetect: false,
            kernel_variant: None,
            kernel_decided: false,
            software_selection: None,
            install_updates: true,
        }
    }
}

/// The shared handle every page receives.
pub type SharedState = Rc<RefCell<WizardState>>;

/// Construct the shared state.
pub fn shared() -> SharedState {
    Rc::new(RefCell::new(WizardState::default()))
}
