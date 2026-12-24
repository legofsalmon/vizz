//! Render the real control panel offscreen to a PNG.
//!
//! Iterating on GUI layout normally needs a display; this renders the
//! actual panel — same code path the app uses — headlessly, so the design
//! can be reviewed on a machine with no window server (and in CI).
//!
//!     cargo run -p vizz-ui --example render_panel -- panel.png

use std::time::Duration;

use vizz_health::{HealthConfig, HealthMonitor};
use vizz_params::{ParamDef, ParamRegistry};
use vizz_ui::{MidiView, OutputStatus, PanelState, PresetEntry, panel};

const DEFAULT_W: u32 = 460;
/// A tall-ish window on a modest display. The panel has to stay usable at
/// this height — the parameter list only ever grows, and a control you
/// cannot scroll to is a control you do not have.
const DEFAULT_H: u32 = 900;
const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;

/// Window size and whether to open every section, both overridable.
///
/// The tests draw the panel with all its sections open on a screen no real
/// window matches. When one of them says a control is missing, the fastest
/// way to find out whether it is missing or merely below the fold is to
/// render at that exact size and look at it.
///
///     cargo run -p vizz-ui --example render_panel -- short.png 900 700 expand
fn options() -> (u32, u32, bool) {
    let arg = |n: usize, fallback: u32| {
        std::env::args()
            .nth(n)
            .and_then(|s| s.parse().ok())
            .unwrap_or(fallback)
    };
    let expand = std::env::args().any(|a| a == "expand");
    (arg(2, DEFAULT_W), arg(3, DEFAULT_H), expand)
}

