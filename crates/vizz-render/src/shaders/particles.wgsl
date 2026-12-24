// Procedural particle field. No vertex buffers: every particle attribute is
// derived in the vertex shader from the instance-free vertex index, so the
// CPU uploads exactly one small uniform struct per frame and the draw-call
// count parameter is just a vertex count. Two triangles per particle.

struct Uniforms {
    // Mat4 first: it needs 16-byte alignment, and putting it anywhere else
    // makes the layout depend on how many scalars happen to precede it.
    view_proj: mat4x4<f32>,
    cam_right: vec3<f32>,
    focus: f32,
    cam_up: vec3<f32>,
    defocus: f32,
    cam_position: vec3<f32>,
    // Height of the target in pixels, for the footprint floor. Filled in
    // by ParticleScene::render from the target it draws into; 0 turns the
    // floor off.
    viewport_h: f32,
    time: f32,          // pre-integrated on CPU: advances at `speed` rate
    aspect: f32,        // width / height
    size: f32,          // particle billboard half-size in view units
    spread: f32,        // field radius in world units
    hue: f32,           // base hue / palette offset 0..1
    saturation: f32,    // 0..1
    brightness: f32,    // value multiplier (master dim already applied)
    shape: f32,         // geometry mode, see sample_shape
    morph: f32,         // 0..1 blend into the next mode
    twist: f32,         // per-shape distortion amount
    palette: f32,       // 0 = classic HSV, 1..4 = cosine gradients
    color_spread: f32,  // how much of the palette the field spans
    color_drive: f32,   // what maps to palette position, see drive_value
    cloud_a: f32,       // slot index for the A cloud
    cloud_b: f32,       // slot index for the B cloud
    cloud_morph: f32,   // 0 = A, 1 = B
    room: RoomPlace,
    // Gravity wells. xyz is the centre, w is the signed strength:
    // positive pulls in, negative pushes away.
    gravity: array<vec4<f32>, 4>,
    // Reach of each well, and the master amount in .w of the second.
    gravity_radius: vec4<f32>,
    gravity_amount: vec4<f32>,
    /// x: how many palette rows hold a real ramp. Rows past this are
    /// empty and read back black, so the index saturates here rather
    /// than sweeping the field into one. y and z: 1 where the cloud_a
    /// and cloud_b slots are drawn sharp, without the scatter; the lanes
    /// were spare. All filled in by the scene.
    palette_rows: vec4<f32>,
    // x present, y aspect, z depth, w relief mode
    video: vec4<f32>,
    // Lamps: xyz where it is, w how bright.
    lamp: array<vec4<f32>, 2>,
    // rgb the lamp's colour, w its radius.
    lamp_tint: array<vec4<f32>, 2>,
    // x ambient, y how much surface orientation counts, z the wind
    // amount, w its rate (see abc_wind).
    light: vec4<f32>,
    // xyz towards the sun, w its level.
    sun_dir: vec4<f32>,
    // rgb the sun's colour.
    sun_tint: vec4<f32>,
    // How a particle is drawn in the glowing mode: x 0 dots, 1 lines,
    // 2 streaks; y the stroke length 0..1; z segments per stroke (1 for
    // dots). See `stroke_ends`.
    stroke: vec4<f32>,
    // x the Gaussian splats' opacity, 0 for off; while it is up each
    // particle takes its own cloud texel and clouds hold still. y the
    // particle count, z and w how many splats the cloud_a and cloud_b
    // slots hold (0 for none), all filled in by the splat pass. See
    // splat.wgsl.
    splat: vec4<f32>,
};

// The room's volume, so the cloud can be placed inside it. Layout must
// match `Placement` in room.rs.
struct RoomPlace {
    front_z: f32,
    depth: f32,
    half_x: f32,
    half_y: f32,
    converge: f32,
    vanish_x: f32,
    vanish_y: f32,
    anchor: f32,   // 0 at the opening, 1 at the back wall
    embed: f32,    // 0 = independent object, 1 = part of the set
    _pad0: f32,
    _pad1: f32,
    _pad2: f32,
};

@group(0) @binding(0) var<uniform> u: Uniforms;

/// Place a point inside the room, returning the position in xyz and the
/// scale it picked up in w.
///
/// Without this the cloud and the room are two objects in one frame: the
/// walls converge, the cloud does not, and the eye reads it as a sprite
/// over a backdrop. Taking the room's cross-section at each point's own
/// depth compresses the object exactly as the set is compressed — near
/// side larger than far side — so it belongs to the space.
fn room_place(p: vec3<f32>) -> vec4<f32> {
    // Uniform branch: costs nothing, and skips the work whenever the room
    // is off, which is the default.
    if (u.room.embed <= 0.001) {
        return vec4<f32>(p, 1.0);
    }
    let depth = max(u.room.depth, 1e-4);
    let centre_z = u.room.front_z - u.room.anchor * depth;
    let z = centre_z + p.z;
    let t = clamp((u.room.front_z - z) / depth, 0.0, 1.0);
    let s = mix(1.0, u.room.converge, t);
    let placed = vec3<f32>(
        u.room.vanish_x * u.room.half_x * t + p.x * s,
        u.room.vanish_y * u.room.half_y * t + p.y * s,
        z,
    );
    return vec4<f32>(mix(p, placed, u.room.embed), mix(1.0, s, u.room.embed));
}
// Trajectory lookup: one texel per point, row-major, attractors stacked.
@group(0) @binding(1) var t_attractor: texture_2d<f32>;
/// Colour ramps, one row per palette. Must match `palette::LUT_W` and
/// `palette::PALETTES`.
const PALETTE_W: u32 = 256u;
const PALETTE_ROWS: u32 = 16u;
@group(0) @binding(2) var t_palette: texture_2d<f32>;
@group(0) @binding(3) var t_video: texture_2d<f32>;
/// Which way each point's surface faces, in the same texel layout as the
/// positions. All-zero where the cloud has no idea — a procedural shape,
/// a video frame, a scan whose file carried none.
@group(0) @binding(4) var t_normal: texture_2d<f32>;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec3<f32>,
    // The stroke's length in half-widths, so the fragment can tell the
    // straight run from the round caps. Zero for a dot.
    @location(2) @interpolate(flat) run: f32,
};

