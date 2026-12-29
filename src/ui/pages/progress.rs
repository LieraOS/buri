// Copyright (C) Jörg Schröder
//! The progress page — the installation unfolding live. The vision's
//! negative reference is a broken animation; this page shows the real
//! work instead: which verb is executing, byte-truthful copy
//! progress, and a log of completed steps. Animation for its own
//! sake is not information.

use gtk4 as gtk;
use gtk4::prelude::*;

use crate::ui::state::SharedState;

thread_local! {
    static PROGRESS_BAR: std::cell::RefCell<Option<gtk::ProgressBar>> = const { std::cell::RefCell::new(None) };
    static STEP_LABEL: std::cell::RefCell<Option<gtk::Label>> = const { std::cell::RefCell::new(None) };
    static LOG_VIEW: std::cell::RefCell<Option<gtk::TextView>> = const { std::cell::RefCell::new(None) };
}

pub fn build(state: &SharedState) -> gtk::Widget {
    let s = crate::ui::i18n::for_lang(state.borrow().ui_language.as_deref().unwrap_or("en"));
    let page = super::page_box(s.progress_title, s.progress_subtitle);

    let step_label = gtk::Label::new(Some(s.progress_preparing));
    step_label.add_css_class("title-3");
    let bar = gtk::ProgressBar::new();
    bar.set_size_request(480, -1);
    bar.set_halign(gtk::Align::Center);
    bar.set_show_text(true);

    let log = gtk::TextView::new();
    log.set_editable(false);
    log.set_monospace(true);
    log.set_cursor_visible(false);
    let scroll = gtk::ScrolledWindow::new();
    scroll.set_child(Some(&log));
    scroll.set_vexpand(true);
    scroll.set_min_content_height(180);

    STEP_LABEL.with(|c| *c.borrow_mut() = Some(step_label.clone()));
    PROGRESS_BAR.with(|c| *c.borrow_mut() = Some(bar.clone()));
    LOG_VIEW.with(|c| *c.borrow_mut() = Some(log.clone()));

    page.append(&step_label);
    page.append(&bar);
    page.append(&scroll);
    page.upcast()
}

/// Update the visible step — called by the orchestration through the
/// main thread.
pub fn set_step(text: &str) {
    STEP_LABEL.with(|c| {
        if let Some(label) = c.borrow().as_ref() {
            label.set_text(text);
        }
    });
}

/// Set copy progress — bytes so far and total, as the engine reports.
pub fn set_progress(fraction: f64, text: &str) {
    PROGRESS_BAR.with(|c| {
        if let Some(bar) = c.borrow().as_ref() {
            bar.set_fraction(fraction.clamp(0.0, 1.0));
            bar.set_text(Some(text));
        }
    });
}

/// Append one line to the installation log.
pub fn log_line(line: &str) {
    LOG_VIEW.with(|c| {
        if let Some(view) = c.borrow().as_ref() {
            let buffer = view.buffer();
            let mut end = buffer.end_iter();
            buffer.insert(&mut end, &format!("{line}\n"));
        }
    });
}

/// The pulse mode for steps without measurable progress.
pub fn pulse() {
    PROGRESS_BAR.with(|c| {
        if let Some(bar) = c.borrow().as_ref() {
            bar.pulse();
        }
    });
}
