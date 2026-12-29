// Copyright (C) Jörg Schröder
//! The network page — positioned after keyboard by decree, because a
//! Wi-Fi passphrase typed in the wrong layout silently becomes wrong.
//! Connectivity is managed inside the installer through the backend
//! the distribution configuration declares — iwd on LieraOS (the
//! Heimdall stack), NetworkManager where distributions run NM. The
//! connection made here is carried into the installed system by the
//! carry-over verb, so nothing is ever typed twice.
//!
//! Every backend operation blocks for seconds — scan, connect, even
//! availability checks. All of them run on worker threads and report
//! back through the main-context poll (the house pattern); the GTK
//! thread never waits on a radio.

use gtk4 as gtk;
use gtk4::glib;
use gtk4::prelude::*;

use buri::config::types::{DistributionConfig, NetworkBackend};

use crate::ui::net::{self, WifiNetwork};
use crate::ui::state::SharedState;

/// Messages from worker threads to the page.
enum NetMsg {
    /// Initial assessment: backend presence and connectivity.
    Status { backend_up: bool, online: bool },
    /// A scan finished.
    Scan(Result<Vec<WifiNetwork>, String>),
    /// A connect attempt finished.
    Connect(Result<(), String>),
}

/// The page's handles as the poll closure needs them — one struct
/// instead of six separate clones.
struct PageHandles {
    status: gtk::Label,
    content: gtk::Box,
    backend: NetworkBackend,
    sender: std::sync::mpsc::Sender<NetMsg>,
    /// The string table this page was built with — static for the
    /// page's lifetime, because a language change rebuilds the whole
    /// page rather than re-rendering it in place.
    s: &'static crate::ui::i18n::Strings,
}

pub fn build(state: &SharedState, config: &DistributionConfig) -> gtk::Widget {
    let s = crate::ui::i18n::for_lang(state.borrow().ui_language.as_deref().unwrap_or("en"));
    let page = super::page_box(s.network_title, s.network_subtitle);

    let backend = config.network_backend;
    let status_label = gtk::Label::new(Some(s.network_checking));
    status_label.add_css_class("title-3");
    status_label.set_wrap(true);
    page.append(&status_label);

    let content = gtk::Box::new(gtk::Orientation::Vertical, 12);
    content.set_halign(gtk::Align::Center);
    page.append(&content);

    let (sender, receiver) = std::sync::mpsc::channel::<NetMsg>();
    let handles = std::rc::Rc::new(PageHandles {
        status: status_label,
        content,
        backend,
        sender,
        s,
    });

    // The main-context poll applying worker results — 100 ms, the
    // established house cadence.
    let handles_for_poll = handles.clone();
    glib::timeout_add_local(std::time::Duration::from_millis(100), move || {
        while let Ok(msg) = receiver.try_recv() {
            apply(&handles_for_poll, msg);
        }
        // The poll lives exactly as long as its widgets — once the
        // window is gone there is nothing left to apply to.
        glib::ControlFlow::Continue
    });

    kickoff_assessment(&handles);

    // Connectivity is never a hard gate — the base install copies
    // the live system offline-capable; only software downloads need it.
    state.borrow_mut().network_configured = true;
    page.upcast()
}

/// Spawn the initial worker: backend presence, then connectivity,
/// then a scan if the machine is offline — one worker because the
/// steps are logically sequential.
fn kickoff_assessment(handles: &std::rc::Rc<PageHandles>) {
    let sender = handles.sender.clone();
    let backend = handles.backend;
    std::thread::spawn(move || {
        let backend_up = net::backend_available(backend);
        let online = backend_up && matches!(net::connectivity(), net::Connectivity::Online);
        let _ = sender.send(NetMsg::Status { backend_up, online });
        if backend_up && !online {
            let result = net::scan(backend);
            let _ = sender.send(NetMsg::Scan(result));
        }
    });
}

