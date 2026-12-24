//! The panel's order: what every control is called, and where it sits.
//!
//! A look is built in seven stages, in the order the renderer works
//! through them: what it is made of, how each particle is drawn, where the
//! colour comes from, what light falls on it, where you stand, the pattern
//! behind or over it, and what happens to the whole picture. The master
//! and the punches follow, because they are for playing rather than
//! building.
//!
//! The names here are for people; the OSC addresses are for wires. An
//! address is public and stable, in show files and in scripts nobody can
//! go and edit, so it never moves to please the panel, and the search
//! finds a control by either.
//!
//! Two levels and no more: a stage shows its main controls, and folds the
//! rest under one heading each. A fold is never inside a fold. The lamps,
//! the wells and the inks are captions within theirs.

use std::sync::OnceLock;

use vizz_params::{ParamDef, ParamId, ParamRegistry};

/// One control as the table spells it. `#` in the address stands for the
/// instance, in a fold that has them.
struct Control {
    addr: &'static str,
    name: &'static str,
    hint: &'static str,
}

const fn c(addr: &'static str, name: &'static str, hint: &'static str) -> Control {
    Control { addr, name, hint }
}

/// Controls wanted sometimes, under one heading.
struct FoldSpec {
    title: &'static str,
    controls: &'static [Control],
    /// The things this fold has several of: how the address numbers each,
    /// and what a person calls it. Addresses count from zero in places;
    /// people do not.
    each: &'static [(&'static str, &'static str)],
    each_controls: &'static [Control],
}

const fn fold(title: &'static str, controls: &'static [Control]) -> FoldSpec {
    FoldSpec { title, controls, each: &[], each_controls: &[] }
}

const fn layer(title: &'static str, each: &'static [(&'static str, &'static str)]) -> FoldSpec {
    FoldSpec { title, controls: &[], each, each_controls: LAYER }
}

struct StageSpec {
    title: &'static str,
    /// What the stage decides, in a few words beside its name.
    job: &'static str,
    /// Always on show.
    main: &'static [Control],
    folds: &'static [FoldSpec],
}

const LAYER: &[Control] = &[
    c("/l#/kind", "Print", "What this layer draws."),
    c("/l#/freq", "How many", "How often it repeats. Two layers at close counts make moiré."),
    c("/l#/scale", "Scale", "Bigger or smaller."),
    c("/l#/color", "Ink", "Which of the four inks it prints in."),
    c("/l#/opacity", "Strength", "From nothing to full ink."),
    c("/l#/drift", "Drift", "How fast it walks. Speed, in Shape, scales it."),
    c("/l#/duty", "Thickness", "Ink against paper."),
    c("/l#/sides", "Sides", "How many corners a polygon or a star has."),
    c("/l#/inset", "Points", "How deep a star is cut."),
    c("/l#/fold", "Kaleidoscope", "Folds it into wedges."),
    c("/l#/rot", "Turn", "Rotates it."),
    c("/l#/x", "Across", "Moves it sideways."),
    c("/l#/y", "Up", "Moves it up or down."),
    c("/l#/phase", "Step", "Jumps it along by part of a repeat."),
    c("/l#/invert", "Swap", "Prints the gaps instead."),
    c("/l#/blend", "Mix", "How it mixes with what is under it."),
];