fn main() {
    let path = std::env::args().nth(1).unwrap_or_else(|| "panel.png".into());
    let (w, h, expand) = options();

    // Mirrors the app's parameter table. Duplicated because it lives in
    // the binary crate, so keep it in step — the point of this preview is
    // that it shows the panel the app actually draws, and a short list
    // would hide exactly the layout problems a long one causes.
    let mut b = ParamRegistry::builder();
    for addr in [
        "/particles/count",
        "/particles/size",
        "/particles/speed",
        "/particles/spread",
        "/particles/hue",
        "/particles/saturation",
        "/particles/brightness",
        "/particles/surface",
        "/particles/stroke",
        "/particles/stroke_len",
        "/particles/glyph",
        "/particles/solid",
        "/particles/solid_detail",
        "/particles/ink",
        "/particles/ink_weight",
        "/particles/liquid",
        "/particles/splat",
        "/particles/plexus",
        "/particles/plexus_reach",
        "/shape/mode",
        "/shape/morph",
        "/shape/twist",
        "/shape/wind",
        "/shape/wind_rate",
        "/fx/trail",
        "/fx/zoom",
        "/fx/spin",
        "/fx/mirror",
        "/fx/glow",
        "/fx/shift",
        "/fx/grade",
        "/fx/exposure",
        "/fx/burn",
        "/punch/flash",
        "/punch/black",
        "/punch/invert",
        "/punch/freeze",
        "/punch/strobe",
        "/color/palette",
        "/color/spread",
        "/color/drive",
        "/camera/distance",
        "/camera/orbit",
        "/camera/elevation",
        "/camera/fov",
        "/camera/focus",
        "/camera/defocus",
        "/camera/pan_x",
        "/camera/pan_y",
        "/camera/at_x",
        "/camera/at_y",
        "/camera/at_z",
        "/camera/move",
        "/camera/move_bars",
        "/camera/move_size",
        "/light/ambient",
        "/light/shape",
        "/light/torch",
        "/light/haze",
        "/light/smoke",
        "/light/scatter",
        "/light/1/x",
        "/light/1/y",
        "/light/1/z",
        "/light/1/radius",
        "/light/1/level",
        "/light/1/hue",
        "/light/1/tint",
        "/light/2/x",
        "/light/2/y",
        "/light/2/z",
        "/light/2/radius",
        "/light/2/level",
        "/light/2/hue",
        "/light/2/tint",
        "/sun/level",
        "/sun/azimuth",
        "/sun/elevation",
        "/sun/hue",
        "/sun/tint",
        "/room/brightness",
        "/room/depth",
        "/room/fade",
        "/room/converge",
        "/room/vanish_x",
        "/room/vanish_y",
        "/room/anchor",
        "/room/embed",
        "/bg/red",
        "/bg/green",
        "/bg/blue",
        "/bg/alpha",
        // The whole gravity layer. It shipped two releases ago and had
        // never once appeared in a panel render — which is how a layout
        // problem in its group would go unseen until a user hit it.
        "/gravity/amount",
        "/gravity/0/x",
        "/gravity/0/y",
        "/gravity/0/z",
        "/gravity/0/strength",
        "/gravity/0/radius",
        "/gravity/1/x",
        "/gravity/1/y",
        "/gravity/1/z",
        "/gravity/1/strength",
        "/gravity/1/radius",
        "/gravity/2/x",
        "/gravity/2/y",
        "/gravity/2/z",
        "/gravity/2/strength",
        "/gravity/2/radius",
        "/gravity/3/x",
        "/gravity/3/y",
        "/gravity/3/z",
        "/gravity/3/strength",
        "/gravity/3/radius",
        "/master/dim",
        "/scene/fire",
        "/scene/time",
        "/scene/curve",
        "/scene/auto",
        "/scene/bars",
        // The deck transport. Hidden from the parameter list like the
        // rest of it, and here for the same reason the record control
        // is: the harness mirrors the registry outright, so a transport
        // parameter costs a line here and nothing on screen.
        "/deck/select",
        "/deck/next",
        "/deck/prev",
        "/column/fire",
        // Transport, and hidden from the parameter list — but the
        // outputs section draws a record button only when this exists,
        // so without it here the one screenshot anyone reviews the panel
        // in cannot show that button at all. The rest are here because
        // the harness mirrors the registry outright now: the gravity
        // transport row and preset recall are what the grids and the
        // preset list read, and a panel preview missing them is a
        // preview of a different app.
        // The vector layer surface, listed literally rather than built
        // with format!() in a loop: the mirrors test greps this file for
        // each address as a string, and a loop would hide them from it.
        // Tedious is the price of greppable.
        "/l1/kind",
        "/l1/freq",
        "/l1/phase",
        "/l1/drift",
        "/l1/duty",
        "/l1/sides",
        "/l1/inset",
        "/l1/fold",
        "/l1/invert",
        "/l1/x",
        "/l1/y",
        "/l1/rot",
        "/l1/scale",
        "/l1/color",
        "/l1/blend",
        "/l1/opacity",
        "/l2/kind",
        "/l2/freq",
        "/l2/phase",
        "/l2/drift",
        "/l2/duty",
        "/l2/sides",
        "/l2/inset",
        "/l2/fold",
        "/l2/invert",
        "/l2/x",
        "/l2/y",
        "/l2/rot",
        "/l2/scale",
        "/l2/color",
        "/l2/blend",
        "/l2/opacity",
        "/l3/kind",
        "/l3/freq",
        "/l3/phase",
        "/l3/drift",
        "/l3/duty",
        "/l3/sides",
        "/l3/inset",
        "/l3/fold",
        "/l3/invert",
        "/l3/x",
        "/l3/y",
        "/l3/rot",
        "/l3/scale",
        "/l3/color",
        "/l3/blend",
        "/l3/opacity",
        "/l4/kind",
        "/l4/freq",
        "/l4/phase",
        "/l4/drift",
        "/l4/duty",
        "/l4/sides",
        "/l4/inset",
        "/l4/fold",
        "/l4/invert",
        "/l4/x",
        "/l4/y",
        "/l4/rot",
        "/l4/scale",
        "/l4/color",
        "/l4/blend",
        "/l4/opacity",
        "/pal/0/r",
        "/pal/0/g",
        "/pal/0/b",
        "/pal/1/r",
        "/pal/1/g",
        "/pal/1/b",
        "/pal/2/r",
        "/pal/2/g",
        "/pal/2/b",
        "/pal/3/r",
        "/pal/3/g",
        "/pal/3/b",
        "/vec/place",
        "/video/depth",
        "/video/relief",
        "/record/active",
        "/tempo/tap",
        "/punch/strobe_div",
        "/gravity/fire",
        "/gravity/time",
        "/gravity/curve",
        "/gravity/auto",
        "/gravity/bars",
        "/preset/recall",
    ] {
        // Labels where the app has them, so the preview shows names under
        // the stepped controls rather than a number that says nothing.
        let def = ParamDef::new(addr, 0.0, 1.0, 0.4);
        b.add(match addr {
            "/shape/mode" => def.labels(&[
                "sphere", "torus", "knot", "grid", "shell", "Lorenz", "Aizawa", "cloud pair",
            ]),
            "/fx/mirror" => def.labels(&["off", "mirror", "quad", "kaleido"]),
            "/color/drive" => def.labels(&["each one", "centre out", "depth", "height"]),
            "/color/palette" => def.labels(&["one hue", "warm", "ember", "ice", "neon"]),
            a if a.ends_with("/kind") && a.starts_with("/l") => def.labels(&[
                "off", "rings", "stripes", "checker", "polygon", "star", "rays", "dots",
            ]),
            a if a.ends_with("/blend") && a.starts_with("/l") => def.labels(&[
                "normal", "multiply", "screen", "add", "difference", "exclusion", "subtract",
            ]),
            a if a.ends_with("/color") && a.starts_with("/l") => {
                def.labels(&["ink 1", "ink 2", "ink 3", "ink 4"])
            }
            a if a.ends_with("/invert") && a.starts_with("/l") => {
                def.labels(&["fill", "invert"])
            }
            "/vec/place" => def.labels(&["behind", "on top"]),
            "/video/relief" => {
                def.labels(&["luminance", "hue", "saturation", "chroma"])
            }
            "/scene/curve" | "/gravity/curve" => {
                def.labels(&["linear", "smooth", "ease in", "ease out", "cut"])
            }
            // Alpha rests opaque, as it does in the app: the preview
            // must show the shipped state, not a transparent one.
            "/bg/alpha" => ParamDef::new(addr, 0.0, 1.0, 1.0),
            "/bg/blue" => ParamDef::new(addr, 0.0, 1.0, 0.008),
            "/bg/red" | "/bg/green" => ParamDef::new(addr, 0.0, 1.0, 0.004),
            "/scene/auto" => def.labels(&["off", "on"]),
            _ => def,
        });
    }
    // The cloud pair, flagged the way the app flags it: `a` is unlisted
    // because it is chosen by clicking a name in CLOUDS, and the other
    // two are the transition's. Added here rather than in the list above
    // so the preview shows what the panel really draws — which is no
    // cloud rows at all.
    b.add(ParamDef::new("/cloud/a", 0.0, 8.0, 0.0).unlisted());
    b.add(ParamDef::new("/cloud/b", 0.0, 8.0, 1.0).driven());
    b.add(ParamDef::new("/cloud/morph", 0.0, 1.0, 0.0).driven());
    let registry = b.build();

    // Plausible live numbers, including one spike so the sparkline and
    // the over-budget counter show something meaningful.
    let mut health = HealthMonitor::new(HealthConfig::default());
    let mut history = Vec::new();
    for i in 0..240 {
        let ms = 6.0 + 2.0 * ((i as f32) / 9.0).sin().abs() + if i == 170 { 12.0 } else { 0.0 };
        health.on_frame(Duration::from_secs_f32(ms / 1000.0));
        history.push(ms);
    }

    let mut state = PanelState {
        project: "Show 1".into(),
        local_address: Some("192.168.1.42".into()),
        takes_root: None,
        record_countdown: None,
        decks: Vec::new(),
        active_deck: 0,
        follow_columns: None,
        recording: None,
        preset_current: Some(6),
        update_available: Some("0.2.0".into()),
        // Shown installable, because that is what the banner looks like
        // on the machine most people run: a signed bundle in
        // /Applications with a release that carries one.
        update: Some(vizz_ui::UpdateView {
            stage: Default::default(),
            installable: true,
            blocker: None,
            recording: false,
        }),
        licence: Some(licence_view()),
        help: Some(vizz_ui::help::HelpView {
            version: env!("CARGO_PKG_VERSION").into(),
            has_licence: true,
            ..Default::default()
        }),
        health: Some(health.snapshot()),
        outputs: vec![
            OutputStatus { name: "syphon:vizz".into(), live: true },
            OutputStatus { name: "ndi:vizz".into(), live: true },
        ],
        frame_times_ms: history,
        frame_budget_ms: 1000.0 / 60.0,
        midi: midi_view(),
        // A plausible live reading, so the preview shows the meters doing
        // something rather than four empty bars.
        audio: audio_view(),
        // A live feed, so the strip's video dot appears in the preview —
        // it only draws when a source was configured.
        video: Some(vizz_ui::VideoStatus { connected: true, label: "ndi:cam".into() }),
        live_cloud: None,
        record: vizz_ui::RecordSetup {
            bytes_per_sec: 62_000_000,
            free_bytes: Some(240_000_000_000),
            ..Default::default()
        },
        video_sources: vizz_ui::VideoSources {
            ndi: vec!["STUDIO-PC (OBS)".into()],
            syphon: vec!["Resolume Arena — Composition".into()],
            cameras: vec!["FaceTime HD Camera".into()],
            notes: Vec::new(),
        },
        audio_bands: vizz_audio::default_bands(),
        audio_auto_bpm: true,
        modulated: Vec::new(),
        facts: Vec::new(),
        edits: Default::default(),
        picture: None,
        displays: Vec::new(),
        output: Default::default(),
        palettes: vec![
            "one hue".into(),
            "warm".into(),
            "ember".into(),
            "ice".into(),
            "neon".into(),
            String::new(),
            "warehouse".into(),
        ],
        clouds: vec![
            "lorenz".into(),
            "aizawa".into(),
            "torso-scan".into(),
            "text:VIZZ".into(),
            "logo.png".into(),
            "(empty)".into(),
            "(empty)".into(),
            "live".into(),
        ],
        bpm: 128.0,
        focus_filter: false,
        grid: preview_grid(),
        gravity_grid: None,
        expand_sections: expand,
        thumb_revision: 0,
        presets: vizz_mod::preset::BUILTINS
            .iter()
            .map(|b| (b.name, true, "built in"))
            .chain([("Warehouse 2", false, "torso-scan")])
            .map(|(name, builtin, source)| PresetEntry {
                name: name.into(),
                builtin,
                about: None,
                source: Some(source.into()),
            })
            .collect(),
        bar_phase: 0.05,
    };

    let (device, queue) = gpu();
    let target = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("panel"),
        size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = target.create_view(&wgpu::TextureViewDescriptor::default());

    // Dark backdrop standing in for the preview the panel floats over.
    let mut enc = device.create_command_encoder(&Default::default());
    enc.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("bg"),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view: &view,
            resolve_target: None,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Clear(wgpu::Color { r: 0.02, g: 0.02, b: 0.05, a: 1.0 }),
                store: wgpu::StoreOp::Store,
            },
            depth_slice: None,
        })],
        depth_stencil_attachment: None,
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    });
    queue.submit([enc.finish()]);

    let mut modulation = vizz_mod::ModEngine::with_defaults();
    modulation.add_route(vizz_mod::Source::Lfo(0), "/particles/hue", 0.3);
    modulation.add_route(vizz_mod::Source::Audio(0), "/particles/size", 0.4);
    // A parameter with a modulator of its own, which is the ordinary case
    // now and the one a preview should show. `/particles/hue` above keeps
    // the shared-LFO case in the same shot.
    modulation.attach_modulator("/particles/speed", 0.35);
    // With an explicit range, which is the mode worth a look.
    if let Some(r) = modulation.routes.iter_mut().find(|r| r.param == "/particles/speed") {
        r.span = Some([0.2, 0.75]);
    }
    let ctx = egui::Context::default();
    vizz_design::look::apply(&ctx);
    // `picture=frame.png` puts a rendered frame where the output goes.
    let frame = std::env::args().find_map(|a| a.strip_prefix("picture=").map(str::to_string)).map(|p| {
        let img = image::open(&p).expect("reading the picture").to_rgba8();
        let size = [img.width() as usize, img.height() as usize];
        let pixels = egui::ColorImage::from_rgba_unmultiplied(size, &img);
        ctx.load_texture("picture", pixels, egui::TextureOptions::LINEAR)
    });
    state.picture = frame.as_ref().map(|t| (t.id(), t.aspect_ratio()));
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::pos2(0.0, 0.0),
            egui::vec2(w as f32, h as f32),
        )),
        ..Default::default()
    };

    let mut renderer = vizz_ui::EguiRendererForPreview::new(&device, FORMAT);
    let mut last = None;
    // Several passes with advancing time: egui sizes a fresh window on the
    // first pass, and fades new windows in over ~0.1s. Rendering at t=0
    // captures the panel mid-fade — nearly invisible.
    // How far down the parameter list to scroll before the shot.
    //
    // The panel's window tops out around a thousand points however tall
    // the display is, and the parameter list scrolls inside it — so
    // everything past the first two dozen rows is unreachable to a static
    // render, which is most of the list and all of the interesting part.
    // Driven with real wheel events over the list rather than by reaching
    // into the scroll area, so what is captured is what a hand would get.
    // `set=/light/1/level:0.8` moves a control first, to see what the list
    // says about a look that uses it.
    for (addr, v) in std::env::args().filter_map(|a| {
        let (addr, v) = a.strip_prefix("set=")?.split_once(':')?;
        Some((addr.to_string(), v.parse::<f32>().ok()?))
    }) {
        assert!(registry.set_by_addr(&addr, v), "no control at {addr}");
    }
    let scroll: f32 = std::env::args()
        .find_map(|a| a.strip_prefix("scroll=").and_then(|v| v.parse().ok()))
        .unwrap_or(0.0);
    for i in 0..12 {
        let mut input = input.clone();
        input.time = Some(i as f64 * 0.05);
        // Once the layout has settled, and in one go: a wheel event per
        // pass would be smoothed into an animation and the last frame
        // would catch it mid-glide.
        if scroll > 0.0 && i == 8 {
            let over = egui::pos2(w as f32 - 60.0, h as f32 * 0.75);
            input.events.push(egui::Event::PointerMoved(over));
            input.events.push(egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: egui::vec2(0.0, -scroll),
                modifiers: Default::default(),
                phase: egui::TouchPhase::Move,
            });
        }
        ctx.begin_pass(input);
        // A name already in use, typed into the save field. Saving used to
        // replace a preset in silence, and the warning that now says so is
        // only reviewable if the preview renders the state it appears in —
        // an empty field draws the one case where there is nothing to say.
        // A row's modulator, opened for review. The editor only exists
        // while a row is open, so a shot of the panel cannot otherwise
        // contain the thing most worth looking at.
        if let Some(addr) = std::env::args().find_map(|a| {
            a.strip_prefix("modulator=").map(str::to_string)
        }) {
            ctx.data_mut(|d| d.insert_temp(egui::Id::new("open-modulator"), addr));
        }
        ctx.data_mut(|d| {
            d.insert_temp(egui::Id::new("preset-save-name"), "Warehouse 2".to_string())
        });
        let _ = panel::draw(&ctx, &registry, &state, &mut modulation, &mut Default::default());
        let out = ctx.end_pass();
        renderer.update_textures(&device, &queue, &out.textures_delta);
        last = Some(out);
    }
    let out = last.unwrap();
    let primitives = ctx.tessellate(out.shapes, out.pixels_per_point);

    let mut enc = device.create_command_encoder(&Default::default());
    renderer
        .render(&device, &queue, &mut enc, &view, &primitives, [w, h], out.pixels_per_point)
        .expect("panel render failed");
    queue.submit([enc.finish()]);
    device.poll(wgpu::PollType::wait_indefinitely()).unwrap();

    save_png(&device, &queue, &target, &path, w, h);
    println!("wrote {path}");
}

