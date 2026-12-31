// SPDX-License-Identifier: MPL-2.0

use super::*;
use crate::{
    syntax::{DocumentSyntax, Registry, Span},
    text::{Text, Transaction},
};
use tree_house_bindings::Grammar;

unsafe extern "C" {
    fn tree_sitter_yaml_external_scanner_create() -> *mut c_void;
    fn tree_sitter_yaml_external_scanner_destroy(payload: *mut c_void);
    fn tree_sitter_yaml_external_scanner_scan(
        payload: *mut c_void,
        lexer: *mut c_void,
        valid: *const bool,
    ) -> bool;
    fn tree_sitter_yaml_external_scanner_deserialize(
        payload: *mut c_void,
        buffer: *const u8,
        length: u32,
    );
    fn ts_language_symbol_count(language: *const ()) -> u32;
    fn ts_language_state_count(language: *const ()) -> u32;
    fn ts_language_field_count(language: *const ()) -> u32;
}

fn original() -> *const LanguageV14 {
    unsafe { tree_sitter_yaml::LANGUAGE.into_raw()() }.cast()
}

#[test]
fn the_mirror_has_the_layout_of_the_grammar_and_the_runtime() {
    let original = original();
    assert_eq!(unsafe { (*original).abi_version }, MIRRORED_ABI);
    let mirror = unsafe { *original };
    let scanner = mirror.external_scanner;
    assert_eq!(
        scanner.create as usize,
        tree_sitter_yaml_external_scanner_create as *const () as usize
    );
    assert_eq!(
        scanner.destroy as usize,
        tree_sitter_yaml_external_scanner_destroy as *const () as usize
    );
    assert_eq!(
        scanner.scan as usize,
        tree_sitter_yaml_external_scanner_scan as *const () as usize
    );
    assert_eq!(
        scanner.serialize.unwrap() as usize,
        tree_sitter_yaml_external_scanner_serialize as *const () as usize
    );
    assert_eq!(
        scanner.deserialize as usize,
        tree_sitter_yaml_external_scanner_deserialize as *const () as usize
    );

    // The runtime reads the same numbers, from the original and from the copy.
    for language in [original.cast(), unsafe { YAML.into_raw()() }] {
        unsafe {
            assert_eq!(
                ts_language_symbol_count(language),
                mirror.symbol_count + mirror.alias_count
            );
            assert_eq!(ts_language_state_count(language), mirror.state_count);
            assert_eq!(ts_language_field_count(language), mirror.field_count);
        }
    }
}

#[test]
fn only_serialize_differs_in_the_copy() {
    let before = unsafe { *original() };
    let copy = unsafe { &*YAML.into_raw()().cast::<Language>() };
    assert_ne!(
        copy.v14.external_scanner.serialize.unwrap() as usize,
        before.external_scanner.serialize.unwrap() as usize
    );
    let mut restored = copy.v14;
    restored.external_scanner.serialize = before.external_scanner.serialize;
    assert_eq!(fields(&restored), fields(&before));
    assert_eq!(copy.later, [0; 8]);
    assert_eq!(unsafe { YAML.into_raw()() }, ptr::from_ref(copy).cast());
}

/// Every field, for comparing without reading the padding.
fn fields(language: &LanguageV14) -> Vec<usize> {
    let LanguageV14 {
        abi_version,
        symbol_count,
        alias_count,
        token_count,
        external_token_count,
        state_count,
        large_state_count,
        production_id_count,
        field_count,
        max_alias_sequence_length,
        parse_table,
        small_parse_table,
        small_parse_table_map,
        parse_actions,
        symbol_names,
        field_names,
        field_map_slices,
        field_map_entries,
        symbol_metadata,
        public_symbol_map,
        alias_map,
        alias_sequences,
        lex_modes,
        lex_fn,
        keyword_lex_fn,
        keyword_capture_token,
        external_scanner: scanner,
        primary_state_ids,
    } = *language;
    let numbers = [
        abi_version,
        symbol_count,
        alias_count,
        token_count,
        external_token_count,
        state_count,
        large_state_count,
        production_id_count,
        field_count,
        max_alias_sequence_length.into(),
        keyword_capture_token.into(),
    ];
    let pointers = [
        parse_table,
        small_parse_table,
        small_parse_table_map,
        parse_actions,
        symbol_names,
        field_names,
        field_map_slices,
        field_map_entries,
        symbol_metadata,
        public_symbol_map,
        alias_map,
        alias_sequences,
        lex_modes,
        lex_fn,
        keyword_lex_fn,
        scanner.states,
        scanner.symbol_map,
        scanner.create,
        scanner.destroy,
        scanner.scan,
        scanner
            .serialize
            .map_or(ptr::null(), |f| f as *const c_void),
        scanner.deserialize,
        primary_state_ids,
    ];
    numbers
        .into_iter()
        .map(|number| number as usize)
        .chain(pointers.into_iter().map(|pointer| pointer as usize))
        .collect()
}

