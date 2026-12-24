//! Which control affects which, said on the panel.
//!
//! Three questions, answered from the one table of needs that the app holds
//! to real pictures (`needs.rs` there): why does this do nothing, what does
//! it depend on, and what depends on it. "Show me" answers a fourth, what
//! it looks like, by moving the control and putting it back.

use std::sync::Arc;
use std::time::Instant;

use vizz_mod::ModEngine;
use vizz_params::{Need, ParamId, ParamRegistry};

use crate::panel::PanelState;
use crate::stages::{self, Row};

/// What is stopping a control, or `None` for one that can act.
///
/// A control is quiet only when nothing could be letting it through: not
/// the faders, not the values the renderer has this frame, and nothing it
/// waits on being moved by a modulator. A reason that blinked in and out
/// with an LFO would be worse than none.
pub(crate) fn quiet<'r>(
    registry: &'r ParamRegistry,
    state: &PanelState,
    modulation: &ModEngine,
    id: ParamId,
) -> Option<&'r Need> {
    let fact = |f| state.facts.contains(&f);
    let need = registry.unmet(id, |p| registry.target(p), fact)?;
    // Smoothing closes on a value and never quite lands, so one that has
    // all but arrived has arrived.
    let live = |p: ParamId| {
        let (def, set) = (&registry.defs()[p.index()], registry.target(p));
        let now = state.modulated.get(p.index()).copied().unwrap_or(set);
        if (now - set).abs() < (def.max - def.min) * 1e-3 { set } else { now }
    };
    registry.unmet(id, live, fact)?;
    let mut driven = false;
    need.when.each_param(&mut |p| {
        driven |= modulation.drives(&registry.defs()[p.index()].addr);
    });
    (!driven).then_some(need)
}

/// The reason last said in a run of rows, so that nine of them waiting on
/// one lamp say it once.
#[derive(Clone, Default)]
pub(crate) struct Said(Option<(&'static str, Option<&'static str>)>);

/// Say why the next row does nothing, above it, with the press that puts it
/// right, unless the row before it was waiting on the same thing.
pub(crate) fn say_why(
    ui: &mut egui::Ui,
    registry: &ParamRegistry,
    need: Option<&Need>,
    indent: f32,
    said: &mut Said,
) {
    let now = need.map(|n| (n.why, n.fix.as_ref().map(|f| f.label)));
    if said.0 == now {
        return;
    }
    said.0 = now;
    let Some(need) = need else { return };
    ui.horizontal_wrapped(|ui| {
        ui.add_space(indent);
        ui.label(
            egui::RichText::new(need.why)
                .size(vizz_design::text::CAPTION)
                .color(vizz_design::ink::SECONDARY),
        );
        let Some(fix) = &need.fix else { return };
        let does = || {
            let each = fix.set.iter().map(|(p, v)| {
                let def = &registry.defs()[p.index()];
                let to = def.label_for(*v).map_or_else(|| format!("{v}"), str::to_string);
                format!("{} to {to}", stages::full_name(&def.addr))
            });
            each.collect::<Vec<_>>().join("\n")
        };
        if ui.small_button(fix.label).on_hover_ui(|ui| _ = ui.label(does())).clicked() {
            for (p, v) in &fix.set {
                registry.set(*p, *v);
            }
        }
    });
}

/// The controls a need hangs from, as a person would name them.
///
/// Some needs can be met half a dozen ways: a lamp wants particles, or a
/// fractal, or haze, or a room drawn solid. All of them are true and a list
/// of them helps nobody, and it would tie the haze to the whole camera. So
/// where the ways are many, the tie is to the one the press would take.
fn ties(need: &Need) -> Vec<ParamId> {
    const FEW: usize = 3;
    let mut all = Vec::new();
    need.when.each_param(&mut |p| {
        if !all.contains(p) {
            all.push(*p);
        }
    });
    match &need.fix {
        Some(fix) if all.len() > FEW => fix.set.iter().map(|(p, _)| *p).collect(),
        _ => all,
    }
}

