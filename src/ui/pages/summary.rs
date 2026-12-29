// Copyright (C) Jörg Schröder
//! The summary page — the complete truth of what is about to happen,
//! confirmed by the user before anything destructive runs. Never a
//! formality: this page is the last moment the plan is just data.

use gtk4 as gtk;
use gtk4::prelude::*;

use buri::config::types::DistributionConfig;

use crate::ui::state::SharedState;

pub fn build(state: &SharedState, config: &DistributionConfig) -> gtk::Widget {
    let s = crate::ui::i18n::for_lang(state.borrow().ui_language.as_deref().unwrap_or("en"));
    let page = super::page_box(s.summary_title, s.summary_subtitle);

    let text = gtk::Label::new(None);
    text.set_halign(gtk::Align::Start);
    text.set_wrap(true);
    text.set_selectable(true);

    // Refresh the text every time the page becomes visible — the
    // label reads live state, no staleness possible.
    let state_for_draw = state.clone();
    let text_for_draw = text.clone();
    let config_for_draw = config.clone();
    text.connect_realize(move |_| {
        text_for_draw.set_text(&render_summary(&state_for_draw, &config_for_draw));
    });
    // Also render immediately — realize may already have passed.
    text.set_text(&render_summary(state, config));

    let scroll = gtk::ScrolledWindow::new();
    scroll.set_child(Some(&text));
    scroll.set_vexpand(true);
    scroll.set_min_content_height(280);
    page.append(&scroll);
    page.upcast()
}

/// Render the plan as the user faces it — complete and plain. Every
/// decision the wizard asked for appears exactly once, in the order
/// the pages asked it; a decision the distribution never offered does
/// not appear at all. This completeness is the page's entire purpose:
/// what is not written here does not happen, what is written here
/// does.
fn render_summary(state: &SharedState, config: &DistributionConfig) -> String {
    let st = state.borrow();
    let s = crate::ui::i18n::for_lang(st.ui_language.as_deref().unwrap_or("en"));
    let yes = s.summary_yes;
    let no = s.summary_no;
    let mut out = String::new();
    out.push_str(&crate::ui::i18n::fill(
        s.summary_language,
        &[("lang", st.ui_language.as_deref().unwrap_or("—"))],
    ));
    out.push_str(&crate::ui::i18n::fill(
        s.summary_timezone,
        &[("tz", st.timezone.as_deref().unwrap_or("—"))],
    ));
    if let Some(kbd) = &st.keyboard {
        out.push_str(&crate::ui::i18n::fill(
            s.summary_keyboard,
            &[("layout", &kbd.layout), ("variant", &kbd.variant)],
        ));
    }
    if st.network_configured {
        out.push_str(s.summary_network_carried);
    } else {
        out.push_str(s.summary_network_none);
    }
    for user in &st.users {
        out.push_str(&crate::ui::i18n::fill(
            s.summary_user,
            &[
                ("name", &user.name),
                ("full", &user.full_name),
                ("sudo", if user.sudo { yes } else { no }),
            ],
        ));
    }
    out.push_str(&crate::ui::i18n::fill(
        s.summary_root,
        &[("value", if st.root_password.is_some() { yes } else { no })],
    ));

    // Drivers — a decision only where the distribution offers one.
    if !config.drivers.is_empty() {
        match &st.driver_branch {
            Some(id) => {
                let label = config
                    .drivers
                    .iter()
                    .find(|b| &b.id == id)
                    .map(|b| b.label.as_str())
                    .unwrap_or(id.as_str());
                let template = if st.driver_autodetect {
                    s.summary_drivers_auto
                } else {
                    s.summary_drivers_chosen
                };
                out.push_str(&crate::ui::i18n::fill(template, &[("label", label)]));
            }
            None => out.push_str(s.summary_drivers_none),
        }
    }

    // Kernel — same rule: a choice only where one was offered.
    if !config.kernels.is_empty() {
        match &st.kernel_variant {
            Some(id) => {
                let label = config
                    .kernels
                    .iter()
                    .find(|v| &v.id == id)
                    .map(|v| v.label.as_str())
                    .unwrap_or(id.as_str());
                out.push_str(&crate::ui::i18n::fill(
                    s.summary_kernel_chosen,
                    &[("label", label)],
                ));
            }
            None => out.push_str(s.summary_kernel_live),
        }
    }

    // Software — the subtraction model in user-facing labels: shipped
    // and deselected is REMOVED, non-shipped and selected is ADDED.
    // Resolved through the same config the orchestration resolves
    // through, so the summary can never promise a different run.
    if !config.software_categories.is_empty() {
        let mut removed: Vec<&str> = Vec::new();
        let mut added: Vec<&str> = Vec::new();
        for category in &config.software_categories {
            for entry in &category.entries {
                let selected = st
                    .software_selection
                    .as_ref()
                    .is_some_and(|sel| sel.contains(&(category.id.clone(), entry.id.clone())));
                if entry.shipped && !selected {
                    removed.push(entry.label.as_str());
                } else if !entry.shipped && selected {
                    added.push(entry.label.as_str());
                }
            }
        }
        if removed.is_empty() && added.is_empty() {
            out.push_str(s.summary_sw_untouched);
        } else {
            if !removed.is_empty() {
                out.push_str(&crate::ui::i18n::fill(
                    s.summary_sw_removed,
                    &[("entries", &removed.join(", "))],
                ));
            }
            if !added.is_empty() {
                out.push_str(&crate::ui::i18n::fill(
                    s.summary_sw_added,
                    &[("entries", &added.join(", "))],
                ));
            }
        }
    }

    // The update pass — rendered exactly under the same conjunction
    // the orchestration resolves: the distribution offers the choice
    // AND the user kept it.
    if config.install.offer_updates {
        if st.install_updates {
            out.push_str(s.summary_updates_yes);
        } else {
            out.push_str(s.summary_updates_no);
        }
    }

    out.push('\n');
    if let Some(disk) = &st.target_disk {
        out.push_str(&crate::ui::i18n::fill(
            s.summary_erased,
            &[
                ("disk", disk),
                (
                    "encryption",
                    if st.encrypt {
                        s.summary_encryption_luks
                    } else {
                        no
                    },
                ),
            ],
        ));
    } else {
        out.push_str(s.summary_no_disk);
    }
    out.push_str(&format!("\n{}", s.summary_erase_warning));
    out
}

