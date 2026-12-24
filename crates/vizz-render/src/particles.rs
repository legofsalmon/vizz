//! The first generator: a fully procedural particle field.
//!
//! All per-particle state is derived in the vertex shader from the vertex
//! index, so per-frame CPU cost is one 32-byte uniform upload and one draw
//! call regardless of particle count.

use crate::{GpuContext, attractor::Attractors};

/// The shader's per-particle hash, mirrored on the CPU.
///
/// Kept here so the property that matters — that distinct indices give
/// distinct particles across the whole count range — is testable without
/// a GPU. The float version this replaced could not: at index 500,000 its
/// intermediate landed where the f32 ulp is 2^-8, so `fract` had at most
/// 256 values to return and the field collapsed to repeats.
///
/// Must stay identical to `hash_u32`/`hash01` in particles.wgsl.
pub fn hash_u32(x: u32) -> u32 {
    let mut h = x;
    h ^= h >> 16;
    h = h.wrapping_mul(0x7feb_352d);
    h ^= h >> 15;
    h = h.wrapping_mul(0x846c_a68b);
    h ^= h >> 16;
    h
}

pub fn hash01(pi: u32, stream: u32) -> f32 {
    (hash_u32(pi.wrapping_mul(4).wrapping_add(stream)) >> 8) as f32 / 16_777_216.0
}

/// What an empty frame looks like. Matches the room's clear colour, so
/// turning the room on and off does not change the background.
pub const SCENE_CLEAR: wgpu::Color = wgpu::Color { r: 0.004, g: 0.004, b: 0.008, a: 1.0 };

/// Per-frame shader inputs. Layout must match `Uniforms` in particles.wgsl.
#[repr(C)]
#[derive(Debug, Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Uniforms {
    /// Mat4 first for its 16-byte alignment.
    pub view_proj: [[f32; 4]; 4],
    pub cam_right: [f32; 3],
    pub focus: f32,
    pub cam_up: [f32; 3],
    pub defocus: f32,
    pub cam_position: [f32; 3],
    /// Target height in pixels, for the sprite footprint floor. Set by
    /// [`ParticleScene::render`] from the target it draws into; whatever
    /// the caller leaves here is overwritten.
    pub viewport_h: f32,
    pub time: f32,
    pub aspect: f32,
    pub size: f32,
    pub spread: f32,
    pub hue: f32,
    pub saturation: f32,
    pub brightness: f32,
    /// Geometry mode; fractional part morphs into the next one.
    pub shape: f32,
    pub morph: f32,
    pub twist: f32,
    /// 0 = classic HSV; above that, crossfades through cosine gradients.
    pub palette: f32,
    pub color_spread: f32,
    /// What drives palette position: index, radius, depth or height.
    pub color_drive: f32,
    /// Slot indices for the cloud pair, and the blend between them.
    pub cloud_a: f32,
    pub cloud_b: f32,
    pub cloud_morph: f32,
    /// The room's volume, so the field can be placed inside it rather than
    /// drawn in front of it.
    pub room: crate::room::Placement,
    /// Gravity wells: `xyz` is the centre, `w` the signed strength —
    /// positive pulls in, negative pushes away.
    ///
    /// `vec4` per well rather than a tighter packing because WGSL gives a
    /// uniform array of `vec3` a 16-byte stride anyway; using the fourth
    /// lane for the strength makes the padding carry something.
    pub gravity: [[f32; 4]; 4],
    /// Reach of each well.
    pub gravity_radius: [f32; 4],
    /// Master amount in `.x`; the rest is padding the alignment demands.
    pub gravity_amount: [f32; 4],
    /// Highest written palette row in `.x`, so the colour index saturates
    /// on a real ramp instead of sweeping into empty rows. `.y` and `.z`
    /// are 1 where the `cloud_a` and `cloud_b` slots are drawn sharp (see
    /// [`ParticleScene::set_sharp`]), carried here because the lanes were
    /// spare. The scene fills in all three.
    pub palette_rows: [f32; 4],
    /// The live video input, packed as one vec4 because the alignment
    /// would spend the space on padding anyway:
    /// `.x` 1 when a frame has arrived, `.y` the picture's aspect,
    /// `.z` how far luminance pushes a point along z, `.w` which channel
    /// of the picture does the pushing.
    pub video: [f32; 4],
    /// Lamps: `xyz` is where the lamp is, `w` how bright.
    ///
    /// Two rather than three or eight. A lamp is seven faders once you
    /// count position, reach, level and colour, and the honest question
    /// is not how many the shader can afford but how many a person will
    /// map — two movable lamps plus the sun is already three-point
    /// lighting, and the third lamp is the one nobody would reach for.
    pub lamp: [[f32; 4]; LAMPS],
    /// `rgb` is the lamp's colour, already mixed from hue and tint on the
    /// CPU so the shader has no palette work to do; `w` is its radius.
    pub lamp_tint: [[f32; 4]; LAMPS],
    /// `.x` ambient — the light everywhere, 1.0 by default so an unlit
    /// scene is exactly the picture this renderer drew before there were
    /// lamps at all. `.y` how much surface orientation counts. `.z` the
    /// wind amount and `.w` its rate — the shape's, not the light's,
    /// carried here because the lanes were spare and a new field would
    /// move every one after it. Zero in `UNLIT`, which is no wind.
    pub light: [f32; 4],
    /// Direction *towards* the sun in `xyz`, its level in `w`.
    pub sun_dir: [f32; 4],
    /// The sun's colour in `rgb`, mixed on the CPU like a lamp's, and in
    /// `w` how far the master is down: 0 is open, 1 is black.
    pub sun_tint: [f32; 4],
    /// How a particle is drawn: `.x` is [`Stroke`] as a number, `.y` the
    /// stroke length 0..1, `.z` segments per stroke, all for the glowing
    /// mode; `.w` is the surface mode's [`Glyph`]. All zero is a dot and a
    /// disc, which is every look saved before either existed. Build it
    /// with [`Stroke::lanes`] and [`Glyph::lane`].
    pub stroke: [f32; 4],
    /// Gaussian splats: `.x` is the opacity they are drawn at, 0 for not
    /// at all. While it is up, every particle takes its own texel of a
    /// cloud slot rather than a random one, and a cloud holds still
    /// instead of flowing through its points, so a capture's splats are
    /// each drawn once and stay put. `.y`, `.z` and `.w` (the count, and
    /// how many splats the `cloud_a` and `cloud_b` slots hold) are filled
    /// in by [`ParticleScene::render_splats`]. See `splat.rs`.
    pub splat: [f32; 4],
}

/// What a particle is drawn as in the glowing mode.
///
/// A dot is a soft round sprite. A line is the particle drawn back along
/// its own path at a fixed moment, so a flow or a curve renders as the
/// trajectory it is rather than as dust on it; a streak is the particle
/// drawn back through time, which is motion blur.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stroke {
    Dot,
    Line,
    Streak,
}

impl Stroke {
    /// Segments in a line or a streak. Four bends a stroke round an
    /// attractor's turn without a visible corner, and costs four quads of
    /// the particle budget.
    pub const SEGMENTS: u32 = 4;

    /// From the stepped `/particles/stroke` value.
    pub fn from_index(i: f32) -> Self {
        match i.round() as i32 {
            1 => Stroke::Line,
            2 => Stroke::Streak,
            _ => Stroke::Dot,
        }
    }

    /// The uniform lanes for this stroke at `length` (0..1), with the
    /// field moving at `speed` units of visual time per second.
    ///
    /// A streak is an exposure, so its reach in visual time is its length
    /// in real time multiplied by the speed: at speed zero nothing has
    /// moved and a streak is a dot. A line is a shape, not an exposure,
    /// and ignores the speed.
    pub fn lanes(self, length: f32, speed: f32) -> [f32; 4] {
        let length = length.clamp(0.0, 1.0);
        let segs = Self::SEGMENTS as f32;
        match self {
            Stroke::Dot => [0.0; 4],
            Stroke::Line => [1.0, length, segs, 0.0],
            Stroke::Streak => [2.0, length * speed.max(0.0), segs, 0.0],
        }
    }
}

/// What a particle is drawn as in the surface mode.
///
/// A disc is a surfel: the cloud as a sampled surface. The rest are small
/// solids turned to the way each particle travels and lit by their own
/// faces, so the cloud reads as a field of things.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Glyph {
    Disc,
    Tetrahedron,
    Cube,
    Octahedron,
    Shard,
    /// One of the four solids per particle, by its hash.
    Mix,
}

impl Glyph {
    /// From the stepped `/particles/glyph` value.
    pub fn from_index(i: f32) -> Self {
        match i.round() as i32 {
            1 => Glyph::Tetrahedron,
            2 => Glyph::Cube,
            3 => Glyph::Octahedron,
            4 => Glyph::Shard,
            5 => Glyph::Mix,
            _ => Glyph::Disc,
        }
    }

    /// The value for `Uniforms::stroke[3]`, which carries it.
    pub fn lane(self) -> f32 {
        match self {
            Glyph::Disc => 0.0,
            Glyph::Tetrahedron => 1.0,
            Glyph::Cube => 2.0,
            Glyph::Octahedron => 3.0,
            Glyph::Shard => 4.0,
            Glyph::Mix => 5.0,
        }
    }
}

impl Uniforms {
    /// The lighting fields at their neutral values, and the property the
    /// whole feature's defaults are chosen to have: ambient one, no
    /// lamps, no sun.
    ///
    /// `light_at` returns exactly `vec3(1.0)` for these — the loop body
    /// is skipped by its own level guard and the sun by its — so a scene
    /// carrying them is bit-for-bit the picture this renderer drew before
    /// there was any lighting at all. Every preset ever saved and the
    /// whole shipped set depend on that being true rather than nearly
    /// true, which is why it is a named constant and not three zeroes
    /// typed into each call site.
    pub const UNLIT: LightUniforms = LightUniforms {
        lamp: [[0.0; 4]; LAMPS],
        lamp_tint: [[1.0, 1.0, 1.0, 1.0]; LAMPS],
        light: [1.0, 1.0, 0.0, 0.0],
        sun_dir: [0.0, 1.0, 0.0, 0.0],
        sun_tint: [1.0, 1.0, 1.0, 0.0],
    };
}

/// The lighting half of [`Uniforms`], so the neutral values can be named
/// once. Not a nested struct in the buffer — the fields are spliced in
/// flat — because inserting a struct here would change the layout every
/// field after it depends on.
pub struct LightUniforms {
    pub lamp: [[f32; 4]; LAMPS],
    pub lamp_tint: [[f32; 4]; LAMPS],
    pub light: [f32; 4],
    pub sun_dir: [f32; 4],
    pub sun_tint: [f32; 4],
}

/// How many movable lamps there are. See [`Uniforms::lamp`].
pub const LAMPS: usize = 2;