fn gpu() -> (wgpu::Device, wgpu::Queue) {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::LowPower,
        compatible_surface: None,
        force_fallback_adapter: false,
        apply_limit_buckets: false,
    }))
    .expect("no GPU adapter");
    pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        label: Some("panel-preview"),
        required_features: wgpu::Features::empty(),
        required_limits: wgpu::Limits::downlevel_defaults(),
        experimental_features: wgpu::ExperimentalFeatures::disabled(),
        memory_hints: wgpu::MemoryHints::Performance,
        trace: wgpu::Trace::Off,
    }))
    .expect("no device")
}

/// The licence section as it looks on a licensed machine, or — with
/// `unlicensed` on the command line — on a copy with no licence under the
/// lock, which is the screen such a copy opens on.
///
///     cargo run -p vizz-ui --example render_panel -- locked.png 460 900 expand unlicensed
fn licence_view() -> vizz_ui::LicenceView {
    let unlicensed = std::env::args().any(|a| a == "unlicensed");
    let snapshot = if unlicensed {
        vizz_licence::Snapshot {
            status: vizz_licence::Status::Invalid,
            headline: vizz_licence::Headline {
                text: "Unlicensed".into(),
                tone: vizz_licence::Tone::Bad,
            },
            details: Vec::new(),
            has_key: false,
            key: None,
            busy: None,
            message: None,
            request_code: Some("9E5B4C1A-0000-4000-8000-ABCDEF012345".into()),
            machine: "8b9dd6da".into(),
            key_configured: true,
        }
    } else {
        vizz_licence::Snapshot {
            status: vizz_licence::Status::Active,
            headline: vizz_licence::Headline {
                text: "Licensed to Test Buyer".into(),
                tone: vizz_licence::Tone::Good,
            },
            details: vec!["updates until 9 Oct 2026".into(), "checks in by 8 Nov 2025".into(), "2 seats".into()],
            has_key: true,
            key: Some("LT-V1ZZ-····-····-4XTC".into()),
            busy: None,
            message: None,
            request_code: Some("9E5B4C1A-0000-4000-8000-ABCDEF012345".into()),
            machine: "8b9dd6da".into(),
            key_configured: true,
        }
    };
    vizz_ui::LicenceView { snapshot, marked: false, locked: unlicensed }
}

