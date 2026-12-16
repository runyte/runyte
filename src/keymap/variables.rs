// SPDX-License-Identifier: MPL-2.0
//! Key variables: names, such as `Leader`, that stand for keys wherever a
//! binding's keys are written.
//!
//! A preset declares its variables with their keys; `keys.variables` in a
//! configuration or a preset of one's own overrides them and declares new
//! ones. Keys are expanded while they are parsed, and the keys as written are
//! kept, so that a binding the preset writes `Leader g g` moves with `Leader`
//! and is shown and exported as written.
//!
//! Every part is bounded: at most [`MAX_VARIABLES`] names of at most
//! [`MAX_NAME_BYTES`] bytes, at most [`MAX_KEYS`] keys once every variable is
//! expanded, and each name is resolved once per pass, so nesting cannot grow
//! the work.
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fmt;
use std::sync::Arc;

use crate::input::{KeyCode, KeyStroke, Modifiers};

use super::KeySequence;

/// At most this many variables in one `keys.variables`.
pub(crate) const MAX_VARIABLES: usize = 256;
/// At most this many bytes in a variable's name.
pub(crate) const MAX_NAME_BYTES: usize = 32;
/// At most this many keys in a sequence, with every variable expanded.
pub(crate) const MAX_KEYS: usize = 8;

/// The variable whose key starts the application menus.
pub(crate) const LEADER: &str = "Leader";
/// The variable whose key starts the pane menu.
pub(crate) const WINDOW: &str = "Window";

/// One key as written: a key, or a variable's name.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub enum KeyToken {
    Key(KeyStroke),
    Variable(Arc<str>),
}

/// Keys as written, with each variable by its name, such as `Leader g g`.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct Authored(Arc<[KeyToken]>);

impl Authored {
    pub fn tokens(&self) -> &[KeyToken] {
        &self.0
    }

    /// The names of the variables it uses, in order, with repeats.
    pub fn variables(&self) -> impl Iterator<Item = &str> {
        self.0.iter().filter_map(|token| match token {
            KeyToken::Variable(name) => Some(&**name),
            KeyToken::Key(_) => None,
        })
    }

    /// Whether `name` is one of its variables.
    pub fn uses(&self, name: &str) -> bool {
        self.variables().any(|used| used == name)
    }
}

impl fmt::Display for Authored {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut label = String::new();
        for (index, token) in self.0.iter().enumerate() {
            if index > 0 {
                label.push(' ');
            }
            match token {
                KeyToken::Key(key) => label.push_str(&key.label()),
                KeyToken::Variable(name) => label.push_str(name),
            }
        }
        formatter.pad(&label)
    }
}

/// Whether `name` is spelled as a variable's name can be, keys aside: an
/// upper-case letter, then letters and digits, at most [`MAX_NAME_BYTES`].
fn has_name_shape(name: &str) -> bool {
    name.len() <= MAX_NAME_BYTES
        && name.chars().next().is_some_and(|c| c.is_ascii_uppercase())
        && name.chars().all(|c| c.is_ascii_alphanumeric())
}

/// Whether `name` can name a variable.
pub(crate) fn check_name(name: &str) -> Result<(), String> {
    if name.len() > MAX_NAME_BYTES {
        return Err(format!(
            "a variable's name is at most {MAX_NAME_BYTES} bytes"
        ));
    }
    if !has_name_shape(name) {
        return Err(
            "a variable's name starts with an upper-case letter and has only letters and digits"
                .into(),
        );
    }
    if KeyStroke::parse(name).is_ok() {
        return Err(format!("{name} is a key, so it cannot name a variable"));
    }
    Ok(())
}

/// The keys `source` names, as written: 1 through [`MAX_KEYS`] keys or
/// variables, separated by spaces. A word that is no key but could name a
/// variable is a variable, whether or not one is declared.
#[cfg(test)]
pub(crate) fn tokens(source: &str) -> Result<Vec<KeyToken>, String> {
    tokens_with(source, &|_| false)
}

/// [`tokens`], where `declared` says which names are variables, so that a
/// modifier on one is named as such.
fn tokens_with(source: &str, declared: &dyn Fn(&str) -> bool) -> Result<Vec<KeyToken>, String> {
    let mut tokens = Vec::new();
    for word in source.split_whitespace() {
        if tokens.len() == MAX_KEYS {
            return Err(format!("expected 1 through {MAX_KEYS} keys"));
        }
        tokens.push(token(word, declared)?);
    }
    if tokens.is_empty() {
        return Err(format!("expected 1 through {MAX_KEYS} keys"));
    }
    Ok(tokens)
}