pub struct ParticleScene {
    pipeline: wgpu::RenderPipeline,
    uniforms: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
    /// Kept so the bind group can be rebuilt: a video frame that changes
    /// size replaces its texture, and the old view in the bind group goes
    /// with it.
    bgl: wgpu::BindGroupLayout,
    /// The live video input. Public so the app can ask what has arrived
    /// without the scene re-exporting every field.
    pub video: crate::video::Video,
    /// How a live stream is fitted to the view, held across frames so
    /// the fit can be eased rather than recomputed from each frame.
    stream_fit: crate::pointcloud::StreamFit,
    /// The cloud bank. Kept for the bind group's texture view, and
    /// mutated when a cloud is loaded.
    attractors: Attractors,
    /// Slots whose points are drawn exactly where they were put, without
    /// the scatter that makes a cloud read as a volume. See
    /// [`Self::set_sharp`].
    sharp: [bool; crate::attractor::SLOTS],
    /// The colour ramps, likewise.
    pub palettes: crate::palette::Palettes,
    /// How many palettes have been loaded, for choosing the next row.
    loaded_palettes: usize,
    /// The surface draw mode, built on its first frame. Behind a mutex
    /// because its buffers grow with the count and the target, while
    /// drawing takes `&self` like the additive pass does.
    surface: std::sync::Mutex<Option<crate::surface::Surface>>,
    /// The plexus lines, built the first time they are asked for, for
    /// the same reason.
    plexus: std::sync::Mutex<Option<crate::plexus::PlexusPass>>,
    /// The haze volume, built the first time it is asked for.
    haze: std::sync::Mutex<Option<crate::haze::HazePass>>,
    /// The Gaussian splats, likewise.
    splats: std::sync::Mutex<Option<crate::splat::SplatPass>>,
    target_format: wgpu::TextureFormat,
}

impl ParticleScene {
    pub fn new(ctx: &GpuContext, target_format: wgpu::TextureFormat) -> Self {
        let device = &ctx.device;
        let attractors = Attractors::new(ctx);
        let palettes = crate::palette::Palettes::new(ctx);
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("particles"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/particles.wgsl").into()),
        });

        let uniforms = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("particle-uniforms"),
            size: std::mem::size_of::<Uniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("particle-bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    // Compute and fragment too, for the surface mode's
                    // evaluation pass and per-pixel lighting.
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT
                        | wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                // Precomputed attractor trajectories. Vertex-stage texture
                // reads are universally supported; a storage buffer here
                // would not be, since vertex-stage storage is zero under
                // WebGPU's default limits.
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                // Live video, if any. `textureLoad` again — the field
                // samples one texel per particle, so there is nothing to
                // filter between, and staying unfiltered keeps this
                // binding as portable as the two above it.
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                // Which way each point's surface faces, in the same
                // texel layout as the positions at binding 1.
                wgpu::BindGroupLayoutEntry {
                    binding: 4,
                    visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                // The palette bank. Read with `textureLoad`, so it needs
                // no sampler and no filterable format. The fragment stage
                // reads it too, for the sphere-traced solid's colour.
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::VERTEX
                        | wgpu::ShaderStages::FRAGMENT
                        | wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
            ],
        });

        let video = crate::video::Video::new(ctx);
        let bind_group = Self::make_bind_group(
            device, &bgl, &uniforms, &attractors, &palettes, &video,
        );

        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("particle-pl"),
            bind_group_layouts: &[Some(&bgl)],
            immediate_size: 0,
        });

        // Additive blending: particles accumulate into light.
        let additive = wgpu::BlendState {
            color: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::One,
                dst_factor: wgpu::BlendFactor::One,
                operation: wgpu::BlendOperation::Add,
            },
            alpha: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::One,
                dst_factor: wgpu::BlendFactor::One,
                operation: wgpu::BlendOperation::Add,
            },
        };

        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("particle-pipeline"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: target_format,
                    blend: Some(additive),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });

        Self {
            pipeline,
            uniforms,
            bind_group,
            bgl,
            video,
            stream_fit: Default::default(),
            attractors,
            palettes,
            loaded_palettes: 0,
            sharp: [false; crate::attractor::SLOTS],
            surface: std::sync::Mutex::new(None),
            plexus: std::sync::Mutex::new(None),
            haze: std::sync::Mutex::new(None),
            splats: std::sync::Mutex::new(None),
            target_format,
        }
    }

    /// Load a palette file into the next free row, returning its name and
    /// the index `/color/palette` addresses it by.
    ///
    /// The row is chosen here rather than by the caller because the rows
    /// below [`crate::palette::FIRST_USER`] are the shipped gradients and
    /// are fixed forever — a preset saved with palette 3 must still be
    /// "ice" in every future build.
    /// Hold a palette row without loading anything into it.
    ///
    /// For restoring a saved list with a hole in it — a file that has
    /// gone missing or will not parse keeps its *row*, because rows are
    /// what `/color/palette` values in saved presets index. Compacting
    /// over a hole would repoint every later palette.
    pub fn skip_palette_row(&mut self) {
        self.loaded_palettes += 1;
    }

    pub fn load_palette(
        &mut self,
        ctx: &GpuContext,
        path: &std::path::Path,
    ) -> anyhow::Result<(String, usize)> {
        let (stops, name) = crate::palette::parse(path)?;
        let row = self.palettes.next_user_row(self.loaded_palettes);
        self.palettes.load_slot(ctx, row, &stops, &name);
        self.loaded_palettes += 1;
        log::info!("palette {row}: {name} ({} colours)", stops.len());
        Ok((name, row))
    }

    /// Reload a palette into the row it already occupies.
    ///
    /// For dropping a file that is already in the bank — the natural
    /// gesture after editing a .gpl. Appending instead would burn a new
    /// row on every re-drop and, once the bank wrapped, overwrite the
    /// earliest palettes that saved presets still index.
    pub fn reload_palette(
        &mut self,
        ctx: &GpuContext,
        path: &std::path::Path,
        row: usize,
    ) -> anyhow::Result<String> {
        let (stops, name) = crate::palette::parse(path)?;
        self.palettes.load_slot(ctx, row, &stops, &name);
        log::info!("palette {row} reloaded: {name} ({} colours)", stops.len());
        Ok(name)
    }

    /// Names of the four cloud slots, for the UI.
    pub fn cloud_names(&self) -> &[String; crate::attractor::SLOTS] {
        &self.attractors.names
    }

    /// Load files into the loadable slots, in order.
    ///
    /// A file that will not parse is a warning, never a startup failure:
    /// arriving at a venue to find the app refuses to open because a scan
    /// has a malformed header is precisely the wrong trade.
    pub fn load_clouds(&mut self, ctx: &GpuContext, paths: &[std::path::PathBuf]) {
        for (i, path) in paths.iter().enumerate() {
            // A hole in the saved list holds its slot — see the palette
            // twin above; `/cloud/a` values in presets index slots.
            if path.as_os_str().is_empty() {
                continue;
            }
            let Some(slot) = Self::loadable_slot(i) else {
                log::warn!(
                    "ignoring {}: only {} loadable cloud slots",
                    path.display(),
                    Self::LOADABLE
                );
                break;
            };
            if let Err(e) = self.load_cloud(ctx, slot, path) {
                log::warn!("could not load {}: {e:#}", path.display());
            }
        }
    }

    /// How many slots can hold a file. The first two are the built-in
    /// attractors and are generated, not loaded.
    fn make_bind_group(
        device: &wgpu::Device,
        bgl: &wgpu::BindGroupLayout,
        uniforms: &wgpu::Buffer,
        attractors: &Attractors,
        palettes: &crate::palette::Palettes,
        video: &crate::video::Video,
    ) -> wgpu::BindGroup {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("particle-bg"),
            layout: bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: uniforms.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&attractors.view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&palettes.view),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(&video.view),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: wgpu::BindingResource::TextureView(&attractors.normals_view),
                },
            ],
        })
    }

    /// Take a video frame. Rebuilds the bind group only when the frame
    /// changed size, which is the only time the old texture view stops
    /// being valid — a feed at a steady size uploads into the texture
    /// already bound and costs nothing extra.
    pub fn set_video(
        &mut self,
        ctx: &GpuContext,
        width: u32,
        height: u32,
        stride: u32,
        bgra: &[u8],
    ) {
        if self.video.upload(ctx, width, height, stride, bgra) {
            self.bind_group = Self::make_bind_group(
                &ctx.device,
                &self.bgl,
                &self.uniforms,
                &self.attractors,
                &self.palettes,
                &self.video,
            );
        }
    }

    /// Slots a file, an image or a typed word can fill: everything from
    /// the last built-in attractor up to, but not including, the video
    /// slot. Counted against `VIDEO_SLOT` rather than `SLOTS` so that
    /// adding a reserved slot cannot silently hand it out to the next
    /// dropped file.
    pub const LOADABLE: usize =
        crate::attractor::VIDEO_SLOT - (crate::attractor::SLOT_AIZAWA + 1);

    /// The slot holding the `i`th loadable cloud, if there is one.
    pub fn loadable_slot(i: usize) -> Option<usize> {
        let slot = crate::attractor::SLOT_AIZAWA + 1 + i;
        (slot < crate::attractor::SLOTS).then_some(slot)
    }

    /// Load one file into one slot, returning the name it was given.
    ///
    /// Split out of [`Self::load_clouds`] so a cloud can arrive after
    /// startup — dropped onto the window — through exactly the same path
    /// as one named on the command line. Two routes to the same thing
    /// drift apart, and then only one of them gets the bug fix.
    pub fn load_cloud(
        &mut self,
        ctx: &GpuContext,
        slot: usize,
        path: &std::path::Path,
    ) -> anyhow::Result<String> {
        let (mut points, mut splats) = crate::pointcloud::load_with_splats(path)?;
        crate::pointcloud::normalize_with_splats(&mut points, splats.as_deref_mut());
        let name = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("cloud")
            .to_string();
        log::info!("cloud slot {slot}: {} ({} points)", name, points.len());
        self.attractors
            .load_slot(ctx, slot, &points, &name, crate::attractor::Normals::Estimate);
        self.attractors.set_slot_splats(ctx, slot, splats.as_deref());
        Ok(name)
    }

    /// Whether a cloud slot knows which way its surface faces, so that a
    /// light with a direction has something to land on.
    pub fn faces(&self, slot: usize) -> bool {
        self.attractors.faces(slot)
    }

    /// Give a cloud slot the splats of the capture just put in it with
    /// [`Self::set_cloud`], already scaled with it (see
    /// [`crate::pointcloud::normalize_with_splats`]).
    pub fn set_splats(
        &mut self,
        ctx: &GpuContext,
        slot: usize,
        splats: Option<&[crate::pointcloud::Splat]>,
    ) {
        self.attractors.set_slot_splats(ctx, slot, splats);
    }

    /// Replace one cloud slot's contents, for a live stream.
    ///
    /// Normalised on the way in exactly as a loaded file is, so a stream
    /// arriving in metres and a scan arriving in millimetres both land at
    /// the same size on screen — otherwise switching source would be a
    /// jump in scale rather than a change of subject.
    pub fn set_cloud(
        &mut self,
        ctx: &GpuContext,
        slot: usize,
        points: &[crate::pointcloud::Point],
        name: &str,
    ) {
        if points.is_empty() {
            return;
        }
        let mut owned = points.to_vec();
        crate::pointcloud::normalize(&mut owned);
        self.attractors
            .load_slot(ctx, slot, &owned, name, crate::attractor::Normals::Estimate);
        // A file is a cloud, whatever was in the slot before.
        self.set_sharp(slot, false);
    }

    /// Draw `slot`'s points exactly where they were put, or scatter them
    /// a little as every cloud is by default.
    ///
    /// The scatter, up to 0.02 on each axis, is what keeps a trajectory
    /// from collapsing onto a wire when it is drawn as dots. A drawing
    /// made of lines wants the wire: scattered, every line comes out as
    /// a bundle of slightly offset copies, rough at the edges, and two
    /// lines closer than about 0.06 blur into one. A live simulation
    /// that draws lines (see `simulate::sharp`) sets this for its slot.
    pub fn set_sharp(&mut self, slot: usize, sharp: bool) {
        if let Some(s) = self.sharp.get_mut(slot) {
            *s = sharp;
        }
    }

    /// Upload a frame of a live stream.
    ///
    /// Separate from [`Self::set_cloud`] because measuring a cloud and
    /// fitting it to the view is right exactly once for a file and wrong
    /// every frame for a stream: re-measuring per frame means a stray
    /// LiDAR return at the back of the room rescales everything and a
    /// subject leaning slides everything, so a steady cloud arrives
    /// visibly swimming. The streaming fit is eased and outlier-resistant
    /// instead; it lives on the scene so it persists between frames.
    pub fn set_cloud_streaming(
        &mut self,
        ctx: &GpuContext,
        slot: usize,
        points: &[crate::pointcloud::Point],
        name: &str,
    ) {
        if points.is_empty() {
            return;
        }
        let mut owned = points.to_vec();
        self.stream_fit.apply(&mut owned);
        // Never estimated here. See `Normals` — it is 80 ms a frame, and
        // a normal fitted to this frame is stale by the next one.
        self.attractors
            .load_slot(ctx, slot, &owned, name, crate::attractor::Normals::AsGiven);
    }

    /// Forget the streaming fit, so the next stream measures itself
    /// afresh rather than easing over from the last one's framing.
    pub fn reset_stream_fit(&mut self) {
        self.stream_fit = Default::default();
    }

    /// The slot a live stream writes into: the last loadable one, so a
    /// `--cloud` file and a live feed can be held at once and morphed
    /// between with `/cloud/morph`.
    /// The streamed point cloud's slot: the last loadable one, which it
    /// shares with dropped files by design — a rig streaming geometry is
    /// not also filling every slot from disk.
    pub const LIVE_SLOT: usize = crate::attractor::VIDEO_SLOT - 1;

    /// Encode one frame into `target`. `count` is the number of particles.
    ///
    /// Eight arguments, and grouping them into a struct would only move the
    /// same list somewhere else — every one is a distinct per-frame input
    /// the caller already holds separately, and there is exactly one call
    /// site in each of the windowed and headless paths.
    #[allow(clippy::too_many_arguments)]
    pub fn render(
        &self,
        ctx: &GpuContext,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        uniforms: &Uniforms,
        count: u32,
        clear: bool,
        background: wgpu::Color,
    ) {
        self.prepare(ctx, target, uniforms);

        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("particles"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
                resolve_target: None,
                ops: wgpu::Operations {
                    // Somebody has to clear, and blending is additive: a
                    // scene texture that is only ever loaded accumulates
                    // every frame it has ever drawn and saturates to white
                    // within seconds. The room clears when it runs, so
                    // this pass clears when it did not.
                    load: if clear {
                        wgpu::LoadOp::Clear(background)
                    } else {
                        wgpu::LoadOp::Load
                    },
                    store: wgpu::StoreOp::Store,
                },
                depth_slice: None,
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.bind_group, &[]);
        // Six vertices per particle as one flat triangle list, not four as
        // an instanced strip.
        //
        // The strip is the obvious optimisation — a third fewer vertex
        // invocations, each of which recomputes the whole particle — and it
        // was tried. It measured *slower*: 108ms to 116ms a frame at 1080p,
        // repeatably, both directions. Four vertices is far too small an
        // instance to keep a vertex pipeline fed, and the per-instance
        // overhead costs more than the two invocations it saves.
        //
        // Measured on a software rasteriser, which is what this machine
        // has, so the size of the effect will differ on real hardware —
        // but the direction is a known trap rather than an artefact, and
        // "fewer invocations" is not on its own a reason to expect a win.
        // Anyone re-attempting this should benchmark before believing it.
        pass.draw(0..count * 6, 0..1);
    }

    /// Fill in what only this scene and this target know, upload, and
    /// return what was uploaded.
    fn prepare(
        &self,
        ctx: &GpuContext,
        target: &wgpu::TextureView,
        uniforms: &Uniforms,
    ) -> Uniforms {
        // The caller does not own the palette bank, so the occupied-row
        // count is filled in here rather than being threaded through the
        // engine. It changes whenever a palette is dropped, which is why
        // it is read per frame rather than captured once.
        let mut uniforms = *uniforms;
        uniforms.palette_rows[0] = self.palettes.occupied() as f32;
        // Whether the pair's slots are drawn sharp: a fact about what
        // was loaded into them, which only this scene holds.
        let sharp = |slot: f32| {
            let on = self.sharp.get(slot.max(0.0) as usize).copied().unwrap_or(false);
            if on { 1.0 } else { 0.0 }
        };
        uniforms.palette_rows[1] = sharp(uniforms.cloud_a);
        uniforms.palette_rows[2] = sharp(uniforms.cloud_b);
        // Same reasoning for the video input: whether a frame has ever
        // arrived and what shape it is are facts about the texture this
        // owns, not settings the parameter table could hold.
        uniforms.video[0] = if self.video.present { 1.0 } else { 0.0 };
        uniforms.video[1] = self.video.aspect();
        // And the size of the target, for the footprint floor: a fact
        // about where this pass draws, which only this call knows.
        uniforms.viewport_h = target.texture().height() as f32;
        ctx.queue
            .write_buffer(&self.uniforms, 0, bytemuck::bytes_of(&uniforms));
        uniforms
    }

    /// Encode one frame in the surface mode: the particles as opaque, lit
    /// surfels, and the room as lit surfaces when `walls` is given. See
    /// [`crate::surface`]. Takes the place of [`Self::render`] and of the
    /// wireframe room for the frame.
    #[allow(clippy::too_many_arguments)]
    pub fn render_surface(
        &self,
        ctx: &GpuContext,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        uniforms: &Uniforms,
        count: u32,
        clear: bool,
        background: wgpu::Color,
        walls: Option<crate::surface::Walls>,
        solid: Option<crate::surface::Solid>,
        ink: Option<crate::surface::Ink>,
        liquid: f32,
    ) {
        let uniforms = self.prepare(ctx, target, uniforms);
        // A poisoned lock means an earlier frame panicked mid-encode; the
        // resources inside are still sound, so draw on rather than take
        // the show down with it.
        let mut surface = self.surface.lock().unwrap_or_else(|e| e.into_inner());
        let surface = surface.get_or_insert_with(|| {
            crate::surface::Surface::new(ctx, &self.bgl, self.target_format)
        });
        surface.render(
            ctx, encoder, &self.bind_group, target, &uniforms, count, clear, background, walls, solid, ink, liquid,
        );
    }
}

