// Copyright (C) Jörg Schröder
//! The software selection page — categorized in a sidebar, because a
//! flat list is not a shape a human being reviews honestly. The
//! semantics are subtraction-first and the page says so: the system
//! being installed already carries everything the live system
//! carried — what the user deselects here is REMOVED from it.
//! Nothing on this page requires a network connection as long as the
//! entries are shipped ones, and the intro text must never claim
//! otherwise.
//!
//! Layout: category list on the left, the chosen category's entries
//! on the right — the shape system settings use, because it is the
//! shape users already know how to read.

use gtk4 as gtk;
use gtk4::prelude::*;

use buri::config::types::{CategoryMode, DistributionConfig};

use crate::ui::state::SharedState;

pub fn build(state: &SharedState, config: &DistributionConfig) -> gtk::Widget {
    let s = crate::ui::i18n::for_lang(state.borrow().ui_language.as_deref().unwrap_or("en"));
    let page = super::page_box(s.software_title, s.software_subtitle);

    // Seed the selection state with the configured defaults — the
    // summary must show the truth even if the user touches nothing.
    // Seed the configured defaults ONLY on the first visit — rebuilding
    // this page (language change) must never overwrite decisions the
    // user already made; the selection state is the truth and the
    // checkboxes below read it.
    {
        let mut st = state.borrow_mut();
        if st.software_selection.is_none() {
            let mut seeded = std::collections::HashSet::new();
            for category in &config.software_categories {
                for entry in &category.entries {
                    if entry.default {
                        seeded.insert((category.id.clone(), entry.id.clone()));
                    }
                }
            }
            // Some is written even when nothing defaults in — the
            // visit itself is the fact, and a user who deselects
            // everything afterwards must never be re-seeded.
            st.software_selection = Some(seeded);
        }
    }

    // Connectivity is judged once per page build — shared by the
    // update checkbox and every additional software entry below. A
    // rebuild (language change) re-judges, which is the honest
    // granularity a wizard page can offer.
    let online = matches!(
        crate::ui::net::connectivity(),
        crate::ui::net::Connectivity::Online
    );

    // The update-pass offer — above everything category-shaped,
    // because it concerns the whole system, not one selection. It
    // exists only when the distribution offers it, and it is honest
    // about the network: without connectivity the wish cannot be
    // fulfilled, so the checkbox is disabled and says why instead of
    // collecting a promise the installer cannot keep.
    if config.install.offer_updates {
        let updates_box = gtk::Box::new(gtk::Orientation::Vertical, 4);
        updates_box.set_margin_bottom(14);
        let check = gtk::CheckButton::with_label(s.software_updates_label);
        check.set_active(state.borrow().install_updates);
        check.set_sensitive(online);
        let state_clone = state.clone();
        check.connect_toggled(move |c| {
            state_clone.borrow_mut().install_updates = c.is_active();
        });
        updates_box.append(&check);
        let hint = gtk::Label::new(Some(if online {
            s.software_updates_hint
        } else {
            s.software_updates_offline
        }));
        hint.add_css_class("dim-label");
        hint.set_wrap(true);
        hint.set_xalign(0.0);
        hint.set_margin_start(26);
        updates_box.append(&hint);
        page.append(&updates_box);
    }

    if config.software_categories.is_empty() {
        let label = gtk::Label::new(Some(s.software_fixed));
        label.add_css_class("dim-label");
        label.set_wrap(true);
        page.append(&label);
        return page.upcast();
    }

    // The split: stack sidebar left, per-category entry pages right.
    let paned = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    paned.set_vexpand(true);

    let stack = gtk::Stack::new();
    stack.set_hexpand(true);
    stack.set_vexpand(true);

    for category in &config.software_categories {
        let scroll = gtk::ScrolledWindow::new();
        scroll.set_vexpand(true);
        let entries_box = gtk::Box::new(gtk::Orientation::Vertical, 8);
        entries_box.set_margin_top(12);
        entries_box.set_margin_start(8);
        entries_box.set_margin_end(8);
        entries_box.set_halign(gtk::Align::Start);
        match category.mode {
            CategoryMode::Exclusive => {
                build_exclusive(&entries_box, state, config, &category.id, s);
            }
            CategoryMode::Multiple => {
                build_multiple(&entries_box, state, config, &category.id, s, online);
            }
        }
        scroll.set_child(Some(&entries_box));
        stack.add_titled(&scroll, Some(&category.id), &category.label);
    }

    let sidebar = gtk::StackSidebar::new();
    sidebar.set_stack(&stack);
    paned.append(&sidebar);

    let separator = gtk::Separator::new(gtk::Orientation::Vertical);
    paned.append(&separator);
    paned.append(&stack);

    page.append(&paned);
    page.upcast()
}

