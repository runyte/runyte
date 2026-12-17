// SPDX-License-Identifier: MPL-2.0
//! The pointer tables: `pointer.REGION.GESTURE: ACTION`.
//!
//! A configuration's top-level `pointer` holds one table per region of the
//! screen. Each entry binds a gesture, a trigger with modifiers, to an
//! action of that region, to `ignore`, or to `null`, which removes a built-in
//! entry of the same spelling. The built-in entries belong to the editor, not
//! to a preset: they are there with any preset, also with `keys.preset:
//! null`, and a person's entries go over them.
//!
//! Which entry decides a press, per region, trigger and set of held
//! modifiers:
//!
//! 1. An exact entry, written without `Any-`, for exactly those modifiers.
//! 2. Otherwise the `Any-` entry whose required modifiers are all held and
//!    are the most. `Any-Shift-LeftDrag` beats `Any-LeftDrag` while Shift is
//!    held, whatever else is.
//! 3. Two `Any-` entries for different actions that still tie are an error;
//!    the order of a table decides nothing. The built-in tables write the
//!    entry for the intersection where two of theirs would tie.
//!
//! `ignore` decides like an action and does nothing: the built-in
//! double-click zoom of media keeps Alt and Shift out with it.
//!
//! The result is compiled into the masks of [`super::pointer_actions::Bindings`],
//! one bit per action, trigger and exact set of modifiers, which the bundled
//! frontends receive. What the tables do not express stays in code: a click
//! and a drag of one button are the same press, and which region a press is
//! in (a border before the text, the tree before the panes) is decided by
//! the code that reads it.
use super::pointer_actions::{Action, Region, Trigger};
use crate::input::{KeyStroke, Modifiers};
use serde_yaml::{Mapping, Value};

/// At most this many entries in one region's table, built-in ones included.
pub const MAX_REGION_ENTRIES: usize = 256;
/// At most this many bytes in one gesture spelling.
pub const MAX_SPELLING_BYTES: usize = 64;
/// The value that matches a gesture and does nothing.
pub const IGNORE: &str = "ignore";

/// A trigger with modifiers, written `[Any-][MODIFIERS-]TRIGGER`.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct Gesture {
    /// Written with `Any-`: the modifiers are required, and others may be
    /// held too.
    pub any: bool,
    /// The bits of the modifiers, as [`Modifiers::bits`].
    pub modifiers: u8,
    pub trigger: Trigger,
}

impl Gesture {
    /// Parses a spelling. `Cmd-` and `Super-` are one modifier, and the
    /// modifiers may come in any order.
    pub fn parse(spelling: &str) -> Result<Self, String> {
        if spelling.len() > MAX_SPELLING_BYTES {
            return Err(format!(
                "a gesture spelling has at most {MAX_SPELLING_BYTES} bytes"
            ));
        }
        let (any, rest) = match spelling.strip_prefix("Any-") {
            Some(rest) => (true, rest),
            None => (false, spelling),
        };
        if rest.contains("Any-") {
            return Err("Any- comes once, before the modifiers".into());
        }
        let (trigger, prefix) = Trigger::ALL
            .into_iter()
            .find_map(|trigger| {
                rest.strip_suffix(trigger.name())
                    .filter(|prefix| prefix.is_empty() || prefix.ends_with('-'))
                    .map(|prefix| (trigger, prefix))
            })
            .ok_or_else(|| {
                format!(
                    "unknown gesture; a gesture ends in one of {}",
                    Trigger::ALL.map(Trigger::name).join(", ")
                )
            })?;
        let modifiers = if prefix.is_empty() {
            Modifiers::NONE
        } else {
            KeyStroke::parse(&format!("{prefix}Left"))
                .map_err(|error| {
                    if error.starts_with("duplicate modifier") {
                        "a modifier is written twice".to_owned()
                    } else {
                        "unknown modifier; the modifiers are Ctrl-, Alt-, Shift-, Super- (or Cmd-), Hyper- and Meta-".to_owned()
                    }
                })?
                .modifiers
        };
        Ok(Self {
            any,
            modifiers: modifiers.bits(),
            trigger,
        })
    }

