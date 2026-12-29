// Copyright (C) Jörg Schröder
//! The wizard window — the frame every page lives in.
//!
//! Structural guarantee, implementing the vision's hard UX rule:
//! the action buttons (Back / Next / Install) live in the window's
//! own bottom bar, OUTSIDE the page area. Pages may scroll whatever
//! they need — the buttons can never be pushed off-screen, because
//! they are not part of the scrollable content at all. Calamares
//! losing its install button under content volume is the negative
//! reference this layout makes impossible by construction.

use adw::prelude::*;
use gtk4 as gtk;
use libadwaita as adw;

use gtk4::glib;

use crate::ui::flow::{page_name, Page, FLOW};
use crate::ui::orchestrate::{self, UiMessage};
use crate::ui::pages;
use crate::ui::state::{shared, SharedState};

/// The wizard window object.
pub struct WizardWindow {
    window: adw::ApplicationWindow,
    stack: gtk::Stack,
    back_button: gtk::Button,
    next_button: gtk::Button,
    page_index: std::cell::Cell<usize>,
    state: SharedState,
    ui_sender: std::cell::RefCell<Option<std::sync::mpsc::Sender<UiMessage>>>,
    config: std::rc::Rc<buri::config::types::DistributionConfig>,
    notify: pages::ForwardNotify,
    /// Page index → the language it was built in. A language change on
    /// Welcome invalidates every page built in the old language; they
    /// are dropped and lazily rebuilt in the new one, restoring their
    /// inputs from the shared state — never losing user decisions.
    built_pages: std::cell::RefCell<std::collections::HashMap<usize, String>>,
}

impl WizardWindow {
    /// Build the window with all pages and present-ready chrome.
    /// The distribution configuration must load — without it the
    /// installer is an empty shell, and the vision says configuration
    /// quality is a feature: absence fails loudly at startup.
    pub fn new(app: &adw::Application) -> adw::ApplicationWindow {
        let config = match buri::config::load::load() {
            Ok(c) => std::rc::Rc::new(c),
            Err(message) => {
                eprintln!("FATAL: {message}");
                std::process::exit(1);
            }
        };

        let initial_strings = crate::ui::i18n::for_lang(
            &std::env::var("LANG")
                .unwrap_or_default()
                .chars()
                .take(2)
                .collect::<String>(),
        );
        let window = adw::ApplicationWindow::builder()
            .application(app)
            .title(&crate::ui::i18n::fill(
                initial_strings.window_title,
                &[("distro", &config.branding.distribution_name)],
            ))
            .default_width(900)
            .default_height(620)
            .build();

        let state = shared();
        let stack = gtk::Stack::new();
        stack.set_transition_type(gtk::StackTransitionType::SlideLeftRight);

        // The forward-state notifier pages use to re-evaluate the
        // Next button the moment their inputs change validity. Wired
        // after the buttons exist; pages receive a clone.
        let notify: pages::ForwardNotify = std::rc::Rc::new(std::cell::RefCell::new(
            Box::new(|| {}) as Box<pages::NotifyFn>,
        ));

        // Build every page once — they read state live, so no rebuild
        // is ever needed when navigating.
        // Pages build LAZILY on first visit — never all upfront. Two
        // correctness reasons: the language chosen on Welcome must
        // govern every later page's construction, and a page rebuilt
        // after a language change must come into existence in the new
        // language. `built_pages` tracks construction along with the
        // language each page was built in.

        let (back_button, next_button) = assemble_chrome(&window, &stack, initial_strings);

        let wizard = std::rc::Rc::new(WizardWindow {
            window: window.clone(),
            stack,
            back_button: back_button.clone(),
            next_button: next_button.clone(),
            page_index: std::cell::Cell::new(0),
            state,
            ui_sender: std::cell::RefCell::new(None),
            config,
            notify: notify.clone(),
            built_pages: std::cell::RefCell::new(std::collections::HashMap::new()),
        });

        wizard.connect_navigation(&wizard);
        {
            let w = wizard.clone();
            *notify.borrow_mut() = Box::new(move || w.refresh_forward());
        }

        wire_installation_channel(&wizard);

        wizard.show_page(0);
        window
    }

    /// Re-evaluate whether the forward button may be active — called
    /// by pages the moment their inputs change validity.
    fn refresh_forward(&self) {
        self.refresh_language_consistency();
        self.refresh_chrome();
        let page = FLOW[self.page_index.get()];
        if page == Page::Progress {
            return;
        }
        self.next_button
            .set_sensitive(pages::forward_allowed(page, &self.state));
    }