const TAU: f32 = 6.28318530718;
/// Smallest sprite half-size, in target pixels; see the footprint floor in
/// vs_main. 1.6 was the value measured in the 2026-09-23 previz review.
const FOOTPRINT_MIN_PX: f32 = 1.6;

// Per-particle randomness, hashed from the *integer* index.
//
// This was a float hash, `fract(p * 0.1031)` with `p` the particle index
// as an f32, and it collapsed. At index 500,000 the product is around
// 51,550, where the f32 ulp is 2^-8 — so `fract` can take at most 256
// distinct values there, on any conforming GPU. All four hashes were the
// same function of the same index, so they collapsed together: measured
// 37.3k distinct particles out of 60k at the default count, and 52.2k out
// of 500,000. Above roughly fifty thousand the count control bought no
// new particles at all, only repeats drawn exactly on top of each other —
// which, with additive blending, made the field hotter rather than denser
// and pushed it into the tone-map shoulder.
//
// An integer mixer has no such cliff: every index gives a distinct hash
// across the whole range, and it costs about what the float multiplies
// did. Stable across GPUs, which is why it is a mixer rather than
// anything involving sine.
fn hash_u32(x: u32) -> u32 {
    var h = x;
    h = h ^ (h >> 16u);
    h = h * 0x7feb352du;
    h = h ^ (h >> 15u);
    h = h * 0x846ca68bu;
    h = h ^ (h >> 16u);
    return h;
}

// One of four independent streams for a particle, in 0..1.
//
// Interleaved as `pi * 4 + stream` rather than hashing the index four
// times with different salts: the mixer decorrelates adjacent inputs, so
// consecutive slots give independent results, and one multiply-add is
// cheaper than four different constants. 24 bits of mantissa is well
// past what any of these drive.
fn hash01(pi: u32, stream: u32) -> f32 {
    return f32(hash_u32(pi * 4u + stream) >> 8u) * (1.0 / 16777216.0);
}

fn hsv2rgb(c: vec3<f32>) -> vec3<f32> {
    let k = vec3<f32>(1.0, 2.0 / 3.0, 1.0 / 3.0);
    let p = abs(fract(c.xxx + k) * 6.0 - vec3<f32>(3.0));
    return c.z * mix(vec3<f32>(1.0), clamp(p - vec3<f32>(1.0), vec3<f32>(0.0), vec3<f32>(1.0)), c.y);
}

// --- Strange attractors -----------------------------------------------
//
// Read from a texture the CPU filled at startup, one texel per trajectory
// point, in time order (see attractor.rs for why it is not iterated here).
// Texels are consecutive in time, so adding the same offset to every
// particle's index sweeps the whole cloud forward along the path.
const ATTRACTOR_POINTS: u32 = 65536u;
const ATTRACTOR_W: u32 = 256u;
/// Slot blocks stacked in the position texture. Must equal
/// `attractor::SLOTS` on the Rust side — the modulo below folds anything
/// past it back onto a lower slot, so when this said 4 against a bank of
/// 8, the third loaded cloud onwards silently showed a different one.
/// Held in step by a test that reads this file.
const CLOUD_SLOTS: u32 = 9u;
/// The slot a live video input occupies, matching `attractor::VIDEO_SLOT`.
const VIDEO_SLOT: u32 = 8u;

/// The video frame as a cloud: a stable grid of points over the picture,
/// pushed along z by how bright or how coloured each one is.
///
/// A grid rather than a scatter, because the same particle must land on
/// the same pixel every frame — a per-frame random sample of a moving
/// picture is visual noise, not a cloud of it. `h` is the particle's own
/// hash and does not change, so the cell it picks does not either.
fn video_texel(h: f32) -> vec4<f32> {
    let dims = textureDimensions(t_video);
    let idx = u32(h * f32(ATTRACTOR_POINTS)) % ATTRACTOR_POINTS;
    let rows = ATTRACTOR_POINTS / ATTRACTOR_W;
    let cell = vec2<f32>(f32(idx % ATTRACTOR_W), f32(idx / ATTRACTOR_W));
    let uv = (cell + 0.5) / vec2<f32>(f32(ATTRACTOR_W), f32(rows));
    let px = min(
        vec2<u32>(uv * vec2<f32>(f32(dims.x), f32(dims.y))),
        dims - vec2<u32>(1u, 1u),
    );
    let c = textureLoad(t_video, px, 0);

    // What the picture pushes with. Luminance is the honest default;
    // hue and saturation give a relief that follows colour rather than
    // brightness, which is what a flat, evenly lit source needs.
    let mx = max(c.r, max(c.g, c.b));
    let mn = min(c.r, min(c.g, c.b));
    let luma = dot(c.rgb, vec3<f32>(0.2126, 0.7152, 0.0722));
    let chroma = mx - mn;
    let sat = select(chroma / max(mx, 1e-5), 0.0, mx <= 0.0);
    var hue = 0.0;
    if (chroma > 1e-5) {
        if (mx == c.r) {
            hue = fract(((c.g - c.b) / chroma) / 6.0);
        } else if (mx == c.g) {
            hue = (((c.b - c.r) / chroma) + 2.0) / 6.0;
        } else {
            hue = (((c.r - c.g) / chroma) + 4.0) / 6.0;
        }
    }
    let mode = u32(u.video.w + 0.5);
    var relief = luma;
    if (mode == 1u) { relief = hue; }
    else if (mode == 2u) { relief = sat; }
    else if (mode == 3u) { relief = chroma; }

    // Fit the picture into the same box the procedural shapes use,
    // without stretching it: the long edge fills the box and the short
    // one is scaled by the aspect, exactly as an imported scan is.
    let aspect = max(u.video.y, 1e-3);
    let fit = select(vec2<f32>(aspect, 1.0), vec2<f32>(1.0, 1.0 / aspect), aspect >= 1.0);
    let plane = (uv * 2.0 - 1.0) * fit;
    // Centred on zero so raising the depth opens the relief out from the
    // plane rather than pushing the whole picture away from the camera.
    let z = (relief - 0.5) * u.video.z;
    let packed = (u32(c.r * 255.0) << 16u) | (u32(c.g * 255.0) << 8u) | u32(c.b * 255.0);
    return vec4<f32>(plane.x, -plane.y, z, bitcast<f32>(packed));
}

