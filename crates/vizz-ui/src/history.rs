//! Taking back what your own hand did, and how far a look has moved.
//!
//! A step is what this app's screens did to the controls: one drag from
//! press to release, one press of a button, one look opened. What arrives
//! from elsewhere, a controller, another machine, a scene on its way in, is
//! not a step. That is somebody playing, and undo is for the person at the
//! panel to take back their own change, never anyone else's.

use std::sync::Arc;
use std::time::{Duration, Instant};

use vizz_mod::preset::Kind;
use vizz_params::{ParamDef, ParamId, ParamRegistry};

use crate::stages;

/// The look as it was opened or saved.
#[derive(Debug)]
struct Opened {
    name: String,
    values: Vec<f32>,
}

#[derive(Debug, Clone)]
struct Change {
    id: ParamId,
    from: f32,
    to: f32,
}

#[derive(Debug)]
struct Step {
    /// What was done, as a name for the button: "Finish · Glow", "opening Butterfly".
    label: String,
    changes: Vec<Change>,
    /// The look before and after, where the step opened one.
    opened: Option<[Option<Arc<Opened>>; 2]>,
    at: Instant,
}

/// Far more than anybody counts back, and small: most steps are one value.
const DEEP: usize = 200;
/// Taps of an arrow key or digits typed into one value box are one change
/// of mind, not five.
const SAME_MOVE: Duration = Duration::from_millis(700);

#[derive(Debug, Default)]
pub struct History {
    past: Vec<Step>,
    future: Vec<Step>,
    /// A drag still in the hand.
    held: Option<Step>,
    /// Where everything stood at the end of the last frame, to see what
    /// opening a look replaced.
    seen: Vec<f32>,
    opened: Option<Arc<Opened>>,
}

/// What the panel shows of it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct EditsView {
    pub undo: Option<String>,
    pub redo: Option<String>,
    /// The look last opened or saved, and how many controls have moved
    /// since.
    pub look: Option<(String, usize)>,
}

/// What taking a step back or forward did.
#[derive(Debug, PartialEq)]
pub struct Moved {
    pub label: String,
    /// The one control it moved, if it was one.
    pub only: Option<ParamId>,
    /// The look now marked as the one on screen, if that changed.
    pub look: Option<Option<String>>,
}

pub fn values(registry: &ParamRegistry) -> Vec<f32> {
    registry.iter().map(|(id, _)| registry.target(id)).collect()
}

/// Controls worth taking back. Not the transport, which says when things
/// happen, and not a flash held for a beat.
fn counts(def: &ParamDef) -> bool {
    !def.transport && !def.gesture
}

fn between(registry: &ParamRegistry, from: &[f32], to: &[f32]) -> Vec<Change> {
    registry
        .iter()
        .filter(|(_, def)| counts(def))
        .filter_map(|(id, _)| {
            let (from, to) = (*from.get(id.index())?, *to.get(id.index())?);
            (from != to).then_some(Change { id, from, to })
        })
        .collect()
}

fn label(registry: &ParamRegistry, changes: &[Change]) -> String {
    let addr = |c: &Change| registry.defs()[c.id.index()].addr.as_str();
    if changes.len() > 1 && changes.iter().all(|c| stages::DrawnAs::SWITCHES.contains(&addr(c))) {
        return "Drawn as".into();
    }
    match changes {
        [one] => stages::full_name(addr(one)),
        [first, rest @ ..] => {
            format!("{} and {} more", stages::full_name(addr(first)), rest.len())
        }
        [] => String::new(),
    }
}

impl Step {
    /// Carry on with the same step: where it began stays, where it got to
    /// moves.
    fn add(&mut self, registry: &ParamRegistry, more: Vec<Change>) {
        for c in more {
            match self.changes.iter_mut().find(|h| h.id == c.id) {
                Some(have) => have.to = c.to,
                None => self.changes.push(c),
            }
        }
        self.changes.retain(|c| c.from != c.to);
        self.label = label(registry, &self.changes);
    }
}

impl History {
    /// The screens have just been drawn, and `before` is where the controls
    /// stood when that began. `holding` while a button is still down.
    pub fn drawn(&mut self, registry: &ParamRegistry, before: &[f32], holding: bool) {
        let changes = between(registry, before, &values(registry));
        if !changes.is_empty() {
            let mut step = self.held.take().unwrap_or_else(|| self.continued(&changes));
            step.add(registry, changes);
            step.at = Instant::now();
            self.held = Some(step);
        }
        if !holding && let Some(step) = self.held.take() {
            self.push(step);
        }
    }

    /// The last step, if this is more of it, or a fresh one.
    fn continued(&mut self, changes: &[Change]) -> Step {
        let more = |s: &mut Step| {
            s.at.elapsed() < SAME_MOVE
                && s.opened.is_none()
                && matches!((&s.changes[..], changes), ([a], [b]) if a.id == b.id)
        };
        self.past.pop_if(more).unwrap_or(Step {
            label: String::new(),
            changes: Vec::new(),
            opened: None,
            at: Instant::now(),
        })
    }

