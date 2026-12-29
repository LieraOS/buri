// Copyright (C) Jörg Schröder
//! The wizard pages — one module per step of the flow.
//!
//! Every page implements the same three verbs:
//! - `build` constructs its widget once at window creation;
//! - `forward_allowed` decides whether the Next button may be active
//!   when the page appears;
//! - `commit` validates and writes the page's fragment into the
//!   shared state — returning false refuses navigation and keeps the
//!   user on the page with the problem visible.

use gtk4 as gtk;

use crate::ui::flow::Page;
use crate::ui::state::SharedState;

pub mod done;
pub mod drivers;
pub mod kernel;
pub mod keyboard;
pub mod location;
pub mod network;
pub mod partitioning;
pub mod passphrase_strength;
pub mod progress;
pub mod software;
pub mod summary;
pub mod users;
pub mod users_validate;
pub mod welcome;
pub mod xkb;

/// The notifier type pages receive: calling it re-evaluates the
/// forward button against the current state. Boxed inside a cell so
/// the window can wire the real implementation after construction.
pub type NotifyFn = dyn Fn();
pub type ForwardNotify = std::rc::Rc<std::cell::RefCell<Box<NotifyFn>>>;

/// Convenience for pages: fire the forward-state notification.
pub fn notify_forward(notify: &ForwardNotify) {
    (notify.borrow())();
}

/// Build the widget of one page.
pub fn build(
    page: Page,
    state: &SharedState,
    notify: ForwardNotify,
    config: &buri::config::types::DistributionConfig,
) -> gtk::Widget {
    match page {
        Page::Welcome => welcome::build(state, config, notify),
        Page::Location => location::build(state, notify),
        Page::Keyboard => keyboard::build(state),
        Page::Network => network::build(state, config),
        Page::Users => users::build(state, notify),
        Page::Drivers => drivers::build(state, config),
        Page::Kernel => kernel::build(state, config),
        Page::Software => software::build(state, config),
        Page::Partitioning => partitioning::build(state),
        Page::Summary => summary::build(state, config),
        Page::Progress => progress::build(state),
        Page::Done => done::build(state),
    }
}

/// May the Next button be active when this page appears?
pub fn forward_allowed(page: Page, state: &SharedState) -> bool {
    match page {
        Page::Welcome => welcome::forward_allowed(state),
        Page::Location => location::forward_allowed(state),
        Page::Keyboard => keyboard::forward_allowed(state),
        Page::Network => network::forward_allowed(state),
        Page::Users => users::forward_allowed(state),
        Page::Drivers => drivers::forward_allowed(state),
        Page::Kernel => kernel::forward_allowed(state),
        Page::Software => software::forward_allowed(state),
        Page::Partitioning => partitioning::forward_allowed(state),
        Page::Summary => true,
        Page::Progress => false,
        Page::Done => true,
    }
}

/// Validate and commit the page into the shared state — false
/// refuses the navigation.
pub fn commit(page: Page, state: &SharedState) -> bool {
    match page {
        Page::Welcome => welcome::commit(state),
        Page::Location => location::commit(state),
        Page::Keyboard => keyboard::commit(state),
        Page::Network => network::commit(state),
        Page::Users => users::commit(state),
        Page::Drivers => drivers::commit(state),
        Page::Kernel => kernel::commit(state),
        Page::Software => software::commit(state),
        Page::Partitioning => partitioning::commit(state),
        _ => true,
    }
}

/// Shared chrome helper — one centered page box with title.
pub fn page_box(title: &str, description: &str) -> gtk::Box {
    use gtk4::prelude::*;
    let outer = gtk::Box::new(gtk::Orientation::Vertical, 16);
    outer.set_margin_top(32);
    outer.set_margin_bottom(32);
    outer.set_margin_start(32);
    outer.set_margin_end(32);
    // Pages fill the window: content-rich pages (software categories,
    // partitioning) must be able to expand into the available space —
    // a centered, natural-height page caps every scrolling area inside
    // it at the content's natural height, which is what shrank the
    // software page to a thumb-sized strip. Pages with little content
    // still read fine top-aligned with these generous margins.
    outer.set_vexpand(true);
    let title_label = gtk::Label::new(Some(title));
    title_label.add_css_class("title-1");
    let desc = gtk::Label::new(Some(description));
    desc.add_css_class("dim-label");
    desc.set_wrap(true);
    outer.append(&title_label);
    outer.append(&desc);
    outer
}
