// Copyright (C) Jörg Schröder
//! The kernel page. The honest shape of kernel selection in this
//! installer: the squashfs already carries the distribution's
//! standard kernel — it booted the live system the user just tested,
//! so keeping it needs no installation work at all. Variants the
//! distribution ships on the medium or through its own repository
//! are alternatives ON TOP. When the configuration names no variants,
//! there is nothing to choose, and the page says exactly that instead
//! of performing a one-button theater.

use gtk4 as gtk;
use gtk4::prelude::*;

use buri::config::types::DistributionConfig;

use crate::ui::state::SharedState;

pub fn build(state: &SharedState, config: &DistributionConfig) -> gtk::Widget {
    let s = crate::ui::i18n::for_lang(state.borrow().ui_language.as_deref().unwrap_or("en"));
    let page = super::page_box(s.kernel_title, s.kernel_subtitle);

    if config.kernels.is_empty() {
        // Nothing to choose is not a missing page — it is a true
        // statement. The kernel the user tested is what they get.
        let label = gtk::Label::new(Some(s.kernel_single));
        label.add_css_class("dim-label");
        label.set_wrap(true);
        label.set_max_width_chars(60);
        state.borrow_mut().kernel_variant = None;
        page.append(&label);
        return page.upcast();
    }

    let box_rows = gtk::Box::new(gtk::Orientation::Vertical, 8);
    box_rows.set_halign(gtk::Align::Center);

    let standard = gtk::CheckButton::with_label(s.kernel_standard);
    standard.set_active(true);
    {
        let state_for_toggle = state.clone();
        standard.connect_toggled(move |check| {
            if check.is_active() {
                let mut st = state_for_toggle.borrow_mut();
                st.kernel_variant = None;
                st.kernel_decided = true;
            }
        });
    }
    box_rows.append(&standard);

    // The distribution's default variant may preselect itself only
    // on a page nobody has decided on yet — on a rebuild the state
    // is the truth, and None there is the user's deliberate standard
    // kernel, never an invitation to re-apply the default.
    let (preselected, decided) = {
        let st = state.borrow();
        (st.kernel_variant.clone(), st.kernel_decided)
    };
    for variant in &config.kernels {
        let row = gtk::CheckButton::with_label(&variant.label);
        row.set_group(Some(&standard));
        if preselected.as_deref() == Some(variant.id.as_str())
            || (!decided && preselected.is_none() && variant.default)
        {
            row.set_active(true);
            let mut st = state.borrow_mut();
            st.kernel_variant = Some(variant.id.clone());
            st.kernel_decided = true;
        }
        let state_for_toggle = state.clone();
        let id = variant.id.clone();
        row.connect_toggled(move |check| {
            if check.is_active() {
                let mut st = state_for_toggle.borrow_mut();
                st.kernel_variant = Some(id.clone());
                st.kernel_decided = true;
            }
        });
        box_rows.append(&row);
    }

    page.append(&box_rows);
    page.upcast()
}

pub fn forward_allowed(_state: &SharedState) -> bool {
    // The kernel page can never block: the standard kernel is always
    // a valid decision, and it is the default.
    true
}

pub fn commit(_state: &SharedState) -> bool {
    true
}