/// Raw texel for a slot, so callers can use the packed colour too.
/// The normal for the same texel `cloud_texel` would read.
///
/// Split out rather than folded into `cloud_texel`, because the position
/// read has three callers that do not want a second texture fetch, and a
/// vertex shader that samples twice as many textures as it needs is a
/// cost paid on every particle of every frame.
fn cloud_normal(which: u32, h: f32, t: f32) -> vec3<f32> {
    if (which == VIDEO_SLOT && u.video.x > 0.5) {
        return vec3<f32>(0.0);
    }
    let flow = select(u32(max(t, 0.0) * 260.0), 0u, u.splat.x > 0.0);
    let idx = (u32(h * f32(ATTRACTOR_POINTS)) + flow) % ATTRACTOR_POINTS;
    let row = (which % CLOUD_SLOTS) * (ATTRACTOR_POINTS / ATTRACTOR_W) + idx / ATTRACTOR_W;
    return textureLoad(t_normal, vec2<u32>(idx % ATTRACTOR_W, row), 0).xyz;
}

fn cloud_texel(which: u32, h: f32, t: f32) -> vec4<f32> {
    // Video is a slot like any other from here on, which is what gets it
    // the morph pair, the palette tint and the spread normalisation
    // without any of them knowing it is live.
    if (which == VIDEO_SLOT && u.video.x > 0.5) {
        return video_texel(h);
    }
    let flow = select(u32(max(t, 0.0) * 260.0), 0u, u.splat.x > 0.0);
    let idx = (u32(h * f32(ATTRACTOR_POINTS)) + flow) % ATTRACTOR_POINTS;
    let row = (which % CLOUD_SLOTS) * (ATTRACTOR_POINTS / ATTRACTOR_W) + idx / ATTRACTOR_W;
    return textureLoad(t_attractor, vec2<u32>(idx % ATTRACTOR_W, row), 0);
}

/// Colour packed into the w channel by the CPU: 8 bits per channel.
/// Imported scans carry colour; procedural slots store white and so take
/// the palette instead.
fn cloud_color(w: f32) -> vec3<f32> {
    let bits = bitcast<u32>(w);
    return vec3<f32>(
        f32((bits >> 16u) & 255u),
        f32((bits >> 8u) & 255u),
        f32(bits & 255u),
    ) / 255.0;
}

fn attractor_point(which: u32, h: f32, t: f32, jitter: vec3<f32>) -> vec3<f32> {
    // Flow rate is in points per unit of visual time, so `/particles/speed`
    // drives it like everything else.
    // Consecutive points are close together, so without a little spread
    // the cloud collapses onto a wire rather than reading as a volume.
    // A slot drawn as lines wants the wire, and is marked sharp.
    let sharp = (which == u32(u.cloud_a) && u.palette_rows.y > 0.5)
        || (which == u32(u.cloud_b) && u.palette_rows.z > 0.5);
    return cloud_texel(which, h, t).xyz + jitter * select(0.02, 0.0, sharp);
}

// Point positions for each geometry mode, all derived from the same four
// hashes so a particle keeps its identity as the shape morphs — the field
// flows between forms instead of being re-scattered.
fn sample_shape(mode: u32, h1: f32, h2: f32, h3: f32, h4: f32, t: f32) -> vec3<f32> {
    switch mode {
        // Solid sphere: uniform by volume, not by angle.
        case 0u: {
            let cz = h2 * 2.0 - 1.0;
            let sxy = sqrt(max(0.0, 1.0 - cz * cz));
            let a = h1 * TAU;
            return vec3<f32>(sxy * cos(a), cz, sxy * sin(a)) * pow(h3, 1.0 / 3.0);
        }
        // Torus.
        case 1u: {
            let major = h1 * TAU;
            let minor = h2 * TAU;
            let r = 0.32 + 0.1 * h3;
            return vec3<f32>(
                (0.68 + r * cos(minor)) * cos(major),
                r * sin(minor),
                (0.68 + r * cos(minor)) * sin(major),
            );
        }
        // Trefoil knot, thickened into a tube.
        case 2u: {
            let u = h1 * TAU;
            let core = vec3<f32>(
                sin(u) + 2.0 * sin(2.0 * u),
                -cos(u) + 2.0 * cos(2.0 * u),
                -sin(3.0 * u),
            ) * 0.26;
            let a = h2 * TAU;
            let jitter = vec3<f32>(cos(a), sin(a), cos(a + 1.7)) * 0.07 * h3;
            return core + jitter;
        }
        // Grid plane: the calm one, good for contrast against the others.
        case 3u: {
            let n = 48.0;
            let ix = floor(h1 * n) / n - 0.5;
            let iz = floor(h2 * n) / n - 0.5;
            return vec3<f32>(ix * 2.0, 0.04 * sin(t + (ix + iz) * 12.0), iz * 2.0);
        }
        // Hollow shell: same sphere, but only near the surface.
        case 4u: {
            let cz = h2 * 2.0 - 1.0;
            let sxy = sqrt(max(0.0, 1.0 - cz * cz));
            let a = h1 * TAU;
            return vec3<f32>(sxy * cos(a), cz, sxy * sin(a)) * (0.9 + 0.1 * h4);
        }
        // Lorenz: the butterfly.
        case 5u: {
            let j = vec3<f32>(h2 * 2.0 - 1.0, h3 * 2.0 - 1.0, h4 * 2.0 - 1.0);
            return attractor_point(0u, h1, t, j);
        }
        // Aizawa: rounder, shell-like, with a spike through the poles.
        case 6u: {
            let j = vec3<f32>(h2 * 2.0 - 1.0, h3 * 2.0 - 1.0, h4 * 2.0 - 1.0);
            return attractor_point(1u, h1, t, j);
        }
        // Cloud pair: any two slots, blended by /cloud/morph. The
        // shape-mode sweep only reaches *adjacent* modes, so morphing an
        // imported scan into an attractor needs its own control. Particles
        // keep their index across the blend, so the same point travels
        // from one cloud to the other rather than the field being
        // re-scattered.
        default: {
            let j = vec3<f32>(h2 * 2.0 - 1.0, h3 * 2.0 - 1.0, h4 * 2.0 - 1.0);
            let a = attractor_point(u32(u.cloud_a), h1, t, j);
            let b = attractor_point(u32(u.cloud_b), h1, t, j);
            return mix(a, b, smoothstep(0.0, 1.0, u.cloud_morph));
        }
    }
}