const STAGES: &[StageSpec] = &[
    StageSpec {
        title: "Shape",
        job: "what it is made of",
        main: &[
            c("/shape/mode", "Form", "What the particles make. Between two forms, they morph."),
            c("/shape/morph", "Morph on", "Pushes the form towards the next one along."),
            c("/particles/count", "Particles", "How many there are. None leaves only the pattern."),
            c("/particles/spread", "Scale", "How big the whole form is."),
            c("/particles/speed", "Speed", "How fast everything moves, patterns included."),
            c("/shape/twist", "Twist", "Wrings the form round its own height."),
        ],
        folds: &[
            fold(
                "Wind",
                &[
                    c("/shape/wind", "Wind", "Blows the form about."),
                    c("/shape/wind_rate", "Gustiness", "How fast the wind changes."),
                ],
            ),
            FoldSpec {
                title: "Gravity",
                controls: &[c("/gravity/amount", "Gravity", "All four wells at once.")],
                each: &[("0", "Well 1"), ("1", "Well 2"), ("2", "Well 3"), ("3", "Well 4")],
                each_controls: &[
                    c("/gravity/#/strength", "Pull", "Above zero pulls in, below pushes away."),
                    c("/gravity/#/radius", "Reach", "How far the well is felt."),
                    c("/gravity/#/x", "Left to right", "Where the well sits."),
                    c("/gravity/#/y", "Up and down", "Where the well sits."),
                    c("/gravity/#/z", "Near and far", "Where the well sits."),
                ],
            },
            fold(
                "Video",
                &[
                    c("/video/depth", "Relief", "How far a live picture is pushed into depth."),
                    c("/video/relief", "Pushed by", "What in the picture pushes it."),
                ],
            ),
        ],
    },
    StageSpec {
        title: "Drawn as",
        job: "what each particle looks like",
        main: &[
            c("/particles/size", "Size", "How big each particle is."),
            c("/particles/brightness", "Brightness", "How strong the particles are, before any finish."),
        ],
        folds: &[
            fold(
                AS_LIGHT,
                &[
                    c("/particles/stroke", "Stroke", "A dot, a line along its path, or a streak of its motion."),
                    c("/particles/stroke_len", "Length", "How long a line or a streak is."),
                ],
            ),
            fold(
                AS_SOLID,
                &[
                    c("/particles/surface", "Solid", "Lit surfaces with depth and shadow, in place of light."),
                    c("/particles/glyph", "Piece", "What each solid particle is."),
                    c("/particles/liquid", "Melt", "Melts the pieces into one glossy surface."),
                    c("/particles/ink", "Pen", "Draws the solid as a pen would."),
                    c("/particles/ink_weight", "Pen weight", "How heavy the pen is."),
                    c("/particles/solid", "Fractal", "Sets a solid fractal among the particles."),
                    c("/particles/solid_detail", "Fractal detail", "The one knob each fractal has."),
                ],
            ),
            fold(AS_PAINT, &[c("/particles/splat", "Opacity", "How solid each dab of paint is.")]),
            fold(
                "Web",
                &[
                    c("/particles/plexus", "Web", "Lines between particles that come close."),
                    c("/particles/plexus_reach", "How close", "How near two must be to join."),
                ],
            ),
        ],
    },
    StageSpec {
        title: "Colour",
        job: "where its colour comes from",
        main: &[
            c("/color/palette", "Palette", "The run of colours the form is painted from."),
            c("/particles/hue", "Hue", "Which colour the one-hue palette starts from."),
            c("/color/spread", "Range", "How much of the palette is used at once."),
            c("/color/drive", "Follows", "What decides which colour a particle gets."),
            c("/particles/saturation", "Saturation", "From grey to full colour."),
        ],
        folds: &[],
    },
    StageSpec {
        title: "Light",
        job: "what falls on it",
        main: &[c("/light/ambient", "Everywhere", "Even light on everything. Lower it to let the lamps show.")],
        folds: &[
            FoldSpec {
                title: "Lamps",
                controls: &[
                    c("/light/torch", "On the camera", "Lamp 1 travels with you."),
                    c("/light/shape", "Modelling", "How much a lamp favours the side facing it."),
                ],
                each: &[("1", "Lamp 1"), ("2", "Lamp 2")],
                each_controls: &[
                    c("/light/#/level", "Level", "How bright the lamp is."),
                    c("/light/#/tint", "Gel", "From white to full colour."),
                    c("/light/#/hue", "Hue", "The colour of the gel."),
                    c("/light/#/radius", "Reach", "How far it throws."),
                    c("/light/#/x", "Left to right", "Where the lamp hangs."),
                    c("/light/#/y", "Up and down", "Where the lamp hangs."),
                    c("/light/#/z", "Near and far", "Where the lamp hangs."),
                ],
            },
            fold(
                "Sun",
                &[
                    c("/sun/level", "Sun", "One hard light from far away, with shadows."),
                    c("/sun/azimuth", "Around", "Which side it comes from."),
                    c("/sun/elevation", "Height", "How high it is."),
                    c("/sun/tint", "Gel", "From white to full colour."),
                    c("/sun/hue", "Hue", "The colour of the gel."),
                ],
            ),
            fold(
                "Haze",
                &[
                    c("/light/haze", "Haze", "Smoke in the air for beams to cut through."),
                    c("/light/smoke", "From particles", "How much the particles thicken it."),
                    c("/light/scatter", "Glare", "How much a lamp flares when you look into it."),
                ],
            ),
        ],
    },
    StageSpec {
        title: "Camera",
        job: "where you stand",
        main: &[
            c("/camera/distance", "Distance", "Walk closer or further."),
            c("/camera/orbit", "Around", "Walk round it."),
            c("/camera/elevation", "Height", "Look from above or below."),
            c("/camera/fov", "Lens", "Wide or long."),
            c("/camera/move", "Move", "A camera path that runs in time with the music."),
            c("/camera/move_bars", "Bars a cycle", "How long one pass of the move takes."),
            c("/camera/move_size", "How far", "How big the move is."),
        ],
        folds: &[
            fold(
                "Focus",
                &[
                    c("/camera/defocus", "Blur", "Softens what is out of focus."),
                    c("/camera/focus", "Focus at", "The distance that stays sharp."),
                ],
            ),
            fold(
                "Framing",
                &[
                    c("/camera/pan_x", "Shift across", "Slides the picture sideways."),
                    c("/camera/pan_y", "Shift up", "Slides the picture up or down."),
                    c("/camera/at_x", "Aim across", "Points the camera at another spot."),
                    c("/camera/at_y", "Aim up", "Points the camera at another spot."),
                    c("/camera/at_z", "Aim deep", "Points the camera at another spot."),
                ],
            ),
            fold(
                ROOM,
                &[
                    c("/room/brightness", "Room", "A box round the form."),
                    c("/room/depth", "Depth", "How deep the box is."),
                    c("/room/fade", "Fade", "How fast its lines die away."),
                    c("/room/converge", "Perspective", "How hard the walls close in."),
                    c("/room/vanish_x", "Far end across", "Where the far wall sits."),
                    c("/room/vanish_y", "Far end up", "Where the far wall sits."),
                    c("/room/embed", "Form follows", "Bends the form to the room's perspective."),
                    c("/room/anchor", "Form stands at", "The front of the room or the back."),
                ],
            ),
        ],
    },
    StageSpec {
        title: "Pattern",
        job: "flat print behind it, or over it",
        main: &[c("/vec/place", "Placed", "Behind the particles, or printed over everything.")],
        folds: &[
            layer("Layer 1", &[("1", "")]),
            layer("Layer 2", &[("2", "")]),
            layer("Layer 3", &[("3", "")]),
            layer("Layer 4", &[("4", "")]),
            FoldSpec {
                title: "Inks",
                controls: &[],
                each: &[("0", "Ink 1"), ("1", "Ink 2"), ("2", "Ink 3"), ("3", "Ink 4")],
                each_controls: &[
                    c("/pal/#/r", "Red", "Mixes the ink. Every layer shares the four."),
                    c("/pal/#/g", "Green", "Mixes the ink. Every layer shares the four."),
                    c("/pal/#/b", "Blue", "Mixes the ink. Every layer shares the four."),
                ],
            },
        ],
    },
    StageSpec {
        title: "Finish",
        job: "what happens to the whole picture",
        main: &[
            c("/fx/trail", "Trails", "How long the last picture hangs around."),
            c("/fx/zoom", "Tunnel", "Pushes the trails outwards or inwards."),
            c("/fx/spin", "Swirl", "Turns the trails."),
            c("/fx/glow", "Glow", "Light spilling from the bright parts."),
            c("/fx/mirror", "Mirror", "Folds the picture."),
            c("/fx/shift", "Colour fringe", "Splits red and blue towards the edges."),
        ],
        folds: &[
            fold(
                "Film",
                &[
                    c("/fx/grade", "Film", "Exposure and colour the way a camera takes them."),
                    c("/fx/exposure", "Exposure", "Brighter or darker, in stops."),
                    c("/fx/burn", "Burn to white", "The hottest light blows out to white."),
                ],
            ),
            fold(
                "Background",
                &[
                    c("/bg/red", "Red", "The paper behind everything."),
                    c("/bg/green", "Green", "The paper behind everything."),
                    c("/bg/blue", "Blue", "The paper behind everything."),
                    c("/bg/alpha", "Solid", "At nothing, only the form is sent, for layering elsewhere."),
                ],
            ),
        ],
    },
    StageSpec {
        // Not "Play": that is the other view, one press away.
        title: "Live",
        job: "for the show, not the look",
        main: &[
            c("/master/dim", "Master", "The whole output, up or down."),
            c("/punch/flash", "Flash", "White while held."),
            c("/punch/strobe", "Strobe", "On the beat while held."),
            c("/punch/black", "Black", "Out while held."),
            c("/punch/freeze", "Freeze", "Holds the picture."),
            c("/punch/invert", "Invert", "A negative while held."),
        ],
        folds: &[],
    },
];