/// Apply one worker message to the widgets — the only place widget
/// mutation happens, always on the main thread.
fn apply(handles: &std::rc::Rc<PageHandles>, msg: NetMsg) {
    match msg {
        NetMsg::Status { backend_up, online } => {
            if !backend_up {
                handles.status.set_text(&crate::ui::i18n::fill(
                    handles.s.network_backend_missing,
                    &[("backend", backend_name(handles.backend))],
                ));
                replace_content(&handles.content, handles.s.network_offline_continue);
            } else if online {
                show_online(handles);
            } else {
                handles.status.set_text(handles.s.network_scanning);
            }
        }
        NetMsg::Scan(Ok(networks)) => {
            if networks.is_empty() {
                handles.status.set_text(handles.s.network_offline);
                replace_content(&handles.content, handles.s.network_no_networks);
            } else {
                handles.status.set_text(handles.s.network_offline);
                build_connect_panel(handles, networks);
            }
        }
        NetMsg::Scan(Err(message)) => {
            handles.status.set_text(handles.s.network_offline);
            replace_content(
                &handles.content,
                &crate::ui::i18n::fill(handles.s.network_scan_failed, &[("message", &message)]),
            );
        }
        NetMsg::Connect(Ok(())) => {
            show_online(handles);
        }
        NetMsg::Connect(Err(message)) => {
            handles.status.set_text(handles.s.network_connect_failed);
            replace_content(&handles.content, &message);
            // After a failure, rescan — the user picks again.
            let sender = handles.sender.clone();
            let backend = handles.backend;
            std::thread::spawn(move || {
                let _ = sender.send(NetMsg::Scan(net::scan(backend)));
            });
        }
    }
}

/// The connected state — same for every path that reaches it.
fn show_online(handles: &std::rc::Rc<PageHandles>) {
    handles.status.set_text(handles.s.network_online);
    replace_content(&handles.content, handles.s.network_carryover);
}

/// Replace the content area with a single hint label.
fn replace_content(content: &gtk::Box, text: &str) {
    while let Some(child) = content.first_child() {
        content.remove(&child);
    }
    let hint = gtk::Label::new(Some(text));
    hint.set_wrap(true);
    hint.add_css_class("dim-label");
    hint.set_max_width_chars(60);
    content.append(&hint);
}

/// The connect panel — network dropdown, passphrase, connect button.
fn build_connect_panel(handles: &std::rc::Rc<PageHandles>, networks: Vec<WifiNetwork>) {
    let content = &handles.content;
    while let Some(child) = content.first_child() {
        content.remove(&child);
    }

    let model = gtk::StringList::new(&[]);
    for net in &networks {
        model.append(&net.ssid);
    }
    let dropdown = gtk::DropDown::new(Some(model), gtk::Expression::NONE);
    dropdown.set_size_request(360, -1);

    let password = gtk::PasswordEntry::new();
    password.set_property("placeholder-text", handles.s.network_wifi_password);
    password.set_size_request(360, -1);

    let connect_button = gtk::Button::with_label(handles.s.network_connect);
    connect_button.add_css_class("suggested-action");

    let networks_rc = std::rc::Rc::new(networks);
    let sender = handles.sender.clone();
    let backend = handles.backend;
    let s_for_click = handles.s;
    let dropdown_for_click = dropdown.clone();
    let password_for_click = password.clone();
    connect_button.connect_clicked(move |button| {
        let Some(net) = networks_rc
            .get(dropdown_for_click.selected() as usize)
            .cloned()
        else {
            return;
        };
        // A secured network without a passphrase cannot join — refuse
        // locally instead of burning a 30-second association timeout.
        if net.secured && password_for_click.text().is_empty() {
            button.set_label(s_for_click.network_password_required);
            return;
        }
        button.set_sensitive(false);
        button.set_label(s_for_click.network_connecting);
        let ssid = net.ssid.clone();
        let pass = password_for_click.text().to_string();
        let sender = sender.clone();
        std::thread::spawn(move || {
            let _ = sender.send(NetMsg::Connect(net::connect(backend, &ssid, &pass)));
        });
    });

    content.append(&dropdown);
    content.append(&password);
    content.append(&connect_button);
}

/// Human-facing backend names for the unavailable message.
fn backend_name(backend: NetworkBackend) -> &'static str {
    match backend {
        NetworkBackend::Iwd => "iwd",
        NetworkBackend::NetworkManager => "NetworkManager",
    }
}

pub fn forward_allowed(_state: &SharedState) -> bool {
    // Never a gate — offline installs are legitimate.
    true
}

pub fn commit(_state: &SharedState) -> bool {
    true
}
