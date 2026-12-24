//! The table held to the picture.
//!
//! Every control the table calls quiet is moved, in many looks, against
//! the renderer the app uses, and the picture must not change by a single
//! byte. Every control it does not call quiet must change the picture in
//! at least one of them, or the table is hiding nothing behind a rule that
//! is never met.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Duration;

use vizz_params::{Fact, ParamId};
use vizz_render::GpuContext;
use vizz_render::output::{OUTPUT_FORMAT, OutputTarget};
use vizz_render::particles::ParticleScene;
use vizz_render::post::{PostChain, SCENE_FORMAT};
use vizz_render::room::Room;
use vizz_render::vector::VectorScene;

use crate::draw;
use crate::engine::FrameEngine;
use crate::params::{AppParams, SHAPE_CLOUD_PAIR};

const W: u32 = 128;
const H: u32 = 72;
/// Enough to see every control by, few enough to draw thousands of frames.
const POINTS: f32 = 2000.0;
/// Long steps, so that anything moving has moved by the last frame, and
/// uneven ones, so nothing on the beat comes back round to where it was.
const FRAMES_MS: [u64; 3] = [700, 400, 530];

/// A look to test in: what differs from the defaults, and what is true
/// outside the parameters.
#[derive(Clone, Default)]
struct Look {
    name: String,
    values: Vec<(String, f32)>,
    facing: bool,
    live: bool,
}

impl Look {
    fn new(name: &str, values: &[(&str, f32)]) -> Self {
        Self {
            name: name.into(),
            values: values.iter().map(|(a, v)| (a.to_string(), *v)).collect(),
            ..Default::default()
        }
    }
    fn fact(&self, f: Fact) -> bool {
        match f {
            Fact::LivePicture => self.live,
            Fact::FacingForm => self.facing,
        }
    }
}

struct Rig {
    ctx: GpuContext,
    room: Room,
    vector: VectorScene,
    vector_print: VectorScene,
    scene: ParticleScene,
    output: OutputTarget,
}

impl Rig {
    fn new() -> Option<Self> {
        let ctx = match pollster::block_on(GpuContext::new(None)) {
            Ok(ctx) => ctx,
            Err(_) if std::env::var_os("VIZZ_REQUIRE_GPU").is_some() => {
                panic!("VIZZ_REQUIRE_GPU is set but no GPU adapter was found")
            }
            Err(_) => {
                eprintln!("no GPU adapter available; skipping GPU test");
                return None;
            }
        };
        let mut scene = ParticleScene::new(&ctx, SCENE_FORMAT);
        // A cloud that knows which way it faces, for the looks that ask.
        let slot = ParticleScene::loadable_slot(0).expect("a slot to load into");
        let cloud = vizz_render::generate::generate(FACING_CLOUD).expect("a generator");
        scene.set_cloud(&ctx, slot, &cloud, FACING_CLOUD);
        Some(Self {
            room: Room::new(&ctx, SCENE_FORMAT),
            vector: VectorScene::new(&ctx, SCENE_FORMAT),
            vector_print: VectorScene::new(&ctx, OUTPUT_FORMAT),
            output: OutputTarget::new(&ctx.device, W, H),
            scene,
            ctx,
        })
    }

    /// A few frames from a cold start at these values, and the last one's
    /// pixels. The same values give the same bytes, every time.
    fn picture(&mut self, params: &Arc<AppParams>) -> Vec<u8> {
        let mut engine = FrameEngine::new(
            Arc::clone(params),
            vizz_audio::AudioEngine::start(Some("\0none")),
        );
        // Not whatever rack this machine was left with.
        engine.modulation = vizz_mod::ModEngine::with_defaults();
        engine.cut();
        let mut post = PostChain::new(&self.ctx, W, H, OUTPUT_FORMAT);
        for ms in FRAMES_MS {
            let inputs =
                engine.begin_frame(self.output.aspect(), Some(Duration::from_millis(ms)));
            let mut encoder = self.ctx.device.create_command_encoder(&Default::default());
            draw::frame(
                &self.ctx,
                &mut encoder,
                draw::Passes {
                    room: &self.room,
                    vector: &self.vector,
                    vector_print: &self.vector_print,
                },
                &mut self.scene,
                &mut post,
                &self.output,
                inputs,
            );
            self.ctx.queue.submit([encoder.finish()]);
        }
        let mut pixels =
            crate::headless::read_pixels(&self.ctx, &self.output.texture, W, H).expect("readback");
        // With the master down the picture is black, and that is all it
        // has to be: what it covers still says so in the alpha.
        if params.registry.target(params.dim) == 0.0 {
            pixels.as_chunks_mut::<4>().0.iter_mut().for_each(|px| px[3] = 255);
        }
        pixels
    }