    /// The spelling as the editor writes it: `Any-` first, then the
    /// modifiers in the order key hints use.
    pub fn spelling(self) -> String {
        let modifiers = Modifiers::from_bits(self.modifiers)
            .expect("six-bit modifiers")
            .label();
        format!(
            "{}{}{}{}",
            if self.any { "Any-" } else { "" },
            modifiers,
            if modifiers.is_empty() { "" } else { "-" },
            self.trigger.name()
        )
    }

    /// Whether this entry applies to a press with modifier bits `set`.
    fn admits(self, set: u8) -> bool {
        if self.any {
            self.modifiers & !set == 0
        } else {
            self.modifiers == set
        }
    }
}

/// What an entry does.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Target {
    Action(Action),
    /// Matches the gesture and does nothing.
    Ignore,
}

impl Target {
    pub fn name(self) -> &'static str {
        match self {
            Self::Action(action) => action.name(),
            Self::Ignore => IGNORE,
        }
    }
}

/// Where an entry comes from.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Origin {
    BuiltIn,
    /// The configuration's `pointer`.
    Person,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Entry {
    pub gesture: Gesture,
    pub target: Target,
    pub origin: Origin,
}

/// The effective entries of every region, and the built-in entries a
/// person removed, which an export writes as `null`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Tables {
    entries: [Vec<Entry>; 8],
    removed: [Vec<Gesture>; 8],
}

/// The built-in entries, as a configuration writes them.
fn built_in_spellings() -> Vec<(Region, &'static str, &'static str)> {
    use Region::*;
    vec![
        (Pane, "Alt-LeftDrag", "pane-move"),
        (Pane, "Alt-Shift-LeftDrag", "pane-extend"),
        (Border, "Any-LeftDrag", "pane-resize"),
        (Text, "Any-LeftDrag", "select"),
        (Text, "Any-Shift-LeftDrag", "extend"),
        // The command modifier on macOS, Ctrl everywhere else.
        (
            Text,
            if cfg!(target_os = "macos") {
                "Super-LeftClick"
            } else {
                "Ctrl-LeftClick"
            },
            "open-link",
        ),
        (Text, "Any-RightClick", "copy"),
        (Text, "Any-WheelUp", "scroll-up"),
        (Text, "Any-WheelDown", "scroll-down"),
        (Text, "Any-WheelLeft", "scroll-left"),
        (Text, "Any-WheelRight", "scroll-right"),
        (Tree, "Any-LeftDrag", "tree-resize"),
        (Tree, "Any-LeftClick", "tree-select"),
        (Tree, "Any-LeftDoubleClick", "tree-open"),
        (Sessions, "Any-LeftClick", "session-activate"),
        (Media, "Any-LeftDrag", "media-auto-select"),
        (Media, "Any-Shift-LeftDrag", "media-region"),
        (Media, "Any-Alt-LeftDrag", "media-pan"),
        // Alt and Shift together pan rather than tie.
        (Media, "Any-Alt-Shift-LeftDrag", "media-pan"),
        (Media, "Any-MiddleDrag", "media-pan"),
        (Media, "Any-RightDrag", "media-pan"),
        // A double click starts a pan with Alt and a region with Shift,
        // and toggles the zoom only without them.
        (Media, "Any-LeftDoubleClick", "media-toggle-zoom"),
        (Media, "Any-Alt-LeftDoubleClick", IGNORE),
        (Media, "Any-Shift-LeftDoubleClick", IGNORE),
        (Media, "Any-Wheel", "media-scroll"),
        (Media, "Any-Shift-Wheel", "media-horizontal"),
        (Media, "Any-Ctrl-Wheel", "media-zoom"),
        (Media, "Any-Super-Wheel", "media-zoom"),
        // With Shift the zoom still wins.
        (Media, "Any-Ctrl-Shift-Wheel", "media-zoom"),
        (Media, "Any-Super-Shift-Wheel", "media-zoom"),
        (Preview, "Any-LeftDrag", "preview-select"),
        (Preview, "Any-Wheel", "preview-scroll"),
        (Preview, "Any-Shift-Wheel", "preview-horizontal"),
        (Preview, "Any-Ctrl-Wheel", "preview-zoom"),
        (Preview, "Any-Super-Wheel", "preview-zoom"),
        (Preview, "Any-Ctrl-Shift-Wheel", "preview-zoom"),
        (Preview, "Any-Super-Shift-Wheel", "preview-zoom"),
        (Window, "Any-LeftClick", "input-overflow-dismiss"),
    ]
}