const SHAPE_COUNT: u32 = 8u;

/// How far along its first parameter a full-length line reaches, by mode.
///
/// The parameter means different things. On a parametric shape it is an
/// angle round the whole form, so a thirtieth of it is a visible arc. On
/// a cloud it is the position along a 65,536-point trajectory, where the
/// Lorenz covers a world unit in about fifty texels, and anything much
/// past thirty-two cuts chords across its turns. Lines are short there
/// and join up because a cloud has tens of thousands of them.
fn line_reach(mode: u32) -> f32 {
    return select(1.0 / 30.0, 32.0 / f32(ATTRACTOR_POINTS), mode >= 5u);
}

// --- Wind -------------------------------------------------------------

// The Arnold–Beltrami–Childress flow with A = B = C = 1: a steady
// solution of the Euler equations, divergence-free by construction, and
// chaotic in its streamlines — the classic example of a simple field
// that mixes. Six trigonometric terms, which is why it can run per
// vertex where a noise curl could not.
fn abc_flow(q: vec3<f32>) -> vec3<f32> {
    return vec3<f32>(sin(q.z) + cos(q.y), sin(q.x) + cos(q.z), sin(q.y) + cos(q.x));
}

// Two octaves of it, each drifting through the field at its own pace so
// the wind never settles into a pattern the eye can lock onto. The
// amplitude is chosen so full wind is a visible lean, not a scatter.
fn abc_wind(p: vec3<f32>, t: f32) -> vec3<f32> {
    let coarse = abc_flow(p * 2.2 + vec3<f32>(t, t * 0.7, t * 1.3));
    let fine = abc_flow(p * 5.1 + vec3<f32>(-t * 1.1, t * 1.7, t * 0.5));
    return (coarse + 0.4 * fine) * 0.22;
}

// How much a mode's rotation should be rigid rather than per-particle.
//
// Giving each particle its own spin rate shears the field into ribbons,
// which is what makes the blobs and bodies of revolution look alive. An
// attractor is neither: the Lorenz butterfly's whole appeal is a form
// that is *not* rotationally symmetric, and differential spin smears its
// two lobes into an anonymous cone within a couple of seconds. Rotate
// those rigidly so the shape survives being turned.
fn rigidity(mode: u32) -> f32 {
    return select(0.0, 1.0, mode >= 5u);
}

/// Imported clouds carry their own colour; procedural ones store white and
/// take the palette. Blended the same way the positions are, so a morph
/// crossfades colour along with shape.
fn cloud_tint(mode_a: u32, mode_b: u32, blend: f32, h: f32, t: f32) -> vec3<f32> {
    let ca = slot_tint(mode_a, h, t);
    let cb = slot_tint(mode_b, h, t);
    return mix(ca, cb, blend);
}

/// The normal for a shape mode, mapped to a slot exactly as `slot_tint`
/// maps colour.
///
/// A shape mode is not a slot index, which is the whole reason this
/// function exists: mode 7 means "the cloud pair" and the slots come from
/// `/cloud/a` and `/cloud/b`, while modes 5 and 6 are the two procedural
/// attractors at slots 0 and 1. Reading the mode as a slot — which is
/// what the first version of this did — asks for slot 7, which is empty,
/// so every normal came back zero and the sun did nothing at all. Nothing
/// in the shader complains about that; it renders a perfectly good
/// picture with the feature silently absent.
///
/// The pair picks a side rather than blending the two, because normals
/// are directions and the average of two opposed directions is zero: a
/// point mid-morph between surfaces facing opposite ways would light as
/// though it faced nowhere.
fn slot_normal(mode: u32, h: f32, t: f32) -> vec3<f32> {
    if (mode == 7u) {
        let which = select(u32(u.cloud_a), u32(u.cloud_b), u.cloud_morph > 0.5);
        return cloud_normal(which, h, t);
    }
    if (mode >= 5u) {
        return cloud_normal(mode - 5u, h, t);
    }
    // A parametric shape is a formula, not a surface anybody measured.
    return vec3<f32>(0.0);
}

fn slot_tint(mode: u32, h: f32, t: f32) -> vec3<f32> {
    if (mode == 7u) {
        return mix(
            cloud_color(cloud_texel(u32(u.cloud_a), h, t).w),
            cloud_color(cloud_texel(u32(u.cloud_b), h, t).w),
            smoothstep(0.0, 1.0, u.cloud_morph),
        );
    }
    if (mode >= 5u) {
        return cloud_color(cloud_texel(mode - 5u, h, t).w);
    }
    return vec3<f32>(1.0);
}

// --- Colour -----------------------------------------------------------

// One row of the palette bank, read by index.
//
// These were four cosine gradients written into this function. The maths
// was elegant and the format was useless: `a + b*cos(TAU*(c*t + d))`
// describes a ramp beautifully and nobody can export one, while every
// palette anyone actually has is a list of colours. The built-ins are now
// baked from exactly those coefficients into the same texture a loaded
// palette lands in, so the shipped looks are unchanged and the shader
// cannot tell the two apart.
//
// `textureLoad` with a manual lerp rather than a filtered sample: this
// runs in the vertex stage, where filtered sampling is the restricted
// path and a plain load is not, and it saves a bind-group entry.
fn cos_palette(id: u32, t: f32) -> vec3<f32> {
    let w = f32(PALETTE_W);
    // The drive value wraps, so the ramp has to as well — sampling past
    // the end must come back to the start rather than clamp, or a slow
    // gradient shows a hard seam once per revolution.
    let x = fract(t) * w;
    let i0 = u32(floor(x)) % PALETTE_W;
    let i1 = (i0 + 1u) % PALETTE_W;
    let f = x - floor(x);
    let row = i32(min(id, max(u32(u.palette_rows.x), 1u)));
    let a = textureLoad(t_palette, vec2<i32>(i32(i0), row), 0).rgb;
    let b = textureLoad(t_palette, vec2<i32>(i32(i1), row), 0).rgb;
    return mix(a, b, f);
}

