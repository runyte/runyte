// SPDX-License-Identifier: MPL-2.0
use super::*;

fn entries(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
    pairs
        .iter()
        .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
        .collect()
}

fn keys(variables: &Variables, name: &str) -> Option<String> {
    variables
        .get(name)
        .map(|variable| variable.keys.to_string())
}

#[test]
fn a_name_is_an_upper_case_letter_then_letters_and_digits_and_no_key() {
    for name in ["Leader", "Window", "Git", "Tools2", "LspGoto"] {
        assert_eq!(check_name(name), Ok(()), "{name}");
    }
    for name in [
        "leader", "2Tools", "Git-menu", "Gît", "", "Space", "Enter", "F12", "Menu", "G",
    ] {
        assert!(check_name(name).is_err(), "{name}");
    }
    assert_eq!(check_name(&"A".repeat(32)), Ok(()));
    assert_eq!(
        check_name(&"A".repeat(33)),
        Err("a variable's name is at most 32 bytes".into())
    );
    assert_eq!(
        check_name("Space"),
        Err("Space is a key, so it cannot name a variable".into())
    );
}

#[test]
fn keys_are_whole_tokens_without_modifiers_on_variables() {
    assert_eq!(
        tokens("Leader g Ctrl-x"),
        Ok(vec![
            KeyToken::Variable("Leader".into()),
            KeyToken::Key(KeyStroke::parse("g").unwrap()),
            KeyToken::Key(KeyStroke::parse("Ctrl-x").unwrap()),
        ])
    );
    let variables = Variables::fallback();
    assert_eq!(
        variables.parse("Ctrl-Leader g"),
        Err(
            "Ctrl-Leader puts a modifier on Leader; a variable stands for whole keys and takes no modifier"
                .into()
        )
    );
    // A modifier on a word that names no variable is a key that cannot be read.
    assert_eq!(
        variables.parse("Ctrl-Nope"),
        Err("unknown key code \"Nope\"".into())
    );
    assert_eq!(tokens(""), Err("expected 1 through 8 keys".into()));
    assert_eq!(
        tokens("a b c d e f g h"),
        Ok(tokens("a b c d e f g h").unwrap())
    );
    assert_eq!(
        tokens("a b c d e f g h i"),
        Err("expected 1 through 8 keys".into())
    );
    // A spelling that is wrong for another reason says so as before.
    assert!(tokens("Shift-a").unwrap_err().contains("Shift-"));
}

#[test]
fn expansion_keeps_the_keys_as_written_and_bounds_the_total() {
    let variables = Variables::fallback()
        .layer(&entries(&[("Git", "Leader g")]), true)
        .0;
    let (sequence, authored) = variables.parse("Git  s").unwrap();
    assert_eq!(sequence.to_string(), "Space g s");
    assert_eq!(authored.unwrap().to_string(), "Git s");
    let (sequence, authored) = variables.parse("g s").unwrap();
    assert_eq!(sequence.to_string(), "g s");
    assert_eq!(authored, None);
    assert_eq!(
        variables.parse("Gti s"),
        Err("unknown key or variable \"Gti\"".into())
    );
    assert_eq!(
        variables.parse("Git a b c d e f g"),
        Err("Git a b c d e f g is more than 8 keys with its variables expanded".into())
    );
}

#[test]
fn an_override_moves_what_is_written_with_it_through_chains() {
    let preset = Variables::declared(&entries(&[
        ("Leader", "Space"),
        ("Window", "Ctrl-w"),
        ("Git", "Leader g"),
    ]))
    .unwrap();
    let (variables, errors) =
        preset.layer(&entries(&[("Leader", "Ctrl-x"), ("Tools", "F5")]), true);
    assert!(errors.is_empty(), "{errors:?}");
    assert_eq!(keys(&variables, "Git").as_deref(), Some("Ctrl-x g"));
    assert_eq!(keys(&variables, "Tools").as_deref(), Some("F5"));
    let git = variables.get("Git").unwrap();
    assert!(git.preset && !git.configured);
    assert!(variables.get("Leader").unwrap().preset);
    assert!(!variables.get("Tools").unwrap().preset);
    let authored = variables.parse("Git s").unwrap().1.unwrap();
    assert_eq!(
        variables.moved_by(&authored),
        BTreeSet::from([Arc::<str>::from("Leader")])
    );
    // Overriding the nested one moves it alone.
    let (variables, _) = preset.layer(&entries(&[("Git", "F2")]), true);
    assert_eq!(keys(&variables, "Leader").as_deref(), Some("Space"));
    assert_eq!(
        variables.moved_by(&variables.parse("Git s").unwrap().1.unwrap()),
        BTreeSet::from([Arc::<str>::from("Git")])
    );
}