    /// A picture with a texture and some colour in it, as a camera sends.
    fn send_live_picture(&mut self) {
        let (w, h) = (64u32, 36u32);
        let bgra: Vec<u8> = (0..w * h)
            .flat_map(|i| {
                let (x, y) = (i % w, i / w);
                [(x * 4) as u8, (y * 7) as u8, ((x ^ y) * 5) as u8, 255]
            })
            .collect();
        self.scene.set_video(&self.ctx, w, h, w * 4, &bgra);
    }
}

const FACING_CLOUD: &str = "boy";

/// The looks to test in, the live ones last: a picture once sent stays.
fn looks(params: &AppParams) -> Vec<Look> {
    let mut looks = vec![Look::new("as it opens", &[])];
    for i in 0..vizz_mod::preset::BUILTINS.len() {
        let b = &vizz_mod::preset::BUILTINS[i];
        looks.push(Look::new(b.name, b.values));
    }
    let solid = ("/particles/surface", 1.0);
    let lamps = [("/light/1/level", 1.5), ("/light/2/level", 1.0), ("/light/1/tint", 0.8), ("/light/2/tint", 0.8), ("/light/ambient", 0.4)];
    let sun = [("/sun/level", 1.5), ("/sun/tint", 0.7)];
    let with = |a: &[(&'static str, f32)], b: &[(&'static str, f32)]| [a, b].concat();
    let mut add = |name: &str, values: Vec<(&str, f32)>| looks.push(Look::new(name, &values));
    add("lamps on light", lamps.to_vec());
    add("lamps on solid", with(&lamps, &[solid]));
    add("sun on solid", with(&sun, &[solid]));
    add("sun on light", sun.to_vec());
    add("solid in a room", with(&with(&lamps, &sun), &[solid, ("/room/brightness", 0.8), ("/room/embed", 0.7)]));
    add("lit empty room", with(&with(&lamps, &sun), &[solid, ("/room/brightness", 0.8), ("/particles/count", 0.0)]));
    add("empty room", vec![("/room/brightness", 0.8), ("/particles/count", 0.0)]);
    add("bent by an unseen room", vec![("/room/embed", 1.0)]);
    add("empty", with(&with(&lamps, &sun), &[("/particles/count", 0.0)]));
    add("empty and hazy", with(&with(&lamps, &sun), &[("/particles/count", 0.0), ("/light/haze", 0.6)]));
    add("pieces", with(&sun, &[solid, ("/particles/glyph", 2.0), ("/particles/size", 0.08)]));
    for (i, name) in ["outline", "hatch", "stipple"].iter().enumerate() {
        add(name, with(&sun, &[("/particles/ink", i as f32 + 1.0), ("/particles/size", 0.05)]));
    }
    for (i, name) in ["bulb", "box", "julia", "sponge"].iter().enumerate() {
        add(name, with(&sun, &[("/particles/solid", i as f32 + 1.0), ("/particles/count", 0.0)]));
    }
    add("melt", with(&lamps, &[("/particles/liquid", 0.7), ("/particles/size", 0.06)]));
    let paint = [("/particles/splat", 0.6), ("/particles/size", 0.05)];
    add("paint", with(&with(&lamps, &sun), &paint));
    add("paint in haze", with(&with(&lamps, &sun), &with(&paint, &[("/light/haze", 0.6)])));
    add("paint and the switch", with(&paint, &[solid]));
    add("paint and the pen", with(&paint, &[("/particles/ink", 1.0)]));
    add("lines", vec![("/particles/stroke", 1.0), ("/particles/size", 0.03)]);
    add("streaks", vec![("/particles/stroke", 2.0), ("/particles/size", 0.03)]);
    add("web", with(&lamps, &[("/particles/plexus", 0.8), ("/particles/plexus_reach", 0.3)]));
    add("web on paint", with(&with(&lamps, &paint), &[("/particles/plexus", 0.8), ("/particles/plexus_reach", 0.3)]));
    add("out of focus", vec![("/camera/defocus", 0.5), ("/particles/size", 0.08)]);
    add("one hue", vec![("/color/palette", 0.0)]);
    add("wind", vec![("/shape/wind", 0.6)]);
    add("wells", vec![("/gravity/amount", 1.0), ("/gravity/0/strength", 0.8), ("/gravity/1/strength", -0.7), ("/gravity/2/strength", 0.6), ("/gravity/3/strength", -0.9)]);
    add("wells, gravity off", vec![("/gravity/amount", 0.0), ("/gravity/0/strength", 0.8)]);
    add("camera move", vec![("/camera/move", 1.0)]);
    add("trails", vec![("/fx/trail", 0.8)]);
    add("film", vec![("/fx/grade", 1.0), ("/particles/size", 0.06)]);
    add("master down", with(&lamps, &[("/master/dim", 0.0)]));
    for kind in 1..=7 {
        let k = kind as f32;
        let four = [("/l1/kind", k), ("/l2/kind", k), ("/l3/kind", k), ("/l4/kind", k),
            ("/l1/color", 0.0), ("/l2/color", 1.0), ("/l3/color", 2.0), ("/l4/color", 3.0),
            ("/l2/opacity", 0.7), ("/l3/opacity", 0.7), ("/l4/opacity", 0.7),
            ("/l2/blend", 5.0), ("/l3/blend", 4.0), ("/l4/blend", 5.0),
            ("/l1/x", -0.3), ("/l2/x", 0.3), ("/l3/y", 0.3), ("/l4/y", -0.3)];
        add(&format!("pattern {kind} behind"), four.to_vec());
        add(&format!("pattern {kind} on top"), with(&four, &[("/vec/place", 1.0)]));
    }
    add("one layer on top", vec![("/l2/kind", 5.0), ("/vec/place", 1.0)]);
    for seed in 0..RANDOM_LOOKS {
        looks.push(random_look(params, seed));
    }

    let mut cloud = Look::new("a cloud under the lights", &with(&with(&lamps, &sun), &[("/shape/mode", SHAPE_CLOUD_PAIR)]));
    cloud.values.push(("/cloud/a".into(), ParticleScene::loadable_slot(0).unwrap() as f32));
    cloud.facing = true;
    looks.push(cloud);
    let slot = vizz_render::attractor::VIDEO_SLOT as f32;
    let screen = Look::new("video", &[("/shape/mode", SHAPE_CLOUD_PAIR), ("/cloud/a", slot), ("/video/depth", 0.5)]);
    looks.push(Look { name: "video with no input".into(), ..screen.clone() });
    looks.push(Look { live: true, ..screen });
    looks.push(Look { live: true, ..Look::new("video not shown", &[]) });
    looks
}