// Cosine palettes are fully saturated by construction, so
// `/particles/saturation` has to be applied by hand for the control to
// stay meaningful once you leave palette 0.
fn mix_sat(c: vec3<f32>, sat: f32) -> vec3<f32> {
    let lum = dot(c, vec3<f32>(0.299, 0.587, 0.114));
    return mix(vec3<f32>(lum), c, sat);
}

// Palette 0 is the original HSV colouring, so the default look is
// unchanged and `/particles/hue` still means what it used to. Above 0 the
// index crossfades on through the cosine gradients.
fn palette_color(idx_raw: f32, t: f32, sat: f32, hue: f32) -> vec3<f32> {
    // Saturate on the last written row. Without this the fader's upper
    // travel crossfades into unwritten rows, which are zeroed texels — the
    // field fades to black over most of the control's throw and there is
    // nothing on screen to say the rows are empty.
    let idx = clamp(idx_raw, 0.0, u.palette_rows.x);
    let hsv = hsv2rgb(vec3<f32>(fract(hue + t), sat, 1.0));
    if (idx <= 0.0) {
        return hsv;
    }
    let ia = u32(floor(idx));
    let f = fract(idx);
    let cur = select(mix_sat(cos_palette(ia, t), sat), hsv, ia == 0u);
    let nxt = mix_sat(cos_palette(ia + 1u, t), sat);
    return mix(cur, nxt, f);
}

// What position in the palette a particle gets. Index is per-particle
// confetti; the others tie colour to the geometry, which is what makes a
// shape read as a solid rather than a cloud of unrelated dots.
fn drive_value(mode: f32, h: f32, radius: f32, depth: f32, height: f32) -> f32 {
    if (mode >= 2.5) {
        return height * 0.5 + 0.5;
    }
    if (mode >= 1.5) {
        return clamp((depth - 1.8) * 0.35, 0.0, 1.0);
    }
    if (mode >= 0.5) {
        return clamp(radius * 0.55, 0.0, 1.0);
    }
    return h;
}

/// One particle before the camera sees it: where it is, the scale the
/// room gave it, and what the colour and normal lookups need.
///
/// Split out of `vs_main` so the surface pass (surface.wgsl) evaluates a
/// particle exactly as the additive pass does. Two copies of this would
/// drift, and the first sign would be a cloud that changed shape when the
/// draw mode was switched.
struct Body {
    p: vec3<f32>,
    // The scale the room's perspective gave the point; 1 with no room.
    scale: f32,
    // Distance from the centre before breathing, for the radius drive.
    radius: f32,
    h1: f32,
    mode_a: u32,
    mode_b: u32,
    blend: f32,
    // How the shape's own space was turned (about y) and scaled on the
    // way to here, for anything with a size and a direction of its own:
    // a splat. The wind and the wells move points without turning them.
    turn: f32,
    grow: f32,
};

/// How many of a slot's texels the splats spread over: a capture's own
/// count, which may be fewer than a slot's, or the whole slot. Follows
/// `slot_normal`: of a morph pair, the one contributing more.
fn splat_texels(mode_a: u32, mode_b: u32, blend: f32) -> f32 {
    if (select(mode_a, mode_b, blend > 0.5) == 7u) {
        let n = select(u.splat.z, u.splat.w, u.cloud_morph > 0.5);
        if (n > 0.0) {
            return n;
        }
    }
    return f32(ATTRACTOR_POINTS);
}

/// How many particles take a texel each: the count, up to `texels`.
/// Particles past that land on a texel again.
fn splat_spaced(texels: f32) -> f32 {
    return max(min(u.splat.y, texels), 1.0);
}

fn body(pi: u32) -> Body {
    return body_at(pi, u.time, 0.0);
}