    fn push(&mut self, step: Step) {
        if step.changes.is_empty() {
            return;
        }
        self.future.clear();
        self.past.push(step);
        if self.past.len() > DEEP {
            self.past.remove(0);
        }
    }

    /// A look was opened, or saved, which marks it as the one to come back
    /// to. By whatever hand: a look replaces everything, and one opened by
    /// mistake is the change most worth taking back.
    pub fn opened(&mut self, registry: &ParamRegistry, name: &str) {
        let now = values(registry);
        let changes = between(registry, &self.seen, &now);
        let was = self.opened.take();
        self.opened = Some(Arc::new(Opened { name: name.into(), values: now }));
        if let Some(step) = self.held.take() {
            self.push(step);
        }
        self.push(Step {
            label: format!("opening {name}"),
            changes,
            opened: Some([was, self.opened.clone()]),
            at: Instant::now(),
        });
    }

    pub fn renamed(&mut self, from: &str, to: &str) {
        if let Some(o) = self.opened.as_ref().filter(|o| o.name == from) {
            self.opened = Some(Arc::new(Opened { name: to.into(), values: o.values.clone() }));
        }
    }

    /// A scene is on its way in, so the picture is no longer that look.
    pub fn left_look(&mut self) {
        self.opened = None;
    }

    /// The end of a frame, with where everything stands.
    pub fn settle(&mut self, now: Vec<f32>) {
        self.seen = now;
    }

    pub fn undo(&mut self, registry: &ParamRegistry) -> Option<Moved> {
        self.go(registry, true)
    }

    pub fn redo(&mut self, registry: &ParamRegistry) -> Option<Moved> {
        self.go(registry, false)
    }

    fn go(&mut self, registry: &ParamRegistry, back: bool) -> Option<Moved> {
        if self.held.is_some() {
            return None;
        }
        loop {
            let step = if back { self.past.pop() } else { self.future.pop() }?;
            // A control that is not where the step left it has been moved
            // since by something that is not a step. It is theirs.
            let mut moved = Vec::new();
            for c in &step.changes {
                let (at, to) = if back { (c.to, c.from) } else { (c.from, c.to) };
                if registry.target(c.id) == at {
                    registry.set(c.id, to);
                    moved.push(c.id);
                }
            }
            let look = step.opened.as_ref().map(|[was, is]| {
                self.opened = if back { was.clone() } else { is.clone() };
                self.opened.as_ref().map(|o| o.name.clone())
            });
            let label = step.label.clone();
            let gone = moved.is_empty();
            if gone {
                // Nothing of it is left to take back, so go on to the next
                // rather than have a press do nothing.
                continue;
            }
            if back { self.future.push(step) } else { self.past.push(step) }
            let only = (moved.len() == 1).then(|| moved[0]);
            return Some(Moved { label, only, look });
        }
    }

    /// What has moved since the look was opened.
    fn since(&self, registry: &ParamRegistry, now: &[f32]) -> Vec<Change> {
        let Some(o) = &self.opened else { return Vec::new() };
        let mut changes = between(registry, now, &o.values);
        changes.retain(|c| Kind::Look.owns_def(&registry.defs()[c.id.index()]));
        changes
    }

    /// Put the look back the way it was opened, as a step of its own.
    /// Returns its name.
    pub fn put_back(&mut self, registry: &ParamRegistry) -> Option<String> {
        let name = self.opened.as_ref()?.name.clone();
        let changes = self.since(registry, &values(registry));
        for c in &changes {
            registry.set(c.id, c.to);
        }
        self.push(Step {
            label: format!("putting {name} back"),
            changes,
            opened: None,
            at: Instant::now(),
        });
        Some(name)
    }