fn token(word: &str, declared: &dyn Fn(&str) -> bool) -> Result<KeyToken, String> {
    let error = match KeyStroke::parse(word) {
        Ok(key) => return Ok(KeyToken::Key(key)),
        Err(error) => error,
    };
    if has_name_shape(word) {
        return Ok(KeyToken::Variable(word.into()));
    }
    // A modifier on a variable, such as `Ctrl-Leader`: a name is a whole key.
    if let Some((_, name)) = word.rsplit_once('-')
        && has_name_shape(name)
        && declared(name)
    {
        return Err(format!(
            "{word} puts a modifier on {name}; a variable stands for whole keys and takes no modifier"
        ));
    }
    Err(error)
}

/// One variable, resolved.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Variable {
    /// Its keys as written, which may use other variables.
    pub written: Authored,
    /// Its keys, with every variable expanded.
    pub keys: KeySequence,
    /// A configuration declared or overrode it, rather than the preset.
    pub configured: bool,
    /// Whether the preset declares it, overridden or not.
    pub preset: bool,
    /// The configured variables its keys come through, itself included.
    moved_by: Arc<[Arc<str>]>,
}

/// The variables in effect, by name.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Variables {
    map: BTreeMap<Arc<str>, Variable>,
}

/// Why a variable could not be resolved in one pass.
#[derive(Clone, Debug)]
enum Failure {
    /// Its own keys are wrong; the message says how.
    Own(String),
    /// It uses itself, through the variables named, the first repeated last.
    Cycle(Vec<Arc<str>>),
    /// It uses this variable, which failed.
    Uses(Arc<str>),
}