/// A particle at visual time `t`, moved `dh` along its own parameter.
///
/// `dh` is what makes a line: the first hash is the particle's place along
/// a cloud's trajectory (or a curve's own parameter), so stepping it walks
/// the particle back along the path it is on. `t` is what makes a streak:
/// the same particle a moment ago. Everything below is a pure function of
/// both, which is why neither needs a history buffer.
fn body_at(pi: u32, t: f32, dh: f32) -> Body {
    // Clamped, not wrapped: the two ends of a trajectory are not
    // neighbours, and a stroke that wrapped from the start of the path to
    // its end would draw a line straight across the form.
    // Blend between adjacent modes so `shape` sweeps continuously rather
    // than cutting — a swept knob is playable, a stepped one is not.
    let mode_a = u32(floor(u.shape)) % SHAPE_COUNT;
    let mode_b = (mode_a + 1u) % SHAPE_COUNT;
    let blend = clamp(fract(u.shape) + u.morph, 0.0, 1.0);

    let step = dh * mix(line_reach(mode_a), line_reach(mode_b), blend);
    // Splats take one texel each, spread evenly over the texels the
    // shape fills, so a capture's splats are drawn none twice and as many
    // as the count allows; a random pick misses a third of them and
    // doubles others, which a dot hides and a splat does not.
    let texels = splat_texels(mode_a, mode_b, blend);
    let spaced = splat_spaced(texels);
    let own = (f32(pi % u32(spaced)) + 0.5) / spaced * texels / f32(ATTRACTOR_POINTS);
    let h1 = clamp(select(hash01(pi, 0u), own, u.splat.x > 0.0) + step, 0.0, 0.9999999);
    let h2 = hash01(pi, 1u);
    let h3 = hash01(pi, 2u);
    let h4 = hash01(pi, 3u);
    // Only evaluate both forms when actually between them. `blend` comes
    // from uniforms, so this branch is uniform across the draw and costs
    // nothing — it just halves the shape work whenever the knob is parked,
    // which is most of the time.
    var p: vec3<f32>;
    if (blend <= 0.001) {
        p = sample_shape(mode_a, h1, h2, h3, h4, t);
    } else if (blend >= 0.999) {
        p = sample_shape(mode_b, h1, h2, h3, h4, t);
    } else {
        let pa = sample_shape(mode_a, h1, h2, h3, h4, t);
        let pb = sample_shape(mode_b, h1, h2, h3, h4, t);
        p = mix(pa, pb, smoothstep(0.0, 1.0, blend));
    }
    p *= u.spread;

    // Rotate around Y at a per-particle rate so the field shears into
    // ribbons rather than turning as a rigid body — except for modes that
    // need their shape to survive the rotation.
    let rigid = mix(rigidity(mode_a), rigidity(mode_b), blend);
    let rate = mix(0.25 + 0.75 * h4, 0.55, rigid);
    let spin = t * rate * (0.4 + u.twist);
    let cs = cos(spin);
    let sn = sin(spin);
    p = vec3<f32>(p.x * cs - p.z * sn, p.y, p.x * sn + p.z * cs);

    // Twist: rotation that increases with height, the classic taffy pull.
    let tw = u.twist * p.y * 3.0;
    let tc = cos(tw);
    let ts = sin(tw);
    p = vec3<f32>(p.x * tc - p.z * ts, p.y, p.x * ts + p.z * tc);

    // Slow breathing keeps the field alive with every control parked.
    let radius = length(p);
    p *= 1.0 + 0.08 * sin(t * 0.5 + radius * 3.0);

    // Wind, when there is any: the field blown through by an ABC flow.
    // Read as a displacement of where the point already is, so it costs
    // no state and works on a scan as it does on a sphere.
    if (u.light.z > 0.0) {
        p += abc_wind(p, t * u.light.w) * u.light.z;
    }

    // Gravity. Applied after the shape is final and before the room, so
    // it deforms the object rather than the set: a well that dragged the
    // room's own geometry around would break the forced perspective, and
    // the whole point of the layer is that it acts *on* the cloud.
    p = apply_gravity(p);

    // Associate the object with the room. Done here, after the shape is
    // final and before the projection, so everything upstream — spin,
    // twist, breathing — still works in the object's own space and only
    // the result is fitted into the set.
    let placed = room_place(p);

    var b: Body;
    b.p = placed.xyz;
    b.scale = placed.w;
    b.radius = radius;
    b.h1 = h1;
    b.mode_a = mode_a;
    b.mode_b = mode_b;
    b.blend = blend;
    b.turn = spin + tw;
    b.grow = u.spread * (1.0 + 0.08 * sin(t * 0.5 + radius * 3.0)) * placed.w;
    return b;
}

/// What colour a particle is before any light or fade reaches it.
/// `view_depth` is the view-space depth, which the depth drive reads.
fn body_albedo(b: Body, view_depth: f32) -> vec3<f32> {
    let drive = drive_value(u.color_drive, b.h1, b.radius, view_depth, b.p.y);
    let t = drive * u.color_spread + 0.03 * sin(u.time * 0.2);
    // An imported cloud's own colour multiplies the palette rather than
    // replacing it, so the palette still works as a tint and a white
    // procedural cloud is unaffected.
    let tint = cloud_tint(b.mode_a, b.mode_b, smoothstep(0.0, 1.0, b.blend), b.h1, u.time);
    return palette_color(u.palette, t, u.saturation, u.hue) * tint * u.brightness;
}

/// The surface's own direction, where the cloud knows it, or zero.
/// Taken from whichever of the morph pair is contributing more — see
/// `slot_normal`.
fn body_normal(b: Body) -> vec3<f32> {
    return slot_normal(select(b.mode_a, b.mode_b, b.blend > 0.5), b.h1, u.time);
}

/// The two ends of one segment of a particle's stroke, as body parameters:
/// `xy` is (time, path offset) at the head end, `zw` at the tail end.
///
/// A dot is a stroke of no length, so both ends are the particle as it is
/// now. Lines walk back along the particle's own parameter at a fixed
/// time, so they hold still when the speed is down and draw the path
/// itself. Streaks walk back in time instead, so they show where the
/// particle has been and vanish when nothing moves, which is what motion
/// blur should do.
fn stroke_ends(seg: u32, segs: u32) -> vec4<f32> {
    let mode = u32(u.stroke.x + 0.5);
    let f0 = f32(seg) / f32(segs);
    let f1 = f32(seg + 1u) / f32(segs);
    if (mode == 1u) {
        // In units of a whole line; `body_at` turns that into a step
        // along whichever parameter the shape has.
        let span = u.stroke.y;
        return vec4<f32>(u.time, -span * f0, u.time, -span * f1);
    }
    if (mode == 2u) {
        // A quarter of a second of visual time at full length.
        let span = u.stroke.y * 0.25;
        return vec4<f32>(u.time - span * f0, 0.0, u.time - span * f1, 0.0);
    }
    return vec4<f32>(u.time, 0.0, u.time, 0.0);
}

