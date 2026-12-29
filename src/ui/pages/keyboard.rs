// Copyright (C) Jörg Schröder
//! The keyboard page — layout and variant selection from the real
//! xkb registry. Position in flow is dictated: BEFORE the network
//! step, because a masked passphrase typed with the wrong layout is
//! silently a wrong passphrase.

use gtk4 as gtk;
use gtk4::prelude::*;

use crate::ui::pages::xkb;
use crate::ui::state::SharedState;

pub fn build(state: &SharedState) -> gtk::Widget {
    let s = crate::ui::i18n::for_lang(state.borrow().ui_language.as_deref().unwrap_or("en"));
    let page = super::page_box(s.keyboard_title, s.keyboard_subtitle);

    let layouts = xkb::load_layouts();
    if layouts.is_empty() {
        let warning = gtk::Label::new(Some(s.keyboard_no_registry));
        warning.add_css_class("error");
        page.append(&warning);
        return page.upcast();
    }

    // The rebuild snapshot — captured BEFORE any widget cascade can
    // fire. The fill and selection machinery below writes through to
    // the state several times during construction (initial commit,
    // refill resetting the selection, handlers answering programmatic
    // changes), so the state's living variant is dead by the time the
    // restoration runs. Restoration truth must come from what the
    // page found, not from what construction left behind.
    let incoming_variant = state
        .borrow()
        .keyboard
        .as_ref()
        .map(|k| k.variant.clone())
        .unwrap_or_default();

    let descriptions: Vec<&str> = layouts.iter().map(|l| l.description.as_str()).collect();
    let model = gtk::StringList::new(&[]);
    for d in &descriptions {
        model.append(d);
    }
    let dropdown = gtk::DropDown::new(Some(model), gtk::Expression::NONE);
    dropdown.set_size_request(320, -1);
    dropdown.set_halign(gtk::Align::Center);
    dropdown.set_enable_search(true);

    // Prefill: the live session's current layout if detectable, the
    // user's earlier choice when navigating back.
    let prefill = state
        .borrow()
        .keyboard
        .as_ref()
        .map(|k| k.layout.clone())
        .or_else(detect_current_layout);
    if let Some(want) = prefill {
        if let Some(pos) = layouts.iter().position(|l| l.name == want) {
            dropdown.set_selected(pos as u32);
        }
    }

    let layouts_rc = std::rc::Rc::new(layouts);
    let layouts_for_signal = layouts_rc.clone();
    let state_for_signal = state.clone();
    dropdown.connect_selected_notify(move |dd| {
        if let Some(layout) = layouts_for_signal.get(dd.selected() as usize) {
            let variant = state_for_signal
                .borrow()
                .keyboard
                .as_ref()
                .map(|k| k.variant.clone())
                .unwrap_or_default();
            state_for_signal.borrow_mut().keyboard = Some(buri::plan::types::KeyboardPlan {
                layout: layout.name.clone(),
                variant,
            });
        }
    });
    // Commit the initial selection as well — prefill is a decision.
    // But a rebuild carries one already: when the prefilled layout IS
    // the state's own, the variant belongs to that decision and must
    // survive the commit — the restoration below can only restore
    // what the commit has not destroyed. Only a genuinely fresh
    // decision starts with the empty variant.
    if let Some(layout) = layouts_rc.get(dropdown.selected() as usize) {
        let mut st = state.borrow_mut();
        let kept_variant = st
            .keyboard
            .as_ref()
            .filter(|k| k.layout == layout.name)
            .map(|k| k.variant.clone())
            .unwrap_or_default();
        st.keyboard = Some(buri::plan::types::KeyboardPlan {
            layout: layout.name.clone(),
            variant: kept_variant,
        });
    }

    // The variant dropdown — refilled whenever the layout changes.
    // "Default" is the empty variant xkb assumes anyway; the rest
    // are the registry's own entries for the chosen layout.
    let variant_model = gtk::StringList::new(&[]);
    let variant_dropdown = gtk::DropDown::new(Some(variant_model.clone()), gtk::Expression::NONE);
    variant_dropdown.set_size_request(320, -1);
    variant_dropdown.set_halign(gtk::Align::Center);

    let refill_variants = {
        let layouts = layouts_rc.clone();
        let dropdown = dropdown.clone();
        let variant_model = variant_model.clone();
        let variant_dropdown = variant_dropdown.clone();
        move || {
            while variant_model.n_items() > 0 {
                variant_model.remove(0);
            }
            variant_model.append(s.keyboard_variant_default);
            if let Some(layout) = layouts.get(dropdown.selected() as usize) {
                for (_, description) in &layout.variants {
                    variant_model.append(description);
                }
            }
            // A layout change invalidates the old variant — resetting
            // the selection fires the variant handler, which writes
            // the empty variant into the plan. Coherence by cascade.
            variant_dropdown.set_selected(0);
        }
    };
    refill_variants();

    // Restore the variant decision the state already carries — the
    // one thing the initial fill must NOT do is treat a rebuild as a
    // fresh visit: a language change drops and rebuilds this page,
    // and the cascade above (commit writes the empty variant, the
    // refill selects "Default") would silently erase a variant the
    // user chose. The layout dropdown already prefilled correctly,
    // so the registry position maps directly: index 0 is the empty
    // default, the registry order lives beyond it. The selection
    // fires the variant handler, which writes the restored truth
    // back into the plan — coherence through the same path the user
    // would have taken.
    if !incoming_variant.is_empty() {
        if let Some(layout) = layouts_rc.get(dropdown.selected() as usize) {
            if let Some(pos) = layout
                .variants
                .iter()
                .position(|(name, _)| name == &incoming_variant)
            {
                variant_dropdown.set_selected((pos + 1) as u32);
            }
        }
    }

    let refill_for_layout = refill_variants.clone();
    dropdown.connect_selected_notify(move |_| refill_for_layout());

    // Variant selection writes into the plan — index 0 is the empty
    // variant, everything beyond maps onto the registry order.
    let layouts_for_variant = layouts_rc.clone();
    let dropdown_for_variant = dropdown.clone();
    let state_for_variant = state.clone();
    variant_dropdown.connect_selected_notify(move |vd| {
        let layout_index = dropdown_for_variant.selected() as usize;
        let Some(layout) = layouts_for_variant.get(layout_index) else {
            return;
        };
        let variant = if vd.selected() == 0 {
            String::new()
        } else {
            layout
                .variants
                .get(vd.selected() as usize - 1)
                .map(|(name, _)| name.clone())
                .unwrap_or_default()
        };
        if let Some(kbd) = state_for_variant.borrow_mut().keyboard.as_mut() {
            kbd.variant = variant;
        }
    });

    let layout_label = gtk::Label::new(Some(s.keyboard_layout));
    let variant_label = gtk::Label::new(Some(s.keyboard_variant));
    let variant_row = gtk::Box::new(gtk::Orientation::Vertical, 4);
    variant_row.append(&variant_label);
    variant_row.append(&variant_dropdown);
    let layout_row = gtk::Box::new(gtk::Orientation::Vertical, 4);
    layout_row.append(&layout_label);
    layout_row.append(&dropdown);

    page.append(&layout_row);
    page.append(&variant_row);
    page.upcast()
}

/// Detect the live session's layout from the environment — XKB
/// variables first, then nothing (detection is a hint, not a fact).
fn detect_current_layout() -> Option<String> {
    for var in ["XKB_DEFAULT_LAYOUT", "XKB_LAYOUT"] {
        if let Ok(value) = std::env::var(var) {
            let first = value.split(',').next().unwrap_or("");
            if !first.is_empty() {
                return Some(first.to_string());
            }
        }
    }
    None
}

pub fn forward_allowed(_state: &SharedState) -> bool {
    true
}

pub fn commit(state: &SharedState) -> bool {
    // A decision must exist — the initial commit makes one unless the
    // registry was empty, which is the page's honest failure state.
    state.borrow().keyboard.is_some()
}
