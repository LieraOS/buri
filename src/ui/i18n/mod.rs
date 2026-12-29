// Copyright (C) Jörg Schröder
//! Installer translations — the four major world languages the vision
//! dictates (English, German, Spanish, French), covering the installer
//! UI only, independent of the target system's locale.
//!
//! Why compile-time tables instead of gettext: the language set is a
//! closed world of exactly four, and the string set is small and
//! installer-specific. Type-safe struct constants turn a missing
//! translation into a COMPILE ERROR instead of gettext's silent
//! English fallback — an installer that claims German but silently
//! drops into English mid-flow is exactly the coherence lie this
//! design exists to prevent. There is no runtime dependency, no
//! .po toolchain, and review shows all four languages side by side.
//!
//! Templates use named placeholders in braces — `{distro}`, `{name}` —
//! substituted with `fill()` at the call site, because word order
//! differs across languages and positional format! args cannot
//! express that.

mod de;
mod en;
mod es;
mod fr;

/// Every user-visible string of the installer UI. One field per
/// string; templates carry `{named}` placeholders.
#[derive(Debug, Clone, Copy)]
pub struct Strings {
    // ---- window chrome ----
    /// Window title template, `{distro}` = distribution name.
    pub window_title: &'static str,
    pub nav_back: &'static str,
    pub nav_next: &'static str,
    pub nav_install: &'static str,
    pub nav_restart: &'static str,
    /// Fatal-error dialog template, `{text}` = the failure detail.
    pub failure_template: &'static str,

    // ---- welcome ----
    /// `{distro}` = distribution name.
    pub welcome_title: &'static str,
    pub welcome_subtitle: &'static str,

    // ---- location ----
    pub location_title: &'static str,
    pub location_subtitle: &'static str,
    pub location_no_database: &'static str,
    pub location_region: &'static str,
    pub location_city: &'static str,

    // ---- keyboard ----
    pub keyboard_title: &'static str,
    pub keyboard_subtitle: &'static str,
    pub keyboard_no_registry: &'static str,
    pub keyboard_layout: &'static str,
    pub keyboard_variant: &'static str,
    pub keyboard_variant_default: &'static str,

    // ---- network ----
    pub network_title: &'static str,
    pub network_subtitle: &'static str,
    pub network_checking: &'static str,
    pub network_online: &'static str,
    pub network_carryover: &'static str,
    pub network_offline: &'static str,
    pub network_scanning: &'static str,
    /// `{backend}` = the missing network backend's name.
    pub network_backend_missing: &'static str,
    pub network_connect: &'static str,
    pub network_connecting: &'static str,
    pub network_connect_failed: &'static str,
    pub network_password_required: &'static str,
    pub network_wifi_password: &'static str,
    pub network_offline_continue: &'static str,
    pub network_no_networks: &'static str,
    /// `{message}` = the backend's scan error detail.
    pub network_scan_failed: &'static str,

    // ---- users ----
    pub users_title: &'static str,
    pub users_subtitle: &'static str,
    pub users_primary_frame: &'static str,
    pub users_login_name: &'static str,
    pub users_full_name: &'static str,
    pub users_password: &'static str,
    pub users_repeat: &'static str,
    pub users_sudo: &'static str,
    pub users_add: &'static str,
    pub users_additional_frame: &'static str,
    pub users_remove: &'static str,
    pub users_root_frame: &'static str,
    pub users_root_check: &'static str,
    pub users_root_password: &'static str,
    pub users_err_colon: &'static str,
    pub users_err_password_short: &'static str,
    pub users_err_passwords_mismatch: &'static str,
    pub users_err_additional_incomplete: &'static str,
    /// `{name}` = the duplicated login name.
    pub users_err_name_twice: &'static str,
    /// `{name}` = the login whose password is missing/short.
    pub users_err_additional_password: &'static str,
    /// `{name}` = the login whose passwords differ.
    pub users_err_additional_mismatch: &'static str,
    pub users_err_root_short: &'static str,
    pub users_err_root_mismatch: &'static str,

    // ---- drivers ----
    pub drivers_title: &'static str,
    pub drivers_subtitle: &'static str,
    /// `{label}` = the detected branch's configured label.
    pub drivers_auto_detected: &'static str,
    pub drivers_auto_none: &'static str,
    pub drivers_detected_fallback: &'static str,

    // ---- kernel ----
    pub kernel_title: &'static str,
    pub kernel_subtitle: &'static str,
    pub kernel_single: &'static str,
    pub kernel_standard: &'static str,

    // ---- software ----
    pub software_title: &'static str,
    pub software_subtitle: &'static str,
    pub software_fixed: &'static str,
    pub software_none: &'static str,
    /// Checkbox label of the update-pass offer.
    pub software_updates_label: &'static str,
    /// Explanation beneath the update checkbox — what the pass does
    /// and why it exists.
    pub software_updates_hint: &'static str,
    /// Shown instead of the hint when no network connection exists —
    /// the checkbox is disabled then, because an update pass without
    /// a network is a promise the installer cannot keep.
    pub software_updates_offline: &'static str,
    /// Group heading for entries the live system already carries —
    /// shown only when a category mixes both shapes.
    pub software_group_shipped: &'static str,
    /// Group heading for entries installable beyond the image —
    /// they all require the network, and the heading says so.
    pub software_group_additional: &'static str,
    /// Offline note replacing the additional group heading when
    /// there is no connection — the entries are disabled then.
    pub software_group_additional_offline: &'static str,