/// The pressed control and everything tied to it.
pub(crate) struct Links {
    of: ParamId,
    /// What it waits on.
    pub depends: Vec<ParamId>,
    /// What waits on it.
    pub affects: Vec<ParamId>,
    /// Nearly every control waits on it, too many to name.
    pub everything: bool,
}

impl Links {
    pub fn new(registry: &ParamRegistry, of: ParamId) -> Self {
        let on_panel: Vec<_> =
            registry.iter().filter(|(_, d)| d.listed && !d.transport).collect();
        // What most of the panel needs, such as the master being up, is
        // true of everything and so tells nobody anything about one thing.
        let broad = |need: &Need| {
            let same = |d: &vizz_params::ParamDef| d.needs.iter().any(|n| n.why == need.why);
            on_panel.iter().filter(|(_, d)| same(d)).count() * 3 > on_panel.len()
        };
        let mut links =
            Self { of, depends: Vec::new(), affects: Vec::new(), everything: false };
        for need in registry.defs()[of.index()].needs.iter().filter(|n| !broad(n)) {
            for p in ties(need) {
                if !links.depends.contains(&p) {
                    links.depends.push(p);
                }
            }
        }
        for (id, def) in &on_panel {
            let mut said = def.needs.iter().filter(|n| ties(n).contains(&of)).peekable();
            links.everything |= said.peek().is_some_and(|n| broad(n));
            if said.any(|n| !broad(n)) {
                links.affects.push(*id);
            }
        }
        // In the order the panel lists them.
        for list in [&mut links.depends, &mut links.affects] {
            let order: Vec<_> = stages::rows(registry).iter().map(|r| r.id).collect();
            list.sort_by_key(|p| order.iter().position(|o| o == p));
        }
        links
    }

    pub fn is(&self, id: ParamId) -> bool {
        self.of == id
    }

    pub fn touches(&self, id: ParamId) -> bool {
        self.depends.contains(&id) || self.affects.contains(&id)
    }
}

fn links_id() -> egui::Id {
    egui::Id::new("control-links")
}
fn pressed_id() -> egui::Id {
    egui::Id::new("pressed-control")
}
fn reveal_id() -> egui::Id {
    egui::Id::new("reveal-control")
}
fn sweep_id() -> egui::Id {
    egui::Id::new("control-sweep")
}

/// Work out the pressed control's ties once a frame, for every row to read.
pub(crate) fn begin(ui: &egui::Ui, registry: &ParamRegistry) {
    let pressed: Option<ParamId> = ui.data(|d| d.get_temp(pressed_id()));
    let links = pressed.map(|p| Arc::new(Links::new(registry, p)));
    ui.data_mut(|d| d.insert_temp(links_id(), links));
}

pub(crate) fn links(ui: &egui::Ui) -> Option<Arc<Links>> {
    ui.data(|d| d.get_temp::<Option<Arc<Links>>>(links_id())).flatten()
}

/// Press a control's name: say what it is tied to, or stop.
pub(crate) fn press(ui: &egui::Ui, id: ParamId) {
    ui.data_mut(|d| match d.get_temp::<ParamId>(pressed_id()) {
        Some(p) if p == id => d.remove::<ParamId>(pressed_id()),
        _ => _ = d.insert_temp(pressed_id(), id),
    });
}

/// Bring a control into view, unless the list is showing a search, which
/// is somebody else's question and not to be cleared for this.
pub(crate) fn show(ctx: &egui::Context, id: ParamId) {
    if !crate::panel::searching(ctx) {
        ctx.data_mut(|d| d.insert_temp(reveal_id(), id));
    }
}

/// The control the list should open its way to, if one was asked for.
pub(crate) fn to_reveal(ui: &egui::Ui) -> Option<ParamId> {
    ui.data(|d| d.get_temp(reveal_id()))
}

/// The list has got there.
pub(crate) fn revealed(ui: &egui::Ui) {
    ui.data_mut(|d| d.remove::<ParamId>(reveal_id()));
}