// How much resolving variables cost on this thread, for tests that bound it
// by the structure of the work rather than by time.
#[cfg(test)]
thread_local! {
    pub(crate) static WORK: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

impl Variables {
    /// The variables an embedded preset declares, which must all be valid.
    pub(crate) fn declared(entries: &[(String, String)]) -> Result<Self, String> {
        let (variables, errors) = Self::default().layer(entries, false);
        match errors.first() {
            Some((name, error)) => Err(format!("variables.{name}: {error}")),
            None => Ok(variables),
        }
    }

    /// `Leader` on `Space` and `Window` on `Ctrl-w`, for keymaps built
    /// without a preset.
    pub(crate) fn fallback() -> Self {
        Self::declared(&[
            (LEADER.into(), "Space".into()),
            (WINDOW.into(), "Ctrl-w".into()),
        ])
        .expect("the fallback variables are valid")
    }

    pub fn get(&self, name: &str) -> Option<&Variable> {
        self.map.get(name)
    }

    pub fn iter(&self) -> impl Iterator<Item = (&str, &Variable)> {
        self.map.iter().map(|(name, variable)| (&**name, variable))
    }

    /// The one key a variable has, if it has one key.
    pub(crate) fn single_key(&self, name: &str) -> Option<KeyStroke> {
        match self.get(name)?.keys.as_slice() {
            [key] => Some(*key),
            _ => None,
        }
    }

    /// `tokens` with every variable expanded: at most [`MAX_KEYS`] keys.
    pub(crate) fn expand(&self, tokens: &[KeyToken]) -> Result<KeySequence, String> {
        let mut keys = Vec::new();
        for token in tokens {
            match token {
                KeyToken::Key(key) => keys.push(*key),
                KeyToken::Variable(name) => keys.extend_from_slice(
                    self.get(name)
                        .ok_or_else(|| format!("unknown key or variable {name:?}"))?
                        .keys
                        .as_slice(),
                ),
            }
            if keys.len() > MAX_KEYS {
                return Err(format!(
                    "{} is more than {MAX_KEYS} keys with its variables expanded",
                    Authored(tokens.into())
                ));
            }
        }
        Ok(KeySequence::new(keys))
    }

    /// The keys `source` names, and the keys as written when it uses a
    /// variable.
    pub(crate) fn parse(&self, source: &str) -> Result<(KeySequence, Option<Authored>), String> {
        let tokens = tokens_with(source, &|name| self.get(name).is_some())?;
        let sequence = self.expand(&tokens)?;
        let authored = tokens
            .iter()
            .any(|token| matches!(token, KeyToken::Variable(_)))
            .then(|| Authored(tokens.into()));
        Ok((sequence, authored))
    }

    /// The configured variables the keys as written come through.
    pub(crate) fn moved_by(&self, authored: &Authored) -> BTreeSet<Arc<str>> {
        authored
            .variables()
            .filter_map(|name| self.get(name))
            .flat_map(|variable| variable.moved_by.iter().cloned())
            .collect()
    }

    /// These variables with `entries`, a configuration's, over them: an entry
    /// with the name of one of these overrides it, and any other declares a
    /// new one. Also returns each entry that was left out, by name, with the
    /// reason. A variable left out keeps the value it has here, if any.
    pub(crate) fn layer(
        &self,
        entries: &[(String, String)],
        configured: bool,
    ) -> (Self, Vec<(String, String)>) {
        let mut errors = Vec::new();
        let mut overrides = BTreeMap::<Arc<str>, Vec<KeyToken>>::new();
        let names = entries
            .iter()
            .map(|(name, _)| name.as_str())
            .collect::<HashSet<_>>();
        let declared = |name: &str| self.get(name).is_some() || names.contains(name);
        for (name, value) in entries {
            let parsed = check_name(name).and_then(|()| tokens_with(value, &declared));
            match parsed {
                Ok(tokens) => {
                    overrides.insert(name.as_str().into(), tokens);
                }
                Err(error) => errors.push((name.clone(), error)),
            }
        }
        // A pass leaves out every override whose own keys are wrong, and
        // the next one tries again those that only used it. Each pass but
        // the last leaves one out, so they are at most one more than the
        // overrides.
        let mut removed = BTreeSet::new();
        loop {
            match self.resolve(&overrides, &removed, configured) {
                Ok(variables) => {
                    let order = entries
                        .iter()
                        .enumerate()
                        .map(|(index, (name, _))| (name.as_str(), index))
                        .collect::<HashMap<_, _>>();
                    errors.sort_by_key(|(name, _)| order.get(name.as_str()).copied());
                    return (variables, errors);
                }
                Err(failed) => {
                    for (name, error) in failed {
                        overrides.remove(&*name);
                        removed.insert(name.clone());
                        errors.push((name.to_string(), error));
                    }
                }
            }
        }
    }

    /// One pass: every variable resolved once, or the overrides to leave
    /// out.
    fn resolve(
        &self,
        overrides: &BTreeMap<Arc<str>, Vec<KeyToken>>,
        removed: &BTreeSet<Arc<str>>,
        configured: bool,
    ) -> Result<Self, Vec<(Arc<str>, String)>> {
        let mut pass = Pass {
            base: self,
            overrides,
            removed,
            configured,
            done: HashMap::new(),
            stack: Vec::new(),
            on_stack: HashSet::new(),
        };
        let names = self
            .map
            .keys()
            .chain(overrides.keys())
            .cloned()
            .collect::<BTreeSet<_>>();
        for name in &names {
            let _ = pass.resolve(name);
        }
        let mut failed = Vec::new();
        let mut dependent = Vec::new();
        let mut map = BTreeMap::new();
        // A preset's variable whose own keys fail, as `LspGoto: Lsp g` does
        // once `Lsp` is overridden with eight keys, fails through the
        // overrides it uses, which are left out for it.
        let mut blamed = BTreeMap::<Arc<str>, String>::new();
        for name in names {
            match pass.done.remove(&name).expect("resolved") {
                Ok(variable) => {
                    map.insert(name, variable);
                }
                Err(Failure::Own(message)) if !overrides.contains_key(&name) => {
                    for culprit in self.overrides_used_by(&name, overrides) {
                        blamed
                            .entry(culprit)
                            .or_insert_with(|| format!("it leaves {name} without keys: {message}"));
                    }
                }
                // Through a cycle or another variable, an override in it is
                // left out with its own message.
                Err(_) if !overrides.contains_key(&name) => {}
                Err(failure @ Failure::Uses(_)) => dependent.push((name, failure_message(failure))),
                Err(failure) => failed.push((name, failure_message(failure))),
            }
        }
        for (name, message) in blamed {
            if !failed.iter().any(|(failing, _)| *failing == name) {
                dependent.retain(|(failing, _)| *failing != name);
                failed.push((name, message));
            }
        }
        if failed.is_empty() && dependent.is_empty() {
            Ok(Self { map })
        } else if failed.is_empty() {
            Err(dependent)
        } else {
            Err(failed)
        }
    }
}

impl Variables {
    /// The nearest overrides `name`'s keys come through: those reached
    /// through the preset's own variables alone.
    fn overrides_used_by(
        &self,
        name: &Arc<str>,
        overrides: &BTreeMap<Arc<str>, Vec<KeyToken>>,
    ) -> BTreeSet<Arc<str>> {
        let mut found = BTreeSet::new();
        let mut seen = HashSet::new();
        let mut pending = vec![name.clone()];
        while let Some(next) = pending.pop() {
            if !seen.insert(next.clone()) {
                continue;
            }
            if overrides.contains_key(&next) {
                found.insert(next);
                continue;
            }
            let Some(variable) = self.get(&next) else {
                continue;
            };
            let tokens = variable.written.tokens();
            pending.extend(tokens.iter().filter_map(|token| match token {
                KeyToken::Variable(used) => Some(used.clone()),
                KeyToken::Key(_) => None,
            }));
        }
        found
    }
}

fn failure_message(failure: Failure) -> String {
    match failure {
        Failure::Own(message) => message,
        Failure::Cycle(path) => {
            let path = path.iter().map(|name| &**name).collect::<Vec<_>>();
            format!("it uses itself: {}", path.join(" uses "))
        }
        Failure::Uses(name) => format!("it uses {name}, which was left out"),
    }
}

/// The state of one resolution pass.
struct Pass<'a> {
    base: &'a Variables,
    overrides: &'a BTreeMap<Arc<str>, Vec<KeyToken>>,
    /// The overrides an earlier pass left out.
    removed: &'a BTreeSet<Arc<str>>,
    configured: bool,
    done: HashMap<Arc<str>, Result<Variable, Failure>>,
    stack: Vec<Arc<str>>,
    on_stack: HashSet<Arc<str>>,
}

