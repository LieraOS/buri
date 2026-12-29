// Copyright (C) Jörg Schröder
//! Application setup — the adwaita application shell.

use adw::prelude::*;
use libadwaita as adw;

use crate::ui::window::WizardWindow;

/// The application id — matches the desktop file.
const APP_ID: &str = "org.buri.install";

/// Run the installer application. This never returns while the
/// wizard is open.
pub fn run() -> i32 {
    let app = adw::Application::builder().application_id(APP_ID).build();
    app.connect_activate(|app| {
        let window = WizardWindow::new(app);
        window.present();
    });
    app.run().into()
}