/// Names to list before saying how many more there are.
const NAMED: usize = 8;

/// Under a pressed control: what it does, what it is tied to, and a go at
/// moving it.
pub(crate) fn detail(ui: &mut egui::Ui, registry: &ParamRegistry, row: &Row, quiet: bool) {
    let Some(links) = links(ui) else { return };
    ui.indent("control-detail", |ui| {
        let hint = row.entry.map_or(row.def.help, |e| e.hint);
        ui.label(egui::RichText::new(hint).color(vizz_design::ink::SECONDARY));
        tied(ui, registry, "Depends on", &links.depends);
        if links.everything {
            ui.small("Affects nearly everything");
        } else {
            tied(ui, registry, "Affects", &links.affects);
        }
        ui.horizontal(|ui| {
            // Not in Play: those are flashes and blackouts, and the hand
            // that wants one is already on it.
            if row.entry.is_some_and(|e| e.stage != "Live") && !quiet {
                show_me(ui, registry, row.id);
            }
            ui.label(
                egui::RichText::new(&row.def.addr)
                    .monospace()
                    .size(vizz_design::text::CAPTION)
                    .color(vizz_design::ink::TERTIARY),
            );
        });
    });
}

fn tied(ui: &mut egui::Ui, registry: &ParamRegistry, label: &str, list: &[ParamId]) {
    if list.is_empty() {
        return;
    }
    // Five switches between them say how the form is drawn, and the panel
    // offers them as one choice. A thing tied to the lot is tied to that.
    let addr = |id: &ParamId| registry.defs()[id.index()].addr.as_str();
    let choice = |id: &&ParamId| stages::DrawnAs::SWITCHES.contains(&addr(id));
    let drawn_as = list.iter().filter(choice).count() > 1;
    let list: Vec<_> = list.iter().filter(|id| !(drawn_as && choice(id))).collect();
    ui.horizontal_wrapped(|ui| {
        ui.small(label);
        if drawn_as && ui.small_button("Drawn as").on_hover_text("go to it").clicked() {
            crate::panel::jump_to(ui, "Drawn as");
        }
        for id in list.iter().take(NAMED) {
            if ui.small_button(stages::full_name(addr(id))).on_hover_text("go to it").clicked() {
                ui.data_mut(|d| {
                    d.insert_temp(pressed_id(), **id);
                    d.insert_temp(reveal_id(), **id);
                });
            }
        }
        if list.len() > NAMED {
            ui.small(format!("and {} more", list.len() - NAMED));
        }
    });
}

/// A control being moved through its range so that somebody can see what it
/// does. It runs whether or not the panel is on screen, because what it
/// moved has to be put back.
#[derive(Clone, Copy)]
struct Sweep {
    id: ParamId,
    was: f32,
    last: f32,
    began: Instant,
    stop: bool,
}

/// Slow enough to see, short enough to wait for.
const SWEEP_SECS: f32 = 3.0;

impl Sweep {
    /// Move on to `secs` in. False once it is over.
    ///
    /// It gives way to anything else that moves the control: a hand, a
    /// pad, a cue. Putting back a value somebody has since replaced would
    /// be taking theirs away.
    fn step(&mut self, registry: &ParamRegistry, secs: f32) -> bool {
        if registry.target(self.id) != self.last {
            return false;
        }
        let def = &registry.defs()[self.id.index()];
        // Up to the top, down to the bottom, and home, a third each.
        let stops = [self.was, def.max, def.min, self.was];
        let along = (secs / SWEEP_SECS * 3.0).clamp(0.0, 3.0);
        let leg = (along as usize).min(2);
        let t = along - leg as f32;
        let eased = t * t * (3.0 - 2.0 * t);
        let at = if along >= 3.0 {
            self.was
        } else {
            stops[leg] + (stops[leg + 1] - stops[leg]) * eased
        };
        registry.set(self.id, at);
        self.last = registry.target(self.id);
        along < 3.0
    }
}

