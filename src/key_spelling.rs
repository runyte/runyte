// SPDX-License-Identifier: MPL-2.0

//! Resolves authored key markers against one active keymap.

use std::collections::{HashMap, HashSet};
use std::ops::Range;

use crate::command::Mode;
use crate::input::KeyStroke;
use crate::keymap::{
    Binding, BindingAvailability, BindingRole, BindingScope, KeySequence, Keymap, default_keymap,
};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ResolvedText {
    pub text: String,
    /// Character ranges occupied by resolved key spellings.
    pub substitutions: Vec<Range<usize>>,
}

pub(crate) mod actionable {
    pub const COMPARE_DISK: &str = "{binding:Space b d}";
    pub const RELOAD: &str = "{binding:Space r}";
    pub const HELP: &str = "{binding:Space ?}";
    pub const MACRO_RECORD: &str = "{binding:Space m m}";
    pub const WORKTREE_MANAGER: &str = "{binding:Space g w}";
    pub const FILE_RELOAD_NOTE: &str = "{binding:Space b d} compares without discarding changes.";
    pub const STALE_SAVE: &str = "file changed on disk; {binding:Space b d} compares, {binding:Space r} reloads, and :write! replaces it";
    pub const STARTUP_HELP: &str = ":? or {binding:Space ?} for help";
    pub const MARKDOWN_SOURCE: &str = "rendered Markdown; {binding:?} returns to the source";

    #[cfg(test)]
    pub const ALL: &[&str] = &[
        COMPARE_DISK,
        RELOAD,
        HELP,
        MACRO_RECORD,
        WORKTREE_MANAGER,
        FILE_RELOAD_NOTE,
        STALE_SAVE,
        STARTUP_HELP,
        MARKDOWN_SOURCE,
    ];
}

const MARKER_KINDS: [&str; 5] = ["key:", "binding:", "prefix:", "literal-key:", "ui:"];

/// Makes text from outside Runyte, such as a plugin's help or labels, pass
/// through [`resolve_with_map`] unchanged. Only a brace that would open a
/// marker needs doubling; every other brace is already literal.
pub(crate) fn escape_markers(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for (at, character) in text.char_indices() {
        if character == '{'
            && MARKER_KINDS
                .iter()
                .any(|kind| text[at + 1..].starts_with(kind))
        {
            escaped.push('{');
        }
        escaped.push(character);
    }
    escaped
}

pub fn resolve(template: &str, keymap: &Keymap) -> Result<ResolvedText, String> {
    resolve_with_map(template, keymap).map(|(resolved, _)| resolved)
}

pub(crate) fn resolve_with_map(
    template: &str,
    keymap: &Keymap,
) -> Result<(ResolvedText, Vec<usize>), String> {
    let mut first = None;
    let resolved = resolve_into(template, keymap, &mut |error| {
        first.get_or_insert(error);
    });
    match first {
        Some(error) => Err(error),
        None => Ok(resolved),
    }
}

/// [`resolve_with_map`] for a page shown to a person, which never fails: a
/// marker that does not resolve is shown as it is written. Runyte escapes the
/// text people and plugins write, so only Runyte's own markers are read; with
/// a built-in keymap every one of them must resolve, which debug builds check.
pub(crate) fn resolve_leniently(template: &str, keymap: &Keymap) -> (ResolvedText, Vec<usize>) {
    #[cfg(test)]
    let built_in = STRICT.get()
        || [false, true]
            .into_iter()
            .any(|fast| std::ptr::eq(keymap, &*crate::keymap::keymap_for(fast)));
    #[cfg(not(test))]
    let built_in = [false, true]
        .into_iter()
        .any(|fast| std::ptr::eq(keymap, &*crate::keymap::keymap_for(fast)));
    resolve_into(template, keymap, &mut |error| {
        debug_assert!(!built_in, "a built-in key marker did not resolve: {error}");
    })
}

/// The text of `template` with every marker resolved, or `None` when one
/// names an action or a prefix the keymap leaves unbound.
pub(crate) fn resolve_bound(template: &str, keymap: &Keymap) -> Option<String> {
    let mut failed = false;
    let text = resolve_into(template, keymap, &mut |_| failed = true)
        .0
        .text;
    (!failed && !text.contains("[unbound")).then_some(text)
}