impl Pass<'_> {
    fn resolve(&mut self, name: &Arc<str>) -> Result<&Variable, Failure> {
        if !self.done.contains_key(name) {
            if self.on_stack.contains(name) {
                let start = self
                    .stack
                    .iter()
                    .position(|other| other == name)
                    .expect("on the stack");
                let mut path = self.stack[start..].to_vec();
                path.push(name.clone());
                return Err(Failure::Cycle(path));
            }
            self.stack.push(name.clone());
            self.on_stack.insert(name.clone());
            let result = self.compute(name);
            self.stack.pop();
            self.on_stack.remove(name);
            self.done.insert(name.clone(), result);
        }
        match &self.done[name] {
            Ok(variable) => Ok(variable),
            Err(failure) => Err(failure.clone()),
        }
    }

    fn compute(&mut self, name: &Arc<str>) -> Result<Variable, Failure> {
        let (tokens, configured) = match self.overrides.get(name) {
            Some(tokens) => (tokens.clone(), self.configured),
            None => {
                let variable = self.base.get(name).expect("declared");
                (variable.written.tokens().to_vec(), variable.configured)
            }
        };
        let mut keys = Vec::new();
        let mut moved_by = BTreeSet::new();
        if configured {
            moved_by.insert(name.clone());
        }
        for token in &tokens {
            #[cfg(test)]
            WORK.with(|work| work.set(work.get() + 1));
            match token {
                KeyToken::Key(key) => keys.push(*key),
                KeyToken::Variable(used) => {
                    if self.base.get(used).is_none() && !self.overrides.contains_key(used) {
                        return Err(if self.removed.contains(used) {
                            Failure::Uses(used.clone())
                        } else {
                            Failure::Own(format!("unknown variable {used:?}"))
                        });
                    }
                    match self.resolve(used) {
                        Ok(variable) => {
                            keys.extend_from_slice(variable.keys.as_slice());
                            moved_by.extend(variable.moved_by.iter().cloned());
                        }
                        Err(Failure::Cycle(path)) if path.contains(name) => {
                            return Err(Failure::Cycle(path));
                        }
                        Err(_) => return Err(Failure::Uses(used.clone())),
                    }
                }
            }
            if keys.len() > MAX_KEYS {
                return Err(Failure::Own(format!(
                    "{} is more than {MAX_KEYS} keys with its variables expanded",
                    Authored(tokens.as_slice().into())
                )));
            }
        }
        let keys = KeySequence::new(keys);
        role_rule(name, &keys).map_err(Failure::Own)?;
        Ok(Variable {
            written: Authored(tokens.into()),
            keys,
            configured,
            preset: self.base.get(name).is_some_and(|variable| variable.preset) || !self.configured,
            moved_by: moved_by.into_iter().collect(),
        })
    }
}

/// What `Leader` and `Window` must be while the editor reads one key for
/// their roles: one key, and for the window key not a character that types.
fn role_rule(name: &str, keys: &KeySequence) -> Result<(), String> {
    match (name, keys.as_slice()) {
        // `Window` keeps the terminal's routing on one key until stage 4d.
        // `Leader` follows the rules of any variable; the overlay lists, which
        // read one key, refuse more until stage 5h.
        (WINDOW, [_, _, ..]) => Err(format!("{name} must be exactly one key")),
        (
            WINDOW,
            [
                KeyStroke {
                    code: KeyCode::Char(_),
                    modifiers: Modifiers::NONE,
                },
            ],
        ) => Err(
            "Window cannot be an unmodified character, which would consume ordinary text input"
                .into(),
        ),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests;
