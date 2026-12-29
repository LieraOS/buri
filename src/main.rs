// Copyright (C) Jörg Schröder
//! buri — the installer UI binary: the GTK4/libadwaita wizard.
//!
//! The wizard assembles the install plan page by page and executes
//! it through the privileged helper over the wire protocol — no
//! privilege in the UI process ever. The earlier diagnostic probe
//! driver served its verification purpose and is superseded by this
//! entry flow, exactly as its documentation announced.

mod ui;

fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .init();

    std::process::exit(ui::app::run());
}
