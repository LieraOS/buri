// Copyright (C) Jörg Schröder
//! The partitioning page — disk selection and installation mode.
//! This first increment implements the dictated standard mode that
//! covers most real installs: use an entire disk, with the mandatory
//! LUKS offer. The mouse-draggable layout editor extends this same
//! page shell as its own increment — the vision's partitioning
//! section is explicit that both exist.

use gtk4 as gtk;
use gtk4::prelude::*;

use crate::ui::pages::passphrase_strength;
use crate::ui::state::SharedState;

pub fn build(state: &SharedState) -> gtk::Widget {
    let s = crate::ui::i18n::for_lang(state.borrow().ui_language.as_deref().unwrap_or("en"));
    let page = super::page_box(s.partitioning_title, s.partitioning_subtitle);

    let inventory = probe_disks();
    if inventory.is_empty() {
        let warning = gtk::Label::new(Some(s.partitioning_no_disk));
        warning.add_css_class("error");
        page.append(&warning);
        return page.upcast();
    }

    let inventory_rc = std::rc::Rc::new(inventory);
    let model = gtk::StringList::new(&[]);
    for (_, human) in inventory_rc.iter() {
        model.append(human);
    }
    let dropdown = gtk::DropDown::new(Some(model), gtk::Expression::NONE);
    dropdown.set_size_request(420, -1);
    dropdown.set_halign(gtk::Align::Center);

    let encrypt_check = gtk::CheckButton::with_label(s.partitioning_encrypt);
    encrypt_check.set_active(true);
    encrypt_check.set_halign(gtk::Align::Center);

    let inventory_for_signal = inventory_rc.clone();
    let state_for_signal = state.clone();
    dropdown.connect_selected_notify(move |dd| {
        if let Some((device, _)) = inventory_for_signal.get(dd.selected() as usize) {
            state_for_signal.borrow_mut().target_disk = Some(device.clone());
        }
    });
    // Initial selection is a decision too — but a rebuild must honor
    // the existing decision: preselect the state's disk if it is still
    // present in the inventory.
    {
        let existing = state.borrow().target_disk.clone();
        let preselect = existing
            .as_ref()
            .and_then(|want| inventory_rc.iter().position(|(dev, _)| dev == want))
            .unwrap_or(0);
        dropdown.set_selected(preselect as u32);
        if let Some((device, _)) = inventory_rc.get(preselect) {
            state.borrow_mut().target_disk = Some(device.clone());
        }
    }

    let pass_box = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    pass_box.set_halign(gtk::Align::Center);
    let pass_entry = gtk::PasswordEntry::new();
    pass_entry.set_property("placeholder-text", s.partitioning_passphrase);
    let pass_confirm = gtk::PasswordEntry::new();
    pass_confirm.set_property("placeholder-text", s.partitioning_repeat_passphrase);
    pass_box.append(&pass_entry);
    pass_box.append(&pass_confirm);

    let pass_feedback = gtk::Label::new(None);
    pass_feedback.add_css_class("error");

    // Live strength indication: a LevelBar plus its verbal reading,
    // visible only while encryption is on and something is typed.
    let strength_box = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    strength_box.set_halign(gtk::Align::Center);
    let strength_bar = gtk::LevelBar::for_interval(0.0, 1.0);
    strength_bar.set_mode(gtk::LevelBarMode::Discrete);
    strength_bar.set_size_request(160, -1);
    let strength_label = gtk::Label::new(None);
    strength_box.append(&strength_bar);
    strength_box.append(&strength_label);
    strength_box.set_visible(false);

    let state_for_signal = state.clone();
    let feedback_for_signal = pass_feedback.clone();
    let entry_for_validate = pass_entry.clone();
    let confirm_for_validate = pass_confirm.clone();
    let strength_box_v = strength_box.clone();
    let strength_bar_v = strength_bar.clone();
    let strength_label_v = strength_label.clone();
    let validate_pass = move || {
        let pass = entry_for_validate.text();
        let confirm = confirm_for_validate.text();
        let mut st = state_for_signal.borrow_mut();
        if !st.encrypt {
            st.luks_password = None;
            feedback_for_signal.set_text("");
            strength_box_v.set_visible(false);
        } else {
            // Strength feedback appears as soon as anything is typed —
            // honest guidance, independent of the validity gate.
            let shown = !pass.is_empty();
            strength_box_v.set_visible(shown);
            if shown {
                let strength = passphrase_strength::estimate(&pass);
                strength_bar_v.set_value(passphrase_strength::level(strength));
                let reading = match strength {
                    passphrase_strength::Strength::Invalid => crate::ui::i18n::fill(
                        s.partitioning_strength_invalid,
                        &[("min", &passphrase_strength::MIN_LENGTH.to_string())],
                    ),
                    passphrase_strength::Strength::Weak => s.partitioning_strength_weak.to_string(),
                    other => crate::ui::i18n::fill(
                        s.partitioning_strength_label,
                        &[(
                            "strength",
                            match other {
                                passphrase_strength::Strength::Fair => s.strength_fair,
                                passphrase_strength::Strength::Strong => s.strength_strong,
                                _ => s.strength_weak,
                            },
                        )],
                    ),
                };
                strength_label_v.set_text(&reading);
            }
            if pass.chars().count() >= passphrase_strength::MIN_LENGTH && pass == confirm {
                st.luks_password = Some(pass.to_string());
                feedback_for_signal.set_text("");
            } else {
                st.luks_password = None;
                if !pass.is_empty() && pass.chars().count() < passphrase_strength::MIN_LENGTH {
                    feedback_for_signal.set_text(s.partitioning_err_short);
                } else if pass != confirm {
                    feedback_for_signal.set_text(s.partitioning_err_mismatch);
                }
            }
        }
    };
    let v = validate_pass.clone();
    pass_entry.connect_changed(move |_| v());
    let v = validate_pass.clone();
    pass_confirm.connect_changed(move |_| v());

    let pass_box_for_toggle = pass_box.clone();
    let strength_box_for_toggle = strength_box.clone();
    let v = validate_pass.clone();
    let state_for_encrypt = state.clone();
    encrypt_check.connect_toggled(move |check| {
        state_for_encrypt.borrow_mut().encrypt = check.is_active();
        pass_box_for_toggle.set_visible(check.is_active());
        if !check.is_active() {
            strength_box_for_toggle.set_visible(false);
        }
        v();
    });
    // Encryption prefill: the checkbox defaults on, but a rebuild
    // restores the stored choice — and with it the typed passphrase.
    {
        let st = state.borrow();
        encrypt_check.set_active(st.encrypt);
        pass_box.set_visible(st.encrypt);
        if let Some(existing_pass) = &st.luks_password {
            pass_entry.set_text(existing_pass);
            pass_confirm.set_text(existing_pass);
        }
    }

    page.append(&dropdown);
    page.append(&encrypt_check);
    page.append(&pass_box);
    page.append(&strength_box);
    page.append(&pass_feedback);
    page.upcast()
}

