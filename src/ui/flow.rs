// Copyright (C) Jörg Schröder
//! The navigation truth of the wizard — the page sequence exactly as
//! the vision dictates, the ordered flow list every navigation
//! decision derives from, and the single mapping point between page
//! and stack name. Own module because this truth is shared between
//! the window driving the flow and the page registry building it —
//! and a shared truth lives nowhere it must be imported sideways.

/// The flow order — the page sequence exactly as the vision dictates:
/// keyboard before network (the passphrase correctness argument),
/// network before software (downloads need connectivity).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Welcome,
    Location,
    Keyboard,
    Network,
    Users,
    Drivers,
    Kernel,
    Software,
    Partitioning,
    Summary,
    Progress,
    Done,
}

/// The ordered page list — single source of truth for navigation.
pub const FLOW: &[Page] = &[
    Page::Welcome,
    Page::Location,
    Page::Keyboard,
    Page::Network,
    Page::Users,
    Page::Drivers,
    Page::Kernel,
    Page::Software,
    Page::Partitioning,
    Page::Summary,
    Page::Progress,
    Page::Done,
];

/// The stack name of one page — single mapping point.
pub fn page_name(page: Page) -> &'static str {
    match page {
        Page::Welcome => "welcome",
        Page::Location => "location",
        Page::Keyboard => "keyboard",
        Page::Network => "network",
        Page::Users => "users",
        Page::Drivers => "drivers",
        Page::Kernel => "kernel",
        Page::Software => "software",
        Page::Partitioning => "partitioning",
        Page::Summary => "summary",
        Page::Progress => "progress",
        Page::Done => "done",
    }
}