    /// The string table of the currently chosen UI language.
    fn strings(&self) -> &'static crate::ui::i18n::Strings {
        crate::ui::i18n::for_lang(self.state.borrow().ui_language.as_deref().unwrap_or("en"))
    }

    /// Window chrome — title and navigation buttons — follows the
    /// chosen language live, because it is shared by all pages and
    /// cannot wait for lazy construction.
    fn refresh_chrome(&self) {
        let s = self.strings();
        self.window.set_title(Some(&crate::ui::i18n::fill(
            s.window_title,
            &[("distro", &self.config.branding.distribution_name)],
        )));
        let page = FLOW[self.page_index.get()];
        let next_label = match page {
            Page::Summary => s.nav_install,
            Page::Done => s.nav_restart,
            _ => s.nav_next,
        };
        if self.next_button.label().as_deref() != Some(next_label) {
            self.next_button.set_label(next_label);
        }
        if self.back_button.label().as_deref() != Some(s.nav_back) {
            self.back_button.set_label(s.nav_back);
        }
    }

    /// Drop every page built in a language that is no longer the
    /// chosen one. Welcome is exempt — it switches its own texts live,
    /// since it is the very place the choice happens. Dropped pages
    /// rebuild lazily on their next visit, restoring their inputs
    /// from the shared state: no user decision is ever lost.
    fn refresh_language_consistency(&self) {
        let current = self
            .state
            .borrow()
            .ui_language
            .clone()
            .unwrap_or_else(|| "en".to_string());
        let stale: Vec<usize> = self
            .built_pages
            .borrow()
            .iter()
            .filter(|(index, lang)| {
                **index != 0 && **lang != current && FLOW[**index] != Page::Progress
            })
            .map(|(index, _)| *index)
            .collect();
        for index in stale {
            if let Some(child) = self.stack.child_by_name(page_name(FLOW[index])) {
                self.stack.remove(&child);
            }
            self.built_pages.borrow_mut().remove(&index);
        }
    }

    /// Build a page into the stack if it does not exist yet — lazy
    /// construction is what lets the chosen language govern every
    /// page's texts without any page ever being rebuilt mid-visit.
    fn ensure_page_built(&self, index: usize) {
        if self.built_pages.borrow().contains_key(&index) {
            return;
        }
        let page = FLOW[index];
        let widget = pages::build(page, &self.state, self.notify.clone(), &self.config);
        self.stack.add_named(&widget, Some(page_name(page)));
        let lang = self
            .state
            .borrow()
            .ui_language
            .clone()
            .unwrap_or_else(|| "en".to_string());
        self.built_pages.borrow_mut().insert(index, lang);
    }

    /// Wire the navigation buttons.
    fn connect_navigation(&self, wizard: &std::rc::Rc<WizardWindow>) {
        let w = wizard.clone();
        self.next_button.connect_clicked(move |_| w.advance());
        let w = wizard.clone();
        self.back_button.connect_clicked(move |_| w.retreat());
    }

    /// Show the page at index and adapt the buttons to it.
    fn show_page(&self, index: usize) {
        self.page_index.set(index);
        self.ensure_page_built(index);
        let page = FLOW[index];
        self.stack.set_visible_child_name(page_name(page));
        self.back_button
            .set_sensitive(index > 0 && page != Page::Progress && page != Page::Done);
        self.refresh_chrome();
        // Pages that must validate before allowing forward motion
        // start closed; their own widgets open the button when ready.
        let forward_allowed = pages::forward_allowed(page, &self.state);
        self.next_button.set_sensitive(forward_allowed);
        // During execution and at the end there is no way back at all.
        self.back_button.set_visible(page != Page::Progress);
    }

    /// One page forward — validating the current page first.
    fn advance(&self) {
        let index = self.page_index.get();
        let page = FLOW[index];
        if page == Page::Done {
            self.window.close();
            return;
        }
        if !pages::commit(page, &self.state) {
            return;
        }
        let next = index + 1;
        if next < FLOW.len() {
            self.show_page(next);
            if FLOW[next] == Page::Progress {
                if let Some(sender) = self.ui_sender.borrow().as_ref() {
                    orchestrate::start_installation(
                        self.state.clone(),
                        self.config.clone(),
                        sender.clone(),
                    );
                }
            }
        }
    }

    /// Navigate to a named page directly — used by the completion
    /// path, which is not linear navigation.
    pub fn show_page_by(&self, page: Page) {
        if let Some(index) = FLOW.iter().position(|p| *p == page) {
            self.show_page(index);
        }
    }

    /// One page back.
    fn retreat(&self) {
        let index = self.page_index.get();
        if index > 0 {
            self.show_page(index - 1);
        }
    }
}

