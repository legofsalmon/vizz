//! One frame's draw order, shared by the window, the headless run and the
//! test that holds the control rules to the picture (`needs.rs`).
//!
//! The order is part of what the controls mean: which pass is skipped, and
//! what covers what, is why some of them do nothing in some looks. Written
//! once so a rule checked against one path is true of the others.

use vizz_render::GpuContext;
use vizz_render::output::OutputTarget;
use vizz_render::particles::ParticleScene;
use vizz_render::post::PostChain;
use vizz_render::room::Room;
use vizz_render::vector::VectorScene;

use crate::engine::FrameInputs;

/// The passes that hold no state from frame to frame.
#[derive(Clone, Copy)]
pub struct Passes<'a> {
    pub room: &'a Room,
    /// Built for the scene's format: the stack behind the particles.
    pub vector: &'a VectorScene,
    /// Built for the output's format: the stack printed over the frame.
    pub vector_print: &'a VectorScene,
}

/// Draw one frame into `output`, everything but the licence mark.
pub fn frame(
    ctx: &GpuContext,
    encoder: &mut wgpu::CommandEncoder,
    passes: Passes,
    scene: &mut ParticleScene,
    post: &mut PostChain,
    output: &OutputTarget,
    mut inputs: FrameInputs,
) {
    // The vector stack paints first when any layer is on — the whole
    // page including the paper colour, so it takes over the clear.
    // Skipped entirely otherwise, which keeps the no-layers frame
    // byte-identical to one rendered before vector layers existed.
    if inputs.vector_active {
        inputs.vector.bg[3] = output.height as f32;
    }
    // Scene placement: behind the particles, inside the feedback chain.
    // Print placement skips this and draws after post below.
    let vector_in_scene = inputs.vector_active && !inputs.vector_print;
    if vector_in_scene {
        passes.vector.render(ctx, encoder, &post.scene_view, &inputs.vector);
    }
    // Room next: it clears when nothing painted before it, and the
    // particles then add on top. Skipped entirely when dark, since it is
    // off by default and drawing invisible lines is wasted work. The
    // surface mode draws the room itself, as walls rather than lines, in
    // the same depth-tested pass as the cloud.
    if inputs.room_visible && !inputs.surface {
        passes.room.render(
            ctx,
            encoder,
            &post.scene_view,
            &inputs.room,
            output.height,
            inputs.background,
            !vector_in_scene,
        );
    }
    if inputs.surface {
        scene.render_surface(
            ctx,
            encoder,
            &post.scene_view,
            &inputs.uniforms,
            inputs.count,
            !vector_in_scene,
            inputs.background,
            inputs.walls(),
            inputs.solid,
            inputs.ink,
            inputs.liquid,
        );
    } else if inputs.splat {
        scene.render_splats(
            ctx,
            encoder,
            &post.scene_view,
            &inputs.uniforms,
            inputs.count,
            !inputs.room_visible && !vector_in_scene,
            inputs.background,
        );
    } else {
        scene.render(
            ctx,
            encoder,
            &post.scene_view,
            &inputs.uniforms,
            inputs.count,
            !inputs.room_visible && !vector_in_scene,
            inputs.background,
        );
    }
    // Over either mode: lines between the nearest particles.
    if let Some(plexus) = inputs.plexus {
        scene.render_plexus(ctx, encoder, &post.scene_view, &inputs.uniforms, inputs.count, plexus);
    }
    // Last over the scene, so it hazes everything drawn before it.
    if let Some(haze) = inputs.haze {
        scene.render_haze(
            ctx,
            encoder,
            &post.scene_view,
            &inputs.uniforms,
            inputs.count,
            haze,
            inputs.surface,
        );
    }
    post.render(ctx, encoder, &output.view, &inputs.post);
    // Print placement: the stack replaces the finished frame, drawn at
    // the output format so no tone-map shoulder or feedback ever touches
    // the ink. The particles and punch gestures deliberately do not reach
    // it — layering wants scene placement.
    if inputs.vector_active && inputs.vector_print {
        passes.vector_print.render(ctx, encoder, &output.view, &inputs.vector);
    }
}