/// The text of [`resolve_leniently`].
pub(crate) fn resolve_text(template: &str, keymap: &Keymap) -> String {
    resolve_leniently(template, keymap).0.text
}

/// Resolves the markers of `template`, telling `failed` of each that does
/// not resolve and keeping it as it is written.
fn resolve_into(
    template: &str,
    keymap: &Keymap,
    failed: &mut dyn FnMut(String),
) -> (ResolvedText, Vec<usize>) {
    let mut text = String::new();
    let mut substitutions = Vec::new();
    let mut offsets = vec![0; template.chars().count() + 1];
    let mut at = 0;
    let mut source_character = 0;
    let mut output_character = 0;
    let mut views = Views::new(keymap);
    while at < template.len() {
        offsets[source_character] = output_character;
        let rest = &template[at..];
        if [
            "{{key:",
            "{{binding:",
            "{{prefix:",
            "{{literal-key:",
            "{{ui:",
        ]
        .iter()
        .any(|prefix| rest.starts_with(prefix))
        {
            text.push('{');
            output_character += 1;
            source_character += 2;
            offsets[source_character - 1] = output_character - 1;
            offsets[source_character] = output_character;
            at += 2;
            continue;
        }
        if rest.starts_with('{')
            && let Some(kind) = MARKER_KINDS
                .into_iter()
                .find(|kind| rest[1..].starts_with(kind))
        {
            let spelling = match rest.find('}') {
                None => Err(format!("unterminated {{{kind} marker")),
                Some(close) => {
                    let body = &rest[1 + kind.len()..close];
                    match kind {
                        "key:" => command_spelling(body, &mut views),
                        "binding:" => binding_spelling(body, &mut views),
                        "prefix:" => prefix_spelling(body, keymap),
                        "literal-key:" => KeyStroke::parse(body).map(|key| key.label()),
                        "ui:" => keymap.ui().named_label(body),
                        _ => unreachable!(),
                    }
                    .map(|spelling| (close, spelling))
                }
            };
            let (close, spelling) = match spelling {
                Ok(resolved) => resolved,
                Err(error) => {
                    // Kept as written: the brace goes through as text, and
                    // what follows it is read again.
                    failed(error);
                    text.push('{');
                    at += 1;
                    source_character += 1;
                    output_character += 1;
                    offsets[source_character] = output_character;
                    continue;
                }
            };
            let start = output_character;
            text.push_str(&spelling);
            output_character += spelling.chars().count();
            substitutions.push(start..output_character);
            let consumed = rest[..=close].chars().count();
            for item in &mut offsets[source_character..source_character + consumed] {
                *item = start;
            }
            source_character += consumed;
            offsets[source_character] = output_character;
            at += close + 1;
            continue;
        }
        let character = rest.chars().next().expect("at is in bounds");
        text.push(character);
        at += character.len_utf8();
        source_character += 1;
        output_character += 1;
        offsets[source_character] = output_character;
    }
    (
        ResolvedText {
            text,
            substitutions,
        },
        offsets,
    )
}

/// The bindings each mode reads in each buffer type, computed once for all
/// the markers of one text.
struct Views<'a> {
    keymap: &'a Keymap,
    read: HashMap<(Mode, BindingScope), Vec<&'a Binding>>,
}

impl<'a> Views<'a> {
    fn new(keymap: &'a Keymap) -> Self {
        Self {
            keymap,
            read: HashMap::new(),
        }
    }

    /// [`Keymap::bindings_for_scope`].
    fn bindings_for_scope(&mut self, mode: Mode, scope: BindingScope) -> &[&'a Binding] {
        let keymap = self.keymap;
        self.read
            .entry((mode, scope))
            .or_insert_with(|| keymap.bindings_for_scope(mode, scope).collect())
    }
}

