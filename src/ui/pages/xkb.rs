// Copyright (C) Jörg Schröder
//! xkb registry access — the real keyboard layout inventory of the
//! system, parsed from /usr/share/X11/xkb/rules/evdev.xml. Never a
//! curated hardcoded list: an installer that decides which languages
//! its users may type in has failed before it started.

use serde::Deserialize;

/// One layout with its variants as the registry knows them.
#[derive(Debug, Clone)]
pub struct Layout {
    /// xkb layout name, e.g. "de".
    pub name: String,
    /// Human-readable description, e.g. "German".
    pub description: String,
    /// Variant names, e.g. "nodeadkeys".
    pub variants: Vec<(String, String)>,
}

#[derive(Debug, Deserialize)]
struct XkbConfig {
    #[serde(rename = "layoutList", default)]
    layout_list: LayoutList,
}

#[derive(Debug, Deserialize, Default)]
struct LayoutList {
    #[serde(rename = "layout", default)]
    layouts: Vec<LayoutEntry>,
}

#[derive(Debug, Deserialize)]
struct LayoutEntry {
    #[serde(rename = "configItem", default)]
    config_item: ConfigItem,
    #[serde(rename = "variantList", default)]
    variant_list: VariantList,
}

#[derive(Debug, Deserialize, Default)]
struct ConfigItem {
    #[serde(default)]
    name: String,
    #[serde(default)]
    description: String,
}

#[derive(Debug, Deserialize, Default)]
struct VariantList {
    #[serde(rename = "variant", default)]
    variants: Vec<VariantEntry>,
}

#[derive(Debug, Deserialize)]
struct VariantEntry {
    #[serde(rename = "configItem", default)]
    config_item: ConfigItem,
}

/// Parse the system xkb registry — the complete layout inventory.
/// Failure yields an empty list and the keyboard page shows its own
/// honest empty state rather than pretending choices exist.
pub fn load_layouts() -> Vec<Layout> {
    let path = "/usr/share/X11/xkb/rules/evdev.xml";
    let content = match std::fs::read_to_string(path) {
        Ok(c) => c,
        Err(_) => return Vec::new(),
    };
    let parsed: Result<XkbConfig, _> = quick_xml::de::from_str(&content);
    match parsed {
        Ok(config) => {
            let mut layouts: Vec<Layout> = config
                .layout_list
                .layouts
                .into_iter()
                .map(|entry| Layout {
                    name: entry.config_item.name.clone(),
                    description: entry.config_item.description.clone(),
                    variants: entry
                        .variant_list
                        .variants
                        .into_iter()
                        .map(|v| {
                            (
                                v.config_item.name.clone(),
                                v.config_item.description.clone(),
                            )
                        })
                        .collect(),
                })
                .filter(|l| !l.name.is_empty())
                .collect();
            layouts.sort_by(|a, b| a.description.cmp(&b.description));
            layouts
        }
        Err(_) => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    //! The registry parse is infrastructure the whole keyboard step
    //! stands on — it must be proven, not hoped for.

    #[test]
    fn real_registry_yields_real_layouts() {
        let layouts = super::load_layouts();
        assert!(
            layouts.len() > 50,
            "a real xkb registry carries far more than 50 layouts — got {}",
            layouts.len()
        );
        // German must exist with its well-known variants — the Z/Y
        // reality the whole flow ordering is built around.
        let german = layouts
            .iter()
            .find(|l| l.name == "de")
            .expect("german layout exists in every xkb registry");
        assert_eq!(german.description, "German");
        assert!(
            german.variants.iter().any(|(name, _)| name == "nodeadkeys"),
            "german carries nodeadkeys in every xkb registry"
        );
    }
}
