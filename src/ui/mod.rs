// Copyright (C) Jörg Schröder
//! The buri wizard UI — a GTK4/libadwaita installer flow.
//!
//! Structure mirrors the vision's flow order. Hard UX requirement
//! implemented architecturally, not per-page: the action buttons
//! live in the window's own footer, OUTSIDE any scrolling content —
//! they cannot be scrolled away no matter what a page contains
//! (the Calamares lost-install-button failure shape).

pub mod app;
pub mod flow;
pub mod i18n;
pub mod net;
pub mod orchestrate;
pub mod pages;
pub mod state;
pub mod window;