/// Radio semantics — one group, none-selectable by toggling the
/// active one off is not a GTK radio behavior, so an explicit
/// "None" entry carries the empty choice honestly.
fn build_exclusive(
    container: &gtk::Box,
    state: &SharedState,
    config: &DistributionConfig,
    category_id: &str,
    s: &'static crate::ui::i18n::Strings,
) {
    let category = config
        .software_categories
        .iter()
        .find(|c| c.id == category_id)
        .expect("category exists");
    let group = gtk::CheckButton::new();
    let category_owned = category_id.to_string();
    let none_row = gtk::CheckButton::with_label(s.software_none);
    none_row.set_group(Some(&group));
    let none_selected = !category.entries.iter().any(|e| {
        state
            .borrow()
            .software_selection
            .as_ref()
            .is_some_and(|sel| sel.contains(&(category_id.to_string(), e.id.clone())))
    });
    none_row.set_active(none_selected);
    {
        let state_for_toggle = state.clone();
        let cat = category_owned.clone();
        none_row.connect_toggled(move |check| {
            if check.is_active() {
                state_for_toggle
                    .borrow_mut()
                    .software_selection
                    .get_or_insert_with(Default::default)
                    .retain(|(c, _)| c != &cat);
            }
        });
    }
    container.append(&none_row);
    for entry in &category.entries {
        let row = gtk::CheckButton::with_label(&entry.label);
        row.set_group(Some(&group));
        row.set_active(
            state
                .borrow()
                .software_selection
                .as_ref()
                .is_some_and(|sel| sel.contains(&(category_id.to_string(), entry.id.clone()))),
        );
        let state_for_toggle = state.clone();
        let cat = category_owned.clone();
        let entry_id = entry.id.clone();
        row.connect_toggled(move |check| {
            if !check.is_active() {
                return;
            }
            let mut st = state_for_toggle.borrow_mut();
            let sel = st.software_selection.get_or_insert_with(Default::default);
            sel.retain(|(c, _)| c != &cat);
            sel.insert((cat.clone(), entry_id.clone()));
        });
        container.append(&row);
    }
}

/// Checkbox semantics — every entry independently. Entries split
/// into the two honesty groups: shipped (deselect to remove) and
/// additional (selected to install — always network-dependent,
/// whatever the channel). The split is visible when both shapes
/// exist, because the two directions must never blur into each
/// other; additional entries disable themselves offline, exactly
/// like the update checkbox, rather than collecting promises the
/// installer cannot keep.
fn build_multiple(
    container: &gtk::Box,
    state: &SharedState,
    config: &DistributionConfig,
    category_id: &str,
    s: &'static crate::ui::i18n::Strings,
    online: bool,
) {
    let category = config
        .software_categories
        .iter()
        .find(|c| c.id == category_id)
        .expect("category exists");

    let shipped: Vec<_> = category.entries.iter().filter(|e| e.shipped).collect();
    let additional: Vec<_> = category.entries.iter().filter(|e| !e.shipped).collect();
    let mixed = !shipped.is_empty() && !additional.is_empty();

    if mixed {
        let heading = gtk::Label::new(Some(s.software_group_shipped));
        heading.add_css_class("dim-label");
        heading.set_xalign(0.0);
        heading.set_margin_top(4);
        container.append(&heading);
    }
    for entry in &shipped {
        build_entry_row(container, state, category_id, entry, true);
    }

    if !additional.is_empty() {
        let heading_text = if online {
            s.software_group_additional
        } else {
            s.software_group_additional_offline
        };
        let heading = gtk::Label::new(Some(heading_text));
        heading.add_css_class("dim-label");
        heading.set_xalign(0.0);
        heading.set_margin_top(12);
        container.append(&heading);
        for entry in &additional {
            build_entry_row(container, state, category_id, entry, online);
        }
    }
}

/// One entry row — the row state comes from the selection truth,
/// never from the config default (a rebuild must never undo a
/// decision). `enabled` is the network honesty: additional entries
/// pass the connectivity, shipped entries always pass true because
/// removal needs no network.
fn build_entry_row(
    container: &gtk::Box,
    state: &SharedState,
    category_id: &str,
    entry: &buri::config::types::SoftwareEntry,
    enabled: bool,
) {
    let row = gtk::CheckButton::with_label(&entry.label);
    row.set_active(
        state
            .borrow()
            .software_selection
            .as_ref()
            .is_some_and(|sel| sel.contains(&(category_id.to_string(), entry.id.clone()))),
    );
    row.set_sensitive(enabled);
    let state_for_toggle = state.clone();
    let cat = category_id.to_string();
    let entry_id = entry.id.clone();
    row.connect_toggled(move |check| {
        let mut st = state_for_toggle.borrow_mut();
        let sel = st.software_selection.get_or_insert_with(Default::default);
        if check.is_active() {
            sel.insert((cat.clone(), entry_id.clone()));
        } else {
            sel.remove(&(cat.clone(), entry_id.clone()));
        }
    });
    container.append(&row);
}

pub fn forward_allowed(_state: &SharedState) -> bool {
    // Every selection state is valid — deselecting everything is a
    // legitimate decision the subtraction semantics fully supports.
    true
}

pub fn commit(_state: &SharedState) -> bool {
    true
}