fn save_png(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    tex: &wgpu::Texture,
    path: &str,
    w: u32,
    h: u32,
) {
    const ALIGN: u32 = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let padded = (w * 4).div_ceil(ALIGN) * ALIGN;
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("panel-readback"),
        size: (padded * h) as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut enc = device.create_command_encoder(&Default::default());
    enc.copy_texture_to_buffer(
        tex.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(padded),
                rows_per_image: None,
            },
        },
        wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
    );
    queue.submit([enc.finish()]);

    let slice = buffer.slice(..);
    let (tx, rx) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |r| {
        let _ = tx.send(r);
    });
    device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    rx.recv().unwrap().unwrap();
    let data = slice.get_mapped_range().unwrap();
    let mut pixels = Vec::with_capacity((w * h * 4) as usize);
    for row in 0..h as usize {
        let start = row * padded as usize;
        pixels.extend_from_slice(&data[start..start + (w * 4) as usize]);
    }
    drop(data);
    buffer.unmap();
    image::RgbaImage::from_raw(w, h, pixels).unwrap().save(path).unwrap();
}

/// A plausible live audio reading.
///
/// The envelopes are *computed* from the raw levels and the shipped gains
/// rather than typed in beside them. Two hand-written arrays drift apart
/// the moment a default changes, and a preview whose meters disagree with
/// its own gain figures is worse than no preview — it is the one thing
/// this is supposed to let you check.
fn audio_view() -> vizz_ui::AudioView {
    // Rough per-band RMS for a track at a healthy input level.
    let raw = [0.10f32, 0.085, 0.055, 0.012];
    let gains = vizz_audio::default_bands();
    vizz_ui::AudioView {
        connected: true,
        device: Some("Scarlett 2i2".into()),
        bands: std::array::from_fn(|i| (raw[i] * gains[i].gain).clamp(0.0, 1.0)),
        raw,
        // Peaks run a little above the running level, as they do live.
        raw_peak: std::array::from_fn(|i| raw[i] * 1.6),
        level: 0.21,
        detected_bpm: 128.0,
        confidence: 0.71,
        dropped: 0,
        clock_midi: false,
        clock_ticking: false,
        reacting: false,
        tap_count: 0,
        auto_bpm: false,
    }
}