const RANDOM_LOOKS: u64 = 20;

/// Settings nobody would choose, for the combinations nobody thought of.
/// Half the controls stay where they open, so that the switches the rules
/// hang from are as often off as on.
fn random_look(params: &AppParams, seed: u64) -> Look {
    let mut state = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0xD1B5_4A32_D192_ED03;
    let mut next = || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state >> 40) as f32 / (1u64 << 24) as f32
    };
    let mut look = Look { name: format!("random {seed}"), ..Default::default() };
    for (_, def) in params.registry.iter() {
        let (stay, at) = (next() < 0.5, def.min + next() * (def.max - def.min));
        // A pattern on top of everything, a punch held, or the master
        // down leaves nothing else to test; each has looks of its own.
        let skip = ["/vec/place", "/master/dim", "/particles/count", "/particles/brightness"]
            .contains(&def.addr.as_str());
        if stay || skip || !def.listed || def.transport || def.gesture {
            continue;
        }
        look.values.push((def.addr.clone(), at));
    }
    look
}

fn controls(params: &AppParams) -> Vec<ParamId> {
    params.registry.iter().filter(|(_, d)| d.listed && !d.transport).map(|(id, _)| id).collect()
}

fn load(params: &AppParams, look: &Look) {
    for (id, def) in params.registry.iter() {
        params.registry.set(id, def.default);
    }
    params.registry.set(params.count, POINTS);
    for (addr, value) in &look.values {
        assert!(params.registry.set_by_addr(addr, *value), "{addr} does not exist");
    }
    let count = params.registry.target(params.count).min(POINTS);
    params.registry.set(params.count, count);
}

