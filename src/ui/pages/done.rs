// Copyright (C) Jörg Schröder
//! The done page — installation complete, restart offered.

use gtk4 as gtk;
use gtk4::prelude::*;

use crate::ui::state::SharedState;

pub fn build(state: &SharedState) -> gtk::Widget {
    let s = crate::ui::i18n::for_lang(state.borrow().ui_language.as_deref().unwrap_or("en"));
    let page = super::page_box(s.done_title, s.done_subtitle);
    let hint = gtk::Label::new(Some(s.done_restart_hint));
    hint.add_css_class("dim-label");
    hint.set_wrap(true);
    page.append(&hint);
    page.upcast()
}