/// A grid part-way through a blend, so the preview shows a filled pad, the
/// arrived-at highlight and the fill of a transition in flight rather than
/// sixteen identical blanks.
fn preview_grid() -> vizz_ui::grid_view::GridView {
    let mut names = vec![None; vizz_ui::grid_view::SLOTS];
    for (slot, name) in [(0, "intro"), (1, "build"), (2, "drop"), (6, "outro")] {
        names[slot] = Some(name.to_string());
    }
    vizz_ui::grid_view::GridView {
        names,
        current: Some(1),
        in_flight: Some((2, 0.62)),
        curve_names: ["linear", "smooth", "ease in", "ease out", "cut"]
            .iter()
            .map(|s| s.to_string())
            .collect(),
        ..Default::default()
    }
}

/// A representative MIDI state for the preview: one device connected and
/// a couple of controls already learned.
fn midi_view() -> MidiView {
    let mut map = vizz_midi::MidiMap::default();
    map.bind(vizz_midi::Source::ControlChange { channel: 0, controller: 7 }, "/master/dim");
    map.bind(vizz_midi::Source::ControlChange { channel: 0, controller: 1 }, "/particles/hue");
    MidiView {
        revision: 0,
        available: true,
        connected: vec!["Launch Control XL".into()],
        map,
        learn_target: None,
        last_source: None,
        clock_bpm: None,
        clock_started: false,
    }
}
