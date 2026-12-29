// Copyright (C) Jörg Schröder
//! The graphics driver page — auto-detect by default, manual override
//! among the distribution-configured branches. Detection implements
//! the mechanism LieraOS has proven in production: NVIDIA assigns PCI
//! device ids in ascending order per architecture generation, so one
//! numeric range per branch separates a GTX 1060 from an RTX 4090 —
//! kernel sysfs truth only, no external database. Only display-class
//! devices (PCI class 0x03…) are evaluated: the audio and USB
//! functions of the same card carry unrelated device ids and must
//! never distort the result.
//!
//! Branch order in the configuration IS the detection priority: the
//! first branch matching any device wins. That ordering carries the
//! mixed-system truth — when a legacy and a modern card coexist, the
//! legacy branch is the only one serving both, because it also covers
//! newer cards.

use gtk4 as gtk;
use gtk4::prelude::*;

use buri::config::types::{DistributionConfig, DriverBranch};

use crate::ui::state::SharedState;

/// VGA/3D/display PCI class codes — the high byte of the class
/// register: 0x03 covers all display controllers.
const DISPLAY_CLASS_PREFIX: &str = "0x03";

/// One display device as the kernel reports it — vendor and device
/// ids, lowercase hex without the 0x prefix.
#[derive(Debug, Clone)]
struct DisplayDevice {
    vendor: String,
    device: String,
}

/// Detect display hardware from sysfs — vendor AND device ids of
/// every display-class PCI device. The device id is what separates
/// generations; vendor-only detection cannot and must not pretend
/// otherwise.
fn detect_display_devices() -> Vec<DisplayDevice> {
    let mut devices = Vec::new();
    let base = std::path::Path::new("/sys/bus/pci/devices");
    let Ok(entries) = std::fs::read_dir(base) else {
        return devices;
    };
    for entry in entries.flatten() {
        let class_path = entry.path().join("class");
        let Ok(class) = std::fs::read_to_string(&class_path) else {
            continue;
        };
        if !class.trim_start().starts_with(DISPLAY_CLASS_PREFIX) {
            continue;
        }
        let read_hex = |name: &str| {
            std::fs::read_to_string(entry.path().join(name))
                .map(|v| v.trim().trim_start_matches("0x").to_lowercase())
                .ok()
        };
        if let (Some(vendor), Some(device)) = (read_hex("vendor"), read_hex("device")) {
            devices.push(DisplayDevice { vendor, device });
        }
    }
    devices
}

/// Whether one device falls into a branch's detection rules: vendor
/// match plus device id inside the configured numeric range. No range
/// configured means the vendor alone decides — correct for vendors
/// without generational driver splits (AMD, Intel in practice).
fn device_matches_branch(device: &DisplayDevice, branch: &DriverBranch) -> bool {
    if !branch.detect_pci_vendors.contains(&device.vendor) {
        return false;
    }
    let Ok(device_id) = u32::from_str_radix(&device.device, 16) else {
        return false;
    };
    if let Some(min) = &branch.detect_device_min {
        let Ok(min) = u32::from_str_radix(min, 16) else {
            return false;
        };
        if device_id < min {
            return false;
        }
    }
    if let Some(max) = &branch.detect_device_max {
        let Ok(max) = u32::from_str_radix(max, 16) else {
            return false;
        };
        if device_id > max {
            return false;
        }
    }
    true
}

/// The branch auto-detection picks — the first configured branch
/// matching ANY display device. Config order is priority: legacy
/// branches are listed first because they typically also cover newer
/// hardware, making them the only correct answer on mixed systems.
fn auto_detected_branch<'a>(config: &'a DistributionConfig) -> Option<&'a str> {
    let devices = detect_display_devices();
    for branch in &config.drivers {
        if devices.iter().any(|d| device_matches_branch(d, branch)) {
            return Some(&branch.id);
        }
    }
    None
}