    // ---- partitioning ----
    pub partitioning_title: &'static str,
    pub partitioning_subtitle: &'static str,
    pub partitioning_no_disk: &'static str,
    pub partitioning_encrypt: &'static str,
    pub partitioning_passphrase: &'static str,
    pub partitioning_repeat_passphrase: &'static str,
    pub partitioning_err_short: &'static str,
    pub partitioning_err_mismatch: &'static str,
    /// `{min}` = minimum length — strength labels below.
    pub partitioning_strength_invalid: &'static str,
    pub partitioning_strength_weak: &'static str,
    /// `{strength}` = fair/strong reading word.
    pub partitioning_strength_label: &'static str,
    pub strength_weak: &'static str,
    pub strength_fair: &'static str,
    pub strength_strong: &'static str,

    // ---- summary ----
    pub summary_title: &'static str,
    pub summary_subtitle: &'static str,
    /// All templates below render one line of the audit text.
    /// `{lang}` = chosen language code.
    pub summary_language: &'static str,
    /// `{layout}` `{variant}` = xkb names.
    pub summary_keyboard: &'static str,
    /// `{name}` `{full}` `{sudo}` = the account facts.
    pub summary_user: &'static str,
    /// `{value}` = yes/no word.
    pub summary_root: &'static str,
    /// `{disk}` `{encryption}` = target facts.
    pub summary_erased: &'static str,
    pub summary_encryption_luks: &'static str,
    pub summary_no_disk: &'static str,
    pub summary_erase_warning: &'static str,
    pub summary_yes: &'static str,
    pub summary_no: &'static str,
    /// `{tz}` = the chosen timezone, region/city shape.
    pub summary_timezone: &'static str,
    /// Network lines — the carryover truth in two shapes: connections
    /// exist and move, or nothing was configured.
    pub summary_network_carried: &'static str,
    pub summary_network_none: &'static str,
    /// Driver lines in three shapes — `{label}` resolves through the
    /// distribution config. None means the open drivers stay.
    pub summary_drivers_chosen: &'static str,
    pub summary_drivers_auto: &'static str,
    pub summary_drivers_none: &'static str,
    /// Kernel lines — `{label}` resolves through the config; the
    /// default is the live kernel the user tested.
    pub summary_kernel_chosen: &'static str,
    pub summary_kernel_live: &'static str,
    /// Software lines — `{entries}` is the comma-joined label list of
    /// deselected shipped entries (the subtraction truth) or selected
    /// additional ones. Untouched when neither exists.
    pub summary_sw_removed: &'static str,
    pub summary_sw_added: &'static str,
    pub summary_sw_untouched: &'static str,
    /// Update-pass lines — rendered only when the distribution offers
    /// the choice at all.
    pub summary_updates_yes: &'static str,
    pub summary_updates_no: &'static str,

    // ---- progress ----
    pub progress_title: &'static str,
    pub progress_subtitle: &'static str,
    pub progress_preparing: &'static str,

    // ---- done ----
    pub done_title: &'static str,
    pub done_subtitle: &'static str,
    pub done_restart_hint: &'static str,

    // ---- orchestration step names (progress page) ----
    // One key per real step of the installation sequence, in order.
    pub step_partition: &'static str,
    pub step_encryption: &'static str,
    pub step_filesystems: &'static str,
    pub step_mount_target: &'static str,
    pub step_mount_source: &'static str,
    pub step_copy: &'static str,
    pub step_storage: &'static str,
    pub step_configure: &'static str,
    pub step_users: &'static str,
    pub step_network: &'static str,
    pub step_remove: &'static str,
    pub step_updates: &'static str,
    pub step_software_additional: &'static str,
    pub step_drivers: &'static str,
    pub step_kernel: &'static str,
    pub step_software_medium: &'static str,
    /// `{name}` is not substituted — the log carries the detail.
    pub step_software_download: &'static str,
    pub step_software_flatpak: &'static str,
    pub step_initramfs: &'static str,
    pub step_bootloader: &'static str,
    pub step_finish: &'static str,
}

/// Substitute `{key}` placeholders in a template, in order.
/// Missing keys are left untouched — visible in output, never silent.
pub fn fill(template: &str, substitutions: &[(&str, &str)]) -> String {
    let mut out = template.to_string();
    for (key, value) in substitutions {
        out = out.replace(&format!("{{{key}}}"), value);
    }
    out
}

/// The string table for an ISO language code — falls back to English
/// for anything outside the four supported languages, which is the
/// honest behavior for a world-language installer: English is the
/// lingua franca fallback, and the fallback is total, never partial.
pub fn for_lang(code: &str) -> &'static Strings {
    match code {
        "de" => &de::DE,
        "es" => &es::ES,
        "fr" => &fr::FR,
        _ => &en::EN,
    }
}