#[test]
fn a_language_that_is_laid_out_differently_is_refused() {
    let mut other_version = unsafe { *original() };
    other_version.abi_version = 15;
    assert!(unsafe { patch::<Yaml>(&other_version) }.is_none());

    let mut other_layout = unsafe { *original() };
    other_layout.external_scanner.serialize = Some(serialize::<Yaml>);
    assert!(unsafe { patch::<Yaml>(&other_layout) }.is_none());

    unsafe extern "C" fn refused() -> *const () {
        static LANGUAGE: Language = REFUSED;
        ptr::from_ref(&LANGUAGE).cast()
    }
    assert!(Grammar::try_from(unsafe { LanguageFn::from_raw(refused) }).is_err());
}

#[test]
fn a_state_is_cut_after_its_last_whole_level() {
    let kept = |written| kept_bytes(written, Yaml::FIXED_BYTES, Yaml::LEVEL_BYTES);
    assert_eq!(kept(10), 10);
    assert_eq!(kept(10 + 4 * 253), 1022);
    assert_eq!(kept(10 + 4 * 254), 1022);
}

#[test]
fn a_cut_state_is_read_back_and_saved_again_unchanged() {
    unsafe {
        // Called as the runtime does, through the language it is given.
        let language = &*YAML.into_raw()().cast::<Language>();
        let serialize = language.v14.external_scanner.serialize.unwrap();
        let scanner = tree_sitter_yaml_external_scanner_create();
        // `deserialize` reads until the length it is given, so it can set up a
        // state of 254 levels that `serialize` cannot save.
        let state: Vec<u16> = (0..5 + 2 * 254).collect();
        let bytes = size_of_val(&state[..]);
        tree_sitter_yaml_external_scanner_deserialize(scanner, state.as_ptr().cast(), bytes as u32);

        let mut saved = [u16::MAX; BUFFER_BYTES / 2];
        assert_eq!(serialize(scanner, saved.as_mut_ptr().cast()), 1022);
        assert_eq!(saved[..511], state[..511]);
        assert_eq!(saved[511], u16::MAX);

        tree_sitter_yaml_external_scanner_deserialize(scanner, saved.as_ptr().cast(), 1022);
        let mut again = [u16::MAX; BUFFER_BYTES / 2];
        assert_eq!(serialize(scanner, again.as_mut_ptr().cast()), 1022);
        assert_eq!(saved, again);
        tree_sitter_yaml_external_scanner_destroy(scanner);
    }
}

fn parse(source: &str, language: &str, registry: &Registry) -> (Text, DocumentSyntax) {
    let text = Text::from_str(source);
    let language = registry.language_for_name(language).unwrap();
    let syntax = DocumentSyntax::new(&text, language, registry).expect("the document parses");
    (text, syntax)
}

fn spans(syntax: &DocumentSyntax, text: &Text, registry: &Registry) -> Vec<Span> {
    syntax.spans(text, registry, 0, text.len_chars())
}

/// The highlighted pieces of `source` and their scopes.
fn scopes(source: &str, language: &str) -> Vec<(String, &'static str)> {
    let registry = Registry::new();
    let (text, syntax) = parse(source, language, &registry);
    spans(&syntax, &text, &registry)
        .into_iter()
        .map(|span| (text.slice_string(span.from, span.to), span.scope.name()))
        .collect()
}

fn compact(depth: usize) -> String {
    format!("{}x\n", "- ".repeat(depth))
}