#[cfg(test)]
mod tests {
    //! The summary is the last moment the plan is just data — a line
    //! missing here is a decision the user never sees executed. These
    //! tests render against the REAL reference distribution config
    //! and prove every decision area appears, the subtraction model
    //! names its victims, and what the distribution never offered
    //! stays silent.

    use std::cell::RefCell;
    use std::rc::Rc;

    use buri::config::types::DistributionConfig;
    use buri::plan::types::{KeyboardPlan, UserPlan};

    use super::render_summary;
    use crate::ui::state::WizardState;

    /// The reference configuration as shipped in data/ — the same
    /// truth the config validation test pins.
    const REFERENCE: &str = include_str!("../../../data/distribution.toml");

    fn reference_config() -> DistributionConfig {
        toml::from_str(REFERENCE).expect("reference config parses")
    }

    fn state_with(selection: &[(&str, &str)]) -> crate::ui::state::SharedState {
        let mut st = WizardState::default();
        st.ui_language = Some("en".into());
        st.timezone = Some("Europe/Berlin".into());
        st.keyboard = Some(KeyboardPlan {
            layout: "de".into(),
            variant: "nodeadkeys".into(),
        });
        st.network_configured = true;
        st.users = vec![UserPlan {
            name: "joerg".into(),
            full_name: "Jörg".into(),
            password: "x".into(),
            sudo: true,
            primary: true,
        }];
        st.driver_branch = Some("nvidia-current".into());
        st.driver_autodetect = false;
        st.target_disk = Some("/dev/sda".into());
        st.encrypt = true;
        st.install_updates = true;
        let mut sel = std::collections::HashSet::new();
        for (cat, entry) in selection {
            sel.insert((cat.to_string(), entry.to_string()));
        }
        st.software_selection = Some(sel);
        Rc::new(RefCell::new(st))
    }

