//! What has to be true before a control does anything.
//!
//! Most of vizz's controls depend on another: a pen's weight does nothing
//! until the pen is on, a lamp's colour does nothing until the lamp is lit.
//! A [`Need`] states one such dependency as data, with the reason in words,
//! so the panel can say why a control is quiet, and which others it hangs
//! from, without a second list that drifts from the renderer.
//!
//! This is only the vocabulary. The app owns the table of what depends on
//! what, as it owns the help lines, and tests it against real pictures.

use crate::ParamId;

/// Something the parameters alone cannot say, which the caller has to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Fact {
    /// A live picture is arriving from a camera, a file or another app.
    LivePicture,
    /// The form on show knows which way its surface faces. Loaded scans
    /// and generated clouds do; the built-in formulas do not.
    FacingForm,
}

/// A condition on the current values. `P` is how a parameter is named: an
/// address while the table is written, a [`ParamId`] once it is built.
#[derive(Debug, Clone, PartialEq)]
pub enum When<P> {
    /// The value is over this.
    Above(P, f32),
    /// The value is this or over.
    AtLeast(P, f32),
    /// The value is further from zero than this, either way.
    Away(P, f32),
    /// The value rounds to one of these positions.
    Step(P, &'static [u32]),
    /// Not about a parameter at all. See [`Fact`].
    Outside(Fact),
    Not(Box<When<P>>),
    Any(Vec<When<P>>),
    All(Vec<When<P>>),
}

impl<P> When<P> {
    pub fn holds(&self, value: &impl Fn(&P) -> f32, fact: &impl Fn(Fact) -> bool) -> bool {
        match self {
            When::Above(p, x) => value(p) > *x,
            When::AtLeast(p, x) => value(p) >= *x,
            When::Away(p, x) => value(p).abs() > *x,
            When::Step(p, steps) => steps.contains(&(value(p).round().max(0.0) as u32)),
            When::Outside(f) => fact(*f),
            When::Not(w) => !w.holds(value, fact),
            When::Any(ws) => ws.iter().any(|w| w.holds(value, fact)),
            When::All(ws) => ws.iter().all(|w| w.holds(value, fact)),
        }
    }

    /// The same condition with every parameter renamed.
    pub fn map<Q>(self, f: &impl Fn(P) -> Q) -> When<Q> {
        let each = |ws: Vec<When<P>>| ws.into_iter().map(|w| w.map(f)).collect();
        match self {
            When::Above(p, x) => When::Above(f(p), x),
            When::AtLeast(p, x) => When::AtLeast(f(p), x),
            When::Away(p, x) => When::Away(f(p), x),
            When::Step(p, s) => When::Step(f(p), s),
            When::Outside(fact) => When::Outside(fact),
            When::Not(w) => When::Not(Box::new(w.map(f))),
            When::Any(ws) => When::Any(each(ws)),
            When::All(ws) => When::All(each(ws)),
        }
    }

    /// Call `f` with every parameter this looks at.
    pub fn each_param(&self, f: &mut impl FnMut(&P)) {
        match self {
            When::Above(p, _) | When::AtLeast(p, _) | When::Away(p, _) | When::Step(p, _) => f(p),
            When::Outside(_) => {}
            When::Not(w) => w.each_param(f),
            When::Any(ws) | When::All(ws) => ws.iter().for_each(|w| w.each_param(f)),
        }
    }
}

/// The press that meets a need: what it does in words, and the values that
/// do it. It changes what stands in the way and nothing else.
#[derive(Debug, Clone, PartialEq)]
pub struct Fix<P = ParamId> {
    pub label: &'static str,
    pub set: Vec<(P, f32)>,
}

/// One thing a control depends on. A control with several needs them all,
/// in the order they are listed: the first one unmet is the one to say.
#[derive(Debug, Clone, PartialEq)]
pub struct Need<P = ParamId> {
    pub when: When<P>,
    /// Why the control does nothing while this is unmet, as a person would
    /// say it: "The pen is off".
    pub why: &'static str,
    /// How to put it right in one press, where values alone can.
    pub fix: Option<Fix<P>>,
}

impl<P> Need<P> {
    pub fn new(when: When<P>, why: &'static str) -> Self {
        Self { when, why, fix: None }
    }

    /// The same need, met by setting these.
    pub fn or(self, label: &'static str, set: Vec<(P, f32)>) -> Self {
        Self { fix: Some(Fix { label, set }), ..self }
    }

    /// The same need with every parameter renamed.
    pub fn map<Q>(self, f: &impl Fn(P) -> Q) -> Need<Q> {
        Need {
            when: self.when.map(f),
            why: self.why,
            fix: self.fix.map(|x| Fix {
                label: x.label,
                set: x.set.into_iter().map(|(p, v)| (f(p), v)).collect(),
            }),
        }
    }
}