/// Where to push a control to see if it does anything.
fn far(params: &AppParams, id: ParamId, t: f32) -> f32 {
    let def = &params.registry.defs()[id.index()];
    let max = if id == params.count { POINTS } else { def.max };
    def.min + t * (max - def.min)
}

fn quiet(params: &AppParams, look: &Look, id: ParamId) -> bool {
    params.registry.unmet(id, |p| params.registry.target(p), |f| look.fact(f)).is_some()
}

#[test]
fn every_control_has_an_entry() {
    let params = AppParams::build();
    let missing: Vec<_> = params
        .registry
        .defs()
        .iter()
        .filter(|d| d.listed && !d.transport && super::needs_for(&d.addr).is_none())
        .map(|d| &d.addr)
        .collect();
    assert!(missing.is_empty(), "say what these depend on, in needs.rs: {missing:?}");
}

/// A control must not wait on itself: it could never be turned on.
#[test]
fn no_control_waits_on_itself() {
    let params = AppParams::build();
    for id in controls(&params) {
        let addr = &params.registry.defs()[id.index()].addr;
        assert!(!params.registry.depends_on(id).contains(&id), "{addr} needs itself");
    }
}

/// A press has to do what it says. From every look, take a control that is
/// quiet and keep pressing: each press meets the need it was offered for,
/// and they never go round in circles.
#[test]
fn every_press_puts_right_what_it_was_offered_for() {
    let params = AppParams::build();
    let reg = &params.registry;
    let mut without = BTreeSet::new();
    let mut pressed = BTreeSet::new();
    for look in looks(&params) {
        for id in controls(&params) {
            load(&params, &look);
            let addr = &reg.defs()[id.index()].addr;
            for turn in 0.. {
                let Some(need) = reg.unmet(id, |p| reg.target(p), |f| look.fact(f)) else { break };
                let Some(fix) = &need.fix else {
                    without.insert(need.why);
                    break;
                };
                pressed.insert(fix.label);
                assert!(turn < 6, "{addr} in {}: still quiet, {:?}", look.name, need.why);
                assert!(fix.set.iter().all(|(p, _)| *p != id), "{addr} is its own fix");
                for (p, v) in &fix.set {
                    reg.set(*p, *v);
                    assert_eq!(reg.target(*p), *v, "{addr}: {:?} is out of range", fix.label);
                }
                let met = need.when.holds(&|p: &ParamId| reg.target(*p), &|f| look.fact(f));
                assert!(met, "{addr} in {}: {:?} did not help", look.name, fix.label);
            }
        }
    }
    // The two that need something from outside, or a choice of layer.
    let expected = ["Needs a video input", "No pattern prints in this ink"];
    assert_eq!(without.into_iter().collect::<Vec<_>>(), expected);
    assert!(pressed.len() > 25, "only {} presses were tried", pressed.len());
}

