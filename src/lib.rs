// Copyright (C) Jörg Schröder
//! Buri — distribution-independent Linux installer.
//!
//! This library crate carries everything the two binaries share:
//! the wire protocol between the unprivileged UI and the privileged
//! helper (`protocol`) and the declarative install plan the wizard
//! produces and the helper validates and executes (`plan`).
//!
//! Architectural contract (see DESIGN.md): the UI never executes
//! tools and never holds root rights; the helper never trusts its
//! input and knows only a closed set of validated verbs.

pub mod client;
pub mod config;
pub mod plan;
pub mod protocol;