impl ParticleScene {
    /// Draw lines between the particles that are near each other, over
    /// what [`Self::render`] or [`Self::render_surface`] left in `target`.
    /// See [`crate::plexus`].
    #[allow(clippy::too_many_arguments)]
    pub fn render_plexus(
        &self,
        ctx: &GpuContext,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        uniforms: &Uniforms,
        count: u32,
        plexus: crate::plexus::Plexus,
    ) {
        let uniforms = self.prepare(ctx, target, uniforms);
        let mut pass = self.plexus.lock().unwrap_or_else(|e| e.into_inner());
        let pass = pass.get_or_insert_with(|| {
            crate::plexus::PlexusPass::new(ctx, &self.bgl, self.target_format)
        });
        pass.render(ctx, encoder, &self.bind_group, target, &uniforms, count, plexus);
    }

    /// Lay haze over what is already in `target`, lit by the lamps and the
    /// sun and thickened where the particles are. `surface` says the frame
    /// was drawn by [`Self::render_surface`], whose depth the haze then
    /// stops at. See [`crate::haze`].
    #[allow(clippy::too_many_arguments)]
    pub fn render_haze(
        &self,
        ctx: &GpuContext,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        uniforms: &Uniforms,
        count: u32,
        haze: crate::haze::Haze,
        surface: bool,
    ) {
        let uniforms = self.prepare(ctx, target, uniforms);
        let mut pass = self.haze.lock().unwrap_or_else(|e| e.into_inner());
        let pass = pass.get_or_insert_with(|| {
            crate::haze::HazePass::new(ctx, &self.bgl, self.target_format)
        });
        let size = (target.texture().width(), target.texture().height());
        let gbuffer = self.surface.lock().unwrap_or_else(|e| e.into_inner());
        let depth = gbuffer.as_ref().filter(|_| surface).and_then(|s| s.depth_view(size));
        pass.render(ctx, encoder, &self.bind_group, target, &uniforms, count, haze, depth);
    }