/// Probe the machine's disks through the helper — the real inventory,
/// never hardcoded. The verb's contract is the `devices` tree with
/// lsblk's own field names; install targets are whole disks only —
/// never partitions, never loops, never read-only media. Failure
/// yields empty and the page shows its honest no-disk state.
fn probe_disks() -> Vec<(String, String)> {
    let client = buri::client::client::HelperClient::spawn();
    let mut client = match client {
        Ok(c) => c,
        Err(_) => return Vec::new(),
    };
    let answer = client.call(&buri::protocol::verb::Verb::Probe);
    let answer = match answer {
        Ok(a) => a,
        Err(_) => return Vec::new(),
    };
    let mut disks = Vec::new();
    if let Some(array) = answer.result.get("devices").and_then(|d| d.as_array()) {
        for disk in array {
            // Only whole disks are install targets — loops are the
            // test harness, partitions are pieces, read-only media
            // cannot receive anything.
            let is_disk = disk.get("type").and_then(|v| v.as_str()) == Some("disk");
            let read_only = disk.get("ro").and_then(|v| v.as_bool()).unwrap_or(false);
            if !is_disk || read_only {
                continue;
            }
            // The structural protection, valid in production exactly as
            // in development: a disk with ANY mounted partition anywhere
            // in its tree is never offered. In a real live session the
            // target disk is never mounted, so nothing is lost — but the
            // live medium itself, the running system's root disk, and
            // every data disk the user mounted can never be selected by
            // accident, inattention, or a bug in this very UI. An
            // installer that offers mounted disks for erasure has failed
            // before the first click.
            if subtree_has_mounts(disk) {
                continue;
            }
            let device = disk.get("path").and_then(|v| v.as_str()).unwrap_or("");
            let model = disk.get("model").and_then(|v| v.as_str()).unwrap_or("");
            let size = disk.get("size").and_then(|v| v.as_u64()).unwrap_or(0);
            if !device.is_empty() && size > 0 {
                let gib = size as f64 / (1024.0 * 1024.0 * 1024.0);
                let human = format!("{device} — {model} ({gib:.0} GiB)");
                disks.push((device.to_string(), human));
            }
        }
    }
    disks
}