fn command_spelling(body: &str, views: &mut Views<'_>) -> Result<String, String> {
    let keymap = views.keymap;
    let mut pieces = body.split(':');
    let name = pieces.next().unwrap_or_default();
    let role = match pieces.next() {
        None | Some("primary") => BindingRole::Primary,
        Some("fast") => BindingRole::Fast,
        Some("compatibility") => BindingRole::Compatibility,
        Some(value) => return Err(format!("unknown binding role {value:?}")),
    };
    if pieces.next().is_some() {
        return Err(format!("invalid key marker {body:?}"));
    }
    if let Some(original) = default_keymap().bindings().iter().find(|binding| {
        binding.scope == BindingScope::Global
            && binding.target.name() == name
            && binding.role == role
    }) {
        return binding_spelling(&original.sequence.to_string(), views);
    }
    let matches = keymap
        .bindings()
        .iter()
        .filter(|binding| {
            binding.scope == BindingScope::Global
                && binding.target.name() == name
                && binding.is_plain_action()
                && binding.role == role
                && matches!(binding.availability, BindingAvailability::Implemented)
        })
        .map(|binding| &binding.sequence)
        .collect::<HashSet<_>>();
    let mut matches = matches.into_iter().collect::<Vec<_>>();
    matches.sort_by_key(|sequence| (sequence.len(), sequence.to_string()));
    if let Some(sequence) = matches.first() {
        return Ok(sequence.to_string());
    }
    // A command only some buffer types bind, such as the directory listing's:
    // its key in the first mode the default binds it in, since a preset may
    // leave it out of Select.
    if let Some(original) = default_keymap().bindings().iter().find(|binding| {
        binding.target.name() == name
            && binding.role == role
            && binding.is_plain_action()
            && binding.scope != BindingScope::Global
    }) {
        return Ok(original_spelling(
            original,
            &original.sequence,
            &original.modes[..1],
            views,
        ));
    }
    if default_keymap()
        .bindings()
        .iter()
        .any(|binding| binding.target.name() == name && binding.role == role)
    {
        return Ok(format!("[unbound: {name}]"));
    }
    Err(format!(
        "no implemented global {role:?} binding for {name:?}"
    ))
}

fn binding_spelling(body: &str, views: &mut Views<'_>) -> Result<String, String> {
    let default = KeySequence::parse(body)?;
    let originals = default_keymap()
        .bindings()
        .iter()
        .filter(|binding| binding.sequence == default || binding.alias.as_ref() == Some(&default))
        .collect::<Vec<_>>();
    if originals.is_empty() {
        return Err(format!("unknown default binding {body:?}"));
    }
    let original = originals[0];
    let modes = original
        .alias_modes
        .filter(|_| original.alias.as_ref() == Some(&default))
        .unwrap_or(original.modes);
    Ok(original_spelling(original, &default, modes, views))
}

/// How `keymap` types in `modes` what the default preset binds as `original`
/// and types as `default`.
fn original_spelling(
    original: &Binding,
    default: &KeySequence,
    modes: &[Mode],
    views: &mut Views<'_>,
) -> String {
    let keymap = views.keymap;
    let mut by_mode = Vec::new();
    for &mode in modes {
        let mut candidates = views
            .bindings_for_scope(mode, original.scope)
            .iter()
            .filter(|binding| {
                binding.macro_binding == original.macro_binding
                    && (binding.program == original.program
                        || (binding.is_plain_action() && original.is_plain_action()))
                    && binding.target == original.target
            })
            .map(|binding| &binding.sequence)
            .collect::<Vec<_>>();
        candidates.sort_by_key(|sequence| (sequence.len(), sequence.to_string()));
        let chosen = keymap
            .spelling_for_default(default)
            .filter(|preferred| candidates.contains(preferred))
            .or_else(|| candidates.first().copied());
        let spelling = chosen.map_or_else(
            || format!("[unbound: {}]", original.target.name()),
            ToString::to_string,
        );
        by_mode.push((mode, spelling));
    }
    if by_mode
        .iter()
        .all(|(_, spelling)| *spelling == by_mode[0].1)
    {
        return by_mode[0].1.clone();
    }
    by_mode
        .into_iter()
        .map(|(mode, spelling)| {
            format!("{spelling} ({})", role_label(keymap, mode, original.scope))
        })
        .collect::<Vec<_>>()
        .join(" / ")
}

/// What the status line calls the mode a role resolves to, so a configured
/// `display-name` or a preset's own modes name the role the same way here.
pub(crate) fn role_label(
    keymap: &Keymap,
    mode: crate::command::Mode,
    scope: BindingScope,
) -> String {
    keymap
        .named_mode_for(mode, scope)
        .and_then(|id| keymap.mode_graph()?.get(id))
        .map_or_else(
            || mode.label().to_owned(),
            |named| named.display_name().to_owned(),
        )
}