pub const AS_LIGHT: &str = "As light";
pub const AS_SOLID: &str = "As solid";
pub const AS_PAINT: &str = "As paint";
pub const ROOM: &str = "Room";
/// Where a control lands that nobody has given a place yet.
pub const UNPLACED: &str = "Not yet placed";

/// One control in its place, the address written out.
#[derive(Debug, PartialEq)]
pub struct Entry {
    pub addr: String,
    pub name: &'static str,
    pub hint: &'static str,
    pub stage: &'static str,
    pub job: &'static str,
    /// The fold it is under, or `None` for one that is always on show.
    pub fold: Option<&'static str>,
    /// Which of several, within the fold: "Lamp 2".
    pub one_of: Option<&'static str>,
}

impl Entry {
    /// Where this sits, as a caption: "Light · Lamp 2".
    pub fn place(&self) -> String {
        match self.one_of.or(self.fold) {
            Some(within) => format!("{} · {within}", self.stage),
            None => self.stage.to_string(),
        }
    }

    /// The name on its own, for a list with no headings to lean on.
    pub fn full_name(&self) -> String {
        let within = self.one_of.or(self.fold).unwrap_or(self.stage);
        if within == self.name {
            self.name.to_string()
        } else {
            format!("{within} · {}", self.name)
        }
    }
}

