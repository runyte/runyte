// SPDX-License-Identifier: MPL-2.0
// Shared by native-target integration tests and every-platform loader tests.
use super::{Keymap, Mode, actions};

pub fn assert_registry(map: &Keymap, fast: bool, platform: &str) {
    let base = if fast {
        include_str!("../fixtures/keymap/runyte-fast.txt")
    } else {
        include_str!("../fixtures/keymap/runyte.txt")
    };
    let platform_bindings = match platform {
        "macos" => include_str!("../fixtures/keymap/platforms/macos.txt"),
        "windows" => include_str!("../fixtures/keymap/platforms/windows.txt"),
        "linux" => include_str!("../fixtures/keymap/platforms/linux.txt"),
        _ => "",
    };
    let mut rows =
        vec!["# Frozen from #151 (0975b492); semantic preset migration baseline.".to_owned()];
    rows.push("[bindings]".into());
    // Stages 7a/7c add discovery and repeat on previously unbound keys. Keep
    // the frozen editing parity fixture; additions have separate tests.
    let added = map
        .bindings()
        .iter()
        .filter(|item| item.target.name() == "describe-mode")
        .collect::<Vec<_>>();
    assert_eq!(added.len(), 1);
    assert_eq!(added[0].sequence.to_string(), "Space h m");
    rows.extend(
        map.bindings()
            .iter()
            .filter(|item| !matches!(item.target.name(), "describe-mode" | "repeat-last-change"))
            .map(|item| format!("{item:?}")),
    );
    rows.push("[namespaces]".into());
    rows.extend(map.namespaces().iter().map(|item| format!("{item:?}")));
    rows.push("[context_actions]".into());
    rows.extend(
        map.all_context_actions()
            .iter()
            .map(|item| format!("{item:?}")),
    );
    fn canonical(lines: impl Iterator<Item = String>) -> Vec<String> {
        let mut result = Vec::new();
        let mut bindings = Vec::new();
        let mut namespaces = Vec::new();
        for line in lines {
            // Stage 4d repeats the fast pane keys `Ctrl-j` and `Ctrl-k` in
            // `text-typing`, over its own, which terminals don't inherit.
            if line.contains("binding_mode: Some(\"text-typing\")") && line.contains("role: Fast") {
                continue;
            }
            // Stage 4d adds `Window Window`, which sends the window key on.
            if line.contains("TerminalSendKey") {
                continue;
            }
            // Stage 4c writes the leader's roles in lists and merge reviews
            // as entries on `Leader` alone, which the frozen preset did as
            // built-in rewrites to Esc.
            if line.starts_with("Binding {")
                && line.contains("authored: Some(Authored([Variable(\"Leader\")]))")
            {
                continue;
            }
            // Floating panes intentionally replace the old window p/t defaults.
            // Their current behavior is exercised by keymap and floating tests;
            // this fixture continues to protect the unchanged pre-YAML preset.
            if line.contains("ToggleFloatingPane")
                || line.contains("ToggleAllFloatingPanes")
                || line.contains("NewFloatingPane")
                || line.contains("ToggleFloatingTerminal")
                || line.contains("NewFloatingTerminal")
                || line.contains("NextFloatingTerminal")
                || line.contains("PreviousDestination")
                || line.contains("AgentReview")
                || line.contains("AgentFeedback")
                || line.contains("Editor(ReviewWorktree)")
                || line.contains("scope: ChangesTree")
                || line.contains("description: \"Agent\"")
                || (line.contains("Editor(OpenTerminal)") && line.contains("role: Compatibility"))
            {
                continue;
            }
            // The keys as written with key variables are the last fields of
            // a binding and a menu title, and came after this fixture.
            let line = match line.find(", authored: ") {
                Some(start) => format!("{} }}", &line[..start]),
                None => line,
            };
            // A menu title now names the table it is in, and the titles come
            // in the order of their tables.
            if line.starts_with("BindingNamespace {") {
                let line = match (line.find(", table: "), line.find(", capability: ")) {
                    (Some(start), Some(end)) if start < end => {
                        format!("{}{}", &line[..start], &line[end..])
                    }
                    _ => line,
                };
                namespaces.push(line);
                continue;
            }
            if line.starts_with("Binding {") {
                let line = line
                    .replace(", macro_binding: None", "")
                    .replace(", retained_default: false", "")
                    .replace(", retained_modes: None", "")
                    .replace(", from_preset: false", "")
                    .replace(", from_preset_file: false", "");
                let line = if line.starts_with("Binding { binding_mode:") {
                    let end = line.find(", modes:").expect("binding mode field");
                    format!("Binding {{{}", &line[end + 1..])
                } else {
                    line
                };
                // Named tables can share a binding through inheritance instead
                // of duplicating its row for each legacy editing role.
                let start = line.find("modes: [").unwrap() + "modes: [".len();
                let end = start + line[start..].find(']').unwrap();
                for mode in line[start..end].split(", ") {
                    bindings.push(format!("{}{}{}", &line[..start], mode, &line[end..]));
                }
            } else {
                result.push(line);
            }
        }
        namespaces.sort();
        result.extend(namespaces);
        bindings.sort();
        result.extend(bindings);
        result
    }
    let expected = base.lines().chain(
        platform_bindings
            .lines()
            .filter(|line| line.starts_with("Binding {")),
    );
    assert_eq!(
        canonical(rows.into_iter()),
        canonical(expected.map(str::to_owned)),
        "{platform}, fast-pane-keys={fast}"
    );
}

pub fn preferred_rows(map: &Keymap, fast: bool) -> Vec<String> {
    let mut rows = Vec::new();
    for mode in [
        Mode::Normal,
        Mode::Select,
        Mode::Insert,
        Mode::Replace,
        Mode::Command,
        Mode::List,
    ] {
        let mut seen = std::collections::HashSet::new();
        for binding in map.bindings().iter().filter(|binding| {
            !matches!(
                binding.target.name(),
                "describe-mode" | "repeat-last-change"
            )
        }) {
            if seen.insert(binding.target)
                && let Some(sequence) = map.global_sequence_for(mode, binding.target)
            {
                rows.push(format!(
                    "{fast}|{}|{}|{sequence}",
                    actions::mode_name(mode),
                    binding.target.name()
                ));
            }
        }
    }
    rows
}

pub fn assert_preferred(mut rows: Vec<String>) {
    let unchanged = |line: &str| {
        ![
            "pane-floating-toggle",
            "pane-floating-toggle-all",
            "pane-floating-new",
            "terminal-floating-toggle",
            "terminal-floating-new",
            "terminal-floating-next",
            "previous-destination",
            "agent-review",
            "agent-review-form",
            "agent-review-open-file",
            "agent-review-terminal",
            "agent-review-hide-terminal",
            "agent-review-compare",
            "agent-review-snapshot",
            "agent-review-worktree",
            "agent-feedback",
            "agent-feedback-send",
            "agent-feedback-show",
        ]
        .iter()
        .any(|name| line.split('|').nth(2) == Some(*name))
    };
    rows.retain(|line| unchanged(line));
    rows.sort();
    assert_eq!(
        rows.join("\n"),
        include_str!("../fixtures/keymap/preferred.txt")
            .lines()
            .filter(|line| unchanged(line))
            .collect::<Vec<_>>()
            .join("\n")
    );
}