/// The installation channel wiring — the worker thread sends, the
/// main context dispatches onto the progress page. Own function
/// because the constructor has no business knowing pulse semantics.
fn wire_installation_channel(wizard: &std::rc::Rc<WizardWindow>) {
    // Receiver closures run on the main thread, so plain widget handles
    // are safe here.
    let (sender, receiver) = std::sync::mpsc::channel::<UiMessage>();
    let w = wizard.clone();
    // Poll the worker channel at 100 ms — the liera-welcome house
    // pattern: cheap, dependable, no glib channel machinery.
    // The bar's honesty law: copy phases are measurable and carry
    // byte truth; every other phase is indeterminate work and the
    // bar pulses — continuously, not once, because a frozen bar is
    // not information. Step transitions reset both the position
    // and the mode, so a finished copy never leaks its 100% into
    // the next phase.
    let determinate = std::cell::Cell::new(false);
    glib::timeout_add_local(std::time::Duration::from_millis(100), move || {
        use crate::ui::pages::progress;
        while let Ok(message) = receiver.try_recv() {
            match message {
                UiMessage::Step(text) => {
                    progress::set_step(&text);
                    determinate.set(false);
                    progress::set_progress(0.0, "");
                    progress::pulse();
                }
                UiMessage::Log(line) => progress::log_line(&line),
                UiMessage::CopyProgress { permille, detail } => {
                    determinate.set(true);
                    progress::set_progress(permille as f64 / 1000.0, &detail);
                }
                UiMessage::Success => {
                    let s = w.strings();
                    progress::set_step(s.done_title);
                    determinate.set(true);
                    progress::set_progress(1.0, s.done_title);
                    w.show_page_by(Page::Done);
                }
                UiMessage::Failure(text) => {
                    let s = w.strings();
                    progress::set_step(&crate::ui::i18n::fill(
                        s.failure_template,
                        &[("text", &text)],
                    ));
                    progress::log_line(&crate::ui::i18n::fill(
                        s.failure_template,
                        &[("text", &text)],
                    ));
                    // A failed installation has no living work —
                    // the bar must stop pretending otherwise.
                    determinate.set(true);
                    progress::set_progress(0.0, "");
                }
            }
        }
        // The continuous pulse — indeterminate phases keep the
        // bar moving at every tick, measurable phases leave the
        // byte truth untouched. When no installation runs this
        // page is invisible, so the beat costs nothing.
        if !determinate.get() {
            progress::pulse();
        }
        glib::ControlFlow::Continue
    });
    *wizard.ui_sender.borrow_mut() = Some(sender);
}

/// Window chrome geometry — the navigation buttons and the content
/// column they live in. Pure layout, no wizard logic: the constructor
/// composes, this function places.
fn assemble_chrome(
    window: &adw::ApplicationWindow,
    stack: &gtk::Stack,
    initial_strings: &crate::ui::i18n::Strings,
) -> (gtk::Button, gtk::Button) {
    let back_button = gtk::Button::with_label(initial_strings.nav_back);
    let next_button = gtk::Button::with_label(initial_strings.nav_next);
    next_button.add_css_class("suggested-action");

    let button_bar = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    button_bar.set_margin_top(12);
    button_bar.set_margin_bottom(12);
    button_bar.set_margin_start(12);
    button_bar.set_margin_end(12);
    button_bar.set_hexpand(true);
    back_button.set_halign(gtk::Align::Start);
    back_button.set_hexpand(true);
    next_button.set_halign(gtk::Align::End);
    button_bar.append(&back_button);
    button_bar.append(&next_button);

    let content = gtk::Box::new(gtk::Orientation::Vertical, 0);
    let header = adw::HeaderBar::new();
    content.append(&header);
    content.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
    stack.set_vexpand(true);
    content.append(stack);
    content.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
    content.append(&button_bar);
    window.set_content(Some(&content));
    (back_button, next_button)
}