    pub fn view(&self, registry: &ParamRegistry, now: &[f32]) -> EditsView {
        EditsView {
            undo: self.past.last().map(|s| s.label.clone()),
            redo: self.future.last().map(|s| s.label.clone()),
            look: self.opened.as_ref().map(|o| (o.name.clone(), self.since(registry, now).len())),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn registry() -> ParamRegistry {
        let mut b = ParamRegistry::builder();
        for a in ["/fx/glow", "/fx/trail", "/shape/twist"] {
            b.add(ParamDef::new(a, 0.0, 1.0, 0.0));
        }
        b.add(ParamDef::new("/scene/time", 0.0, 8.0, 0.0).transport());
        b.build()
    }

    struct Hand {
        reg: ParamRegistry,
        h: History,
    }

    impl Hand {
        fn new() -> Self {
            let reg = registry();
            let mut h = History::default();
            h.settle(values(&reg));
            Self { reg, h }
        }
        /// One frame in which the screens set these.
        fn frame(&mut self, set: &[(&str, f32)], holding: bool) {
            let before = values(&self.reg);
            for (a, v) in set {
                assert!(self.reg.set_by_addr(a, *v));
            }
            self.h.drawn(&self.reg, &before, holding);
            self.h.settle(values(&self.reg));
        }
        fn at(&self, a: &str) -> f32 {
            self.reg.target(self.reg.id(a).unwrap())
        }
        fn undo(&mut self) -> Option<String> {
            let m = self.h.undo(&self.reg);
            self.h.settle(values(&self.reg));
            m.map(|m| m.label)
        }
        fn view(&self) -> EditsView {
            self.h.view(&self.reg, &values(&self.reg))
        }
        fn redo(&mut self) -> Option<String> {
            self.h.redo(&self.reg).map(|m| m.label)
        }
    }

    #[test]
    fn a_drag_is_one_step() {
        let mut a = Hand::new();
        for i in 1..=8 {
            a.frame(&[("/fx/glow", i as f32 / 10.0)], true);
        }
        a.frame(&[], false);
        assert_eq!(a.h.past.len(), 1);
        assert_eq!(a.undo().as_deref(), Some("Finish · Glow"));
        assert_eq!(a.at("/fx/glow"), 0.0);
        a.redo();
        assert_eq!(a.at("/fx/glow"), 0.8);
        assert_eq!(a.undo().as_deref(), Some("Finish · Glow"));
        assert_eq!(a.undo(), None);
    }

    #[test]
    fn a_new_step_forgets_what_was_undone() {
        let mut a = Hand::new();
        a.frame(&[("/fx/glow", 0.5)], false);
        a.undo();
        a.frame(&[("/fx/trail", 0.5)], false);
        assert_eq!(a.redo(), None);
    }

    /// Typing 0.75 sets 0, 0.7 and 0.75 on the way.
    #[test]
    fn typing_a_value_is_one_step() {
        let mut a = Hand::new();
        for v in [0.7, 0.75] {
            a.frame(&[("/fx/glow", v)], false);
        }
        a.frame(&[("/fx/trail", 0.2)], false);
        assert_eq!(a.h.past.len(), 2);
        a.undo();
        a.undo();
        assert_eq!((a.at("/fx/glow"), a.at("/fx/trail")), (0.0, 0.0));
    }

    /// A pad or another machine has moved it since. Undo leaves theirs
    /// alone, and goes on to something it can take back.
    #[test]
    fn undo_never_takes_back_somebody_elses_change() {
        let mut a = Hand::new();
        a.frame(&[("/fx/trail", 0.3)], false);
        a.frame(&[("/fx/glow", 0.5)], false);
        a.reg.set_by_addr("/fx/glow", 0.9);
        a.h.settle(values(&a.reg));
        assert_eq!(a.undo().as_deref(), Some("Finish · Trails"));
        assert_eq!((a.at("/fx/glow"), a.at("/fx/trail")), (0.9, 0.0));
    }

    #[test]
    fn transport_is_not_a_step() {
        let mut a = Hand::new();
        a.frame(&[("/scene/time", 4.0)], false);
        assert_eq!(a.undo(), None);
    }

    #[test]
    fn a_look_opened_by_mistake_comes_back_edits_and_all() {
        let mut a = Hand::new();
        a.frame(&[("/fx/glow", 0.5)], false);
        // Applied by the engine, between frames, as every recall is.
        a.reg.set_by_addr("/fx/glow", 0.1);
        a.reg.set_by_addr("/shape/twist", 0.6);
        a.h.opened(&a.reg, "Butterfly");
        a.h.settle(values(&a.reg));
        assert_eq!(a.view().look, Some(("Butterfly".into(), 0)));
        a.frame(&[("/fx/trail", 0.4)], false);
        assert_eq!(a.view().look, Some(("Butterfly".into(), 1)));
        a.undo();
        assert_eq!(a.undo().as_deref(), Some("opening Butterfly"));
        assert_eq!((a.at("/fx/glow"), a.at("/shape/twist")), (0.5, 0.0));
        assert_eq!(a.view().look, None, "no look was open before it");
        a.redo();
        assert_eq!(a.view().look, Some(("Butterfly".into(), 0)));
    }

    #[test]
    fn putting_a_look_back_can_itself_be_undone() {
        let mut a = Hand::new();
        a.h.opened(&a.reg, "Tunnel");
        a.frame(&[("/fx/glow", 0.5)], false);
        a.frame(&[("/shape/twist", 0.5)], false);
        assert_eq!(a.h.put_back(&a.reg).as_deref(), Some("Tunnel"));
        assert_eq!((a.at("/fx/glow"), a.at("/shape/twist")), (0.0, 0.0));
        a.h.settle(values(&a.reg));
        a.undo();
        assert_eq!((a.at("/fx/glow"), a.at("/shape/twist")), (0.5, 0.5));
    }
}