/// Reads a target: an action of `region`, `ignore`, or `None` for `null`.
fn target(region: Region, gesture: Gesture, value: &Value) -> Result<Option<Target>, String> {
    let name = match value {
        Value::Null => return Ok(None),
        Value::String(name) => name.as_str(),
        Value::Tagged(_) => return Err("a YAML tag is not read".into()),
        _ => return Err("expected an action, ignore or null".into()),
    };
    if name == IGNORE {
        // It decides like an action, so only where an action could.
        if !region_takes(region, gesture.trigger) {
            return Err(format!(
                "no action of pointer.{} takes {}{}",
                region.name(),
                gesture.trigger.name(),
                if region == Region::Tree && gesture.trigger.is_directional_wheel() {
                    "; the wheel in the tree follows scroll-up and scroll-down in pointer.text"
                } else {
                    ""
                }
            ));
        }
        return Ok(Some(Target::Ignore));
    }
    let action = Action::ALL
        .into_iter()
        .find(|action| action.name() == name)
        .ok_or_else(|| format!("unknown action \"{}\"", shown(name)))?;
    if action.region() != region {
        return Err(format!(
            "{name} belongs to pointer.{}, not pointer.{}",
            action.region().name(),
            region.name()
        ));
    }
    if !action.accepts(gesture.trigger) {
        return Err(format!(
            "{name} takes {}",
            Trigger::ALL
                .into_iter()
                .filter(|trigger| action.accepts(*trigger))
                .map(Trigger::name)
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    Ok(Some(Target::Action(action)))
}

/// A name from a file as a message shows it: control characters escaped,
/// so that nothing in it acts on a terminal, and the invisible and
/// reordering ones that menu titles reject, with the joiner and the tag
/// characters, so that it reads as it is written; and cut to the length of
/// a gesture spelling, so that no message grows with what a file holds.
pub(crate) fn shown(name: &str) -> String {
    let hidden = |character: char| {
        let code = u32::from(character);
        character.is_control()
            || code == 0x200D
            || (0xE0000..=0xE007F).contains(&code)
            || super::mode_graph::INVISIBLE
                .iter()
                .any(|&(first, last)| (first..=last).contains(&code))
    };
    let mut text = String::new();
    for character in name.chars() {
        let piece: String = if hidden(character) {
            character.escape_unicode().collect()
        } else {
            character.into()
        };
        if text.len() + piece.len() > MAX_SPELLING_BYTES {
            text.push('…');
            return text;
        }
        text.push_str(&piece);
    }
    text
}

/// Whether some action of `region` takes `trigger`.
fn region_takes(region: Region, trigger: Trigger) -> bool {
    Action::ALL
        .into_iter()
        .any(|action| action.region() == region && action.accepts(trigger))
}

/// The other platforms' spellings of a built-in entry whose spelling
/// depends on the platform: the command modifier's link click.
fn platform_spellings(region: Region, gesture: Gesture) -> Option<[&'static str; 2]> {
    let spellings = ["Ctrl-LeftClick", "Super-LeftClick"];
    (region == Region::Text
        && spellings
            .iter()
            .any(|spelling| Gesture::parse(spelling) == Ok(gesture)))
    .then_some(spellings)
}

/// A press two entries for different actions both decide.
struct Tie {
    first: Entry,
    second: Entry,
    set: u8,
}

impl Tables {
    /// The built-in tables.
    pub fn built_in() -> &'static Self {
        static BUILT_IN: std::sync::OnceLock<Tables> = std::sync::OnceLock::new();
        BUILT_IN.get_or_init(|| {
            let mut tables = Self {
                entries: Default::default(),
                removed: Default::default(),
            };
            for (region, spelling, name) in built_in_spellings() {
                let gesture = Gesture::parse(spelling).expect("a built-in gesture");
                let target = target(region, gesture, &Value::String(name.into()))
                    .expect("a built-in target")
                    .expect("no built-in null");
                tables.entries[region as usize].push(Entry {
                    gesture,
                    target,
                    origin: Origin::BuiltIn,
                });
            }
            tables
        })
    }

    /// The effective entries of `region`, built-in ones first.
    pub fn entries(&self, region: Region) -> &[Entry] {
        &self.entries[region as usize]
    }

    /// Reads a configuration's `pointer` over the built-in tables. Every
    /// mistake is reported in `errors` and leaves out only what it names:
    /// one entry, one region, or, for a `pointer` that is no mapping, every
    /// entry of the person's.
    pub fn configured(section: Option<&Value>, errors: &mut Vec<String>) -> Self {
        let mut tables = Self::built_in().clone();
        let Some(section) = section else {
            return tables;
        };
        // A YAML tag anywhere under `pointer` leaves out what it is on, and
        // nothing is read through one.
        let regions = match section {
            Value::Null => return tables,
            Value::Mapping(regions) if regions.len() <= Region::ALL.len() => regions,
            Value::Mapping(_) => {
                errors.push(format!(
                    "pointer rejected: at most {} region tables, {}; the built-in gestures were kept",
                    Region::ALL.len(),
                    Region::ALL.map(Region::name).join(", ")
                ));
                return tables;
            }
            Value::Tagged(_) => {
                errors.push(
                    "pointer rejected: a YAML tag is not read; the built-in gestures were kept"
                        .into(),
                );
                return tables;
            }
            _ => {
                errors.push(
                    "pointer rejected: expected a mapping of region tables; the built-in gestures were kept"
                        .into(),
                );
                return tables;
            }
        };
        for (name, table) in regions {
            let Value::String(name) = name else {
                errors.push(
                    "pointer: region names are plain strings; that table was left out".into(),
                );
                continue;
            };
            let Some(region) = Region::ALL.into_iter().find(|region| region.name() == name) else {
                errors.push(format!(
                    "pointer.{}: unknown region; the regions are {}",
                    shown(name),
                    Region::ALL.map(Region::name).join(", ")
                ));
                continue;
            };
            let entries = match table {
                Value::Null => continue,
                Value::Mapping(entries) => entries,
                Value::Tagged(_) => {
                    errors.push(format!(
                        "pointer.{name}: a YAML tag is not read; its entries were left out"
                    ));
                    continue;
                }
                _ => {
                    errors.push(format!(
                        "pointer.{name}: expected a mapping of gestures; its entries were left out"
                    ));
                    continue;
                }
            };
            tables.configure(region, entries, errors);
        }
        tables
    }

    /// Applies one region's entries. What it reports does not depend on
    /// their order.
    fn configure(&mut self, region: Region, entries: &Mapping, errors: &mut Vec<String>) {
        let name = region.name();
        if entries.len() > MAX_REGION_ENTRIES {
            errors.push(format!(
                "pointer.{name}: at most {MAX_REGION_ENTRIES} entries; its entries were left out"
            ));
            return;
        }
        let mut parsed = Vec::new();
        for (key, value) in entries {
            let Value::String(spelling) = key else {
                errors.push(format!(
                    "pointer.{name}: gestures are plain strings; that entry was left out"
                ));
                continue;
            };
            let result = Gesture::parse(spelling)
                .and_then(|gesture| target(region, gesture, value).map(|target| (gesture, target)));
            match result {
                Ok((gesture, target)) => parsed.push((spelling.as_str(), gesture, target)),
                Err(reason) => errors.push(format!(
                    "pointer.{name}.{}: {reason}; the entry was left out",
                    shown(spelling)
                )),
            }
        }
        // Two spellings of one gesture, as `Cmd-` and `Super-` are, are
        // all left out, whatever their order.
        let mut kept = Vec::new();
        for (index, &(spelling, gesture, target)) in parsed.iter().enumerate() {
            let same = parsed
                .iter()
                .filter(|(_, other, _)| *other == gesture)
                .map(|(spelling, _, _)| shown(spelling))
                .collect::<Vec<_>>();
            if same.len() == 1 {
                kept.push((spelling, gesture, target));
            } else if parsed
                .iter()
                .position(|(_, other, _)| *other == gesture)
                .is_some_and(|first| first == index)
            {
                let names = if same.len() == 2 {
                    format!("{} and {}", same[0], same[1])
                } else {
                    format!("{}, {} and {} more", same[0], same[1], same.len() - 2)
                };
                errors.push(format!(
                    "pointer.{name}: {names} are one gesture; the entries were left out"
                ));
            }
        }
        let built_in = Self::built_in().entries(region);
        let before = self.clone();
        let index = region as usize;
        for &(spelling, gesture, target) in &kept {
            let existing = self.entries[index]
                .iter()
                .position(|entry| entry.gesture == gesture);
            match (target, existing) {
                (None, Some(position)) => {
                    // Only a built-in entry has the spelling of a null.
                    let entry = self.entries[index].remove(position);
                    debug_assert_eq!(entry.origin, Origin::BuiltIn);
                    self.removed[index].push(gesture);
                }
                (None, None) => {
                    // A null that removes nothing is silent, as an export
                    // writes nulls for entries only some platforms have.
                    // One that names the other spelling of a built-in entry
                    // the table leaves alone says which to write.
                    let other = Gesture {
                        any: !gesture.any,
                        ..gesture
                    };
                    if built_in.iter().any(|entry| entry.gesture == other)
                        && !kept.iter().any(|(_, written, _)| *written == other)
                    {
                        errors.push(format!(
                            "pointer.{name}.{}: removes nothing; the built-in entry is {}: write {}: null",
                            shown(spelling),
                            other.spelling(),
                            other.spelling()
                        ));
                    }
                }
                (Some(target), Some(position)) => {
                    self.entries[index][position] = Entry {
                        gesture,
                        target,
                        origin: Origin::Person,
                    };
                }
                (Some(target), None) => self.entries[index].push(Entry {
                    gesture,
                    target,
                    origin: Origin::Person,
                }),
            }
        }
        if self.entries[index].len() > MAX_REGION_ENTRIES {
            errors.push(format!(
                "pointer.{name}: at most {MAX_REGION_ENTRIES} entries; its entries were left out"
            ));
            *self = before;
            return;
        }
        // A tie between two actions leaves out the person's entries for its
        // trigger in this region, so that the built-in ones decide there.
        for trigger in Trigger::ALL {
            let Some(tie) = self.tie(region, trigger) else {
                continue;
            };
            let cause =
                if tie.first.origin == Origin::BuiltIn && tie.second.origin == Origin::BuiltIn {
                    " once a built-in entry is removed"
                } else {
                    ""
                };
            errors.push(format!(
                "pointer.{name}: {} ({}) and {} ({}) tie for {}{cause}; write {} for the action it should run. The entries for {} were left out",
                tie.first.gesture.spelling(),
                tie.first.target.name(),
                tie.second.gesture.spelling(),
                tie.second.target.name(),
                Gesture {
                    any: false,
                    modifiers: tie.set,
                    trigger,
                }
                .spelling(),
                Gesture {
                    any: true,
                    modifiers: tie.first.gesture.modifiers | tie.second.gesture.modifiers,
                    trigger,
                }
                .spelling(),
                trigger.name()
            ));
            self.restore(region, trigger, &before);
        }
    }

    /// Puts back the entries `before` had for `trigger` in `region`.
    fn restore(&mut self, region: Region, trigger: Trigger, before: &Self) {
        let index = region as usize;
        self.entries[index].retain(|entry| entry.gesture.trigger != trigger);
        self.entries[index].extend(
            before.entries[index]
                .iter()
                .filter(|entry| entry.gesture.trigger == trigger),
        );
        self.removed[index].retain(|gesture| gesture.trigger != trigger);
        self.removed[index].extend(
            before.removed[index]
                .iter()
                .filter(|gesture| gesture.trigger == trigger),
        );
    }

    /// The entries of `region` for `trigger`.
    fn for_trigger(&self, region: Region, trigger: Trigger) -> Vec<Entry> {
        self.entries[region as usize]
            .iter()
            .filter(|entry| entry.gesture.trigger == trigger)
            .copied()
            .collect()
    }

    /// The first tie for `trigger` in `region`, if any.
    fn tie(&self, region: Region, trigger: Trigger) -> Option<Tie> {
        let entries = self.for_trigger(region, trigger);
        (0..64u8).find_map(|set| decide(&entries, set).err())
    }

    /// The masks the frontends read: for each action and trigger, the sets
    /// of modifiers it decides.
    pub fn masks(&self) -> [[u64; 14]; 27] {
        let mut masks = [[0; 14]; 27];
        for region in Region::ALL {
            for trigger in Trigger::ALL {
                let entries = self.for_trigger(region, trigger);
                if entries.is_empty() {
                    continue;
                }
                for set in 0..64u8 {
                    if let Ok(Some(Entry {
                        target: Target::Action(action),
                        ..
                    })) = decide(&entries, set)
                    {
                        masks[action as usize][trigger as usize] |= 1u64 << set;
                    }
                }
            }
        }
        masks
    }

    /// The spellings of the entries that bind `action` and decide some
    /// press, in table order: what help and messages call its gestures.
    pub fn spellings(&self, action: Action) -> Vec<String> {
        let region = action.region();
        let mut spellings = Vec::new();
        for trigger in Trigger::ALL {
            let entries = self.for_trigger(region, trigger);
            for entry in &entries {
                if entry.target == Target::Action(action)
                    && (0..64u8).any(|set| {
                        decide(&entries, set)
                            .is_ok_and(|decided| decided.map(|d| d.gesture) == Some(entry.gesture))
                    })
                {
                    spellings.push(entry.gesture.spelling());
                }
            }
        }
        spellings
    }

    /// The top-level `pointer` section that loads back to these tables:
    /// every region's effective entries, and `null` for each built-in entry
    /// that was removed. A built-in entry whose spelling depends on the
    /// platform is left out while it is unchanged, so that it loads as the
    /// built-in entry on every platform; removed, it is written as `null`
    /// in every platform's spelling.
    pub fn export(&self) -> Value {
        let mut regions = Mapping::new();
        for region in Region::ALL {
            let index = region as usize;
            let mut table = Mapping::new();
            for gesture in &self.removed[index] {
                match platform_spellings(region, *gesture) {
                    Some(spellings) => {
                        for spelling in spellings {
                            let taken = self.entries[index]
                                .iter()
                                .any(|entry| Gesture::parse(spelling) == Ok(entry.gesture));
                            if !taken {
                                table.insert(spelling.into(), Value::Null);
                            }
                        }
                    }
                    None => {
                        table.insert(gesture.spelling().into(), Value::Null);
                    }
                }
            }
            for entry in &self.entries[index] {
                if entry.origin == Origin::BuiltIn
                    && platform_spellings(region, entry.gesture).is_some()
                {
                    continue;
                }
                table.insert(entry.gesture.spelling().into(), entry.target.name().into());
            }
            if !table.is_empty() {
                regions.insert(region.name().into(), table.into());
            }
        }
        regions.into()
    }
}

/// What decides a press with modifier bits `set` among the entries of one
/// region and trigger: its entry, or a tie.
fn decide(entries: &[Entry], set: u8) -> Result<Option<Entry>, Tie> {
    let admitted = entries.iter().filter(|entry| entry.gesture.admits(set));
    if let Some(exact) = admitted.clone().find(|entry| !entry.gesture.any) {
        return Ok(Some(*exact));
    }
    let most = admitted
        .clone()
        .map(|entry| entry.gesture.modifiers.count_ones())
        .max();
    let mut best = admitted.filter(|entry| Some(entry.gesture.modifiers.count_ones()) == most);
    let Some(first) = best.next() else {
        return Ok(None);
    };
    match best.find(|other| other.target != first.target) {
        Some(second) => Err(Tie {
            first: *first,
            second: *second,
            set,
        }),
        None => Ok(Some(*first)),
    }
}

#[cfg(test)]
#[path = "../tests/pointer_tables.rs"]
mod tests;
