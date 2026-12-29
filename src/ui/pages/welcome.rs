// Copyright (C) Jörg Schröder
//! The welcome page — installer UI language selection. Covers the
//! installer itself only; the target system's locale is a separate
//! later decision, exactly as the vision separates them.
//!
//! This page is the one exception to lazy language handling: it is
//! where the choice happens, so it cannot afford to be rebuilt on
//! change — instead it rewrites its own texts live the moment the
//! selection moves, and the window chrome follows through the
//! central refresh. Every later page is lazily built in the chosen
//! language from the start.

use gtk4 as gtk;
use gtk4::prelude::*;

use crate::ui::i18n::{fill, for_lang};
use crate::ui::state::SharedState;

/// The four major world languages the installer itself speaks —
/// dictated, covering the installer UI only.
const LANGUAGES: &[(&str, &str)] = &[
    ("en", "English"),
    ("de", "Deutsch"),
    ("es", "Español"),
    ("fr", "Français"),
];

pub fn build(
    state: &SharedState,
    config: &buri::config::types::DistributionConfig,
    notify: super::ForwardNotify,
) -> gtk::Widget {
    // The page assembles the standard page chrome itself instead of
    // calling page_box — it must keep references to its own title and
    // subtitle labels to rewrite them on language change.
    let outer = gtk::Box::new(gtk::Orientation::Vertical, 16);
    outer.set_margin_top(32);
    outer.set_margin_bottom(32);
    outer.set_margin_start(32);
    outer.set_margin_end(32);
    outer.set_vexpand(true);
    let title_label = gtk::Label::new(None);
    title_label.add_css_class("title-1");
    let desc = gtk::Label::new(None);
    desc.add_css_class("dim-label");
    desc.set_wrap(true);
    outer.append(&title_label);
    outer.append(&desc);

    let model = gtk::StringList::new(&[]);
    for (_, human) in LANGUAGES {
        model.append(human);
    }
    let dropdown = gtk::DropDown::new(Some(model), gtk::Expression::NONE);
    dropdown.set_size_request(320, -1);
    dropdown.set_halign(gtk::Align::Center);

    // Restore a previous decision when navigating back; otherwise
    // prefill from the live session's locale, falling back to en.
    let prefill = state.borrow().ui_language.clone().or_else(|| {
        let env_lang = std::env::var("LANG").unwrap_or_default();
        LANGUAGES
            .iter()
            .find(|(code, _)| env_lang.starts_with(code))
            .map(|(code, _)| code.to_string())
    });
    if let Some(lang) = &prefill {
        if let Some(pos) = LANGUAGES.iter().position(|(code, _)| code == lang) {
            dropdown.set_selected(pos as u32);
        }
    }

    // Live language switching: the title and subtitle of THIS page
    // follow the choice immediately — the user reads the consequence
    // of their decision in the language they just picked.
    let apply_texts = {
        let title_label = title_label.clone();
        let desc = desc.clone();
        let distro = config.branding.distribution_name.clone();
        move |code: &str| {
            let s = for_lang(code);
            title_label.set_text(&fill(s.welcome_title, &[("distro", &distro)]));
            desc.set_text(s.welcome_subtitle);
        }
    };

    let state_for_signal = state.clone();
    let apply_for_signal = apply_texts.clone();
    dropdown.connect_selected_notify(move |dd| {
        if let Some((code, _)) = LANGUAGES.get(dd.selected() as usize) {
            state_for_signal.borrow_mut().ui_language = Some(code.to_string());
            apply_for_signal(code);
            // The window must hear about this: its central refresh
            // re-labels the chrome and drops every page built in the
            // previous language, so nothing stale survives the change.
            super::notify_forward(&notify);
        }
    });
    // Commit the initial selection as well — prefill is a decision.
    if let Some((code, _)) = LANGUAGES.get(dropdown.selected() as usize) {
        state.borrow_mut().ui_language = Some(code.to_string());
        apply_texts(code);
    }

    outer.append(&dropdown);
    outer.upcast()
}

pub fn forward_allowed(_state: &SharedState) -> bool {
    true
}

pub fn commit(_state: &SharedState) -> bool {
    true
}