fn show_me(ui: &mut egui::Ui, registry: &ParamRegistry, id: ParamId) {
    let running = ui.data(|d| d.get_temp::<Sweep>(sweep_id()));
    if let Some(mut sweep) = running.filter(|s| s.id == id) {
        if ui.small_button("Stop").on_hover_text("put it back now").clicked() {
            // Home on the next tick, not here: what the panel does while
            // it draws is an edit to be undone, and this is not one.
            sweep.stop = true;
            ui.data_mut(|d| d.insert_temp(sweep_id(), sweep));
        }
        return;
    }
    let button = egui::Button::new("Show me").small();
    if ui
        .add_enabled(running.is_none(), button)
        .on_hover_text(
            "moves it through its range and puts it back, in three seconds. \
             Your outputs show it too",
        )
        .clicked()
    {
        let was = registry.target(id);
        let sweep = Sweep { id, was, last: was, began: Instant::now(), stop: false };
        ui.data_mut(|d| d.insert_temp(sweep_id(), sweep));
    }
}

/// End a sweep now, with its control back home, so that what comes next
/// finds everything where the person left it.
pub(crate) fn stop(ctx: &egui::Context, registry: &ParamRegistry) {
    if let Some(mut sweep) = ctx.data(|d| d.get_temp::<Sweep>(sweep_id())) {
        sweep.step(registry, SWEEP_SECS);
        ctx.data_mut(|d| d.remove::<Sweep>(sweep_id()));
    }
}

/// The control a sweep is holding: where it belongs, and where the sweep
/// last put it.
pub(crate) fn sweeping(ctx: &egui::Context) -> Option<(ParamId, f32, f32)> {
    ctx.data(|d| d.get_temp::<Sweep>(sweep_id())).map(|s| (s.id, s.was, s.last))
}

