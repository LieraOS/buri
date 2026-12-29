// Copyright (C) Jörg Schröder
//! The users page — the deliberate improvement over Calamares:
//! a primary user, unlimited additional users each with their own
//! password and individual sudo decision, and a root account that
//! exists only if the user explicitly asks for it. Half-filled
//! additional accounts block navigation honestly rather than being
//! silently dropped: every account the user started must either be
//! completed or removed, never ignored.

use gtk4 as gtk;
use gtk4::prelude::*;

use crate::ui::state::SharedState;

/// One additional-user card's input widgets, kept together so the
/// validation closure can read them all.
struct AdditionalCard {
    frame: gtk::Frame,
    name: gtk::Entry,
    pass: gtk::PasswordEntry,
    confirm: gtk::PasswordEntry,
    sudo: gtk::CheckButton,
}

pub fn build(state: &SharedState, notify: super::ForwardNotify) -> gtk::Widget {
    let s = crate::ui::i18n::for_lang(state.borrow().ui_language.as_deref().unwrap_or("en"));
    let page = super::page_box(s.users_title, s.users_subtitle);

    let scroll = gtk::ScrolledWindow::new();
    scroll.set_vexpand(true);
    let content = gtk::Box::new(gtk::Orientation::Vertical, 18);
    content.set_halign(gtk::Align::Center);
    scroll.set_child(Some(&content));

    // ---- Primary user -------------------------------------------------
    let primary_frame = gtk::Frame::new(Some(s.users_primary_frame));
    let primary_grid = form_grid();
    let name_entry = gtk::Entry::new();
    name_entry.set_placeholder_text(Some("Login name"));
    let full_entry = gtk::Entry::new();
    full_entry.set_placeholder_text(Some("Full name"));
    let pass_entry = gtk::PasswordEntry::new();
    pass_entry.set_property("placeholder-text", "Password");
    let confirm_entry = gtk::PasswordEntry::new();
    confirm_entry.set_property("placeholder-text", "Repeat password");
    let sudo_check = gtk::CheckButton::with_label("Administrator (sudo)");
    sudo_check.set_active(true);
    attach_row(&primary_grid, 0, s.users_login_name, &name_entry);
    attach_row(&primary_grid, 1, s.users_full_name, &full_entry);
    attach_row(&primary_grid, 2, s.users_password, &pass_entry);
    attach_row(&primary_grid, 3, s.users_repeat, &confirm_entry);
    primary_grid.attach(&sudo_check, 1, 4, 1, 1);
    primary_frame.set_child(Some(&primary_grid));
    content.append(&primary_frame);

    // ---- Additional users ---------------------------------------------
    let additional_box = gtk::Box::new(gtk::Orientation::Vertical, 10);
    content.append(&additional_box);
    let add_button = gtk::Button::with_label(s.users_add);
    add_button.set_halign(gtk::Align::Start);
    content.append(&add_button);

    // ---- Root account ---------------------------------------------------
    let root_frame = gtk::Frame::new(Some(s.users_root_frame));
    let root_box = gtk::Box::new(gtk::Orientation::Vertical, 8);
    root_box.set_margin_top(8);
    root_box.set_margin_bottom(8);
    root_box.set_margin_start(8);
    root_box.set_margin_end(8);
    let root_check = gtk::CheckButton::with_label(s.users_root_check);
    let root_grid = form_grid();
    let root_entry = gtk::PasswordEntry::new();
    root_entry.set_property("placeholder-text", "Root password");
    let root_confirm = gtk::PasswordEntry::new();
    root_confirm.set_property("placeholder-text", "Repeat root password");
    attach_row(&root_grid, 0, s.users_root_password, &root_entry);
    attach_row(&root_grid, 1, s.users_repeat, &root_confirm);
    // Hidden until explicitly wanted — a greyed-out field asks a
    // question the user never asked; an absent field does not.
    root_grid.set_visible(false);
    root_box.append(&root_check);
    root_box.append(&root_grid);
    root_frame.set_child(Some(&root_box));
    content.append(&root_frame);

    let feedback = gtk::Label::new(None);
    feedback.add_css_class("error");
    feedback.set_wrap(true);
    content.append(&feedback);

    // The cards vector lives behind the same RefCell discipline as the
    // rest of the page state; validation reads every card every time.
    let cards: std::rc::Rc<std::cell::RefCell<Vec<AdditionalCard>>> =
        std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));

    let entries = (
        name_entry.clone(),
        full_entry.clone(),
        pass_entry.clone(),
        confirm_entry.clone(),
        sudo_check.clone(),
        root_check.clone(),
        root_entry.clone(),
        root_confirm.clone(),
    );
    let cards_for_validate = cards.clone();
    let state_for_signal = state.clone();
    let feedback_for_signal = feedback.clone();
    let notify_for_validate = notify.clone();
    let validate = move || {
        let (name, full, pass, confirm, sudo, rootc, rootp, rootc2) = &entries;
        let card_data: Vec<(String, String, String, bool)> = cards_for_validate
            .borrow()
            .iter()
            .map(|c| {
                (
                    c.name.text().to_string(),
                    c.pass.text().to_string(),
                    c.confirm.text().to_string(),
                    c.sudo.is_active(),
                )
            })
            .collect();
        let outcome = super::users_validate::validate_users(
            s,
            &name.text(),
            &full.text(),
            &pass.text(),
            &confirm.text(),
            sudo.is_active(),
            &card_data,
            rootc.is_active(),
            &rootp.text(),
            &rootc2.text(),
        );
        match outcome {
            Ok((users, root_password)) => {
                let mut st = state_for_signal.borrow_mut();
                st.users = users;
                st.root_password = root_password;
                feedback_for_signal.set_text("");
            }
            Err(message) => {
                state_for_signal.borrow_mut().users = Vec::new();
                if !message.is_empty() {
                    feedback_for_signal.set_text(&message);
                }
            }
        }
        super::notify_forward(&notify_for_validate);
    };

    // Wiring: every primary/root input revalidates.
    for entry in [
        name_entry.upcast_ref::<gtk::Editable>(),
        full_entry.upcast_ref(),
    ] {
        let v = validate.clone();
        entry.connect_changed(move |_| v());
    }
    for pw in [
        pass_entry.upcast_ref::<gtk::Editable>(),
        confirm_entry.upcast_ref(),
        root_entry.upcast_ref(),
        root_confirm.upcast_ref(),
    ] {
        let v = validate.clone();
        pw.connect_changed(move |_| v());
    }
    {
        let v = validate.clone();
        sudo_check.connect_toggled(move |_| v());
    }
    {
        let v = validate.clone();
        let grid = root_grid.clone();
        root_check.connect_toggled(move |check| {
            grid.set_visible(check.is_active());
            v();
        });
    }

    // The add-user button grows the card list; each card carries its
    // own remove button. Both revalidate through the same closure.
    {
        let validate_for_add = validate.clone();
        let cards_for_add = cards.clone();
        let additional_box_for_add = additional_box.clone();
        add_button.connect_clicked(move |_| {
            let card = build_card(
                &cards_for_add,
                &additional_box_for_add,
                validate_for_add.clone(),
                s,
            );
            cards_for_add.borrow_mut().push(card);
            validate_for_add();
        });
    }

    // Prefill from the shared state — the page may be a rebuild after
    // a language change, and a rebuild must restore every account the
    // user already entered, never present empty fields over living
    // decisions. The state carries the truth; the widgets are rebuilt
    // to match it.
    {
        let st = state.borrow();
        if let Some(primary) = st.users.iter().find(|u| u.primary) {
            name_entry.set_text(&primary.name);
            full_entry.set_text(&primary.full_name);
            pass_entry.set_text(&primary.password);
            confirm_entry.set_text(&primary.password);
            sudo_check.set_active(primary.sudo);
        }
        if let Some(root_pass) = &st.root_password {
            root_check.set_active(true);
            root_entry.set_text(root_pass);
            root_confirm.set_text(root_pass);
        }
        let additional: Vec<buri::plan::types::UserPlan> =
            st.users.iter().filter(|u| !u.primary).cloned().collect();
        drop(st);
        for extra in additional {
            let card = build_card(&cards, &additional_box, validate.clone(), s);
            card.name.set_text(&extra.name);
            card.pass.set_text(&extra.password);
            card.confirm.set_text(&extra.password);
            card.sudo.set_active(extra.sudo);
            cards.borrow_mut().push(card);
        }
    }

    page.append(&scroll);
    page.upcast()
}