fn prefix_spelling(body: &str, keymap: &Keymap) -> Result<String, String> {
    let default = KeySequence::parse(body)?;
    if !default_keymap()
        .namespaces()
        .iter()
        .any(|namespace| namespace.sequence == default)
    {
        return Err(format!("unknown default prefix {body:?}"));
    }
    keymap
        .spelling_for_default(&default)
        .map(|sequence| {
            // A prefix works while keys follow it, with a title or without,
            // in some buffer type: a terminal's own keys can outlive the
            // others.
            if BindingScope::ALL.iter().any(|&scope| {
                [Mode::Normal, Mode::Select, Mode::Insert, Mode::Replace]
                    .into_iter()
                    .any(|mode| {
                        matches!(
                            keymap.lookup_in(mode, scope, sequence),
                            crate::keymap::Lookup::Prefix(_)
                        )
                    })
            }) {
                sequence.to_string()
            } else {
                format!("[unbound prefix: {body}]")
            }
        })
        .ok_or_else(|| format!("default prefix {body:?} has no live spelling"))
}

#[cfg(test)]
pub(crate) fn stale_namespace_literals(template: &str) -> Vec<String> {
    let mut unmarked = String::new();
    let mut rest = template;
    while let Some(open) = rest.find('{') {
        unmarked.push_str(&rest[..open]);
        rest = &rest[open..];
        let marker = ["{key:", "{binding:", "{prefix:", "{literal-key:", "{ui:"]
            .into_iter()
            .any(|prefix| rest.starts_with(prefix));
        if marker && let Some(close) = rest.find('}') {
            unmarked.extend(std::iter::repeat_n(' ', rest[..=close].chars().count()));
            rest = &rest[close + 1..];
        } else {
            unmarked.push('{');
            rest = &rest[1..];
        }
    }
    unmarked.push_str(rest);

    let mut defaults = default_keymap()
        .bindings()
        .iter()
        .map(|binding| &binding.sequence)
        .chain(default_keymap().namespaces().iter().map(|namespace| &namespace.sequence))
        .filter(|sequence| {
            matches!(sequence.as_slice().first(), Some(key) if *key == crate::keymap::Key::char(' ') || *key == crate::keymap::Key::ctrl('w'))
        })
        .map(ToString::to_string)
        .collect::<Vec<_>>();
    defaults.sort_by_key(|sequence| std::cmp::Reverse(sequence.len()));
    defaults.dedup();
    defaults
        .into_iter()
        .filter(|sequence| {
            unmarked.match_indices(sequence).any(|(at, _)| {
                let previous = unmarked[..at].chars().next_back();
                let next = unmarked[at + sequence.len()..].chars().next();
                let word = |character: char| character.is_ascii_alphanumeric() || character == '_';
                !previous.is_some_and(word) && !next.is_some_and(word)
            })
        })
        .collect()
}