/// Carry a sweep on, once a frame, wherever the panel is.
pub(crate) fn tick(ctx: &egui::Context, registry: &ParamRegistry) {
    let Some(mut sweep) = ctx.data(|d| d.get_temp::<Sweep>(sweep_id())) else { return };
    let secs = if sweep.stop { SWEEP_SECS } else { sweep.began.elapsed().as_secs_f32() };
    let going = sweep.step(registry, secs);
    ctx.data_mut(|d| {
        if going {
            d.insert_temp(sweep_id(), sweep);
        } else {
            d.remove::<Sweep>(sweep_id());
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use vizz_params::{ParamDef, When};

    fn lamps() -> ParamRegistry {
        let mut b = ParamRegistry::builder();
        b.add(ParamDef::new("/light/1/level", 0.0, 2.0, 0.0));
        b.add(ParamDef::new("/light/1/tint", 0.0, 1.0, 0.0));
        b.add(ParamDef::new("/light/1/hue", 0.0, 1.0, 0.25));
        // Enough others that the lamp's needs are not most of the panel's.
        for n in ["trail", "mirror", "kaleido", "warp", "zoom", "spin", "glow"] {
            b.add(ParamDef::new(format!("/fx/{n}"), 0.0, 1.0, 0.0));
        }
        let lit = || {
            Need::new(When::Above("/light/1/level".to_string(), 0.0), "This lamp is off")
                .or("Turn it on", vec![("/light/1/level".to_string(), 1.0)])
        };
        b.fill_needs(|addr| match addr {
            "/light/1/tint" => vec![lit()],
            "/light/1/hue" => vec![
                lit(),
                Need::new(When::Above("/light/1/tint".to_string(), 0.0), "This lamp is white"),
            ],
            _ => vec![],
        });
        b.build()
    }

    #[test]
    fn a_reason_shows_only_while_nothing_could_let_it_through() {
        let reg = lamps();
        let (level, hue) = (reg.id("/light/1/level").unwrap(), reg.id("/light/1/hue").unwrap());
        let mut state = PanelState::default();
        let mut mods = ModEngine::with_defaults();
        let why = |state: &PanelState, mods: &ModEngine| {
            quiet(&reg, state, mods, hue).map(|n| n.why)
        };
        assert_eq!(why(&state, &mods), Some("This lamp is off"));
        // Still fading out, so it still shows; then as good as gone.
        state.modulated = reg.defs().iter().map(|d| d.default).collect();
        state.modulated[level.index()] = 0.4;
        state.modulated[reg.id("/light/1/tint").unwrap().index()] = 0.4;
        assert_eq!(why(&state, &mods), None);
        state.modulated[level.index()] = 1e-5;
        assert_eq!(why(&state, &mods), Some("This lamp is off"));
        // A modulator takes it above and below nothing all night.
        mods.attach_modulator("/light/1/level", 0.5);
        assert_eq!(why(&state, &mods), None);
    }

    #[test]
    fn a_control_knows_what_it_is_tied_to() {
        let reg = lamps();
        let id = |a| reg.id(a).unwrap();
        let (level, tint, hue) =
            (id("/light/1/level"), id("/light/1/tint"), id("/light/1/hue"));
        let l = Links::new(&reg, tint);
        assert_eq!((l.depends.as_slice(), l.affects.as_slice()), (&[level][..], &[hue][..]));
        assert!(l.is(tint) && l.touches(level) && l.touches(hue));
        assert!(!l.touches(id("/fx/glow")));
        let l = Links::new(&reg, level);
        assert_eq!(l.affects.len(), 2, "the lamp's level affects its gel and its hue");
    }

    #[test]
    fn show_me_goes_both_ways_and_comes_home() {
        let reg = lamps();
        let id = reg.id("/light/1/hue").unwrap();
        let mut s = Sweep { id, was: 0.25, last: 0.25, began: Instant::now(), stop: false };
        let (mut low, mut high) = (1.0f32, 0.0f32);
        for i in 0..60 {
            assert!(s.step(&reg, i as f32 * 0.05), "stopped early at {i}");
            low = low.min(reg.target(id));
            high = high.max(reg.target(id));
        }
        assert!(low < 0.02 && high > 0.98, "only went from {low} to {high}");
        assert!(!s.step(&reg, SWEEP_SECS + 0.2));
        assert_eq!(reg.target(id), 0.25);
    }

    /// Haze is one of four ways to give a camera something to look at. That
    /// does not make the camera one of the things haze is for.
    #[test]
    fn a_need_met_many_ways_ties_to_the_one_offered() {
        let mut b = ParamRegistry::builder();
        for a in ["/count", "/solid", "/room", "/haze", "/orbit", "/a", "/b", "/c"] {
            b.add(ParamDef::new(a, 0.0, 1.0, 0.0));
        }
        b.fill_needs(|addr| {
            let any = ["/count", "/solid", "/room", "/haze"];
            let any = any.map(|a| When::Above(a.to_string(), 0.0)).to_vec();
            let need = Need::new(When::Any(any), "There is nothing here to look at");
            if addr == "/orbit" {
                vec![need.or("Add particles", vec![("/count".to_string(), 1.0)])]
            } else {
                vec![]
            }
        });
        let reg = b.build();
        let id = |a| reg.id(a).unwrap();
        assert_eq!(Links::new(&reg, id("/orbit")).depends, [id("/count")]);
        assert_eq!(Links::new(&reg, id("/count")).affects, [id("/orbit")]);
        assert!(Links::new(&reg, id("/haze")).affects.is_empty());
    }

    /// A pad fired, or a hand on the fader: theirs is the value to keep.
    #[test]
    fn show_me_gives_way_to_anybody_else() {
        let reg = lamps();
        let id = reg.id("/light/1/hue").unwrap();
        let mut s = Sweep { id, was: 0.25, last: 0.25, began: Instant::now(), stop: false };
        assert!(s.step(&reg, 0.5));
        reg.set(id, 0.6);
        assert!(!s.step(&reg, 0.6));
        assert_eq!(reg.target(id), 0.6);
    }
}