/// The one that matters: a control the table calls quiet changes nothing.
///
/// All of a look's quiet controls are moved at once, which makes this
/// cheap, and taken apart only if the picture changed, to name the one
/// that did it.
#[test]
fn a_quiet_control_changes_nothing() {
    let Some(mut rig) = Rig::new() else { return };
    let params = Arc::new(AppParams::build());
    let reg = &params.registry;
    let mut wrong = BTreeMap::<String, BTreeSet<String>>::new();
    let mut sent = false;
    for look in looks(&params) {
        if look.live && !sent {
            rig.send_live_picture();
            sent = true;
        }
        load(&params, &look);
        let before = rig.picture(&params);
        let all: Vec<ParamId> =
            controls(&params).into_iter().filter(|id| quiet(&params, &look, *id)).collect();
        for t in [1.0, 0.0] {
            let mut left = all.clone();
            while !left.is_empty() {
                // Move as many as stay quiet together. A well's strength
                // and gravity's depth each wait on the other, so those go
                // in turns.
                load(&params, &look);
                let (mut moved, mut later) = (Vec::new(), Vec::new());
                for id in left {
                    let was = reg.target(id);
                    reg.set(id, far(&params, id, t));
                    if quiet(&params, &look, id) && moved.iter().all(|m| quiet(&params, &look, *m)) {
                        moved.push(id);
                    } else {
                        reg.set(id, was);
                        later.push(id);
                    }
                }
                assert!(!moved.is_empty(), "{}: nothing can move on its own", look.name);
                if rig.picture(&params) != before {
                    for id in culprits(&mut rig, &params, &look, t, &before, &moved) {
                        let addr = reg.defs()[id.index()].addr.clone();
                        wrong.entry(addr).or_default().insert(look.name.clone());
                    }
                }
                left = later;
            }
        }
    }
    assert!(wrong.is_empty(), "called quiet, but changed the picture: {wrong:#?}");
}

/// The table says nothing shows with the master down, and it is the fader
/// somebody grabs when the wrong thing is on a big screen: every look has
/// to go to black, whatever it is drawn with.
#[test]
fn the_master_takes_every_look_to_black() {
    let Some(mut rig) = Rig::new() else { return };
    let params = Arc::new(AppParams::build());
    let mut lit = Vec::new();
    for look in looks(&params).into_iter().filter(|l| !l.live) {
        load(&params, &look);
        params.registry.set(params.dim, 0.0);
        let brightest = rig
            .picture(&params)
            .as_chunks::<4>()
            .0
            .iter()
            .map(|px| px[0].max(px[1]).max(px[2]))
            .max();
        if brightest != Some(0) {
            lit.push((look.name, brightest));
        }
    }
    assert!(lit.is_empty(), "still lit with the master down: {lit:?}");
}

/// Which of `moved`, a set known to have changed the picture between
/// them, did it. Halved each time, since it is usually one of a hundred.
fn culprits(
    rig: &mut Rig,
    params: &Arc<AppParams>,
    look: &Look,
    t: f32,
    before: &[u8],
    moved: &[ParamId],
) -> Vec<ParamId> {
    if moved.len() == 1 {
        return moved.to_vec();
    }
    let (a, b) = moved.split_at(moved.len() / 2);
    let mut found = Vec::new();
    for half in [a, b] {
        load(params, look);
        for &id in half {
            params.registry.set(id, far(params, id, t));
        }
        if rig.picture(params) != before {
            found.extend(culprits(rig, params, look, t, before, half));
        }
    }
    found
}

/// The other way round: every control does something somewhere, in a look
/// where the table says it can.
#[test]
fn every_control_changes_some_picture() {
    let Some(mut rig) = Rig::new() else { return };
    let params = Arc::new(AppParams::build());
    let reg = &params.registry;
    let mut left = controls(&params);
    let mut sent = false;
    for look in looks(&params) {
        if look.live && !sent {
            rig.send_live_picture();
            sent = true;
        }
        load(&params, &look);
        if left.iter().all(|id| quiet(&params, &look, *id)) {
            continue;
        }
        let before = rig.picture(&params);
        left.retain(|&id| {
            load(&params, &look);
            if quiet(&params, &look, id) {
                return true;
            }
            let was = reg.target(id);
            !([0.37, 1.0, 0.0].iter().any(|t| {
                let to = far(&params, id, *t);
                reg.set(id, to);
                to != was && rig.picture(&params) != before
            }))
        });
    }
    let left: Vec<_> = left.iter().map(|id| &reg.defs()[id.index()].addr).collect();
    assert!(left.is_empty(), "never changed any picture: {left:?}");
}