@vertex
fn vs_main(@builtin(vertex_index) vi: u32) -> VsOut {
    // `count` is a budget of quads, not of particles: a stroke of four
    // segments spends four, so turning lines on does not multiply the
    // cost of a frame. With one segment this is the old indexing exactly.
    let segs = max(u32(u.stroke.z + 0.5), 1u);
    let quad = vi / 6u;
    let pi = quad / segs;
    let seg = quad % segs;
    let corner = vi % 6u;
    var offsets = array<vec2<f32>, 6>(
        vec2<f32>(-1.0, -1.0), vec2<f32>(1.0, -1.0), vec2<f32>(-1.0, 1.0),
        vec2<f32>(-1.0, 1.0), vec2<f32>(1.0, -1.0), vec2<f32>(1.0, 1.0),
    );
    let off = offsets[corner];

    let ends = stroke_ends(seg, segs);
    let b = body_at(pi, ends.x, ends.y);
    let p = b.p;
    let stroked = segs > 1u || u.stroke.x > 0.5;
    var tail = p;
    if (stroked) {
        tail = body_at(pi, ends.z, ends.w).p;
    }

    // Real projection, so the camera can move and the room can line up
    // with the frame. The old fixed transform could not express either.
    let centre = u.view_proj * vec4<f32>(p, 1.0);
    let tail_clip = u.view_proj * vec4<f32>(tail, 1.0);
    if (centre.w < 0.02 || tail_clip.w < 0.02) {
        // Behind the camera: emit a degenerate off-screen vertex rather
        // than letting the perspective divide flip it back into view.
        var cull: VsOut;
        cull.pos = vec4<f32>(4.0, 4.0, 2.0, 1.0);
        cull.uv = vec2<f32>(0.0);
        cull.color = vec3<f32>(0.0);
        cull.run = 0.0;
        return cull;
    }

    // Depth of field, done by resizing the sprite rather than blurring the
    // frame: a defocused point light *is* a larger, dimmer disc, so this is
    // closer to the real thing than a post-process blur and costs nothing.
    let dist = distance(p, u.cam_position);
    let coc = 1.0 + abs(dist - u.focus) * u.defocus * 2.5;
    // Sprites shrink with the object they belong to. Leaving them at a
    // fixed size while the shape around them compresses is what gives a
    // miniature away — the grain of the thing has to scale too.
    var half = u.size * coc * b.scale;

    // Footprint floor. A sprite smaller than a pixel is point-sampled by
    // the rasteriser: it lands on a pixel centre or it does not, so a
    // field of them flickers as they move. Widen anything under
    // FOOTPRINT_MIN_PX to that size and dim it by the area it gained, so
    // it is low-passed rather than dropped and carries the same light.
    // This is the screen-space filter of Mip-Splatting (Yu et al., CVPR
    // 2024), applied to a disc instead of a Gaussian. On the Confetti look
    // it took frame-to-frame shimmer from 37% to 23% in the 2026-09-23
    // previz review.
    var energy = 1.0;
    if (u.viewport_h > 0.0) {
        let grow = footprint_grow(p, half, centre, FOOTPRINT_MIN_PX);
        // The light is the area, and a stroke's area is its run plus its
        // caps: `(πh + 2L)h` for half-width `h` and length `L`. Widening
        // `h` grows the caps by the square and the run only linearly, so
        // a long stroke dims by about `1/grow` and a stroke of no length
        // by `1/grow²`, which is the dot's rule — a still streak is a dot
        // and must carry a dot's light.
        let run_len = 2.0 * distance(p, tail);
        let h0 = half;
        let h1 = half * grow;
        energy = ((3.14159265 * h0 + run_len) * h0) / ((3.14159265 * h1 + run_len) * h1);
        half = h1;
    }

    var corner_pos: vec3<f32>;
    var uv = off;
    var run = 0.0;
    if (stroked) {
        // A ribbon from head to tail, turned to face the eye: its width
        // runs across the segment and across the view at once. Only the
        // outer ends get round caps; an interior joint is covered by its
        // neighbour, and capping it as well would double the light there.
        let axis = tail - p;
        let len = length(axis);
        let to_eye = normalize(u.cam_position - p);
        var along = u.cam_right;
        if (len > 1e-6) {
            along = axis / len;
        }
        var across = cross(along, to_eye);
        if (dot(across, across) < 1e-8) {
            across = u.cam_up;
        }
        across = normalize(across);
        run = len / half;
        let head_cap = select(0.0, 1.0, seg == 0u);
        let tail_cap = select(0.0, 1.0, seg + 1u == segs);
        // off.x = -1 is the head, +1 the tail.
        let at_tail = off.x > 0.0;
        let x = select(-head_cap, run + tail_cap, at_tail);
        corner_pos = p + along * (x * half) + across * (off.y * half);
        uv = vec2<f32>(x, off.y);
    } else {
        // Billboard in world space against the camera basis, so sprites
        // face the camera from any angle instead of only from straight on.
        corner_pos = p + (u.cam_right * off.x + u.cam_up * off.y) * half;
    }
    var clip4 = u.view_proj * vec4<f32>(corner_pos, 1.0);

    // A stroke carries its particle's light spread along it, as an
    // exposure does: the dot's area over the whole stroke's. Without
    // this, light grows with length, and long lines on a dense cloud
    // burn the frame out instead of drawing it.
    if (stroked) {
        let whole = 2.0 * distance(p, tail) * f32(segs);
        energy *= (3.14159265 * half) / (3.14159265 * half + whole);
    }

    // Spreading the same energy over a wider disc dims it; without this,
    // defocusing brightens the frame instead of softening it.
    let bokeh = energy / (coc * coc);
    // Distance fade so depth still reads without a depth buffer.
    var fade = clamp(1.7 - centre.w * 0.28, 0.15, 1.0) * bokeh;
    // A streak fades towards where the particle was, so it reads as
    // motion with a direction rather than as a dash.
    // Only as far as it has moved: a streak that has not gone anywhere
    // is a dot, and a dot does not fade along a length it does not have.
    if (u32(u.stroke.x + 0.5) == 2u) {
        let taper = 0.8 * (f32(seg) + 0.5) / f32(segs);
        fade *= 1.0 - taper * smoothstep(0.0, 1.0, run);
    }
    // `w` after the view-projection is the view-space depth, which is what
    // the depth-driven palette wants.
    var normal = body_normal(b);
    // Two-sided. A plane fit cannot tell a normal from its opposite, and
    // resolving that across a whole cloud is a global problem that still
    // comes out backwards for a scan of a room, where the surfaces you
    // want lit face inwards. Flipping towards the eye makes every surface
    // face the viewer, which with no shadows in the picture is not
    // inconsistent with anything — and the alternative is half of every
    // scan rendering black for a reason nobody could diagnose from the
    // front of a stage.
    let to_eye = u.cam_position - p;
    normal = normal * select(-1.0, 1.0, dot(normal, to_eye) >= 0.0);
    let col = body_albedo(b, centre.w) * fade * light_at(p, normal);

    var out: VsOut;
    out.pos = clip4;
    out.uv = uv;
    out.color = col;
    out.run = run;
    return out;
}

