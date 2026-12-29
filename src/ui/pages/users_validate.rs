// Copyright (C) Jörg Schröder
//! Validation for the users page — the pure rules, separated from
//! the widget wiring so they can be unit-tested without a display.
//! The same rules the plan validation enforces on the wire, applied
//! here so the user cannot navigate past a broken account.

/// Validate every input set — the same rules the plan validation
/// enforces on the wire, applied here so the user cannot navigate
/// past a broken account. Returns all users and the optional root
/// password on success.
#[allow(clippy::too_many_arguments)]
pub fn validate_users(
    s: &'static crate::ui::i18n::Strings,
    name: &str,
    full: &str,
    pass: &str,
    confirm: &str,
    sudo: bool,
    additional: &[(String, String, String, bool)],
    root_wanted: bool,
    root_pass: &str,
    root_confirm: &str,
) -> Result<(Vec<buri::plan::types::UserPlan>, Option<String>), String> {
    if name.is_empty() {
        return Err(String::new());
    }
    if full.contains(':') {
        return Err(s.users_err_colon.into());
    }
    if pass.len() < 4 {
        return Err(if pass.is_empty() {
            String::new()
        } else {
            s.users_err_password_short.into()
        });
    }
    if pass != confirm {
        return Err(s.users_err_passwords_mismatch.into());
    }

    let mut users = vec![buri::plan::types::UserPlan {
        name: name.to_string(),
        full_name: full.to_string(),
        password: pass.to_string(),
        sudo,
        primary: true,
    }];

    // Every additional card must be complete and consistent — a card
    // the user added is a stated intention, and dropping it silently
    // would install something other than what the summary shows.
    for (aname, apass, aconfirm, asudo) in additional {
        if aname.is_empty() {
            return Err(s.users_err_additional_incomplete.into());
        }
        if users.iter().any(|u| u.name == *aname) {
            return Err(crate::ui::i18n::fill(
                s.users_err_name_twice,
                &[("name", aname)],
            ));
        }
        if apass.len() < 4 {
            return Err(crate::ui::i18n::fill(
                s.users_err_additional_password,
                &[("name", aname)],
            ));
        }
        if apass != aconfirm {
            return Err(crate::ui::i18n::fill(
                s.users_err_additional_mismatch,
                &[("name", aname)],
            ));
        }
        users.push(buri::plan::types::UserPlan {
            name: aname.clone(),
            full_name: String::new(),
            password: apass.clone(),
            sudo: *asudo,
            primary: false,
        });
    }

    if root_wanted {
        if root_pass.len() < 4 {
            return Err(s.users_err_root_short.into());
        }
        if root_pass != root_confirm {
            return Err(s.users_err_root_mismatch.into());
        }
    }

    Ok((
        users,
        if root_wanted {
            Some(root_pass.to_string())
        } else {
            None
        },
    ))
}

#[cfg(test)]
mod tests {
    use super::validate_users;
    use crate::ui::i18n::for_lang;

    fn en() -> &'static crate::ui::i18n::Strings {
        for_lang("en")
    }

    #[test]
    fn primary_only_valid() {
        let (users, root) = validate_users(
            en(),
            "alice",
            "Alice A",
            "secret1",
            "secret1",
            true,
            &[],
            false,
            "",
            "",
        )
        .expect("valid primary must pass");
        assert_eq!(users.len(), 1);
        assert!(users[0].primary);
        assert_eq!(root, None);
    }

    #[test]
    fn duplicate_login_names_are_rejected() {
        let additional = vec![(
            "bob".to_string(),
            "pass123".to_string(),
            "pass123".to_string(),
            false,
        )];
        let outcome = validate_users(
            en(),
            "bob",
            "Bob",
            "secret1",
            "secret1",
            true,
            &additional,
            false,
            "",
            "",
        );
        assert!(outcome.is_err());
    }

    #[test]
    fn twenty_additional_users_all_pass() {
        // The vision's explicit stress: even twenty accounts must
        // install — validation must not cap the count anywhere.
        let additional: Vec<_> = (0..20)
            .map(|i| {
                (
                    format!("user{i}"),
                    "pass1234".to_string(),
                    "pass1234".to_string(),
                    i % 2 == 0,
                )
            })
            .collect();
        let (users, _) = validate_users(
            en(),
            "primary",
            "P",
            "secret1",
            "secret1",
            true,
            &additional,
            false,
            "",
            "",
        )
        .expect("twenty additional users must validate");
        assert_eq!(users.len(), 21);
    }

    #[test]
    fn half_filled_card_blocks() {
        let additional = vec![(String::new(), String::new(), String::new(), false)];
        let outcome = validate_users(
            en(),
            "alice",
            "A",
            "secret1",
            "secret1",
            true,
            &additional,
            false,
            "",
            "",
        );
        assert!(outcome.is_err());
    }

    #[test]
    fn root_requires_matching_passwords_when_wanted() {
        let outcome = validate_users(
            en(),
            "alice",
            "A",
            "secret1",
            "secret1",
            true,
            &[],
            true,
            "rootpass",
            "different",
        );
        assert!(outcome.is_err());
        let (_, root) = validate_users(
            en(),
            "alice",
            "A",
            "secret1",
            "secret1",
            true,
            &[],
            true,
            "rootpass",
            "rootpass",
        )
        .expect("matching root passwords must pass");
        assert_eq!(root.as_deref(), Some("rootpass"));
    }
}
