// SPDX-License-Identifier: MPL-2.0
//! Bounded progress through one binding's program.
//!
//! Editor bindings and the bindings of lists and merge reviews run their
//! steps differently, but take the same path through a program: this is that
//! path. A caller asks for the next step once the one before has finished, so
//! a later step never runs before its turn.

use super::{
    actions::Action,
    program::{Condition, Prefix, Program, Step, StepOptions},
};

/// What a program does next.
pub(crate) enum Progress {
    /// Answer with [`ProgramCursor::resolve_condition`].
    Condition(Condition),
    Action(Action, StepOptions),
    /// Every step of the binding has run and its mode has an `after-each`
    /// program, or wants to know that the binding ended. Continue with
    /// [`ProgramCursor::begin_hook`], or drop the cursor.
    BodyDone,
}

#[derive(Clone, Debug)]
pub(crate) struct ProgramCursor {
    program: Program,
    /// Actions taken so far, of the binding or of its hook.
    taken: usize,
    /// The branches being run, innermost last. Empty for a flat program
    /// without a hook, which `taken` addresses directly.
    frames: Vec<(Program, usize)>,
    framed: bool,
    pending_branch: Option<(Program, Program)>,
    /// The step of `program` at which the hook starts.
    hook_start: Option<usize>,
    in_hook: bool,
    conditional: bool,
    step_continues: bool,
    step_continues_on_failure: bool,
    /// A step failed and let the program go on.
    failed: bool,
}

impl ProgramCursor {
    pub fn new(program: &Program) -> Self {
        Self::with_boundary(program.clone(), None, program.has_conditions())
    }

    /// Runs `body`, reports [`Progress::BodyDone`], and can then run `hook`,
    /// which may be absent when the caller only needs the report.
    pub fn with_hook(body: &Program, hook: Option<&Program>) -> Self {
        let combined = match hook {
            Some(hook) => {
                Program::from_steps(body.steps().iter().chain(hook.steps()).cloned().collect())
                    .expect("effective binding and hook validated together")
            }
            None => body.clone(),
        };
        Self::with_boundary(combined, Some(body.steps().len()), body.has_conditions())
    }

    fn with_boundary(program: Program, hook_start: Option<usize>, conditional: bool) -> Self {
        let framed = program.has_conditions() || hook_start.is_some();
        Self {
            frames: if framed {
                vec![(program.clone(), 0)]
            } else {
                Vec::new()
            },
            program,
            taken: 0,
            framed,
            pending_branch: None,
            hook_start,
            in_hook: false,
            conditional,
            step_continues: true,
            step_continues_on_failure: false,
            failed: false,
        }
    }

    /// The next step, or `None` at the end. Also `None` while a condition is
    /// unanswered.
    pub fn advance(&mut self) -> Option<Progress> {
        if self.pending_branch.is_some() || !self.step_continues {
            return None;
        }
        let step = if self.framed {
            loop {
                if self.frames.len() == 1 && self.hook_start == Some(self.frames[0].1) {
                    return Some(Progress::BodyDone);
                }
                let (body, next) = self.frames.last_mut()?;
                if let Some(step) = body.steps().get(*next).cloned() {
                    *next += 1;
                    break step;
                }
                self.frames.pop();
            }
        } else {
            self.program.steps().get(self.taken).cloned()?
        };
        let (action, options) = match step {
            Step::If {
                condition,
                then,
                otherwise,
            } => {
                self.pending_branch = Some((*then, *otherwise));
                self.step_continues_on_failure = false;
                return Some(Progress::Condition(condition));
            }
            Step::Action(action) => (action, StepOptions::default()),
            Step::ActionWithOptions { action, options } => (action, options),
        };
        self.step_continues_on_failure = options.continue_on_failure;
        self.step_continues = action.can_continue();
        self.taken += 1;
        Some(Progress::Action(action, options))
    }

    pub fn awaits_condition(&self) -> bool {
        self.pending_branch.is_some()
    }

    pub fn resolve_condition(&mut self, value: bool) {
        if let Some((then, otherwise)) = self.pending_branch.take() {
            self.frames.push((if value { then } else { otherwise }, 0));
        }
    }

    /// Starts the hook after [`Progress::BodyDone`]. Returns `false` when there
    /// is none.
    pub fn begin_hook(&mut self) -> bool {
        let Some(boundary) = self.hook_start.take() else {
            return false;
        };
        if boundary == self.program.steps().len() {
            return false;
        }
        let hook =
            Program::from_steps(self.program.steps()[boundary..].to_vec()).expect("validated hook");
        self.conditional = hook.has_conditions();
        self.frames = vec![(hook.clone(), 0)];
        self.program = hook;
        self.taken = 0;
        self.in_hook = true;
        true
    }

    /// The current step failed. Returns whether the program goes on anyway, in
    /// which case the binding has failed and a hook it has not reached does
    /// not run.
    pub fn continue_after_failure(&mut self) -> bool {
        self.failed |= self.step_continues_on_failure;
        self.step_continues_on_failure
    }

    pub fn failed(&self) -> bool {
        self.failed
    }

    /// Whether steps follow the current one, including those of a hook.
    pub fn steps_remain(&self) -> bool {
        if self.framed {
            self.frames
                .iter()
                .any(|(body, next)| *next < body.steps().len())
        } else {
            self.taken < self.program.steps().len()
        }
    }

    /// The steps left to run, without a hook the binding has not reached.
    pub fn rest(&self) -> Option<Program> {
        if !self.step_continues {
            return None;
        }
        let mut steps = Vec::new();
        if self.framed {
            for (depth, (body, next)) in self.frames.iter().enumerate().rev() {
                let end = self
                    .hook_start
                    .filter(|_| depth == 0)
                    .unwrap_or(body.steps().len());
                steps.extend_from_slice(&body.steps()[*next..end]);
            }
        } else {
            steps.extend_from_slice(&self.program.steps()[self.taken..]);
        }
        (!steps.is_empty())
            .then(|| Program::from_steps(steps).expect("part of a validated program"))
    }

    pub fn program(&self) -> &Program {
        &self.program
    }

    pub fn taken(&self) -> usize {
        self.taken
    }

    pub fn hook_start(&self) -> Option<usize> {
        self.hook_start
    }

    pub fn in_hook(&self) -> bool {
        self.in_hook
    }

    /// Whether the steps being run, of the binding or of its hook, branch.
    pub fn conditional(&self) -> bool {
        self.conditional
    }
}

/// The count `action` runs with, taking it from `pending` when the step neither
/// overrides nor refuses it.
pub(crate) fn step_count(
    action: &Action,
    options: StepOptions,
    pending: &mut Option<usize>,
    original: Option<usize>,
) -> Option<usize> {
    if !action
        .target()
        .id()
        .descriptor()
        .is_some_and(|descriptor| descriptor.policy.count.accepts())
    {
        return None;
    }
    match options.count {
        Prefix::Consume => pending.take(),
        Prefix::Inherit => original,
        Prefix::None => None,
        Prefix::Fixed(count) => Some(count),
    }
}
