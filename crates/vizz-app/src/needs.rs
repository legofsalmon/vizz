//! What every control depends on.
//!
//! The panel shows about two hundred controls, and in any one look most of
//! them change nothing: the pen's weight while the pen is off, a lamp's
//! colour while the lamp is dark, all of the particles while a pattern is
//! printed over them. The renderer has always known which; this table says
//! it as data, beside the help lines, so the panel can say it too.
//!
//! The rule is one way. A control with an unmet need changes *nothing*, and
//! the tests below move every one of them against the real renderer to
//! prove it. A control whose needs are met can change the picture, but may
//! still happen not to in a given look: a lamp hung far from everything, or
//! a mirror over a picture that was already symmetrical.
//!
//! When a new control is added, [`needs_for`] returns `None` for it until
//! it has an entry here, and a test says so.

use vizz_params::{Fact, Need, When};

type W = When<String>;

/// The level under which the engine and the shaders treat a control as off.
const OFF: f32 = 0.001;

fn on(addr: impl Into<String>) -> W {
    When::Above(addr.into(), OFF)
}
fn not(w: W) -> W {
    When::Not(Box::new(w))
}
/// A stepped control past its first position, which is always "off".
fn picked(addr: impl Into<String>) -> W {
    When::AtLeast(addr.into(), 0.5)
}

// --- What is on screen -------------------------------------------------

fn layer_on(i: usize) -> W {
    picked(format!("/l{i}/kind"))
}
fn any_layer() -> W {
    When::Any((1..=crate::params::VECTOR_LAYERS).map(layer_on).collect())
}
/// A pattern printed over the finished frame replaces all of it.
fn printed_over() -> W {
    When::All(vec![picked("/vec/place"), any_layer()])
}
fn points() -> W {
    When::AtLeast("/particles/count".into(), 1.0)
}
fn solid() -> W {
    picked("/particles/solid")
}
/// Particles, or the fractal that is drawn without them.
fn form() -> W {
    When::Any(vec![points(), solid()])
}
fn room() -> W {
    When::Above("/room/brightness".into(), 0.002)
}
/// A solid, the pen and the liquid exist only in the surface pass, so
/// choosing one chooses that pass, over the paint and over the switch.
fn surface_forced() -> W {
    When::Any(vec![solid(), picked("/particles/ink"), on("/particles/liquid")])
}
fn as_paint() -> W {
    When::All(vec![on("/particles/splat"), not(surface_forced())])
}
fn as_solid() -> W {
    When::Any(vec![
        surface_forced(),
        When::All(vec![picked("/particles/surface"), not(on("/particles/splat"))]),
    ])
}
fn haze() -> W {
    on("/light/haze")
}

// --- The reasons -------------------------------------------------------

fn need(when: W, why: &'static str) -> Need<String> {
    Need::new(when, why)
}
fn seen() -> Vec<Need<String>> {
    vec![master_up(), uncovered()]
}
fn master_up() -> Need<String> {
    need(When::Above("/master/dim".into(), 0.0), "The master is down")
}
fn uncovered() -> Need<String> {
    need(not(printed_over()), "A pattern printed on top covers this")
}
/// `scene` where a print does not hide it, or a pattern that walks.
fn moving(scene: W) -> W {
    let mut any: Vec<W> = (1..=crate::params::VECTOR_LAYERS)
        .map(|i| When::All(vec![layer_on(i), repeats(i), When::Away(format!("/l{i}/drift"), 0.0)]))
        .collect();
    any.push(When::All(vec![scene, not(printed_over())]));
    When::Any(any)
}
fn needs_points() -> Need<String> {
    need(points(), "This look has no particles")
}
fn needs_form() -> Need<String> {
    need(form(), "This look has no particles")
}
fn needs_glow() -> Need<String> {
    need(
        When::All(vec![not(as_solid()), not(as_paint())]),
        "Only for particles drawn as light",
    )
}
fn needs_solid_pass() -> Need<String> {
    need(as_solid(), "Only for particles drawn as solid")
}
/// Somewhere for a light to land: a form that takes light, the walls the
/// surface pass draws, or haze to cut a beam through.
fn needs_lit() -> [Need<String>; 2] {
    [
        need(
            When::Any(vec![form(), haze(), When::All(vec![room(), as_solid()])]),
            "There is nothing here for light to fall on",
        ),
        need(
            When::Any(vec![not(as_paint()), haze()]),
            "Paint keeps its own colour and ignores light",
        ),
    ]
}
/// A light with a direction needs to know which way things face.
fn needs_facing() -> Need<String> {
    need(
        When::Any(vec![as_solid(), haze(), When::Outside(Fact::FacingForm)]),
        "The sun needs something solid to land on",
    )
}

/// `seen()` and then these, in the order they should be said.
fn when_seen(more: impl IntoIterator<Item = Need<String>>) -> Option<Vec<Need<String>>> {
    let mut all = seen();
    all.extend(more);
    Some(all)
}

