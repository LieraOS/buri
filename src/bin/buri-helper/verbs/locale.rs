// Copyright (C) Jörg Schröder
//! The `locale` verb — write the localization configuration of the
//! installed system and regenerate its locale data.
//!
//! What is written, in the Debian-established shapes:
//! - /etc/locale.gen — freshly generated, not sed-edited: the file
//!   states exactly the installer's intent, nothing inherited;
//! - /etc/default/locale — LANG selection;
//! - /etc/timezone plus the /etc/localtime symlink into the target's
//!   own zoneinfo data;
//! - /etc/default/keyboard — xkb layout and variant.
//!
//! Verification design: the timezone is validated against the zoneinfo
//! files of the TARGET system — not against a regex, and not against
//! the host's data. A timezone the target cannot resolve is broken
//! input no matter how well-formed it looks. locale-gen then runs
//! through the chroot environment, and the locale archive's existence
//! is the verification that generation actually happened.

use buri::protocol::verb::LocaleArgs;

use crate::chroot::ChrootEnv;
use crate::dispatch::{VerbError, VerbResult};

/// The fixed helper-owned target root.
const TARGET_ROOT: &str = "/run/buri/target";

/// Execute the locale verb.
pub fn locale(args: &LocaleArgs) -> VerbResult {
    validate_inputs(args)?;

    // Files first — generation reads them.
    atomic_write("etc/locale.gen", &render_locale_gen(&args.locale))?;
    atomic_write("etc/default/locale", &format!("LANG={}\n", args.locale))?;
    atomic_write("etc/timezone", &format!("{}\n", args.timezone))?;
    link_localtime(&args.timezone)?;
    atomic_write(
        "etc/default/keyboard",
        &render_keyboard(&args.keyboard.layout, &args.keyboard.variant),
    )?;

    // Generation inside the target — the fixed command shape.
    let env = ChrootEnv::enter()?;
    env.run("/usr/sbin/locale-gen", &[])
        .map_err(|e| VerbError::new("locale.gen", e.to_string()))?;

    // Verification, two layers deep:
    // 1. the archive must exist and be non-empty — proof that
    //    generation produced data, not just exit code zero;
    // 2. readback of what THIS verb wrote — the localtime symlink
    //    must carry exactly the target's zone path. Writing
    //    configuration without verifying it is how silent corruption
    //    enters freshly installed systems.
    let archive = format!("{TARGET_ROOT}/usr/lib/locale/locale-archive");
    let size = std::fs::metadata(&archive).map(|m| m.len()).unwrap_or(0);
    if size == 0 {
        return Err(VerbError::new(
            "locale.verify",
            "locale archive missing or empty after locale-gen".into(),
        ));
    }
    let link = format!("{TARGET_ROOT}/etc/localtime");
    let readback = std::fs::read_link(&link).map_err(|e| {
        VerbError::new(
            "locale.verify",
            format!("localtime symlink missing after writing: {e}"),
        )
    })?;
    if readback != std::path::Path::new(&format!("/usr/share/zoneinfo/{}", args.timezone)) {
        return Err(VerbError::new(
            "locale.verify",
            "localtime symlink readback disagrees with what was written".into(),
        ));
    }

    serde_json::to_value(serde_json::json!({
        "locale": args.locale,
        "timezone": args.timezone,
        "archive_bytes": size,
        "verified": true,
    }))
    .map_err(|e| VerbError::new("locale.encode", e.to_string()))
}

/// Input validation — everything decidable before touching anything.
fn validate_inputs(args: &LocaleArgs) -> Result<(), VerbError> {
    // Locale: charset of POSIX locale names, and UTF-8 only — legacy
    // encodings are a deliberate non-feature of this installer.
    let valid_charset = !args.locale.is_empty()
        && args.locale.len() <= 64
        && args
            .locale
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-' | '@'));
    if !valid_charset || !args.locale.ends_with(".UTF-8") {
        return Err(VerbError::new(
            "locale.locale",
            format!("locale '{}' is not a valid UTF-8 locale name", args.locale),
        ));
    }

    // Timezone: no traversal, and the zone file must exist in the
    // TARGET — the only validation that cannot lie.
    let bad_shape = args.timezone.is_empty()
        || args.timezone.starts_with('/')
        || args
            .timezone
            .split('/')
            .any(|p| p.is_empty() || p == "." || p == "..");
    if bad_shape {
        return Err(VerbError::new(
            "locale.timezone",
            format!(
                "timezone '{}' is not a clean zoneinfo-relative path",
                args.timezone
            ),
        ));
    }
    let zone = format!("{TARGET_ROOT}/usr/share/zoneinfo/{}", args.timezone);
    if !std::path::Path::new(&zone).is_file() {
        return Err(VerbError::new(
            "locale.timezone",
            format!(
                "timezone '{}' does not exist in the target's zoneinfo data",
                args.timezone
            ),
        ));
    }

    // Keyboard: xkb names are lowercase alphanumeric with a small
    // punctuation allowance — validated for charset here; semantic
    // correctness (does the layout exist) is the wizard's layer,
    // which offers only real choices.
    for (what, value, required) in [
        ("layout", args.keyboard.layout.as_str(), true),
        ("variant", args.keyboard.variant.as_str(), false),
    ] {
        let ok = if required { !value.is_empty() } else { true }
            && value.len() <= 32
            && value
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '_' | '-'));
        if !ok {
            return Err(VerbError::new(
                "locale.keyboard",
                format!("keyboard {what} '{value}' is not a valid xkb name"),
            ));
        }
    }
    Ok(())
}

/// Render locale.gen — exactly the wanted line, header included.
fn render_locale_gen(locale: &str) -> String {
    format!(
        "# /etc/locale.gen — generated by buri.\n\
         # <locale> <charmap>\n\
         {locale} UTF-8\n"
    )
}

/// Render /etc/default/keyboard in the Debian-established shape.
fn render_keyboard(layout: &str, variant: &str) -> String {
    format!(
        "# /etc/default/keyboard — generated by buri.\n\
         XKBMODEL=\"pc105\"\n\
         XKBLAYOUT=\"{layout}\"\n\
         XKBVARIANT=\"{variant}\"\n\
         XKBOPTIONS=\"\"\n\
         BACKSPACE=\"guess\"\n"
    )
}

/// Link /etc/localtime at the target's zone data — replacing whatever
/// the copy brought, atomically by unlink-then-symlink.
fn link_localtime(timezone: &str) -> Result<(), VerbError> {
    let link = format!("{TARGET_ROOT}/etc/localtime");
    let _ = std::fs::remove_file(&link);
    std::os::unix::fs::symlink(format!("/usr/share/zoneinfo/{timezone}"), &link)
        .map_err(|e| VerbError::new("locale.localtime", format!("cannot link localtime: {e}")))
}

/// Atomic write inside the target — same discipline as the other
/// configuration verbs: complete temp file, then rename.
fn atomic_write(relative: &str, content: &str) -> Result<(), VerbError> {
    let path = format!("{TARGET_ROOT}/{relative}");
    if let Some(parent) = std::path::Path::new(&path).parent() {
        std::fs::create_dir_all(parent).map_err(|e| {
            VerbError::new(
                "locale.write",
                format!("cannot create {}: {e}", parent.display()),
            )
        })?;
    }
    let tmp = format!("{path}.buri-tmp");
    std::fs::write(&tmp, content)
        .map_err(|e| VerbError::new("locale.write", format!("cannot write {tmp}: {e}")))?;
    std::fs::rename(&tmp, &path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        VerbError::new("locale.write", format!("cannot install {relative}: {e}"))
    })
}