#[cfg(test)]
thread_local! {
    static STRICT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Runs `f` with every page resolved strictly on this thread, as Runyte's own
/// pages are against the built-in Runyte keymaps: for a keymap compiled from
/// a configuration that names no text of a person's own, such as the Vim
/// preset's.
#[cfg(test)]
pub(crate) fn strictly<T>(f: impl FnOnce() -> T) -> T {
    STRICT.set(true);
    let result = f();
    STRICT.set(false);
    result
}

/// The Vim preset's keymaps, without and with the fast-pane keys.
#[cfg(test)]
pub(crate) fn vim_keymaps() -> [std::sync::Arc<Keymap>; 2] {
    [false, true].map(|fast| {
        let compiled = crate::keymap::configured::compile_configuration(
            &serde_yaml::from_str("keys: {preset: vim}").unwrap(),
            &crate::keymap::keymap_for(fast),
        );
        assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
        compiled.keymap
    })
}

#[cfg(test)]
pub(crate) fn assert_authored_template(template: &str) {
    assert_eq!(
        stale_namespace_literals(template),
        Vec::<String>::new(),
        "unmarked remappable key in {template:?}"
    );
    for fast_pane_keys in [false, true] {
        let keymap = crate::keymap::keymap_for(fast_pane_keys);
        resolve(template, &keymap).unwrap_or_else(|error| {
            panic!("marker failed against fast_pane_keys={fast_pane_keys}: {error}")
        });
    }
}

#[cfg(test)]
mod tests {
    use serde_yaml::Value;

    use super::*;

    /// Runyte's own pages resolve every marker against the Vim preset's
    /// keymaps too, whose pointers the debug check does not know.
    #[test]
    fn runyte_pages_resolve_strictly_under_the_vim_preset() {
        for keymap in vim_keymaps() {
            strictly(|| {
                for &scope in BindingScope::ALL {
                    for topic in [crate::help::HelpTopic::for_context(scope)]
                        .into_iter()
                        .chain(crate::help::HelpTopic::ALL.iter().copied())
                    {
                        for read_only in [false, true] {
                            crate::help::render(
                                topic,
                                crate::command::GrammarKind::Runyte,
                                scope,
                                &keymap,
                                read_only,
                            );
                        }
                    }
                }
                crate::manual::render_document_for(&keymap);
                crate::about::render_document_for(&keymap);
                for template in actionable::ALL {
                    resolve_text(template, &keymap);
                }
            });
        }
    }

    #[test]
    fn unicode_marker_offsets_and_escaped_boundaries_stay_exact() {
        let marker = "{literal-key:界}";
        let template = format!("λ{marker}e\u{301}{{{{key:nope}}");
        let (resolved, map) = resolve_with_map(&template, default_keymap()).unwrap();
        assert_eq!(resolved.text, "λ界e\u{301}{key:nope}");
        assert_eq!(resolved.substitutions.len(), 1);
        assert_eq!(resolved.substitutions[0], 1..2);
        let after_marker = 1 + marker.chars().count();
        assert_eq!(map[0], 0);
        assert!(map[1..after_marker].iter().all(|offset| *offset == 1));
        assert_eq!(&map[after_marker..after_marker + 5], &[2, 3, 4, 4, 5]);
        assert_eq!(*map.last().unwrap(), resolved.text.chars().count());
    }

    #[test]
    fn large_unmarked_page_has_identity_character_offsets() {
        let template = "λe\u{301} literal prose\n".repeat(8192);
        let (resolved, map) = resolve_with_map(&template, default_keymap()).unwrap();
        assert_eq!(resolved.text, template);
        assert!(resolved.substitutions.is_empty());
        assert_eq!(map.len(), template.chars().count() + 1);
        assert!(
            map.iter()
                .enumerate()
                .all(|(index, mapped)| index == *mapped)
        );
    }

    #[test]
    fn actionable_message_inventory_has_only_resolvable_marked_keys() {
        for template in actionable::ALL {
            assert_authored_template(template);
        }
    }

    #[test]
    fn markers_resolve_and_other_braces_remain_literal() {
        let rendered = resolve(
            "{binding:Space g l} {prefix:Space g} {literal-key:Space} {n,m}",
            default_keymap(),
        )
        .unwrap();
        assert_eq!(rendered.text, "Space g l Space g Space {n,m}");
        assert_eq!(rendered.substitutions.len(), 3);
        assert!(resolve("{literal-key:Space x}", default_keymap()).is_err());
        assert_eq!(
            resolve("{{binding:Space g l}", default_keymap())
                .unwrap()
                .text,
            "{binding:Space g l}"
        );
    }

    #[test]
    fn escaped_text_resolves_to_itself() {
        for text in [
            "{key:nope}",
            "{binding:Space g l}",
            "{{prefix:x}",
            "{{{literal-key:Space x}}",
            "{n,m} {} {",
            "é{key:ß}",
            "{key:",
        ] {
            let escaped = escape_markers(text);
            let (resolved, map) = resolve_with_map(&escaped, default_keymap()).unwrap();
            assert_eq!(resolved.text, text);
            assert!(resolved.substitutions.is_empty());
            assert_eq!(map.len(), escaped.chars().count() + 1);
        }
    }

    #[test]
    fn configured_spellings_follow_the_resolved_registry() {
        let value: Value = serde_yaml::from_str("variables: {Leader: Ctrl-x}\n").unwrap();
        let compiled = crate::keymap::configured::compile(&value, default_keymap());
        let rendered = resolve("{binding:Space g l}", &compiled.keymap).unwrap();
        assert_eq!(rendered.text, "Ctrl-x g l");
    }

    #[test]
    fn equivalent_plain_invocation_keeps_the_authored_spelling() {
        let compiled = crate::keymap::configured::compile_configuration(
            &serde_yaml::from_str(
                "key-tables: {text-normal: {bind: {'Space r': null, F6: reload}}, text-select: {bind: {'Space r': null, F6: reload}}}",
            )
            .unwrap(),
            default_keymap(),
        );
        assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
        assert_eq!(
            resolve("{binding:Space r}", &compiled.keymap).unwrap().text,
            "F6"
        );
    }

    #[test]
    fn role_labels_name_the_modes_the_status_line_shows() {
        let label = |source: &str| {
            let config: crate::config::Config = serde_yaml::from_str(source).unwrap();
            let compiled =
                crate::keymap::configured::compile_configuration(&config, default_keymap());
            assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
            resolve("{binding:Space ?}", &compiled.keymap).unwrap().text
        };
        assert_eq!(
            label("key-tables: {text-select: {bind: {Space ?: null}}}"),
            "Space ? (NOR) / [unbound: show-help] (SEL)"
        );
        assert_eq!(
            label(
                "key-tables: {text-select: {display-name: PICK, bind: {Space ?: null}}, text-normal: {display-name: NAV}}"
            ),
            "Space ? (NAV) / [unbound: show-help] (PICK)"
        );
    }

    #[test]
    fn composed_default_spelling_requires_the_whole_program() {
        let mut bindings = default_keymap().bindings().to_vec();
        for binding in &mut bindings {
            if binding.sequence == KeySequence::parse("d").unwrap() {
                binding.sequence = KeySequence::parse("F6").unwrap();
            }
        }
        let rebound = Keymap::new(bindings).unwrap();
        assert_eq!(resolve("{binding:d}", &rebound).unwrap().text, "F6");

        let replaced = crate::keymap::configured::compile_configuration(
            &serde_yaml::from_str(
                "key-tables: {text-normal: {bind: {d: cut-selection}}, text-select: {bind: {d: cut-selection}}}",
            )
            .unwrap(),
            default_keymap(),
        );
        assert!(replaced.errors.is_empty(), "{:?}", replaced.errors);
        assert_eq!(
            resolve("{binding:d}", &replaced.keymap).unwrap().text,
            "[unbound: cut-selection]"
        );
    }

    #[test]
    fn sentinel_map_moves_both_prefixes_and_their_namespaces_in_both_variants() {
        let value: Value =
            serde_yaml::from_str("variables: {Leader: Ctrl-x, Window: Ctrl-a}\n").unwrap();
        for fast in [false, true] {
            let built_in = crate::keymap::keymap_for(fast);
            let compiled = crate::keymap::configured::compile(&value, &built_in);
            assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
            let rendered = resolve(
                "{prefix:Space} {prefix:Ctrl-w} {prefix:Space g} {binding:Space g l} {binding:,}",
                &compiled.keymap,
            )
            .unwrap();
            assert_eq!(rendered.text, "Ctrl-x Ctrl-a Ctrl-x g Ctrl-x g l ,");
            for template in actionable::ALL {
                let rendered = resolve(template, &compiled.keymap).unwrap();
                assert!(!rendered.text.contains("{binding:"));
                assert!(!rendered.text.contains("Space"));
            }
        }
    }
    #[test]
    fn ui_markers_resolve_effective_actions_and_escape_external_text() {
        let compiled = crate::keymap::configured::compile(
            &serde_yaml::from_str(
                "control-tables: {context-launcher: {Tab: null, F8: open-actions}, hover: {Enter: null}}",
            )
            .unwrap(),
            default_keymap(),
        );
        assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
        let (resolved, offsets) = resolve_with_map(
            "λ {ui:context-launcher.open-actions} {ui:hover.accept}",
            &compiled.keymap,
        )
        .unwrap();
        assert_eq!(resolved.text, "λ F8 unbound");
        assert_eq!(resolved.substitutions, vec![2..4, 5..12]);
        assert_eq!(offsets.last(), Some(&12));
        let external = "{ui:missing.owner} λ {ui:context-launcher.open-actions}";
        assert_eq!(
            resolve(&escape_markers(external), &compiled.keymap)
                .unwrap()
                .text,
            external
        );
        for invalid in [
            "{ui:missing.owner}",
            "{ui:hover.missing}",
            "{ui:hover}",
            "{ui:hover.accept",
        ] {
            assert!(resolve(invalid, &compiled.keymap).is_err(), "{invalid}");
        }
    }
}