/// What the control at `addr` depends on, or `None` for an address this
/// table has never heard of. Transport is not here: it says when things
/// happen, not what they look like, so it always works.
pub fn needs_for(addr: &str) -> Option<Vec<Need<String>>> {
    let parts: Vec<&str> = addr.trim_start_matches('/').split('/').collect();
    match parts[..] {
        ["master", "dim"] => Some(vec![]),

        // Shape
        ["particles", "count"] => when_seen([]),
        // A print walks as fast as everything else does.
        ["particles", "speed"] => {
            Some(vec![master_up(), need(moving(form()), "Nothing here is moving")])
        }
        ["particles", "spread"] | ["shape", "twist"] => when_seen([needs_form()]),
        ["shape", "mode" | "morph" | "wind"] => when_seen([needs_points()]),
        ["shape", "wind_rate"] => {
            when_seen([needs_points(), need(When::Above("/shape/wind".into(), 0.0), "There is no wind")])
        }
        ["gravity", "amount"] => {
            let pulls = (0..crate::params::GRAVITY_WELLS)
                .map(|i| When::Away(format!("/gravity/{i}/strength"), OFF))
                .collect();
            when_seen([needs_points(), need(When::Any(pulls), "None of the wells pulls yet")])
        }
        ["gravity", n, what @ ("strength" | "x" | "y" | "z" | "radius")] => {
            let mut needs = vec![needs_points(), need(on("/gravity/amount"), "Gravity is off")];
            if what != "strength" {
                let pull = When::Away(format!("/gravity/{n}/strength"), OFF);
                needs.push(need(pull, "This well has no pull"));
            }
            when_seen(needs)
        }
        ["video", "depth" | "relief"] => {
            let slot: &'static [u32] = &[vizz_render::attractor::VIDEO_SLOT as u32];
            // The clouds are the last form, and a morph can lean into them
            // from the one before.
            let showing = When::All(vec![
                When::Above("/shape/mode".into(), 5.0),
                When::Any(vec![
                    When::Step("/cloud/a".into(), slot),
                    When::All(vec![
                        When::Above("/cloud/morph".into(), 0.0),
                        When::Step("/cloud/b".into(), slot),
                    ]),
                ]),
            ]);
            when_seen([
                needs_points(),
                need(When::Outside(Fact::LivePicture), "Needs a video input"),
                need(showing, "The form is not showing the video"),
            ])
        }

        // Drawn as
        ["particles", "size"] => when_seen([needs_points()]),
        ["particles", "brightness"] => when_seen([needs_form()]),
        ["particles", "surface"] => when_seen([
            need(not(surface_forced()), "Already drawn as solid, for the pen, the melt or the fractal"),
            need(not(on("/particles/splat")), "The particles are drawn as paint"),
        ]),
        // Paint takes the place of the switch to solid even with nothing to
        // paint, and that switch also turns a room's walls to plaster.
        ["particles", "splat"] => when_seen([
            need(
                When::Any(vec![points(), picked("/particles/surface")]),
                "This look has no particles",
            ),
            need(not(surface_forced()), "Drawn as solid, for the pen, the melt or the fractal"),
        ]),
        ["particles", "stroke"] => when_seen([needs_points(), needs_glow()]),
        ["particles", "stroke_len"] => when_seen([
            needs_points(),
            needs_glow(),
            need(picked("/particles/stroke"), "Dots have no length"),
        ]),
        ["particles", "glyph"] => when_seen([needs_points(), needs_solid_pass()]),
        ["particles", "solid" | "ink" | "liquid"] => when_seen([]),
        ["particles", "solid_detail"] => when_seen([need(solid(), "No fractal is chosen")]),
        ["particles", "ink_weight"] => {
            when_seen([need(picked("/particles/ink"), "The pen is off")])
        }
        ["particles", "plexus"] => when_seen([needs_points()]),
        ["particles", "plexus_reach"] => {
            when_seen([needs_points(), need(on("/particles/plexus"), "The web is off")])
        }

        // Colour
        ["color", "palette" | "spread"] | ["particles", "saturation"] => {
            when_seen([needs_form()])
        }
        ["color", "drive"] => when_seen([needs_points()]),
        ["particles", "hue"] => when_seen([
            needs_form(),
            need(
                not(When::AtLeast("/color/palette".into(), 1.0)),
                "Only tints the single-hue palette",
            ),
        ]),

        // Light
        ["light", "ambient"] => when_seen(needs_lit()),
        ["light", "torch"] => {
            when_seen(needs_lit().into_iter().chain([need(on("/light/1/level"), "Lamp 1 is off")]))
        }
        ["light", "shape"] => when_seen(needs_lit().into_iter().chain([
            need(
                When::Any(vec![on("/light/1/level"), on("/light/2/level")]),
                "Both lamps are off",
            ),
            need(
                When::Any(vec![as_solid(), When::Outside(Fact::FacingForm)]),
                "A lamp needs something solid to model",
            ),
        ])),
        ["light", "haze"] => when_seen([]),
        ["light", "smoke"] => when_seen([needs_points(), need(haze(), "There is no haze")]),
        ["light", "scatter"] => when_seen([need(haze(), "There is no haze")]),
        ["light", n, what @ ("level" | "x" | "y" | "z" | "radius" | "hue" | "tint")] => {
            let mut needs = Vec::from(needs_lit());
            if what != "level" {
                needs.push(need(on(format!("/light/{n}/level")), "This lamp is off"));
            }
            if what == "hue" {
                needs.push(need(When::Above(format!("/light/{n}/tint"), 0.0), "This lamp is white"));
            }
            when_seen(needs)
        }
        ["sun", what] => {
            let mut needs = Vec::from(needs_lit());
            needs.push(needs_facing());
            if what != "level" {
                needs.push(need(on("/sun/level"), "The sun is down"));
            }
            if what == "hue" {
                needs.push(need(When::Above("/sun/tint".into(), 0.0), "The sun is white"));
            }
            when_seen(needs)
        }

        // Camera
        ["camera", "defocus"] => when_seen([needs_points(), needs_glow()]),
        // The haze reaches as far as the camera is focused, so it answers
        // to this in every look.
        ["camera", "focus"] => when_seen(
            [
                needs_points(),
                needs_glow(),
                need(When::Above("/camera/defocus".into(), 0.0), "Nothing is out of focus"),
            ]
            .map(|n| need(When::Any(vec![n.when, haze()]), n.why)),
        ),
        ["camera", what] => {
            let mut needs = vec![need(
                When::Any(vec![form(), room(), haze()]),
                "There is nothing here to look at",
            )];
            if what.starts_with("move_") {
                needs.push(need(picked("/camera/move"), "The camera is standing still"));
            }
            when_seen(needs)
        }
        ["room", "brightness"] => when_seen([]),
        ["room", "embed"] => when_seen([needs_form()]),
        ["room", "anchor"] => when_seen([
            needs_form(),
            need(When::Above("/room/embed".into(), 0.0), "The form ignores the room"),
        ]),
        ["room", "fade"] => when_seen([need(room(), "The room is off")]),
        // The room's shape also bends a form set in it, seen or not.
        ["room", _] => when_seen([need(
            When::Any(vec![room(), When::All(vec![When::Above("/room/embed".into(), 0.0), form()])]),
            "The room is off",
        )]),

        // Pattern
        ["vec", "place"] => Some(vec![
            master_up(),
            need(any_layer(), "No pattern is on"),
        ]),
        ["pal", n, _] => {
            let ink: &'static [u32] = match n {
                "0" => &[0],
                "1" => &[1],
                "2" => &[2],
                _ => &[3],
            };
            let printing = (1..=crate::params::VECTOR_LAYERS)
                .map(|i| When::All(vec![layer_on(i), When::Step(format!("/l{i}/color"), ink)]))
                .collect();
            Some(vec![
                master_up(),
                need(When::Any(printing), "No pattern prints in this ink"),
            ])
        }
        [layer, what] if layer_index(layer).is_some() => {
            let i = layer_index(layer)?;
            let kind = |kinds, why| need(When::Step(format!("/l{i}/kind"), kinds), why);
            let mut needs =
                vec![master_up()];
            if what != "kind" {
                needs.push(need(layer_on(i), "This layer is off"));
            }
            match what {
                "freq" | "phase" | "drift" => {
                    needs.push(need(repeats(i), "A single shape does not repeat"));
                }
                "duty" => needs.push(kind(
                    &[1, 2, 6, 7],
                    "Only rings, stripes, rays and dots have a thickness",
                )),
                "sides" => needs.push(kind(&[4, 5], "Only a polygon or a star has sides")),
                "inset" => needs.push(kind(&[5], "Only a star has points")),
                _ => {}
            }
            Some(needs)
        }

        // Finish
        ["fx", what] => match what {
            "zoom" | "spin" => {
                when_seen([need(When::Above("/fx/trail".into(), 0.0), "There are no trails")])
            }
            "exposure" | "burn" => {
                when_seen([need(When::Above("/fx/grade".into(), 0.0), "The film finish is off")])
            }
            _ => when_seen([]),
        },
        ["bg", "alpha"] => when_seen([need(not(any_layer()), "Patterns print on solid paper")]),
        ["bg", _] => {
            Some(vec![master_up()])
        }
        // White and the negative land after the master, and show with it
        // down. A print goes on after every punch, though a freeze stops
        // the clock it walks by.
        ["punch", "flash" | "invert"] => Some(vec![uncovered()]),
        ["punch", "freeze"] => Some(vec![
            master_up(),
            need(moving(not(printed_over())), "A pattern printed on top covers this"),
        ]),
        ["punch", _] => when_seen([]),
        _ => None,
    }
}

/// Rings, stripes, checks, rays and dots; a polygon and a star are drawn once.
fn repeats(i: usize) -> W {
    When::Step(format!("/l{i}/kind"), &[1, 2, 3, 6, 7])
}

fn layer_index(segment: &str) -> Option<usize> {
    segment.strip_prefix('l')?.parse().ok()
}

#[cfg(test)]
mod tests;
