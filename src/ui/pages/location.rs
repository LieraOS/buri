// Copyright (C) Jörg Schröder
//! The location page — timezone selection from the real zoneinfo
//! database on the live system. The vision asks for a world map as
//! in Calamares; the functional core is the continent/city dropdown
//! pair implemented here, fed by /usr/share/zoneinfo itself — never
//! a hand-copied list that could drift from the system's own truth.
//! The map widget is a tracked enhancement; the page as it stands
//! already decides the timezone completely.

use gtk4 as gtk;
use gtk4::prelude::*;

use crate::ui::pages::{notify_forward, ForwardNotify};
use crate::ui::state::SharedState;

/// One level of the zoneinfo hierarchy: region → zones.
fn load_regions() -> Vec<(String, Vec<String>)> {
    let base = std::path::Path::new("/usr/share/zoneinfo");
    let mut regions: Vec<(String, Vec<String>)> = Vec::new();
    let Ok(entries) = std::fs::read_dir(base) else {
        return regions;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        // Skip the meta directories that are not regions.
        if matches!(name.as_str(), "posix" | "right") {
            continue;
        }
        let mut zones: Vec<String> = Vec::new();
        if let Ok(children) = std::fs::read_dir(&path) {
            for child in children.flatten() {
                if child.path().is_file() {
                    zones.push(child.file_name().to_string_lossy().into_owned());
                }
            }
        }
        if !zones.is_empty() {
            zones.sort();
            regions.push((name, zones));
        }
    }
    regions.sort_by(|a, b| a.0.cmp(&b.0));
    regions
}

pub fn build(state: &SharedState, notify: ForwardNotify) -> gtk::Widget {
    let s = crate::ui::i18n::for_lang(state.borrow().ui_language.as_deref().unwrap_or("en"));
    let page = super::page_box(s.location_title, s.location_subtitle);

    let regions = std::rc::Rc::new(load_regions());
    if regions.is_empty() {
        let warning = gtk::Label::new(Some(s.location_no_database));
        warning.add_css_class("error");
        page.append(&warning);
        return page.upcast();
    }

    let region_model = gtk::StringList::new(&[]);
    for (region, _) in regions.iter() {
        region_model.append(region);
    }
    let region_dropdown = gtk::DropDown::new(Some(region_model), gtk::Expression::NONE);
    region_dropdown.set_size_request(380, -1);
    region_dropdown.set_halign(gtk::Align::Center);

    let city_model = gtk::StringList::new(&[]);
    let city_dropdown = gtk::DropDown::new(Some(city_model.clone()), gtk::Expression::NONE);
    city_dropdown.set_size_request(380, -1);
    city_dropdown.set_halign(gtk::Align::Center);

    // Selecting a region refills the city list; selecting a city
    // writes the timezone into the plan.
    let regions_for_region = regions.clone();
    let city_model_for_region = city_model.clone();
    let city_dropdown_for_region = city_dropdown.clone();
    let regions_for_city = regions.clone();
    let state_for_city = state.clone();

    let region_dropdown_for_city = region_dropdown.clone();
    city_dropdown.connect_selected_notify(move |dd| {
        let region_index = region_dropdown_for_city.selected() as usize;
        if let Some((region, zones)) = regions_for_city.get(region_index) {
            if let Some(city) = zones.get(dd.selected() as usize) {
                let zone = format!("{region}/{city}");
                state_for_city.borrow_mut().timezone = Some(zone);
                notify_forward(&notify);
            }
        }
    });

    region_dropdown.connect_selected_notify(move |rd| {
        while city_model_for_region.n_items() > 0 {
            city_model_for_region.remove(0);
        }
        if let Some((_, zones)) = regions_for_region.get(rd.selected() as usize) {
            for zone in zones {
                city_model_for_region.append(zone);
            }
        }
        // The refill resets the selection to the first city, which
        // fires the city handler and writes the zone — no stale state.
        city_dropdown_for_region.set_selected(0);
    });

    // Prefill: the state's existing decision first — language rebuilds
    // and back-navigation must restore the user's choice, not reset it.
    // Otherwise Europe, since most of the live systems this first
    // ships on sit there. The selection must exist either way.
    let existing = state.borrow().timezone.clone();
    let prefill_region = existing
        .as_deref()
        .and_then(|tz| tz.split('/').next().map(str::to_string));
    let region_index = prefill_region
        .as_deref()
        .and_then(|want| regions.iter().position(|(r, _)| r == want))
        .or_else(|| regions.iter().position(|(r, _)| r == "Europe"))
        .unwrap_or(0);
    region_dropdown.set_selected(region_index as u32);

    // The city prefill follows the same rule: a stored timezone's city
    // part wins over the alphabetical first.
    if let Some(tz) = existing.as_deref() {
        if let Some((region, city)) = tz.split_once('/') {
            if let Some((r, zones)) = regions.iter().find(|(r, _)| *r == region) {
                let _ = r;
                if let Some(pos) = zones.iter().position(|z| z == city) {
                    city_dropdown.set_selected(pos as u32);
                }
            }
        }
    }

    let region_row = centered_row(s.location_region, &region_dropdown);
    let city_row = centered_row(s.location_city, &city_dropdown);
    page.append(&region_row);
    page.append(&city_row);
    page.upcast()
}

fn centered_row(label: &str, widget: &impl gtk::prelude::IsA<gtk::Widget>) -> gtk::Box {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    row.set_halign(gtk::Align::Center);
    let label = gtk::Label::new(Some(label));
    label.set_size_request(70, -1);
    label.set_halign(gtk::Align::End);
    row.append(&label);
    row.append(widget);
    row
}

pub fn forward_allowed(state: &SharedState) -> bool {
    state.borrow().timezone.is_some()
}

pub fn commit(state: &SharedState) -> bool {
    state.borrow().timezone.is_some()
}