/// How much a sprite of half-size `half` at `p` must grow to be at least
/// `min_px` target pixels across its half-width. 1 when it already is.
fn footprint_grow(p: vec3<f32>, half: f32, centre: vec4<f32>, min_px: f32) -> f32 {
    let probe = u.view_proj * vec4<f32>(p + u.cam_up * half, 1.0);
    let r_px = abs(probe.y / probe.w - centre.y / centre.w) * (u.viewport_h * 0.5);
    return max(min_px / max(r_px, 1e-4), 1.0);
}

// Attractors and deflectors, as a displacement of the finished shape.
//
// A displacement rather than a simulation, deliberately. Every particle
// here is derived from its index with no state carried between frames —
// that is what makes the count free to change and the whole field
// scrubbable — and integrating velocities would throw all of that away
// for the sake of physics nobody is checking. What a VJ wants from a
// gravity well is that the cloud bends around it, and bending is a
// function of position.
//
// The falloff is `r^2 / (d^2 + r^2)`: one at the centre, a half at the
// radius, and asymptotically nothing beyond. Smooth everywhere, no
// singularity to divide by, and no discontinuity at the edge of the
// well's reach — a hard cutoff shows up as a visible shell in the cloud.
fn apply_gravity(p: vec3<f32>) -> vec3<f32> {
    let amount = u.gravity_amount.x;
    if (amount <= 0.001) {
        return p;
    }
    var out = p;
    for (var i = 0u; i < 4u; i = i + 1u) {
        let well = u.gravity[i];
        let strength = well.w;
        if (abs(strength) <= 0.001) {
            continue;
        }
        let r = max(u.gravity_radius[i], 0.01);
        let d = out - well.xyz;
        let d2 = dot(d, d);
        let falloff = (r * r) / (d2 + r * r);
        // Normalising by the distance rather than with `normalize` keeps
        // a particle sitting exactly on the centre from producing a NaN
        // and taking the whole draw with it.
        let dir = d / sqrt(max(d2, 1e-6));
        // Positive strength pulls in, so the sign reads the way the word
        // "attractor" does. Clamped to the distance so a strong well
        // gathers particles at its centre instead of flinging them out
        // the far side, which reads as an explosion rather than gravity.
        let travel = min(strength * falloff * amount, sqrt(d2));
        out = out - dir * travel;
    }
    return out;
}

/// The master fader, 1 open and 0 black. Almost everything arrives already
/// dimmed; this is for what lights itself, such as an ink drawing's paper.
fn master() -> f32 {
    return 1.0 - u.sun_tint.w;
}

/// How much light reaches a point, as a multiplier on its own colour.
///
/// A multiplier rather than a replacement: everything upstream — the
/// palette, the scan's own RGB, the depth fade — is still what the point
/// *is*, and light is what happens to it. Replacing would throw the
/// palette away the moment a lamp came up, which is the one thing this
/// must not do to an existing look.
///
/// With ambient at 1 and every level at 0 this returns exactly
/// `vec3(1.0)`, so an unlit scene is bit-for-bit the picture this shader
/// drew before lighting existed. That is the property the defaults are
/// chosen for and the one the tests pin.
///
/// `n` is the surface normal, or the zero vector where the cloud has
/// none — procedural shapes, live video, and any scan whose file carried
/// none and whose estimate has not finished. Zero means "no orientation
/// to speak of", and every directional term stands down rather than
/// guessing: a made-up normal lights a wall the wrong way round, which is
/// worse than not lighting it.
fn light_at(p: vec3<f32>, n: vec3<f32>) -> vec3<f32> {
    var acc = vec3<f32>(u.light.x);
    let oriented = dot(n, n) > 0.25;
    // How much orientation counts, and only where there is any.
    let shape = select(0.0, u.light.y, oriented);
    for (var i = 0u; i < 2u; i = i + 1u) {
        let level = u.lamp[i].w;
        if (level <= 0.001) {
            continue;
        }
        let d = p - u.lamp[i].xyz;
        let r = max(u.lamp_tint[i].w, 0.01);
        let d2 = dot(d, d);
        // The same `r^2 / (d^2 + r^2)` the gravity wells use: one at the
        // centre, a half at the radius, asymptotically nothing beyond,
        // and no singularity to divide by. A lamp and a well reaching
        // the same distance should reach the same distance.
        let falloff = (r * r) / (d2 + r * r);
        // Facing the lamp, where the cloud knows which way it faces.
        // Normalised by the distance rather than with `normalize` so a
        // point sitting exactly on the lamp cannot produce a NaN and take
        // the whole draw with it.
        let toward = -d / sqrt(max(d2, 1e-6));
        let ndotl = max(dot(n, toward), 0.0);
        acc += u.lamp_tint[i].rgb * (level * falloff * mix(1.0, ndotl, shape));
    }
    let sun = u.sun_dir.w;
    if (sun > 0.001 && oriented) {
        acc += u.sun_tint.rgb * (sun * max(dot(n, u.sun_dir.xyz), 0.0));
    }
    return acc;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    // Soft round sprite. Alpha carries the same falloff as the colour,
    // which makes it coverage: it accumulates where the field is dense and
    // stays at the background's own alpha where nothing was drawn.
    //
    // This used to write 1.0, on the reasoning that additive blending made
    // alpha irrelevant. It was irrelevant only while the output was always
    // opaque — and it was actively wrong, because the blend adds alpha too,
    // so every sprite contributed a full 1.0 across its whole quad
    // including the parts that had faded to nothing. Anything downstream
    // reading alpha as coverage saw a solid rectangle per particle.
    // A stroke is the same profile pulled out along x: flat across its
    // run, round at its caps. For a dot `run` is zero and this is
    // `length(uv)` exactly, so a dot is the sprite it always was.
    let x = select(max(in.uv.x - in.run, 0.0), -in.uv.x, in.uv.x < 0.0);
    let d = length(vec2<f32>(x, in.uv.y));
    let a = smoothstep(1.0, 0.1, d);
    let cover = a * a;
    return vec4<f32>(in.color * cover, cover);
}