/// Every control in panel order.
pub fn entries() -> &'static [Entry] {
    static ALL: OnceLock<Vec<Entry>> = OnceLock::new();
    ALL.get_or_init(|| {
        let mut all = Vec::new();
        for s in STAGES {
            let mut put = |addr: String, c: &Control, fold, one_of| {
                all.push(Entry { addr, name: c.name, hint: c.hint, stage: s.title, job: s.job, fold, one_of });
            };
            for c in s.main {
                put(c.addr.to_string(), c, None, None);
            }
            for f in s.folds {
                for c in f.controls {
                    put(c.addr.to_string(), c, Some(f.title), None);
                }
                for (n, title) in f.each {
                    for c in f.each_controls {
                        let one_of = (!title.is_empty()).then_some(*title);
                        put(c.addr.replace('#', n), c, Some(f.title), one_of);
                    }
                }
            }
        }
        all
    })
}

pub fn entry(addr: &str) -> Option<&'static Entry> {
    entries().iter().find(|e| e.addr == addr)
}

/// What to call a parameter where there is no heading over it: its name
/// if it has one, its address if not.
pub fn full_name(addr: &str) -> String {
    entry(addr).map_or_else(|| addr.trim_start_matches('/').to_string(), Entry::full_name)
}

/// Whether what somebody typed finds this parameter: by its name, by where
/// it sits, by a position it can take, or by the address it has always had.
/// `needle` is lower case.
pub fn matches(def: &ParamDef, needle: &str) -> bool {
    let has = |s: &str| s.to_lowercase().contains(needle);
    has(&def.addr)
        || entry(&def.addr).is_some_and(|e| {
            has(e.name) || has(e.stage) || e.fold.is_some_and(has) || e.one_of.is_some_and(has)
        })
        || def.labels.is_some_and(|ls| ls.iter().any(|l| has(l)))
}