fn mappings(depth: usize) -> String {
    (0..depth)
        .map(|level| format!("{}k:\n", " ".repeat(level)))
        .collect()
}

/// Sequences at the column of the key they belong to, two levels a step.
fn same_column(depth: usize) -> String {
    (0..depth / 2)
        .map(|step| format!("{0}k:\n{0}-\n", " ".repeat(step)))
        .collect()
}

#[test]
fn yaml_nested_beyond_the_scanners_limit_parses_and_keeps_what_is_before_it() {
    for depth in [252, 253, 254, 255, 300] {
        for source in [compact(depth), mappings(depth), same_column(depth)] {
            let source = format!("# before\nfirst: 1\n---\n{source}");
            let scopes = scopes(&source, "yaml");
            assert!(scopes.contains(&("# before".into(), "comment")), "{depth}");
        }
    }
    scopes(&compact(5_000), "yaml");
    scopes(&mappings(1_000), "yaml");
    scopes(&same_column(1_000), "yaml");
}

/// The tree may end at the deep part, so nothing is said about the tail's
/// highlighting, only that the document parses and can still be edited.
#[test]
fn a_document_that_goes_on_after_deep_nesting_parses_and_can_be_edited() {
    let registry = Registry::new();
    let tail = "after: 1 # c\n".repeat(100);
    for deep in [
        format!("{}---\n", compact(254)),
        format!("deep:\n  {}", compact(300)),
    ] {
        let source = format!("# before\nfirst: 1\n---\n{deep}{tail}");
        let (mut text, mut syntax) = parse(&source, "yaml", &registry);
        let is_first_comment =
            |span: &Span| (span.from, span.to, span.scope.name()) == (0, 8, "comment");
        assert!(
            spans(&syntax, &text, &registry)
                .iter()
                .any(is_first_comment)
        );

        let before = text.clone();
        let edit = Transaction::insert(text.len_chars(), "last: 2\n");
        text.apply(&edit);
        assert!(syntax.update(&before, &text, &edit, &registry));
        assert!(
            spans(&syntax, &text, &registry)
                .iter()
                .any(is_first_comment)
        );
    }
}

#[test]
fn a_block_scalar_at_the_limit_parses() {
    for depth in [252, 253, 254] {
        let source = format!("{}|\n{}text\n", "- ".repeat(depth), " ".repeat(600));
        scopes(&source, "yaml");
    }
}

#[test]
fn malformed_deep_yaml_parses() {
    for source in [
        "- ".repeat(300) + "]\n} : -\n",
        "- ".repeat(300) + "\"open\n? a\n",
        "? ".repeat(300) + "[\n: b\n",
        mappings(300) + "- x\n\t- y\n]\n",
        "  a: [\nb: {\n".repeat(300),
    ] {
        scopes(&source, "yaml");
    }
}

#[test]
fn deep_yaml_in_markdown_leaves_the_rest_highlighted() {
    let shallow = "```yaml\n# shallow\nkey: 1\n```\n";
    for source in [
        format!("# Title\n\n```yaml\n{}```\n\n{shallow}", compact(300)),
        format!("---\n{}---\n\n# Title\n\n{shallow}", compact(300)),
    ] {
        let scopes = scopes(&source, "markdown");
        assert!(scopes.contains(&("Title".into(), "markup.heading")));
        assert!(scopes.contains(&("# shallow".into(), "comment")));
    }
}

#[test]
fn edits_across_the_limit_match_a_fresh_parse() {
    let registry = Registry::new();
    let (mut text, mut syntax) = parse(&compact(253), "yaml", &registry);
    for (edit, depth) in [
        (Transaction::insert(0, "- "), 254),
        (Transaction::insert(0, "- ".repeat(50)), 304),
        (Transaction::delete(0, 102), 253),
    ] {
        let before = text.clone();
        text.apply(&edit);
        assert_eq!(text.to_string(), compact(depth));
        assert!(syntax.update(&before, &text, &edit, &registry));
        let (_, fresh) = parse(&compact(depth), "yaml", &registry);
        assert_eq!(
            spans(&syntax, &text, &registry),
            spans(&fresh, &text, &registry),
            "{depth}"
        );
    }
}