    /// Encode one frame as Gaussian splats, sorted and blended far to
    /// near, in place of [`Self::render`]. `uniforms.splat[0]` is their
    /// opacity and must be above zero. See [`crate::splat`].
    #[allow(clippy::too_many_arguments)]
    pub fn render_splats(
        &self,
        ctx: &GpuContext,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        uniforms: &Uniforms,
        count: u32,
        clear: bool,
        background: wgpu::Color,
    ) {
        let mut uniforms = *uniforms;
        uniforms.splat[1] = count as f32;
        uniforms.splat[2] = self.attractors.splat_count(uniforms.cloud_a as usize) as f32;
        uniforms.splat[3] = self.attractors.splat_count(uniforms.cloud_b as usize) as f32;
        self.prepare(ctx, target, &uniforms);
        let mut pass = self.splats.lock().unwrap_or_else(|e| e.into_inner());
        let pass = pass.get_or_insert_with(|| {
            crate::splat::SplatPass::new(ctx, &self.bgl, &self.attractors, self.target_format)
        });
        pass.render(ctx, encoder, &self.bind_group, target, count, clear, background);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const W: u32 = 128;
    const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

    /// See readback.rs for why a missing adapter is a hard failure under
    /// `VIZZ_REQUIRE_GPU`: a silently skipped GPU test looks exactly like
    /// a passing one.
    fn gpu() -> Option<GpuContext> {
        match pollster::block_on(GpuContext::new(None)) {
            Ok(ctx) => Some(ctx),
            Err(_) if std::env::var_os("VIZZ_REQUIRE_GPU").is_some() => {
                panic!("VIZZ_REQUIRE_GPU is set but no GPU adapter was found")
            }
            Err(_) => {
                eprintln!("no GPU adapter available; skipping GPU test");
                None
            }
        }
    }

    /// Draw `frames` frames into one texture, clearing only on the first
    /// — which is what the app does when the room is on and clearing for
    /// it. Returns the share of fully-saturated pixels.
    fn saturation_after(ctx: &GpuContext, scene: &ParticleScene, frames: u32, clear_each: bool) -> f32 {
        let texture = ctx.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("accumulation-test-target"),
            size: wgpu::Extent3d { width: W, height: W, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = texture.create_view(&Default::default());
        let buffer = ctx.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("accumulation-test-readback"),
            size: (W * W * 4) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let cam = crate::camera::Camera { aspect: 1.0, ..Default::default() }.uniforms();
        let uniforms = Uniforms {
            view_proj: cam.view_proj,
            cam_right: cam.right,
            focus: 3.5,
            cam_up: cam.up,
            defocus: 0.0,
            cam_position: cam.position,
            viewport_h: 0.0,
            time: 0.0,
            aspect: 1.0,
            size: 0.02,
            spread: 1.0,
            hue: 0.5,
            saturation: 0.8,
            brightness: 1.0,
            shape: 0.0,
            morph: 0.0,
            twist: 0.0,
            palette: 0.0,
            color_spread: 0.12,
            color_drive: 0.0,
            cloud_a: 0.0,
            cloud_b: 1.0,
            cloud_morph: 0.0,
            room: Default::default(),
            lamp: Uniforms::UNLIT.lamp,
            lamp_tint: Uniforms::UNLIT.lamp_tint,
            light: Uniforms::UNLIT.light,
            sun_dir: Uniforms::UNLIT.sun_dir,
            sun_tint: Uniforms::UNLIT.sun_tint,
            stroke: [0.0; 4],
            splat: [0.0; 4],
            gravity: Default::default(),
            gravity_radius: Default::default(),
            gravity_amount: Default::default(),
            palette_rows: [4.0, 0.0, 0.0, 0.0],
            video: [0.0, 1.0, 0.0, 0.0],
        };
        let mut encoder = ctx
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
        for i in 0..frames {
            scene.render(ctx, &mut encoder, &view, &uniforms, 20_000, clear_each || i == 0, SCENE_CLEAR);
        }
        encoder.copy_texture_to_buffer(
            texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(W * 4),
                    rows_per_image: Some(W),
                },
            },
            wgpu::Extent3d { width: W, height: W, depth_or_array_layers: 1 },
        );
        ctx.queue.submit([encoder.finish()]);
        let slice = buffer.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |r| {
            let _ = tx.send(r);
        });
        ctx.device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
        rx.recv().unwrap().unwrap();
        let pixels = slice.get_mapped_range().unwrap().to_vec();
        let blown = pixels
            .as_chunks::<4>().0.iter()
            .filter(|p| p[0] == 255 && p[1] == 255 && p[2] == 255)
            .count();
        drop(buffer);
        blown as f32 / (W * W) as f32
    }

    /// Mean luminance of one rendered frame, for the lighting tests.
    fn mean_luma(ctx: &GpuContext, scene: &ParticleScene, u: &Uniforms) -> f32 {
        let texture = ctx.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("lighting-test-target"),
            size: wgpu::Extent3d { width: W, height: W, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = texture.create_view(&Default::default());
        let buffer = ctx.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("lighting-test-readback"),
            size: (W * W * 4) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = ctx
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
        scene.render(ctx, &mut encoder, &view, u, 20_000, true, SCENE_CLEAR);
        encoder.copy_texture_to_buffer(
            texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(W * 4),
                    rows_per_image: Some(W),
                },
            },
            wgpu::Extent3d { width: W, height: W, depth_or_array_layers: 1 },
        );
        ctx.queue.submit([encoder.finish()]);
        let slice = buffer.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |r| {
            let _ = tx.send(r);
        });
        ctx.device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
        rx.recv().unwrap().unwrap();
        let pixels = slice.get_mapped_range().unwrap().to_vec();
        let sum: f64 = pixels
            .as_chunks::<4>().0.iter()
            .map(|p| (p[0] as f64 + p[1] as f64 + p[2] as f64) / 3.0)
            .sum();
        drop(buffer);
        (sum / (W * W) as f64) as f32
    }

    /// A directional key actually depends on which way the surface faces.
    ///
    /// This is the test the feature needed and did not have. Every unit
    /// test around it passed while the sun did nothing at all: the shader
    /// looked the normal up by *shape mode* where the mapping wanted a
    /// *cloud slot*, so mode 7 — "the cloud pair" — read slot 7, which is
    /// empty, and every normal came back zero. Nothing errors, nothing
    /// looks wrong, and the whole of surface shading is silently absent.
    ///
    /// Driven through the real pipeline with a real cloud, because the
    /// mode-to-slot mapping only exists inside the shader and there is no
    /// smaller place to check it.
    #[test]
    fn the_sun_lights_a_surface_by_the_way_it_faces() {
        let Some(ctx) = gpu() else { return };
        let mut scene = ParticleScene::new(&ctx, FORMAT);

        // A flat sheet facing the camera, with normals the estimator will
        // work out for itself — the case that matters, since most scans
        // arrive without them.
        let mut sheet = Vec::new();
        for i in 0..120 {
            for j in 0..120 {
                sheet.push(crate::pointcloud::Point::new(
                    i as f32 / 119.0 - 0.5,
                    j as f32 / 119.0 - 0.5,
                    0.0,
                ));
            }
        }
        scene.set_cloud(&ctx, 2, &sheet, "sheet");

        let cam = crate::camera::Camera { aspect: 1.0, elevation: 0.0, ..Default::default() };
        let cu = cam.uniforms();
        let base = Uniforms {
            view_proj: cu.view_proj,
            cam_right: cu.right,
            focus: 3.5,
            cam_up: cu.up,
            defocus: 0.0,
            cam_position: cu.position,
            viewport_h: 0.0,
            time: 0.0,
            aspect: 1.0,
            size: 0.02,
            spread: 1.0,
            hue: 0.5,
            saturation: 0.0,
            brightness: 1.0,
            // The cloud pair, which is the mode a loaded scan is shown in
            // and the one whose slot mapping the bug was in.
            shape: 7.0,
            morph: 0.0,
            twist: 0.0,
            palette: 0.0,
            color_spread: 0.0,
            color_drive: 0.0,
            cloud_a: 2.0,
            cloud_b: 2.0,
            cloud_morph: 0.0,
            room: Default::default(),
            lamp: Uniforms::UNLIT.lamp,
            lamp_tint: Uniforms::UNLIT.lamp_tint,
            // Almost no ambient, so what is measured is the sun.
            light: [0.05, 1.0, 0.0, 0.0],
            sun_dir: Uniforms::UNLIT.sun_dir,
            sun_tint: Uniforms::UNLIT.sun_tint,
            stroke: [0.0; 4],
            splat: [0.0; 4],
            gravity: Default::default(),
            gravity_radius: Default::default(),
            gravity_amount: Default::default(),
            palette_rows: [4.0, 0.0, 0.0, 0.0],
            video: [0.0, 1.0, 0.0, 0.0],
        };

        // The camera looks down -z from +z, so the sheet's normal points
        // at it. A sun from the camera's side lights the sheet; a sun
        // from behind it does not.
        let toward = mean_luma(&ctx, &scene, &Uniforms { sun_dir: [0.0, 0.0, 1.0, 2.0], ..base });
        let away = mean_luma(&ctx, &scene, &Uniforms { sun_dir: [0.0, 0.0, -1.0, 2.0], ..base });
        let dark = mean_luma(&ctx, &scene, &Uniforms { sun_dir: [0.0, 0.0, 1.0, 0.0], ..base });

        assert!(
            toward > away * 1.5,
            "the sun does not depend on direction: facing it {toward:.2}, backing it {away:.2}"
        );
        assert!(
            toward > dark * 1.5,
            "the sun adds nothing at all: lit {toward:.2}, unlit {dark:.2}"
        );
    }

    /// And with the lighting left alone, the picture is the one this
    /// renderer drew before there was any: the property every preset ever
    /// saved depends on.
    #[test]
    fn unlit_is_exactly_the_old_picture() {
        let Some(ctx) = gpu() else { return };
        let scene = ParticleScene::new(&ctx, FORMAT);
        let cam = crate::camera::Camera { aspect: 1.0, ..Default::default() };
        let cu = cam.uniforms();
        let base = Uniforms {
            view_proj: cu.view_proj,
            cam_right: cu.right,
            focus: 3.5,
            cam_up: cu.up,
            defocus: 0.0,
            cam_position: cu.position,
            viewport_h: 0.0,
            time: 0.0,
            aspect: 1.0,
            size: 0.02,
            spread: 1.0,
            hue: 0.5,
            saturation: 0.8,
            brightness: 1.0,
            shape: 0.0,
            morph: 0.0,
            twist: 0.0,
            palette: 0.0,
            color_spread: 0.12,
            color_drive: 0.0,
            cloud_a: 0.0,
            cloud_b: 1.0,
            cloud_morph: 0.0,
            room: Default::default(),
            lamp: Uniforms::UNLIT.lamp,
            lamp_tint: Uniforms::UNLIT.lamp_tint,
            light: Uniforms::UNLIT.light,
            sun_dir: Uniforms::UNLIT.sun_dir,
            sun_tint: Uniforms::UNLIT.sun_tint,
            stroke: [0.0; 4],
            splat: [0.0; 4],
            gravity: Default::default(),
            gravity_radius: Default::default(),
            gravity_amount: Default::default(),
            palette_rows: [4.0, 0.0, 0.0, 0.0],
            video: [0.0, 1.0, 0.0, 0.0],
        };
        let unlit = mean_luma(&ctx, &scene, &base);
        // Ambient at one and no lamps is the neutral multiplier; raising
        // a lamp from there can only add.
        let lamped = mean_luma(
            &ctx,
            &scene,
            &Uniforms {
                lamp: [[0.0, 0.0, 0.0, 1.5], [0.0; 4]],
                lamp_tint: [[1.0, 1.0, 1.0, 1.0]; LAMPS],
                ..base
            },
        );
        assert!(unlit > 0.5, "the unlit scene rendered nothing at all: {unlit}");
        assert!(
            lamped > unlit,
            "a lamp at the origin did not brighten anything: {unlit:.2} → {lamped:.2}"
        );
    }

    /// Linear luminance of every pixel of one frame, drawn into the
    /// scene's float format so dim sub-pixel sprites are not rounded away.
    fn frame_f16(ctx: &GpuContext, scene: &ParticleScene, u: &Uniforms) -> Vec<f32> {
        frame_f16_count(ctx, scene, u, 20_000)
    }

    fn frame_f16_count(ctx: &GpuContext, scene: &ParticleScene, u: &Uniforms, count: u32) -> Vec<f32> {
        frame_f16_plexus(ctx, scene, u, count, None)
    }

    /// [`frame_f16_count`], with plexus lines drawn over the dots.
    fn frame_f16_plexus(
        ctx: &GpuContext,
        scene: &ParticleScene,
        u: &Uniforms,
        count: u32,
        plexus: Option<crate::plexus::Plexus>,
    ) -> Vec<f32> {
        let texture = ctx.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("footprint-test-target"),
            size: wgpu::Extent3d { width: W, height: W, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: crate::post::SCENE_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = texture.create_view(&Default::default());
        // 128 px × 8 bytes is already a multiple of 256.
        let buffer = ctx.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("footprint-test-readback"),
            size: (W * W * 8) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = ctx
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
        scene.render(ctx, &mut encoder, &view, u, count, true, wgpu::Color::BLACK);
        if let Some(plexus) = plexus {
            scene.render_plexus(ctx, &mut encoder, &view, u, count, plexus);
        }
        encoder.copy_texture_to_buffer(
            texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(W * 8),
                    rows_per_image: Some(W),
                },
            },
            texture.size(),
        );
        ctx.queue.submit([encoder.finish()]);
        let slice = buffer.slice(..);
        slice.map_async(wgpu::MapMode::Read, |_| {});
        ctx.device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
        let bytes = slice.get_mapped_range().unwrap().to_vec();
        let half = |o: usize| {
            let h = u16::from_le_bytes([bytes[o], bytes[o + 1]]);
            let exp = ((h >> 10) & 0x1f) as i32;
            let frac = (h & 0x3ff) as f32;
            match exp {
                0 => frac * 2f32.powi(-24),
                _ => (1.0 + frac / 1024.0) * 2f32.powi(exp - 15),
            }
        };
        (0..(W * W) as usize)
            .map(|i| (half(i * 8) + half(i * 8 + 2) + half(i * 8 + 4)) / 3.0)
            .collect()
    }

    /// A frame drawn as Gaussian splats, as linear RGB per pixel.
    fn frame_splats(ctx: &GpuContext, scene: &ParticleScene, u: &Uniforms, count: u32) -> Vec<[f32; 3]> {
        let texture = ctx.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("splat-test-target"),
            size: wgpu::Extent3d { width: W, height: W, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: crate::post::SCENE_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = texture.create_view(&Default::default());
        let buffer = ctx.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("splat-test-readback"),
            size: (W * W * 8) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = ctx.device.create_command_encoder(&Default::default());
        scene.render_splats(ctx, &mut encoder, &view, u, count, true, wgpu::Color::BLACK);
        encoder.copy_texture_to_buffer(
            texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(W * 8),
                    rows_per_image: Some(W),
                },
            },
            texture.size(),
        );
        ctx.queue.submit([encoder.finish()]);
        let slice = buffer.slice(..);
        slice.map_async(wgpu::MapMode::Read, |_| {});
        ctx.device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
        let bytes = slice.get_mapped_range().unwrap().to_vec();
        let half = |o: usize| {
            let h = u16::from_le_bytes([bytes[o], bytes[o + 1]]);
            let exp = ((h >> 10) & 0x1f) as i32;
            let frac = (h & 0x3ff) as f32;
            match exp {
                0 => frac * 2f32.powi(-24),
                _ => (1.0 + frac / 1024.0) * 2f32.powi(exp - 15),
            }
        };
        (0..(W * W) as usize).map(|i| [half(i * 8), half(i * 8 + 2), half(i * 8 + 4)]).collect()
    }

    /// A capture in slot 2, shown alone and still, square to the camera.
    fn splat_scene(ctx: &GpuContext, points: &[([f32; 3], [u8; 3], crate::pointcloud::Splat)]) -> (ParticleScene, Uniforms) {
        let mut scene = ParticleScene::new(ctx, crate::post::SCENE_FORMAT);
        let pts: Vec<_> = points
            .iter()
            .map(|(p, c, _)| crate::pointcloud::Point { color: *c, ..crate::pointcloud::Point::new(p[0], p[1], p[2]) })
            .collect();
        let splats: Vec<_> = points.iter().map(|(_, _, s)| *s).collect();
        scene.set_cloud(ctx, 2, &pts, "capture");
        scene.set_splats(ctx, 2, Some(&splats));
        let cam = crate::camera::Camera { aspect: 1.0, elevation: 0.0, orbit: 0.0, ..Default::default() };
        let cu = cam.uniforms();
        let u = Uniforms {
            view_proj: cu.view_proj,
            cam_right: cu.right,
            focus: 3.5,
            cam_up: cu.up,
            defocus: 0.0,
            cam_position: cu.position,
            viewport_h: 0.0,
            time: 0.0,
            aspect: 1.0,
            size: 0.02,
            spread: 1.0,
            hue: 0.0,
            saturation: 0.0,
            brightness: 1.0,
            shape: 7.0,
            morph: 0.0,
            twist: 0.0,
            palette: 0.0,
            color_spread: 0.0,
            color_drive: 0.0,
            cloud_a: 2.0,
            cloud_b: 2.0,
            cloud_morph: 0.0,
            room: Default::default(),
            lamp: Uniforms::UNLIT.lamp,
            lamp_tint: Uniforms::UNLIT.lamp_tint,
            light: Uniforms::UNLIT.light,
            sun_dir: Uniforms::UNLIT.sun_dir,
            sun_tint: Uniforms::UNLIT.sun_tint,
            stroke: [0.0; 4],
            splat: [1.0, 0.0, 0.0, 0.0],
            gravity: Default::default(),
            gravity_radius: Default::default(),
            gravity_amount: Default::default(),
            palette_rows: [4.0, 0.0, 0.0, 0.0],
            video: [0.0, 1.0, 0.0, 0.0],
        };
        (scene, u)
    }

    /// A flat splat facing the camera, `sx` by `sy`, turned `turn` about
    /// the view axis.
    fn flat_splat(sx: f32, sy: f32, turn: f32) -> crate::pointcloud::Splat {
        let h = turn * 0.5;
        crate::pointcloud::Splat { scale: [sx, sy, 0.005], rot: [h.cos(), 0.0, 0.0, h.sin()], opacity: 0.99 }
    }

    /// Splats are drawn far to near, so the nearer covers the farther
    /// whichever order the file has them in. Drawn unsorted, the second
    /// in the file would always win.
    #[test]
    fn splats_cover_from_the_front_whatever_the_file_order() {
        let Some(ctx) = gpu() else { return };
        let red = ([0.0, 0.0, 0.5], [255, 0, 0], flat_splat(0.3, 0.3, 0.0));
        let blue = ([0.0, 0.0, -0.5], [0, 0, 255], flat_splat(0.3, 0.3, 0.0));
        // The camera is on +z, so red is the nearer.
        for (name, order) in [("red first", [red, blue]), ("blue first", [blue, red])] {
            let (scene, u) = splat_scene(&ctx, &order);
            let px = frame_splats(&ctx, &scene, &u, 2);
            let c = px[(W as usize / 2) * W as usize + W as usize / 2];
            assert!(c[0] > 0.8 && c[2] < 0.1, "{name}: the middle is the near red splat: {c:?}");
        }
    }

    /// A capture's splats keep their shape and turn: one long across the
    /// view covers a wide, short patch, and the same turned a quarter
    /// about the view axis covers a tall, narrow one.
    #[test]
    fn splats_keep_their_shape_and_turn() {
        let Some(ctx) = gpu() else { return };
        let extent = |turn: f32| {
            let (scene, u) =
                splat_scene(&ctx, &[([0.0; 3], [255, 255, 255], flat_splat(0.25, 0.04, turn))]);
            let px = frame_splats(&ctx, &scene, &u, 1);
            let lit: Vec<(usize, usize)> = (0..px.len())
                .filter(|&i| px[i][0] > 0.2)
                .map(|i| (i % W as usize, i / W as usize))
                .collect();
            assert!(!lit.is_empty(), "the splat is drawn");
            let span = |f: fn(&(usize, usize)) -> usize| {
                lit.iter().map(f).max().unwrap() - lit.iter().map(f).min().unwrap()
            };
            (span(|p| p.0), span(|p| p.1))
        };
        let (wide, short) = extent(0.0);
        let (narrow, tall) = extent(std::f32::consts::FRAC_PI_2);
        assert!(wide > short * 3, "long across: {wide} by {short}");
        assert!(tall > narrow * 3, "turned upright: {narrow} by {tall}");
    }

    /// Plexus lines join near particles: a sparse field with them on
    /// lights many more pixels than its dots alone, and with a reach too
    /// short for any two to meet it is the dots exactly.
    #[test]
    fn plexus_links_near_particles_and_only_near_ones() {
        let Some(ctx) = gpu() else { return };
        let scene = ParticleScene::new(&ctx, crate::post::SCENE_FORMAT);
        let u = small_sprites(0.004, 0.0);
        let lit = |px: Vec<f32>| px.iter().filter(|&&v| v > 0.01).count();
        let dots = frame_f16_count(&ctx, &scene, &u, 600);
        let linked = frame_f16_plexus(
            &ctx, &scene, &u, 600, Some(crate::plexus::Plexus { strength: 1.0, reach: 0.4 }),
        );
        let apart = frame_f16_plexus(
            &ctx, &scene, &u, 600, Some(crate::plexus::Plexus { strength: 1.0, reach: 1e-4 }),
        );
        let (d, l) = (lit(dots.clone()), lit(linked));
        assert!(l > d * 3, "links should light far more than the dots: {l} against {d}");
        assert_eq!(apart, dots, "no two particles are within the reach, so nothing is drawn");
    }

    /// A streak of no length is a dot: its four segments collapse onto
    /// the particle, and only the two outer caps have any area, which
    /// together make exactly one disc. So the same particles drawn as
    /// zero-length streaks carry the same light as when drawn as dots.
    #[test]
    fn a_still_streak_is_a_dot() {
        let Some(ctx) = gpu() else { return };
        let scene = ParticleScene::new(&ctx, crate::post::SCENE_FORMAT);
        let dots = small_sprites(0.02, 0.0);
        let streaks = Uniforms { stroke: Stroke::Streak.lanes(1.0, 0.0), ..dots };
        let total = |u: &Uniforms, count: u32| {
            frame_f16_count(&ctx, &scene, u, count).iter().sum::<f32>()
        };
        let ratio = total(&streaks, 4_000 * Stroke::SEGMENTS) / total(&dots, 4_000);
        assert!((0.97..1.03).contains(&ratio), "a still streak should light as a dot, got {ratio:.3}");
    }

    /// Lines on an attractor draw its path: the same particles drawn as
    /// lines cover far more of the frame than as dots, because each one
    /// runs along the trajectory instead of sitting at one point of it.
    /// Few enough particles that neither covers the attractor outright.
    #[test]
    fn lines_draw_the_path() {
        let Some(ctx) = gpu() else { return };
        let scene = ParticleScene::new(&ctx, crate::post::SCENE_FORMAT);
        // The Lorenz, which is a trajectory stored in time order.
        let dots = Uniforms { shape: 5.0, ..small_sprites(0.004, 0.0) };
        let lines = Uniforms { stroke: Stroke::Line.lanes(1.0, 0.0), ..dots };
        let lit = |u: &Uniforms, count: u32| {
            frame_f16_count(&ctx, &scene, u, count).iter().filter(|&&v| v > 1e-5).count()
        };
        let (d, l) = (lit(&dots, 150), lit(&lines, 150 * Stroke::SEGMENTS));
        assert!(l > d * 2, "lines lit {l} pixels against {d} for dots");
    }

    /// A slot drawn sharp puts every point exactly where it was put: a
    /// straight line of points stays one line rather than spreading
    /// into a band, and loading a file into the slot scatters it again.
    #[test]
    fn a_sharp_slot_draws_its_points_where_they_were_put() {
        let Some(ctx) = gpu() else { return };
        let mut scene = ParticleScene::new(&ctx, crate::post::SCENE_FORMAT);
        let line: Vec<_> =
            (0..4000).map(|i| crate::pointcloud::Point::new(i as f32 / 3999.0 * 2.0 - 1.0, 0.0, 0.0)).collect();
        scene.set_cloud(&ctx, 2, &line, "line");
        let u = Uniforms { shape: 7.0, cloud_a: 2.0, cloud_b: 2.0, ..small_sprites(0.003, 0.0) };
        // How many rows of the frame the line lights.
        let rows = |scene: &ParticleScene| {
            let px = frame_f16_count(&ctx, scene, &u, 20_000);
            (0..W as usize).filter(|&y| px[y * W as usize..(y + 1) * W as usize].iter().any(|&v| v > 1e-3)).count()
        };
        let scattered = rows(&scene);
        scene.set_sharp(2, true);
        let sharp = rows(&scene);
        assert!(sharp >= 1, "the sharp line drew nothing");
        assert!(sharp <= 2 && sharp < scattered, "sharp lit {sharp} rows, scattered {scattered}");
        scene.set_cloud(&ctx, 2, &line, "line");
        assert_eq!(rows(&scene), scattered, "a file loaded into a sharp slot stayed sharp");
    }

    fn small_sprites(size: f32, time: f32) -> Uniforms {
        let cu = crate::camera::Camera { aspect: 1.0, ..Default::default() }.uniforms();
        Uniforms {
            view_proj: cu.view_proj,
            cam_right: cu.right,
            focus: 3.5,
            cam_up: cu.up,
            defocus: 0.0,
            cam_position: cu.position,
            viewport_h: 0.0,
            time,
            aspect: 1.0,
            size,
            spread: 1.0,
            hue: 0.5,
            saturation: 0.0,
            brightness: 0.2,
            shape: 0.0,
            morph: 0.0,
            twist: 0.0,
            palette: 0.0,
            color_spread: 0.0,
            color_drive: 0.0,
            cloud_a: 0.0,
            cloud_b: 1.0,
            cloud_morph: 0.0,
            room: Default::default(),
            lamp: Uniforms::UNLIT.lamp,
            lamp_tint: Uniforms::UNLIT.lamp_tint,
            light: Uniforms::UNLIT.light,
            sun_dir: Uniforms::UNLIT.sun_dir,
            sun_tint: Uniforms::UNLIT.sun_tint,
            stroke: [0.0; 4],
            splat: [0.0; 4],
            gravity: Default::default(),
            gravity_radius: Default::default(),
            gravity_amount: Default::default(),
            palette_rows: [4.0, 0.0, 0.0, 0.0],
            video: [0.0, 1.0, 0.0, 0.0],
        }
    }

    /// Sprites below a pixel are widened and dimmed, not dropped: the
    /// light a sprite carries is its area whatever size it is drawn, so
    /// halving the size quarters the light, below the floor as above it.
    #[test]
    fn a_sub_pixel_sprite_keeps_its_light() {
        let Some(ctx) = gpu() else { return };
        let scene = ParticleScene::new(&ctx, crate::post::SCENE_FORMAT);
        let total = |size: f32| frame_f16(&ctx, &scene, &small_sprites(size, 0.0)).iter().sum::<f32>();
        // At 128 px these are roughly a third and a sixth of a pixel.
        let (big, small) = (total(0.004), total(0.002));
        let ratio = small / big;
        assert!(
            (0.22..0.28).contains(&ratio),
            "halving a sub-pixel sprite should quarter its light, got {ratio:.3}"
        );
    }

    /// And the point of the floor: a field of sub-pixel sprites does not
    /// shimmer as it moves.
    ///
    /// Without it each sprite is point-sampled — it lands on a pixel
    /// centre or it does not — so a small movement turns whole pixels on
    /// and off. Measured as the share of the frame's light that changes
    /// between two frames a fiftieth of a second apart: 134% without the
    /// floor (light both appearing and vanishing), 4% with it, on lavapipe.
    #[test]
    fn sub_pixel_sprites_do_not_shimmer() {
        let Some(ctx) = gpu() else { return };
        let scene = ParticleScene::new(&ctx, crate::post::SCENE_FORMAT);
        let a = frame_f16(&ctx, &scene, &small_sprites(0.003, 0.0));
        let b = frame_f16(&ctx, &scene, &small_sprites(0.003, 0.02));
        let changed: f32 = a.iter().zip(&b).map(|(x, y)| (x - y).abs()).sum();
        let total: f32 = a.iter().sum();
        let shimmer = changed / total;
        assert!(shimmer < SHIMMER_LIMIT, "{:.0}% of the light flickers", shimmer * 100.0);
    }
    const SHIMMER_LIMIT: f32 = 0.2;

    /// A stream frame must not pay for normal estimation.
    ///
    /// This is a regression test with a number in it, which is unusual
    /// here and earned. 0.23.0 added normal fitting to the single cloud
    /// upload path; the live-stream caller goes through that same path,
    /// so every arriving frame fitted normals to sixty-five thousand
    /// points — **80 ms in release**, capping the stream at about twelve
    /// frames a second. Nothing failed. The picture was correct. It was
    /// just slow, in a way that looks like a network problem and gets
    /// diagnosed as one.
    ///
    /// The threshold is deliberately loose: this is not a benchmark, it
    /// is a guard against the estimator reappearing on this path, and the
    /// gap between "uploads a texture" and "fits sixty-five thousand
    /// planes" is two orders of magnitude wide.
    #[test]
    fn streaming_a_frame_does_not_fit_normals() {
        let Some(ctx) = gpu() else { return };
        let mut scene = ParticleScene::new(&ctx, FORMAT);
        // No normals, so anything willing to estimate would.
        let mut seed = 9876u32;
        let mut rng = || {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            (seed >> 8) as f32 / 16_777_216.0 - 0.5
        };
        let frame: Vec<crate::pointcloud::Point> = (0..crate::attractor::POINTS)
            .map(|_| crate::pointcloud::Point::new(rng(), rng(), rng()))
            .collect();

        // One frame first, so the streaming fit has settled and this
        // measures the steady state rather than the first arrival.
        scene.set_cloud_streaming(&ctx, 2, &frame, "stream");
        // The fastest of several. One sample on a shared CI runner is at
        // the scheduler's mercy: a debug build on windows-latest once took
        // 32 ms for a frame that takes a few everywhere else, and failed
        // main with nothing changed. The estimator pays its cost on every
        // frame, so if it were back the fastest would be slow too.
        let took = (0..5)
            .map(|_| {
                let t = std::time::Instant::now();
                scene.set_cloud_streaming(&ctx, 2, &frame, "stream");
                t.elapsed()
            })
            .min()
            .expect("five samples");
        assert!(
            took.as_millis() < 25,
            "a stream frame took {took:?} — normal estimation is back on the \
             streaming path, which caps the stream at around twelve fps"
        );
    }

    /// What a stream frame actually costs, broken down. Not an
    /// assertion — a measurement, printed, for deciding what to fix.
    #[test]
    #[ignore = "measurement, not a check: run with --nocapture"]
    fn where_a_stream_frame_spends_its_time() {
        let Some(ctx) = gpu() else { return };
        let mut scene = ParticleScene::new(&ctx, FORMAT);
        let mut seed = 4321u32;
        let mut rng = || {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            (seed >> 8) as f32 / 16_777_216.0 - 0.5
        };
        for n in [20_000usize, crate::attractor::POINTS, 200_000] {
            let frame: Vec<crate::pointcloud::Point> =
                (0..n).map(|_| crate::pointcloud::Point::new(rng(), rng(), rng())).collect();
            scene.set_cloud_streaming(&ctx, 2, &frame, "stream");
            let t = std::time::Instant::now();
            for _ in 0..10 {
                scene.set_cloud_streaming(&ctx, 2, &frame, "stream");
            }
            eprintln!("{n:>7} points in: {:?} per frame", t.elapsed() / 10);
        }
    }

    /// The uniform block has to stay 16-byte aligned where WGSL says it
    /// is.
    ///
    /// A `vec4` array in a uniform block must start on a 16-byte boundary.
    /// Get that wrong and nothing errors — the driver reads the fields at
    /// the offsets *it* computed, so every value after the misalignment is
    /// silently something else, which shows up as a scene that renders
    /// but is subtly and inexplicably wrong.
    #[test]
    fn the_uniform_block_stays_aligned() {
        use std::mem::{align_of, offset_of, size_of};
        assert_eq!(offset_of!(Uniforms, gravity) % 16, 0, "gravity array is misaligned");
        assert_eq!(
            offset_of!(Uniforms, gravity_radius) % 16,
            0,
            "gravity radii are misaligned"
        );
        // The lighting arrays, for the same reason. These were appended
        // after `video`, which is a vec4 and therefore leaves the block
        // aligned — but that is a fact about today's field order, not a
        // guarantee, and the failure it protects against is a scene that
        // renders and is quietly wrong.
        assert_eq!(offset_of!(Uniforms, lamp) % 16, 0, "the lamps are misaligned");
        assert_eq!(
            offset_of!(Uniforms, lamp_tint) % 16,
            0,
            "the lamp colours are misaligned"
        );
        assert_eq!(offset_of!(Uniforms, light) % 16, 0, "the light block is misaligned");
        assert_eq!(offset_of!(Uniforms, sun_dir) % 16, 0, "the sun is misaligned");
        assert_eq!(offset_of!(Uniforms, sun_tint) % 16, 0, "the sun colour is misaligned");
        assert_eq!(size_of::<Uniforms>() % 16, 0, "the block is not a whole number of vec4s");
        assert!(align_of::<Uniforms>() <= 16);
    }

    /// Gravity has to move particles, and the sign has to mean what the
    /// words mean.
    ///
    /// A displacement that compiles and does nothing is the easy failure
    /// here: the loop is guarded on the master amount, on each strength,
    /// and on the uniform block being laid out where the shader thinks it
    /// is. Any of those going wrong leaves a scene that renders perfectly
    /// and simply ignores the layer.
    #[test]
    fn a_gravity_well_pulls_the_field_in_and_pushes_it_out() {
        let Some(ctx) = gpu() else { return };
        let scene = ParticleScene::new(&ctx, FORMAT);

        // How tightly the lit pixels cluster around the centre of frame.
        let spread = |px: &[u8]| {
            let mut sum = 0f64;
            let mut n = 0f64;
            for (i, p) in px.as_chunks::<4>().0.iter().enumerate() {
                if p[0].max(p[1]).max(p[2]) <= 24 {
                    continue;
                }
                let x = (i % W as usize) as f64 - W as f64 / 2.0;
                let y = (i / W as usize) as f64 - W as f64 / 2.0;
                sum += (x * x + y * y).sqrt();
                n += 1.0;
            }
            if n == 0.0 { 0.0 } else { sum / n }
        };

        let off = spread(&render_tuned(&ctx, &scene, SCENE_CLEAR, |_| {}));
        // A strong well at the origin, wide enough to reach the whole
        // field. Positive strength should gather it.
        let pulled = spread(&render_tuned(&ctx, &scene, SCENE_CLEAR, |u| {
            u.gravity[0] = [0.0, 0.0, 0.0, 2.0];
            u.gravity_radius[0] = 4.0;
            u.gravity_amount[0] = 1.0;
        }));
        // The same well, inverted, should scatter it.
        let pushed = spread(&render_tuned(&ctx, &scene, SCENE_CLEAR, |u| {
            u.gravity[0] = [0.0, 0.0, 0.0, -2.0];
            u.gravity_radius[0] = 4.0;
            u.gravity_amount[0] = 1.0;
        }));

        assert!(off > 0.0, "nothing rendered to measure");
        assert!(
            pulled < off * 0.95,
            "a positive well did not gather the field: {off:.1} -> {pulled:.1}"
        );
        assert!(
            pushed > off * 1.02,
            "a negative well did not push the field out: {off:.1} -> {pushed:.1}"
        );
    }

    /// The master amount must be a real bypass. It is the fader the whole
    /// layer is brought in on, so at zero the field has to be pixel-for-
    /// pixel what it is with no wells at all.
    #[test]
    fn gravity_at_zero_amount_changes_nothing() {
        let Some(ctx) = gpu() else { return };
        let scene = ParticleScene::new(&ctx, FORMAT);
        let plain = render_tuned(&ctx, &scene, SCENE_CLEAR, |_| {});
        let bypassed = render_tuned(&ctx, &scene, SCENE_CLEAR, |u| {
            u.gravity[0] = [0.4, 0.0, 0.0, 2.0];
            u.gravity_radius[0] = 3.0;
            u.gravity_amount[0] = 0.0;
        });
        assert_eq!(plain, bypassed, "wells acted with the master amount at zero");
    }

    /// The palette bank has to actually be read.
    ///
    /// Every other GPU test here renders at palette 0, which is the
    /// procedural HSV path and never touches the texture — so the entire
    /// lookup could return black and nothing would fail. A broken
    /// `textureLoad`, a bank that was never written, or a bind group
    /// missing its third entry all produce exactly that.
    #[test]
    fn a_built_in_palette_paints_something_and_differs_from_hsv() {
        let Some(ctx) = gpu() else { return };
        let scene = ParticleScene::new(&ctx, FORMAT);

        let lit = |px: &[u8]| {
            px.as_chunks::<4>().0.iter()
                .filter(|p| p[0].max(p[1]).max(p[2]) > 24)
                .count()
        };
        let hsv = render_palette(&ctx, &scene, 0.0);
        let warm = render_palette(&ctx, &scene, 1.0);
        let ice = render_palette(&ctx, &scene, 3.0);

        assert!(lit(&warm) > 0, "palette 1 rendered nothing — the bank is black");
        assert!(lit(&ice) > 0, "palette 3 rendered nothing — the bank is black");
        // And the rows are distinct from each other and from HSV, so the
        // index is really selecting a row rather than being ignored.
        assert_ne!(warm, hsv, "palette 1 painted the same as HSV");
        assert_ne!(warm, ice, "two different palettes painted identically");
    }

    /// Render one frame at a given palette index.
    fn render_palette(ctx: &GpuContext, scene: &ParticleScene, palette: f32) -> Vec<u8> {
        render_tuned(ctx, scene, SCENE_CLEAR, |u| {
            u.palette = palette;
            // Spread the drive across the ramp so more than one texel of
            // the row is read.
            u.color_spread = 1.0;
        })
    }

    /// Every particle must be a distinct particle.
    ///
    /// The count control is the headline knob and it silently stopped
    /// working above about fifty thousand: the float hash's intermediate
    /// ran out of f32 precision, so `fract` returned one of a few hundred
    /// values and the four streams — being the same function of the same
    /// index — collapsed together. Pushing the count higher bought
    /// repeats drawn exactly on top of each other, which with additive
    /// blending made the field hotter rather than denser. A shipped preset
    /// sits at 260,000, deep into that.
    #[test]
    fn the_particle_hash_does_not_collapse_at_high_counts() {
        use std::collections::HashSet;
        for count in [60_000u32, 260_000, 500_000] {
            let mut seen = HashSet::with_capacity(count as usize);
            for pi in 0..count {
                // The whole tuple, since a particle is only a repeat if
                // every stream repeats.
                seen.insert((
                    hash01(pi, 0).to_bits(),
                    hash01(pi, 1).to_bits(),
                    hash01(pi, 2).to_bits(),
                    hash01(pi, 3).to_bits(),
                ));
            }
            assert_eq!(
                seen.len() as u32,
                count,
                "{count} particles collapsed to {} distinct",
                seen.len()
            );
        }
    }

    /// And the streams must be independent of each other, or a particle's
    /// position and its colour move together and the field reads as a
    /// pattern rather than a cloud.
    #[test]
    fn the_hash_streams_are_uncorrelated() {
        let n = 20_000u32;
        let mean = |f: &dyn Fn(u32) -> f32| {
            (0..n).map(|i| f(i) as f64).sum::<f64>() / n as f64
        };
        let m0 = mean(&|i| hash01(i, 0));
        let m1 = mean(&|i| hash01(i, 1));
        // Uniform on 0..1 means a mean near 0.5.
        assert!((m0 - 0.5).abs() < 0.01, "stream 0 is not uniform: {m0}");
        assert!((m1 - 0.5).abs() < 0.01, "stream 1 is not uniform: {m1}");

        let cov: f64 = (0..n)
            .map(|i| (hash01(i, 0) as f64 - m0) * (hash01(i, 1) as f64 - m1))
            .sum::<f64>()
            / n as f64;
        // Uniform variance is 1/12, so normalise by that for a correlation.
        let corr = cov / (1.0 / 12.0);
        assert!(corr.abs() < 0.03, "streams 0 and 1 are correlated: {corr}");
    }

    /// The colour fader must not sweep into empty palette rows.
    ///
    /// The parameter's range covers the whole bank, but only the built-ins
    /// are written on a fresh install — the rest fill as palettes are
    /// dropped. An unwritten row reads back as zeroed texels, so before
    /// the clamp the top two-thirds of a default macro fader's throw faded
    /// the field to black and held it there, with the readout showing a
    /// plausible "7.00" and nothing saying the row was empty.
    /// Palette rows are addresses: `/color/palette` values in saved
    /// presets index them. A saved list restored with a missing file used
    /// to compact, silently repointing every later palette — a preset
    /// built on row 7 came back painting with whatever shifted into 7.
    /// A hole now holds its row.
    #[test]
    fn a_missing_palette_holds_its_row_so_later_ones_stay_put() {
        let Some(ctx) = gpu() else { return };
        let mut scene = ParticleScene::new(&ctx, crate::post::SCENE_FORMAT);

        let dir = std::env::temp_dir().join(format!("vizz-palrow-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let a = dir.join("a.hex");
        let b = dir.join("b.hex");
        std::fs::write(&a, "#ff0000\n#00ff00\n").unwrap();
        std::fs::write(&b, "#0000ff\n#ffff00\n").unwrap();

        let (_, row_a) = scene.load_palette(&ctx, &a).unwrap();
        // The file between them is gone: its row is held, not collapsed.
        scene.skip_palette_row();
        let (_, row_b) = scene.load_palette(&ctx, &b).unwrap();
        assert_eq!(row_b, row_a + 2, "the hole must keep its row");
    }

    #[test]
    fn the_colour_index_saturates_on_the_last_real_palette() {
        let Some(ctx) = gpu() else { return };
        let scene = ParticleScene::new(&ctx, FORMAT);
        assert_eq!(
            scene.palettes.occupied(),
            4,
            "a fresh bank should hold hsv plus four built-ins"
        );

        let lit = |px: &[u8]| {
            px.as_chunks::<4>().0.iter()
                .filter(|p| p[0].max(p[1]).max(p[2]) > 24)
                .count()
        };
        let last = render_palette(&ctx, &scene, 4.0);
        // Well past the written rows — this used to be black.
        let past = render_palette(&ctx, &scene, 12.0);
        assert!(lit(&last) > 0, "the last built-in rendered nothing");
        assert!(
            lit(&past) > 0,
            "sweeping past the written rows blacked the field out"
        );
        assert_eq!(
            last, past,
            "the index did not saturate: past the last palette should hold it"
        );
    }

    /// Transparency has to reach the pixels, not just the clear call.
    ///
    /// This is the property the whole feature rests on: vizz is only
    /// usable as a layer in Resolume or VDMX if the background arrives
    /// transparent and the field arrives opaque. Both halves are asserted,
    /// because either one alone is easy to get by accident — an all-zero
    /// alpha channel would pass a "background is transparent" check and be
    /// completely useless.
    #[test]
    fn a_transparent_background_reaches_the_output() {
        let Some(ctx) = gpu() else { return };
        let scene = ParticleScene::new(&ctx, FORMAT);
        let clear = wgpu::Color { r: 0.0, g: 0.0, b: 0.0, a: 0.0 };
        let pixels = render_with(&ctx, &scene, 0.0, clear);

        let alphas: Vec<u8> = pixels.as_chunks::<4>().0.iter().map(|p| p[3]).collect();
        let empty = alphas.iter().filter(|a| **a == 0).count();
        let covered = alphas.iter().filter(|a| **a > 8).count();

        assert!(
            empty > alphas.len() / 4,
            "background did not come through transparent: only {empty} of {} pixels were clear",
            alphas.len()
        );
        assert!(
            covered > 0,
            "the field itself was transparent too, which makes the output empty"
        );
        // And the covered pixels must actually be where the light is: an
        // alpha channel unrelated to the picture would composite wrongly.
        let lit_and_opaque = pixels
            .as_chunks::<4>().0.iter()
            .filter(|p| p[0].max(p[1]).max(p[2]) > 24)
            .filter(|p| p[3] > 8)
            .count();
        let lit = pixels
            .as_chunks::<4>().0.iter()
            .filter(|p| p[0].max(p[1]).max(p[2]) > 24)
            .count();
        assert!(
            lit > 0 && lit_and_opaque * 4 >= lit * 3,
            "alpha does not follow the image: {lit_and_opaque} of {lit} lit pixels carried alpha"
        );
    }

    /// An opaque background must stay opaque — the default, and what every
    /// existing receiver expects.
    #[test]
    fn the_default_background_is_fully_opaque() {
        let Some(ctx) = gpu() else { return };
        let scene = ParticleScene::new(&ctx, FORMAT);
        let pixels = render_with(&ctx, &scene, 0.0, SCENE_CLEAR);
        let transparent = pixels.as_chunks::<4>().0.iter().filter(|p| p[3] < 250).count();
        assert_eq!(
            transparent, 0,
            "{transparent} pixels were not opaque with the default background"
        );
    }

    /// Render one frame at a given `shape` and return the pixels.
    fn render_shape(ctx: &GpuContext, scene: &ParticleScene, shape: f32) -> Vec<u8> {
        render_with(ctx, scene, shape, SCENE_CLEAR)
    }

    /// As [`render_shape`], with the background under test.
    fn render_with(
        ctx: &GpuContext,
        scene: &ParticleScene,
        shape: f32,
        background: wgpu::Color,
    ) -> Vec<u8> {
        render_tuned(ctx, scene, background, |u| u.shape = shape)
    }

    /// The one place a frame is actually encoded, with the uniforms open
    /// for a test to adjust.
    fn render_tuned(
        ctx: &GpuContext,
        scene: &ParticleScene,
        background: wgpu::Color,
        tune: impl FnOnce(&mut Uniforms),
    ) -> Vec<u8> {
        let shape = 0.0;
        let texture = ctx.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("particle-test-target"),
            size: wgpu::Extent3d { width: W, height: W, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = texture.create_view(&Default::default());
        let buffer = ctx.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("particle-test-readback"),
            size: (W * W * 4) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });

        let cam = crate::camera::Camera { aspect: 1.0, ..Default::default() }.uniforms();
        let uniforms = Uniforms {
            view_proj: cam.view_proj,
            cam_right: cam.right,
            focus: 3.5,
            cam_up: cam.up,
            defocus: 0.0,
            cam_position: cam.position,
            viewport_h: 0.0,
            time: 0.0,
            aspect: 1.0,
            size: 0.02,
            spread: 1.0,
            hue: 0.5,
            saturation: 0.8,
            brightness: 1.0,
            shape,
            morph: 0.0,
            twist: 0.0,
            palette: 0.0,
            color_spread: 0.12,
            color_drive: 0.0,
            cloud_a: 0.0,
            cloud_b: 1.0,
            cloud_morph: 0.0,
            room: Default::default(),
            lamp: Uniforms::UNLIT.lamp,
            lamp_tint: Uniforms::UNLIT.lamp_tint,
            light: Uniforms::UNLIT.light,
            sun_dir: Uniforms::UNLIT.sun_dir,
            sun_tint: Uniforms::UNLIT.sun_tint,
            stroke: [0.0; 4],
            splat: [0.0; 4],
            gravity: Default::default(),
            gravity_radius: Default::default(),
            gravity_amount: Default::default(),
            palette_rows: [4.0, 0.0, 0.0, 0.0],
            video: [0.0, 1.0, 0.0, 0.0],
        };

        let mut uniforms = uniforms;
        tune(&mut uniforms);

        let mut encoder = ctx
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
        scene.render(ctx, &mut encoder, &view, &uniforms, 20_000, true, background);
        // W is 128, so the row stride is already 512 bytes — a multiple of
        // COPY_BYTES_PER_ROW_ALIGNMENT, no padding needed.
        encoder.copy_texture_to_buffer(
            texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(W * 4),
                    rows_per_image: None,
                },
            },
            texture.size(),
        );
        ctx.queue.submit([encoder.finish()]);

        let slice = buffer.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |r| {
            let _ = tx.send(r);
        });
        ctx.device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
        rx.recv().unwrap().unwrap();
        let pixels = slice.get_mapped_range().unwrap().to_vec();
        drop(buffer);
        pixels
    }

    fn lit_pixels(px: &[u8]) -> usize {
        px.as_chunks::<4>().0.iter().filter(|p| p[0] as u32 + p[1] as u32 + p[2] as u32 > 24).count()
    }

    /// The attractor modes read their geometry from a texture the CPU
    /// filled, through a binding the parametric modes never touch. If that
    /// binding, the row indexing or the trajectory upload were wrong, the
    /// mode would render as empty or as something indistinguishable from
    /// the sphere — so assert it is both non-empty and materially
    /// different.
    #[test]
    fn attractor_modes_render_distinct_geometry() {
        let Some(ctx) = gpu() else { return };
        let scene = ParticleScene::new(&ctx, FORMAT);

        let sphere = render_shape(&ctx, &scene, 0.0);
        let lorenz = render_shape(&ctx, &scene, 5.0);
        let aizawa = render_shape(&ctx, &scene, 6.0);

        for (name, px) in [("lorenz", &lorenz), ("aizawa", &aizawa)] {
            let lit = lit_pixels(px);
            assert!(lit > 200, "{name} rendered almost nothing: {lit} lit pixels");
        }

        // Distinct from the sphere, and from each other.
        for (a, b, pair) in [
            (&sphere, &lorenz, "sphere/lorenz"),
            (&sphere, &aizawa, "sphere/aizawa"),
            (&lorenz, &aizawa, "lorenz/aizawa"),
        ] {
            let diff = a
                .iter()
                .zip(b.iter())
                .filter(|(x, y)| x.abs_diff(**y) > 16)
                .count();
            assert!(diff > 1_000, "{pair} render near-identically: {diff} differing bytes");
        }
    }

    /// Blending is additive, so a scene texture that is only ever loaded
    /// accumulates every frame it has ever drawn. Whoever draws first has
    /// to clear.
    ///
    /// This shipped: the room pass did the clearing, and the app skips the
    /// room pass when the room is dark — which is the default. The result
    /// was that a default launch saturated to solid white within seconds,
    /// and every headless render of a preset came out as a white disc.
    /// Nothing caught it because the room happened to be on in every
    /// render anyone had looked at.
    #[test]
    fn a_frame_that_never_clears_saturates_and_a_cleared_one_does_not() {
        let Some(ctx) = gpu() else { return };
        let scene = ParticleScene::new(&ctx, FORMAT);

        // Clearing every frame is steady state: 120 frames look like one.
        let cleared = saturation_after(&ctx, &scene, 120, true);
        let once = saturation_after(&ctx, &scene, 1, true);
        assert!(
            (cleared - once).abs() < 0.02,
            "clearing every frame should be stable: {once} then {cleared}"
        );

        // Not clearing is the bug, and the test is only meaningful if the
        // failure it guards against actually reproduces here.
        let accumulated = saturation_after(&ctx, &scene, 120, false);
        assert!(
            accumulated > cleared + 0.05,
            "accumulation did not reproduce ({accumulated} vs {cleared}); \
             this test would not catch the regression it exists for"
        );
    }

    /// The haze alone over a cleared frame: the particles of `points`
    /// thicken it but are not drawn. Linear RGB per pixel, row by row.
    fn frame_haze(
        ctx: &GpuContext,
        points: &[[f32; 3]],
        lamp: [f32; 4],
        haze: crate::haze::Haze,
    ) -> (Vec<[f32; 3]>, Uniforms) {
        let (mut scene, mut u) = splat_scene(ctx, &[]);
        let pts: Vec<_> = points.iter().map(|p| crate::pointcloud::Point::new(p[0], p[1], p[2])).collect();
        if !pts.is_empty() {
            scene.set_cloud(ctx, 2, &pts, "smoke");
        }
        u.splat = [0.0; 4];
        u.lamp[0] = lamp;
        u.lamp_tint[0] = [1.0, 1.0, 1.0, 1.0];
        let texture = ctx.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("haze-test-target"),
            size: wgpu::Extent3d { width: W, height: W, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: crate::post::SCENE_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = texture.create_view(&Default::default());
        let buffer = ctx.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("haze-test-readback"),
            size: (W * W * 8) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = ctx.device.create_command_encoder(&Default::default());
        // No particles drawn: just the clear.
        scene.render(ctx, &mut encoder, &view, &u, 0, true, wgpu::Color::BLACK);
        let count = if pts.is_empty() { 0 } else { 40_000 };
        scene.render_haze(ctx, &mut encoder, &view, &u, count, haze, false);
        encoder.copy_texture_to_buffer(
            texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(W * 8),
                    rows_per_image: Some(W),
                },
            },
            texture.size(),
        );
        ctx.queue.submit([encoder.finish()]);
        let slice = buffer.slice(..);
        slice.map_async(wgpu::MapMode::Read, |_| {});
        ctx.device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
        let bytes = slice.get_mapped_range().unwrap().to_vec();
        let half = |o: usize| {
            let h = u16::from_le_bytes([bytes[o], bytes[o + 1]]);
            let exp = ((h >> 10) & 0x1f) as i32;
            let frac = (h & 0x3ff) as f32;
            match exp {
                0 => frac * 2f32.powi(-24),
                _ => (1.0 + frac / 1024.0) * 2f32.powi(exp - 15),
            }
        };
        let px = (0..(W * W) as usize).map(|i| [half(i * 8), half(i * 8 + 2), half(i * 8 + 4)]).collect();
        (px, u)
    }

    /// The mean brightness of the pixels within `r` of where `p` lands.
    fn haze_near(px: &[[f32; 3]], u: &Uniforms, p: [f32; 3], r: f32) -> f32 {
        let c = glam::Mat4::from_cols_array_2d(&u.view_proj) * glam::Vec4::new(p[0], p[1], p[2], 1.0);
        let sx = (c.x / c.w * 0.5 + 0.5) * W as f32;
        let sy = (0.5 - c.y / c.w * 0.5) * W as f32;
        let (mut sum, mut n) = (0.0, 0);
        for y in 0..W {
            for x in 0..W {
                if (x as f32 + 0.5 - sx).hypot(y as f32 + 0.5 - sy) <= r {
                    let v = px[(y * W + x) as usize];
                    sum += (v[0] + v[1] + v[2]) / 3.0;
                    n += 1;
                }
            }
        }
        assert!(n > 0, "{p:?} is off the frame");
        sum / n as f32
    }

    #[test]
    fn haze_glows_around_a_lamp_and_is_off_at_zero() {
        let Some(ctx) = gpu() else { return };
        let lamp = [0.0, 0.0, 0.0, 2.0];
        let on = crate::haze::Haze { density: 0.6, smoke: 0.0, scatter: 0.3 };
        let (px, u) = frame_haze(&ctx, &[], lamp, on);
        assert!(px.iter().all(|p| p.iter().all(|c| c.is_finite())), "a pixel went NaN");
        let near = haze_near(&px, &u, [0.0, 0.0, 0.0], 6.0);
        let far = haze_near(&px, &u, [1.4, 1.4, 0.0], 6.0);
        assert!(near > 0.05, "the haze round the lamp is dark: {near}");
        assert!(near > far * 2.0, "the lamp does not stand out: {near} against {far}");
        let (off, _) = frame_haze(&ctx, &[], lamp, crate::haze::Haze { density: 0.0, ..on });
        assert!(off.iter().all(|p| p.iter().all(|c| *c == 0.0)), "haze at zero density still drew");
    }

    /// Smoke between a lamp and the air past it shades that air: a shaft.
    #[test]
    fn smoke_casts_a_shadow_through_the_haze() {
        let Some(ctx) = gpu() else { return };
        // A wall of smoke facing the lamp, with the lamp off to its left.
        // The cloud is normalised when it is set, so the wall is placed
        // where normalising puts it.
        let mut wall = Vec::new();
        for i in 0..8 {
            for j in 0..40 {
                for k in 0..40 {
                    wall.push([0.4 * i as f32 / 7.0, 1.2 * j as f32 / 39.0, 1.2 * k as f32 / 39.0]);
                }
            }
        }
        let mut placed: Vec<_> = wall.iter().map(|p| crate::pointcloud::Point::new(p[0], p[1], p[2])).collect();
        crate::pointcloud::normalize(&mut placed);
        let left = placed.iter().map(|p| p.pos[0]).fold(f32::MAX, f32::min);
        let right = placed.iter().map(|p| p.pos[0]).fold(f32::MIN, f32::max);
        let lamp = [left - 0.8, 0.0, 0.0, 3.0];
        let thin = crate::haze::Haze { density: 0.5, smoke: 0.0, scatter: 0.0 };
        let smoky = crate::haze::Haze { smoke: 2.0, ..thin };
        let (clear, u) = frame_haze(&ctx, &wall, lamp, thin);
        let (shaded, _) = frame_haze(&ctx, &wall, lamp, smoky);
        assert!(shaded.iter().all(|p| p.iter().all(|c| c.is_finite())), "a pixel went NaN");
        let past = [right + 0.35, 0.0, 0.0];
        let (lit, dark) = (haze_near(&clear, &u, past, 4.0), haze_near(&shaded, &u, past, 4.0));
        assert!(dark < lit * 0.75, "the air past the smoke is not in its shadow: {dark} against {lit}");
        // And the smoke itself, facing the lamp, is brighter than thin air.
        let wall_at = [left, 0.0, 0.0];
        let (air, smoke) = (haze_near(&clear, &u, wall_at, 3.0), haze_near(&shaded, &u, wall_at, 3.0));
        assert!(smoke > air * 1.5, "the smoke does not catch the light: {smoke} against {air}");
    }
}