/// Not a check: makes `vizz-mod/src/looks.pack`, the pictures a first
/// launch shows on the tiles. Run it when a look that ships is added or
/// changed:
///
/// `cargo test -p vizz-app --release -- --ignored photograph_the_looks`
#[test]
#[ignore = "writes the pictures the looks ship with"]
fn photograph_the_looks_vizz_comes_with() {
    use image::ImageEncoder;
    // Drawn larger than kept, as the app does, so a fine point is a fine
    // point and not a pixel.
    const W: u32 = 1280;
    const H: u32 = 720;
    let (w, h) = (2 * vizz_mod::thumb::MAX_W, 2 * vizz_mod::thumb::MAX_H);
    let Some(mut rig) = Rig::new() else { return };
    rig.output = OutputTarget::new(&rig.ctx.device, W, H);
    let builtins = vizz_mod::preset::BUILTINS.iter().map(|b| b.name.to_string());
    let set = vizz_mod::sets::electronic().presets;
    let mut pictures = Vec::new();
    for name in builtins.chain(set.iter().map(|(n, _)| n.clone())) {
        let params = Arc::new(AppParams::build());
        let preset = set
            .iter()
            .find(|(n, _)| *n == name)
            .map(|(_, p)| p.clone())
            .or_else(|| vizz_mod::preset::by_name(&name))
            .expect("a look");
        preset.apply(&params.registry);
        let mut engine = FrameEngine::new(
            Arc::clone(&params),
            vizz_audio::AudioEngine::start(Some("\0none")),
        );
        engine.modulation = vizz_mod::ModEngine::with_defaults();
        engine.cut();
        let mut post = PostChain::new(&rig.ctx, W, H, OUTPUT_FORMAT);
        // Three seconds, which is what trails take to fill.
        for _ in 0..90 {
            let inputs = engine.begin_frame(rig.output.aspect(), Some(Duration::from_millis(33)));
            let mut encoder = rig.ctx.device.create_command_encoder(&Default::default());
            draw::frame(
                &rig.ctx,
                &mut encoder,
                draw::Passes {
                    room: &rig.room,
                    vector: &rig.vector,
                    vector_print: &rig.vector_print,
                },
                &mut rig.scene,
                &mut post,
                &rig.output,
                inputs,
            );
            rig.ctx.queue.submit([encoder.finish()]);
            rig.ctx.device.poll(wgpu::PollType::wait_indefinitely()).expect("poll");
        }
        let bgra =
            crate::headless::read_pixels(&rig.ctx, &rig.output.texture, W, H).expect("readback");
        let rgb: Vec<u8> = bgra.as_chunks::<4>().0.iter().flat_map(|p| [p[2], p[1], p[0]]).collect();
        let full = image::RgbImage::from_raw(W, H, rgb).expect("a frame");
        let small = image::imageops::resize(&full, w, h, image::imageops::FilterType::Triangle);
        let rgb8 = image::ExtendedColorType::Rgb8;
        let mut jpeg = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 85)
            .write_image(&small, w, h, rgb8)
            .expect("a jpeg");
        let mut png = Vec::new();
        image::codecs::png::PngEncoder::new(&mut png).write_image(&small, w, h, rgb8).expect("a png");
        let kept = if png.len() <= jpeg.len() { png } else { jpeg };
        eprintln!("{name}: {} bytes", kept.len());
        pictures.push((name, kept));
    }
    let to = concat!(env!("CARGO_MANIFEST_DIR"), "/../vizz-mod/src/looks.pack");
    std::fs::write(to, vizz_mod::thumb::pack(&pictures)).expect("writing the pictures");
}