/// Whether any node in the device subtree carries a mountpoint —
/// lsblk reports mountpoints as an array per device; a single
/// non-empty entry anywhere disqualifies the whole disk.
fn subtree_has_mounts(node: &serde_json::Value) -> bool {
    if let Some(mountpoints) = node.get("mountpoints").and_then(|m| m.as_array()) {
        let mounted = mountpoints
            .iter()
            .any(|mp| mp.as_str().map(|s| !s.is_empty()).unwrap_or(false));
        if mounted {
            return true;
        }
    }
    if let Some(children) = node.get("children").and_then(|c| c.as_array()) {
        return children.iter().any(subtree_has_mounts);
    }
    false
}

pub fn forward_allowed(state: &SharedState) -> bool {
    let st = state.borrow();
    // Encryption chosen means the passphrase must be validly entered —
    // an encrypted install without its passphrase is a brick.
    st.target_disk.is_some() && (!st.encrypt || st.luks_password.is_some())
}

pub fn commit(state: &SharedState) -> bool {
    forward_allowed(state)
}

#[cfg(test)]
mod tests {
    //! The mount protection is the installer's structural guarantee
    //! against offering the running system's own disks for erasure —
    //! it is proven here, shape by shape, against lsblk's real JSON.

    fn node(mountpoints: serde_json::Value, children: Vec<serde_json::Value>) -> serde_json::Value {
        serde_json::json!({
            "mountpoints": mountpoints,
            "children": children,
        })
    }

    #[test]
    fn unmounted_disk_is_offered() {
        let disk = node(
            serde_json::json!([null]),
            vec![node(serde_json::json!([null]), vec![])],
        );
        assert!(!super::subtree_has_mounts(&disk));
    }

    #[test]
    fn mounted_partition_disqualifies_whole_disk() {
        // The root-disk shape: the disk itself unmounted, one child
        // mounted at / — exactly /dev/sda on a running system.
        let disk = node(
            serde_json::json!([null]),
            vec![
                node(serde_json::json!(["/boot/efi"]), vec![]),
                node(serde_json::json!(["/"]), vec![]),
            ],
        );
        assert!(super::subtree_has_mounts(&disk));
    }

    #[test]
    fn deep_nested_mount_disqualifies() {
        // LVM/crypt shape: the mount sits two levels down.
        let disk = node(
            serde_json::json!([null]),
            vec![node(
                serde_json::json!([null]),
                vec![node(serde_json::json!(["/home"]), vec![])],
            )],
        );
        assert!(super::subtree_has_mounts(&disk));
    }

    #[test]
    fn empty_mountpoints_array_is_unmounted() {
        let disk = node(serde_json::json!([]), vec![]);
        assert!(!super::subtree_has_mounts(&disk));
    }
}