pub fn build(state: &SharedState, config: &DistributionConfig) -> gtk::Widget {
    let s = crate::ui::i18n::for_lang(state.borrow().ui_language.as_deref().unwrap_or("en"));
    let page = super::page_box(s.drivers_title, s.drivers_subtitle);

    let detected = auto_detected_branch(config).map(str::to_string);
    let auto_label = match &detected {
        Some(id) => {
            let label = config
                .drivers
                .iter()
                .find(|b| &b.id == id)
                .map(|b| b.label.as_str())
                .unwrap_or(s.drivers_detected_fallback);
            crate::ui::i18n::fill(s.drivers_auto_detected, &[("label", label)])
        }
        None => s.drivers_auto_none.to_string(),
    };

    let group = gtk::CheckButton::new();
    let mut buttons: Vec<(String, gtk::CheckButton)> = Vec::new();

    let auto_row = gtk::CheckButton::with_label(&auto_label);
    auto_row.set_group(Some(&group));
    auto_row.set_active(true);
    buttons.push(("auto".to_string(), auto_row.clone()));

    let labels_box = gtk::Box::new(gtk::Orientation::Vertical, 8);
    labels_box.set_halign(gtk::Align::Center);
    labels_box.append(&auto_row);

    for branch in &config.drivers {
        let row = gtk::CheckButton::with_label(&branch.label);
        row.set_group(Some(&group));
        buttons.push((branch.id.clone(), row.clone()));
        labels_box.append(&row);
    }

    // Prefill on rebuild: a manual branch decision must survive a
    // language rebuild — restore the radio selection from the state.
    {
        let st = state.borrow();
        if !st.driver_autodetect {
            if let Some(want) = &st.driver_branch {
                if let Some((_, button)) = buttons.iter().find(|(id, _)| id == want) {
                    button.set_active(true);
                }
            }
        }
    }

    // Every toggle writes the decision into the plan immediately —
    // the summary reads state, not widgets.
    let buttons_rc = std::rc::Rc::new(buttons);
    for (id, button) in buttons_rc.iter() {
        let state_for_toggle = state.clone();
        let id = id.clone();
        let detected_for_toggle = detected.clone();
        button.connect_toggled(move |check| {
            if !check.is_active() {
                return;
            }
            let mut st = state_for_toggle.borrow_mut();
            if id == "auto" {
                st.driver_branch = detected_for_toggle.clone();
                st.driver_autodetect = true;
            } else {
                st.driver_branch = Some(id.clone());
                st.driver_autodetect = false;
            }
        });
    }

    // The default decision is a decision too — but only a first visit
    // may make it. The combination of no auto flag and no branch is
    // the one shape only an untouched state can have: every decision
    // path — manual branch, manual auto, this very seed — leaves at
    // least one of the two set. A rebuild after a language change
    // carries the user's own decision, and overwriting it with the
    // detection would silently undo exactly what the prefill above
    // restored.
    {
        let mut st = state.borrow_mut();
        if !st.driver_autodetect && st.driver_branch.is_none() {
            st.driver_branch = detected;
            st.driver_autodetect = true;
        }
    }

    page.append(&labels_box);
    page.upcast()
}

pub fn forward_allowed(state: &SharedState) -> bool {
    // Auto-detect with no detection result is valid — it means the
    // base system carries the hardware. Only an entirely undecided
    // page blocks, which the default selection already prevents.
    state.borrow().driver_autodetect || state.borrow().driver_branch.is_some()
}

pub fn commit(state: &SharedState) -> bool {
    forward_allowed(state)
}

#[cfg(test)]
mod tests {
    //! Generation detection is correctness-critical: the wrong branch
    //! installs a driver the hardware cannot boot with. These tests
    //! prove the range logic against the exact hardware reality that
    //! caught the original vendor-only misdetection.

    use buri::config::types::DriverBranch;

    use super::{device_matches_branch, DisplayDevice};

    fn branch(id: &str, min: Option<&str>, max: Option<&str>) -> DriverBranch {
        DriverBranch {
            id: id.into(),
            label: id.into(),
            detect_pci_vendors: vec!["10de".into()],
            detect_device_min: min.map(str::to_string),
            detect_device_max: max.map(str::to_string),
            packages: vec![],
            medium_debs: None,
        }
    }

    fn nvidia(device_hex: &str) -> DisplayDevice {
        DisplayDevice {
            vendor: "10de".into(),
            device: device_hex.into(),
        }
    }

    #[test]
    fn gtx_1060_is_legacy_not_current() {
        // GP106 = 1c03 — the exact card on the user's production
        // machine that the vendor-only logic would have served the
        // unusable current driver.
        let legacy = branch("nvidia-legacy", None, Some("1e01"));
        let current = branch("nvidia-current", Some("1e02"), None);
        assert!(device_matches_branch(&nvidia("1c03"), &legacy));
        assert!(!device_matches_branch(&nvidia("1c03"), &current));
    }

    #[test]
    fn turing_boundary_exact() {
        // 1e02 is the first Turing id — the threshold is inclusive.
        let legacy = branch("nvidia-legacy", None, Some("1e01"));
        let current = branch("nvidia-current", Some("1e02"), None);
        assert!(!device_matches_branch(&nvidia("1e01"), &current));
        assert!(device_matches_branch(&nvidia("1e01"), &legacy));
        assert!(device_matches_branch(&nvidia("1e02"), &current));
        assert!(!device_matches_branch(&nvidia("1e02"), &legacy));
    }

    #[test]
    fn future_unknown_device_is_current_never_legacy() {
        // The asymmetric safety rule: an id nobody recognizes is a
        // card newer than this installer — the current branch has no
        // upper bound, legacy is historically closed.
        let legacy = branch("nvidia-legacy", None, Some("1e01"));
        let current = branch("nvidia-current", Some("1e02"), None);
        assert!(device_matches_branch(&nvidia("ff01"), &current));
        assert!(!device_matches_branch(&nvidia("ff01"), &legacy));
    }

    #[test]
    fn wrong_vendor_never_matches() {
        let legacy = branch("nvidia-legacy", None, Some("1e01"));
        let intel = DisplayDevice {
            vendor: "8086".into(),
            device: "1c03".into(),
        };
        assert!(!device_matches_branch(&intel, &legacy));
    }
}