/// A control ready to draw.
#[derive(Clone, Copy)]
pub struct Row<'a> {
    pub id: ParamId,
    pub def: &'a ParamDef,
    pub entry: Option<&'static Entry>,
}

/// The registry's controls in panel order, then any the table has missed.
/// Transport is left out: it says when things happen, and lives beside
/// the pads. So are the parameters with a better home than a row.
pub fn rows(registry: &ParamRegistry) -> Vec<Row<'_>> {
    let mut rows: Vec<Row> = entries()
        .iter()
        .filter_map(|e| {
            let id = registry.id(&e.addr)?;
            Some(Row { id, def: &registry.defs()[id.index()], entry: Some(e) })
        })
        .filter(|r| listed(r.def))
        .collect();
    rows.extend(unplaced(registry));
    rows
}

fn listed(def: &ParamDef) -> bool {
    def.listed && !def.transport
}

/// Controls with no place in the table. They still get a row, under a
/// heading that says so, because one nobody can find is worse than one in
/// the wrong company. The app's tests hold this at none.
pub fn unplaced(registry: &ParamRegistry) -> Vec<Row<'_>> {
    registry
        .iter()
        .filter(|(_, d)| listed(d) && entry(&d.addr).is_none())
        .map(|(id, def)| Row { id, def, entry: None })
        .collect()
}

/// Every parameter there is, for picking one: the panel's in its order,
/// then the rest by address.
pub fn all(registry: &ParamRegistry) -> Vec<&ParamDef> {
    let rows = rows(registry).into_iter().map(|r| r.def);
    rows.chain(registry.iter().map(|(_, d)| d).filter(|d| !listed(d))).collect()
}

/// The stages in order, for the row that jumps between them.
pub fn titles() -> impl Iterator<Item = &'static str> {
    STAGES.iter().map(|s| s.title)
}

/// How the particles are drawn, as one choice of three.
///
/// The renderer has five switches for it, and which of them wins is a rule
/// nobody should have to learn: a pen, a melt or a fractal draws solid
/// whatever the solid switch says, and paint overrides that switch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DrawnAs {
    Light,
    Solid,
    Paint,
}

impl DrawnAs {
    pub const ALL: [DrawnAs; 3] = [DrawnAs::Light, DrawnAs::Solid, DrawnAs::Paint];

    /// The switches the choice sets, any of which can decide it.
    pub const SWITCHES: [&str; 5] = [
        "/particles/surface",
        "/particles/splat",
        "/particles/solid",
        "/particles/ink",
        "/particles/liquid",
    ];