    /// The shipped-default selection of the reference config — what
    /// the software page seeds on first visit.
    fn default_selection() -> Vec<(String, String)> {
        reference_config()
            .software_categories
            .iter()
            .flat_map(|cat| {
                cat.entries
                    .iter()
                    .filter(|e| e.shipped)
                    .map(|e| (cat.id.clone(), e.id.clone()))
                    .collect::<Vec<_>>()
            })
            .collect()
    }

    #[test]
    fn every_decision_area_appears() {
        // Steam deselected (shipped — the subtraction victim), Heroic
        // selected (non-shipped — the addition), everything else at
        // the shipped defaults.
        let owned = default_selection();
        let mut selection: Vec<(&str, &str)> = owned
            .iter()
            .map(|(c, e)| (c.as_str(), e.as_str()))
            .collect();
        selection.retain(|(_, e)| *e != "steam");
        selection.push(("games", "heroic"));
        let text = render_summary(&state_with(&selection), &reference_config());

        assert!(
            text.contains("Timezone: Europe/Berlin"),
            "timezone line:\n{text}"
        );
        assert!(
            text.contains("configured connections move into the installation"),
            "network carryover line:\n{text}"
        );
        assert!(
            text.contains("NVIDIA GeForce RTX 20-series or newer"),
            "driver label resolved through config:\n{text}"
        );
        assert!(
            !text.contains("(automatic detection)"),
            "manual choice must not wear the auto badge:\n{text}"
        );
        assert!(
            text.contains("REMOVED because deselected: Steam"),
            "the subtraction victim named:\n{text}"
        );
        assert!(
            text.contains("Additionally installed: Heroic Games Launcher"),
            "the addition named:\n{text}"
        );
        assert!(
            text.contains("System updates: pulled in during installation"),
            "update pass line:\n{text}"
        );
        // The reference config ships no kernel variants — the choice
        // never existed, so the summary stays silent about it.
        assert!(
            !text.contains("Kernel:"),
            "no kernel line without kernel choices:\n{text}"
        );
    }

    #[test]
    fn untouched_selection_renders_as_tested() {
        let owned = default_selection();
        let selection: Vec<(&str, &str)> = owned
            .iter()
            .map(|(c, e)| (c.as_str(), e.as_str()))
            .collect();
        let text = render_summary(&state_with(&selection), &reference_config());
        assert!(
            text.contains("exactly as tested — nothing removed, nothing added"),
            "untouched line:\n{text}"
        );
        assert!(!text.contains("REMOVED"), "no phantom removal:\n{text}");
    }

    #[test]
    fn autodetected_driver_wears_the_badge() {
        let shared = state_with(&[]);
        shared.borrow_mut().driver_autodetect = true;
        let text = render_summary(&shared, &reference_config());
        assert!(
            text.contains("(automatic detection)"),
            "auto badge present:\n{text}"
        );
    }

    #[test]
    fn no_driver_detection_means_open_drivers_line() {
        let shared = state_with(&[]);
        {
            let mut st = shared.borrow_mut();
            st.driver_branch = None;
            st.driver_autodetect = true;
        }
        let text = render_summary(&shared, &reference_config());
        assert!(
            text.contains("open drivers you tested"),
            "open-drivers line:\n{text}"
        );
    }

    #[test]
    fn skipped_network_and_updates_render_their_negative_truth() {
        let shared = state_with(&[]);
        {
            let mut st = shared.borrow_mut();
            st.network_configured = false;
            st.install_updates = false;
        }
        let text = render_summary(&shared, &reference_config());
        assert!(
            text.contains("no configured connections carried over"),
            "negative network line:\n{text}"
        );
        assert!(
            text.contains("System updates: skipped"),
            "negative updates line:\n{text}"
        );
    }
}