/// A labeled grid for one account's fields.
fn form_grid() -> gtk::Grid {
    let grid = gtk::Grid::new();
    grid.set_row_spacing(10);
    grid.set_column_spacing(12);
    grid.set_margin_top(8);
    grid.set_margin_bottom(8);
    grid.set_margin_start(8);
    grid.set_margin_end(8);
    grid
}

/// Attach one label+field row.
fn attach_row(
    grid: &gtk::Grid,
    row: i32,
    label: &str,
    field: &impl gtk::prelude::IsA<gtk::Widget>,
) {
    let l = gtk::Label::new(Some(label));
    l.set_halign(gtk::Align::End);
    grid.attach(&l, 0, row, 1, 1);
    grid.attach(field, 1, row, 1, 1);
}

/// Build one additional-user card with its remove button. Removing
/// detaches the frame and drops the card from the vector — the two
/// must stay in lockstep or validation would read ghosts.
fn build_card(
    cards: &std::rc::Rc<std::cell::RefCell<Vec<AdditionalCard>>>,
    parent: &gtk::Box,
    validate: impl Fn() + 'static + Clone,
    s: &'static crate::ui::i18n::Strings,
) -> AdditionalCard {
    let frame = gtk::Frame::new(Some(s.users_additional_frame));
    let outer = gtk::Box::new(gtk::Orientation::Vertical, 6);
    outer.set_margin_top(4);
    outer.set_margin_bottom(4);
    outer.set_margin_start(4);
    outer.set_margin_end(4);

    let grid = form_grid();
    let name = gtk::Entry::new();
    name.set_placeholder_text(Some("Login name"));
    let pass = gtk::PasswordEntry::new();
    pass.set_property("placeholder-text", "Password");
    let confirm = gtk::PasswordEntry::new();
    confirm.set_property("placeholder-text", "Repeat password");
    let sudo = gtk::CheckButton::with_label(s.users_sudo);
    attach_row(&grid, 0, s.users_login_name, &name);
    attach_row(&grid, 1, s.users_password, &pass);
    attach_row(&grid, 2, s.users_repeat, &confirm);
    grid.attach(&sudo, 1, 3, 1, 1);
    outer.append(&grid);

    for editable in [
        name.upcast_ref::<gtk::Editable>(),
        pass.upcast_ref(),
        confirm.upcast_ref(),
    ] {
        let v = validate.clone();
        editable.connect_changed(move |_| v());
    }
    {
        let v = validate.clone();
        sudo.connect_toggled(move |_| v());
    }

    let remove = gtk::Button::with_label(s.users_remove);
    remove.set_halign(gtk::Align::End);
    outer.append(&remove);
    frame.set_child(Some(&outer));
    parent.append(&frame);

    let card = AdditionalCard {
        frame: frame.clone(),
        name,
        pass,
        confirm,
        sudo,
    };

    // Removal: find the card by frame identity, drop it, detach the
    // widget, revalidate. Frame identity is stable because GTK widgets
    // are unique objects — no index bookkeeping that could drift.
    {
        let cards_for_remove = cards.clone();
        let frame_for_remove = frame.clone();
        remove.connect_clicked(move |_| {
            let mut vec = cards_for_remove.borrow_mut();
            if let Some(pos) = vec.iter().position(|c| c.frame == frame_for_remove) {
                vec.remove(pos);
            }
            drop(vec);
            frame_for_remove.unparent();
            validate();
        });
    }

    card
}

pub fn forward_allowed(state: &SharedState) -> bool {
    !state.borrow().users.is_empty()
}

pub fn commit(state: &SharedState) -> bool {
    !state.borrow().users.is_empty()
}