    pub fn label(self) -> &'static str {
        match self {
            DrawnAs::Light => "light",
            DrawnAs::Solid => "solid",
            DrawnAs::Paint => "paint",
        }
    }

    pub fn hint(self) -> &'static str {
        match self {
            DrawnAs::Light => "Each particle glows, and they add up where they overlap.",
            DrawnAs::Solid => "Lit surfaces with depth, shadows and a side that faces you.",
            DrawnAs::Paint => "Soft dabs of colour, laid one over another.",
        }
    }

    /// The fold with this one's own controls.
    pub fn fold(self) -> &'static str {
        match self {
            DrawnAs::Light => AS_LIGHT,
            DrawnAs::Solid => AS_SOLID,
            DrawnAs::Paint => AS_PAINT,
        }
    }

    /// What the renderer will do with the values as they stand.
    pub fn now(registry: &ParamRegistry) -> Self {
        let at = |addr| registry.id(addr).map_or(0.0, |id| registry.target(id));
        let forced = ["/particles/solid", "/particles/ink"].iter().any(|a| at(a) >= 0.5)
            || at("/particles/liquid") > 0.001;
        if forced {
            DrawnAs::Solid
        } else if at("/particles/splat") > 0.001 {
            DrawnAs::Paint
        } else if at("/particles/surface") >= 0.5 {
            DrawnAs::Solid
        } else {
            DrawnAs::Light
        }
    }

    /// Make it so, changing only what stands in the way.
    pub fn choose(self, registry: &ParamRegistry) {
        if self == Self::now(registry) {
            return;
        }
        let set = |addr, v| {
            registry.set_by_addr(addr, v);
        };
        if self != DrawnAs::Solid {
            for addr in ["/particles/solid", "/particles/ink", "/particles/liquid"] {
                set(addr, 0.0);
            }
        }
        match self {
            DrawnAs::Light => {
                set("/particles/surface", 0.0);
                set("/particles/splat", 0.0);
            }
            DrawnAs::Solid => {
                set("/particles/surface", 1.0);
                set("/particles/splat", 0.0);
            }
            DrawnAs::Paint => set("/particles/splat", 0.85),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_look_reads_in_the_order_it_is_drawn() {
        let order: Vec<_> = titles().collect();
        assert_eq!(
            order,
            ["Shape", "Drawn as", "Colour", "Light", "Camera", "Pattern", "Finish", "Live"]
        );
    }

    #[test]
    fn every_control_has_one_place_and_one_name_there() {
        let mut addrs = std::collections::BTreeSet::new();
        let mut names = std::collections::BTreeSet::new();
        for e in entries() {
            assert!(addrs.insert(&e.addr), "{} is placed twice", e.addr);
            assert!(!e.addr.contains('#'), "{} was never numbered", e.addr);
            let at = (e.stage, e.fold, e.one_of, e.name);
            assert!(names.insert(at), "two controls are both {at:?}");
            assert!(e.hint.ends_with('.') && e.hint.len() > 8, "{}: {:?}", e.addr, e.hint);
        }
    }

    /// A stage is read at a glance: past about seven the eye starts
    /// again from the top.
    #[test]
    fn a_stage_opens_with_seven_controls_at_most() {
        for s in STAGES {
            assert!((1..=7).contains(&s.main.len()), "{} opens with {}", s.title, s.main.len());
        }
    }

    #[test]
    fn a_name_stands_alone_where_there_is_no_heading() {
        assert_eq!(full_name("/light/2/hue"), "Lamp 2 · Hue");
        assert_eq!(full_name("/l3/kind"), "Layer 3 · Print");
        assert_eq!(full_name("/shape/wind"), "Wind", "not Wind · Wind");
        assert_eq!(full_name("/camera/elevation"), "Camera · Height");
        assert_eq!(full_name("/scene/fire"), "scene/fire", "transport keeps its address");
    }

    #[test]
    fn search_finds_new_names_old_names_and_positions() {
        static FORMS: &[&str] = &["sphere", "Lorenz"];
        let form = ParamDef::new("/shape/mode", 0.0, 1.0, 0.0).labels(FORMS);
        for typed in ["form", "shape/mode", "mode", "lorenz"] {
            assert!(matches(&form, typed), "{typed:?} should find the form");
        }
        let gel = ParamDef::new("/light/2/tint", 0.0, 1.0, 0.0);
        for typed in ["gel", "tint", "lamp 2", "lamps"] {
            assert!(matches(&gel, typed), "{typed:?} should find lamp 2's gel");
        }
        assert!(!matches(&gel, "camera"));
    }

    #[test]
    fn choosing_how_it_is_drawn_takes_effect() {
        let addrs = ["surface", "splat", "solid", "ink", "liquid"];
        let mut b = ParamRegistry::builder();
        for a in addrs {
            b.add(ParamDef::new(format!("/particles/{a}"), 0.0, 1.0, 0.0));
        }
        let reg = b.build();
        // From every mix of the five switches, one press gets there.
        for mix in 0..32u32 {
            for want in DrawnAs::ALL {
                for (i, a) in addrs.iter().enumerate() {
                    reg.set_by_addr(&format!("/particles/{a}"), (mix >> i & 1) as f32);
                }
                want.choose(&reg);
                assert_eq!(DrawnAs::now(&reg), want, "from {mix:05b}");
            }
        }
        // And one already there is left alone, pen and all.
        for a in addrs {
            reg.set_by_addr(&format!("/particles/{a}"), 0.0);
        }
        reg.set_by_addr("/particles/ink", 1.0);
        DrawnAs::Solid.choose(&reg);
        assert_eq!(reg.target(reg.id("/particles/ink").unwrap()), 1.0);
        assert_eq!(reg.target(reg.id("/particles/surface").unwrap()), 0.0);
    }
}