#[test]
fn a_wrong_override_is_left_out_and_the_preset_value_kept() {
    let preset = Variables::fallback();
    let (variables, errors) = preset.layer(
        &entries(&[
            ("Window", "w"),
            ("Tools", "Leader t"),
            ("bad", "F3"),
            ("Missing", "Nowhere x"),
            ("Two", "Leader x"),
            ("Long", "Two a b c d e f g"),
            ("Twice", "Long"),
        ]),
        true,
    );
    assert_eq!(
        errors,
        [
            (
                "Window".into(),
                "Window cannot be an unmodified character, which would consume ordinary text input"
                    .into()
            ),
            (
                "bad".into(),
                "a variable's name starts with an upper-case letter and has only letters and digits"
                    .into()
            ),
            ("Missing".into(), "unknown variable \"Nowhere\"".into()),
            (
                "Long".into(),
                "Two a b c d e f g is more than 8 keys with its variables expanded".into()
            ),
            ("Twice".into(), "it uses Long, which was left out".into()),
        ]
    );
    assert_eq!(keys(&variables, "Leader").as_deref(), Some("Space"));
    assert_eq!(keys(&variables, "Window").as_deref(), Some("Ctrl-w"));
    // What used a restored variable follows the preset's value.
    assert_eq!(keys(&variables, "Tools").as_deref(), Some("Space t"));
    assert_eq!(keys(&variables, "Missing"), None);
}

#[test]
fn every_variable_of_a_cycle_is_reported() {
    let preset =
        Variables::declared(&entries(&[("Leader", "Space"), ("Git", "Leader g")])).unwrap();
    let (variables, errors) = preset.layer(
        &entries(&[
            ("Aa", "Bb"),
            ("Bb", "Aa"),
            ("Leader", "Git"),
            ("Cc", "Aa x"),
        ]),
        true,
    );
    assert_eq!(
        errors,
        [
            ("Aa".into(), "it uses itself: Aa uses Bb uses Aa".into()),
            ("Bb".into(), "it uses itself: Aa uses Bb uses Aa".into()),
            (
                "Leader".into(),
                "it uses itself: Git uses Leader uses Git".into()
            ),
            ("Cc".into(), "it uses Aa, which was left out".into()),
        ]
    );
    assert_eq!(keys(&variables, "Git").as_deref(), Some("Space g"));
}

/// Each name is resolved once a pass, so nesting that doubles the keys at
/// each step costs no more than the tokens written.
#[test]
fn hostile_nesting_is_resolved_in_work_linear_in_what_is_written() {
    let mut nested = vec![("V0".to_owned(), "a".to_owned())];
    for index in 1..MAX_VARIABLES {
        nested.push((
            format!("V{index}"),
            format!("V{} V{}", index - 1, index - 1),
        ));
    }
    let tokens: usize = nested
        .iter()
        .map(|(_, value)| value.split_whitespace().count())
        .sum();
    let fallback = Variables::fallback();
    WORK.with(|work| work.set(0));
    let (variables, errors) = fallback.layer(&nested, true);
    let work = WORK.with(std::cell::Cell::get);
    assert_eq!(keys(&variables, "V3").as_deref(), Some("a a a a a a a a"));
    assert_eq!(keys(&variables, "V4"), None);
    assert_eq!(errors.len(), MAX_VARIABLES - 4);
    assert!(work <= 4 * (tokens + 2), "{work} for {tokens} tokens");

    // A chain as long as the limit allows.
    let chain = (0..MAX_VARIABLES)
        .map(|index| {
            let value = if index == 0 {
                "F1".to_owned()
            } else {
                format!("C{}", index - 1)
            };
            (format!("C{index}"), value)
        })
        .collect::<Vec<_>>();
    WORK.with(|work| work.set(0));
    let (variables, errors) = fallback.layer(&chain, true);
    assert!(errors.is_empty());
    assert_eq!(keys(&variables, "C255").as_deref(), Some("F1"));
    assert!(WORK.with(std::cell::Cell::get) <= MAX_VARIABLES + 2);
}

/// A preset's variable written with another, as `LspGoto: Lsp g`, fails
/// when an override makes it too long. The override is left out for it, and
/// both keep the preset's keys.
#[test]
fn an_override_that_breaks_a_nested_preset_variable_is_left_out() {
    let preset = Variables::declared(&entries(&[
        ("Leader", "Space"),
        ("Lsp", "Leader l"),
        ("LspGoto", "Lsp g"),
    ]))
    .unwrap();
    let (variables, errors) = preset.layer(&entries(&[("Lsp", "a b c d e f g h")]), true);
    assert_eq!(
        errors,
        [(
            "Lsp".into(),
            "it leaves LspGoto without keys: Lsp g is more than 8 keys with its variables expanded"
                .into()
        )]
    );
    assert_eq!(keys(&variables, "Lsp").as_deref(), Some("Space l"));
    assert_eq!(keys(&variables, "LspGoto").as_deref(), Some("Space l g"));
    // Through an override of the outer one as well.
    let (variables, errors) = preset.layer(
        &entries(&[("Leader", "F12"), ("Lsp", "Leader a b c d e f g")]),
        true,
    );
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert_eq!(errors[0].0, "Lsp");
    assert_eq!(keys(&variables, "Leader").as_deref(), Some("F12"));
    assert_eq!(keys(&variables, "LspGoto").as_deref(), Some("F12 l g"));
}

#[test]
fn the_leader_may_be_several_keys_and_the_window_key_one() {
    let preset = Variables::fallback();
    let (variables, errors) =
        preset.layer(&entries(&[("Leader", "F1 F2"), ("Window", "F3 F4")]), true);
    assert_eq!(
        errors,
        [("Window".into(), "Window must be exactly one key".into())]
    );
    assert_eq!(
        variables.get("Leader").unwrap().keys,
        KeySequence::parse("F1 F2").unwrap()
    );
}
