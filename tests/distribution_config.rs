// Copyright (C) Jörg Schröder
//! The shipped distribution.toml is the reference every adopting
//! distribution copies — it must parse strictly and pass structural
//! validation at all times. A broken reference configuration shipping
//! in the repository is exactly the failure this test exists to catch.

use buri::config::types::DistributionConfig;

/// The reference configuration as shipped in data/.
const REFERENCE: &str = include_str!("../data/distribution.toml");

#[test]
fn reference_config_parses_and_validates() {
    let config: DistributionConfig =
        toml::from_str(REFERENCE).expect("reference distribution.toml must parse");

    assert_eq!(config.branding.distribution_name, "LieraOS");
    assert!(!config.drivers.is_empty(), "driver branches configured");
    // An empty kernel list is the honest state, not a failure: the
    // squashfs always carries the standard kernel, and variants only
    // exist when the distribution actually ships them. What must hold
    // is that every configured variant has a real source.
    for kernel in &config.kernels {
        assert!(
            !kernel.packages.is_empty() || kernel.medium_debs.is_some(),
            "kernel variant {} carries neither packages nor medium debs",
            kernel.id
        );
    }
    // Shipped software entries must name what deselection removes —
    // a shipped entry without remove packages is a lying checkbox.
    for category in &config.software_categories {
        for entry in &category.entries {
            if entry.shipped {
                assert!(
                    !entry.remove_packages.is_empty(),
                    "shipped entry {}.{} names no remove packages",
                    category.id,
                    entry.id
                );
            }
        }
    }
    assert!(
        !config.software_categories.is_empty(),
        "software categories configured"
    );

    // Every driver branch with detection vendors must carry lowercase
    // hex — sysfs reports lowercase, case drift silently breaks detect.
    for branch in &config.drivers {
        for vendor in &branch.detect_pci_vendors {
            assert!(
                vendor
                    .chars()
                    .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()),
                "branch {} vendor {} must be lowercase hex",
                branch.id,
                vendor
            );
        }
    }

    // Exclusive categories must not preselect more than one entry —
    // radio semantics cannot represent two defaults.
    for category in &config.software_categories {
        if matches!(category.mode, buri::config::types::CategoryMode::Exclusive) {
            let defaults = category.entries.iter().filter(|e| e.default).count();
            assert!(
                defaults <= 1,
                "exclusive category {} has {} default entries",
                category.id,
                defaults
            );
        }
    }
}
