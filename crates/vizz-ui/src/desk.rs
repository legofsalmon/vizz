//! The one arrangement every screen shares: the picture, large and whole,
//! with everything else round it.
//!
//! The controls used to float over the picture in a window of their own,
//! so the part of it you were changing was the part you could not see. Now
//! the picture has its place, the looks sit under it as pictures, and the
//! controls of the look on screen are beside it.

use egui::vec2;

use crate::panel::{PanelActions, PanelState};
use crate::performance::{self, PerformanceActions, Tiles};
use vizz_design::{ink, radius, space, surface, text};

/// Under this, the picture and the controls cannot stand side by side with
/// either of them any use, and they stack instead.
pub(crate) const SIDE_BY_SIDE: f32 = 820.0;
/// The controls' column. Wide enough for a name, a slider, its number and
/// its marks.
const CONTROLS_W: f32 = 372.0;
/// Below this there is no room for a row of pictures and a list of controls,
/// and the controls are what a cramped window is open for.
pub(crate) const STRIP_MIN_H: f32 = 560.0;
/// The looks' tiles, the same on both screens.
pub(crate) const TILE: egui::Vec2 = vec2(128.0, 72.0);

/// Which of the two screens is up.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum View {
    Build,
    Play,
}

/// Build or Play, in the same place on both. Returns the other one when it
/// is pressed.
pub(crate) fn view_switch(ui: &mut egui::Ui, now: View) -> Option<View> {
    let mut to = None;
    egui::Frame::NONE.fill(surface::WELL).corner_radius(radius::CONTROL).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            for (view, name, hint) in [
                (View::Build, "Build", "make and change a look  (P)"),
                (View::Play, "Play", "play your looks at a show  (P)"),
            ] {
                let on = view == now;
                let word = egui::RichText::new(name).size(text::BODY);
                let button = egui::Button::selectable(on, word).min_size(vec2(56.0, 24.0));
                let pressed = ui.add(button).on_hover_text(hint);
                if pressed.clicked() && !on {
                    to = Some(view);
                }
            }
        });
    });
    to
}

/// Where the picture was last drawn, for what is said over it.
fn picture_id() -> egui::Id {
    egui::Id::new("picture-rect")
}

/// Anchor something to the picture rather than to the window, so that a
/// notice never lands on the controls or the looks. The window is what is
/// left when the picture fills it.
pub(crate) fn over_picture(
    area: egui::Area,
    ctx: &egui::Context,
    align: egui::Align2,
    offset: [f32; 2],
) -> egui::Area {
    match ctx.data(|d| d.get_temp::<egui::Rect>(picture_id())) {
        Some(at) => area.pivot(align).fixed_pos(align.pos_in_rect(&at) + offset.into()),
        None => area.anchor(align, offset),
    }
}

pub(crate) fn has_picture(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp::<egui::Rect>(picture_id())).is_some()
}

/// The picture is not in a place of its own this frame.
pub(crate) fn no_picture(ctx: &egui::Context) {
    ctx.data_mut(|d| d.remove::<egui::Rect>(picture_id()));
}

pub(crate) fn ground(fill: egui::Color32) -> egui::Frame {
    egui::Frame::NONE.fill(fill).inner_margin(egui::Margin::same(space::SECTION as i8))
}

/// The column beside the picture. One panel for both screens, so the width
/// it was dragged to in one is its width in the other.
pub(crate) fn controls_column(screen: egui::Rect) -> egui::Panel {
    egui::Panel::right("desk-controls")
        .resizable(true)
        .default_size(CONTROLS_W)
        .size_range(300.0..=(screen.width() * 0.5).max(300.0))
}

/// Lay the window out: `top` along it, `controls` beside the picture or
/// under it, and the looks beneath the picture.
pub(crate) fn lay_out(
    ctx: &egui::Context,
    state: &PanelState,
    actions: &mut PanelActions,
    top: impl FnOnce(&mut egui::Ui, &mut PanelActions),
    controls: impl FnOnce(&mut egui::Ui, &mut PanelActions),
) {
    let screen = ctx.input(|i| i.raw.screen_rect).unwrap_or_else(|| ctx.content_rect());
    let mut root = egui::Ui::new(
        ctx.clone(),
        egui::Id::new("desk"),
        egui::UiBuilder::new().layer_id(egui::LayerId::background()).max_rect(screen),
    );
    egui::Panel::top("desk-top")
        .frame(ground(surface::BASE))
        .show(&mut root, |ui| top(ui, actions));
    let strip = |ui: &mut egui::Ui, actions: &mut PanelActions| {
        if screen.height() >= STRIP_MIN_H {
            egui::Panel::bottom("desk-looks")
                .frame(ground(surface::BASE))
                .show(ui, |ui| looks(ui, state, actions));
        }
    };
    if screen.width() >= SIDE_BY_SIDE {
        controls_column(screen)
            .frame(ground(surface::BASE))
            .show(&mut root, |ui| {
                spot(ui, crate::guide::Spot::Controls);
                controls(ui, actions);
            });
        strip(&mut root, actions);
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(surface::GROOVE))
            .show(&mut root, |ui| picture(ui, state.picture.map(|p| p.0), state.picture_aspect()));
        return;
    }
    // One above the other: the picture whole at the top, and never so tall
    // that the controls under it are a slit.
    let tall = (screen.width() / state.picture_aspect()).min(screen.height() * 0.32);
    egui::Panel::top("desk-picture")
        .frame(egui::Frame::NONE.fill(surface::GROOVE))
        .exact_size(tall)
        .show(&mut root, |ui| picture(ui, state.picture.map(|p| p.0), state.picture_aspect()));
    if screen.height() >= STRIP_MIN_H {
        egui::Panel::top("desk-looks-under")
            .frame(ground(surface::BASE))
            .show(&mut root, |ui| looks(ui, state, actions));
    }
    egui::CentralPanel::default()
        .frame(ground(surface::BASE))
        .show(&mut root, |ui| {
            spot(ui, crate::guide::Spot::Controls);
            controls(ui, actions);
        });
}

/// Say where a part of the screen is, for the first steps to point at.
fn spot(ui: &egui::Ui, spot: crate::guide::Spot) {
    crate::guide::here(ui.ctx(), spot, ui.max_rect().expand(space::SECTION));
}

pub(crate) fn picture(ui: &mut egui::Ui, texture: Option<egui::TextureId>, aspect: f32) {
    let room = ui.available_rect_before_wrap();
    let at = performance::letterbox(room, aspect);
    if let Some(texture) = texture {
        ui.painter().image(
            texture,
            at,
            egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
            egui::Color32::WHITE,
        );
    }
    ui.data_mut(|d| d.insert_temp(picture_id(), room));
    ui.allocate_rect(room, egui::Sense::hover());
}

/// The looks, as pictures in a row, and the field that saves the one on
/// screen among them.
fn looks(ui: &mut egui::Ui, state: &PanelState, actions: &mut PanelActions) {
    let top = ui.next_widget_position().y;
    ui.horizontal_wrapped(|ui| {
        ui.label(egui::RichText::new("Looks").size(text::BODY).strong().color(ink::PRIMARY));
        ui.add_space(space::INSET);
        crate::panel::save_look(ui, state, actions);
    });
    ui.add_space(space::GAP);
    let mut asked = PerformanceActions::default();
    let tiles = Tiles {
        midi: &state.midi,
        current: state.preset_current,
        thumb_revision: state.thumb_revision,
        pads: &state.grid.names,
        size: TILE,
        hint: "open",
    };
    look_tiles(ui, &tiles, &state.presets, &mut asked);
        if let Some(slot) = asked.preset_slot {
            actions.preset_load = state.presets.get(slot as usize - 1).map(|p| p.name.clone());
        }
        if let Some(name) = asked.preset_rename_start {
            crate::panel::begin_rename(ui.ctx(), name);
        }
        if asked.preset_rephoto.is_some() {
            actions.preset_rephoto = asked.preset_rephoto;
        }
        if asked.preset_delete.is_some() {
            actions.preset_delete = asked.preset_delete;
        }
        if asked.grid.assign.is_some() {
            actions.grid.assign = asked.grid.assign;
        }
        if asked.set_learn_target.is_some() {
            actions.set_learn_target = asked.set_learn_target;
        }
        if asked.clear_slot_binding.is_some() {
            actions.clear_slot_binding = asked.clear_slot_binding;
        }
    let mut at = ui.min_rect();
    at.min.y = top;
    crate::guide::here(ui.ctx(), crate::guide::Spot::Looks, at.expand(space::INSET));
}

/// One row of looks, scrolled to the one that has just come up.
pub(crate) fn look_tiles(
    ui: &mut egui::Ui,
    tiles: &Tiles<'_>,
    looks: &[crate::PresetEntry],
    asked: &mut PerformanceActions,
) {
    let shown = egui::Id::new("desk-look-shown");
    let arrived = ui.data(|d| d.get_temp::<Option<usize>>(shown)) != Some(tiles.current);
    ui.data_mut(|d| d.insert_temp(shown, tiles.current));
    // A wheel over a row that only goes sideways means sideways.
    let before = ui.style().always_scroll_the_only_direction;
    ui.style_mut().always_scroll_the_only_direction = true;
    egui::ScrollArea::horizontal().id_salt("desk-looks").auto_shrink([false, true]).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = space::INSET;
            // Grouped by what each was built on. The number stays the look's
            // own: it is what a key and a MIDI button address.
            let mut group = None;
            for i in crate::by_source(looks) {
                let look = &looks[i];
                let source = look.source.as_deref().unwrap_or("other");
                if group != Some(source) {
                    if group.replace(source).is_some() {
                        ui.add_space(space::INSET);
                    }
                    ui.label(egui::RichText::new(source).size(text::CAPTION).color(ink::TERTIARY));
                }
                let family = performance::entry_family(look);
                let tile = performance::preset_tile(ui, tiles, asked, i, look, family);
                if arrived && tiles.current == Some(i + 1) {
                    tile.scroll_to_me(None);
                }
            }
        });
    });
    ui.style_mut().always_scroll_the_only_direction = before;
}

#[cfg(test)]
mod tests {
    use super::*;

    /// At every size a window is likely to be, the picture has a place of
    /// its own: big enough to judge, whole, and under nothing.
    #[test]
    fn the_picture_is_whole_at_every_size() {
        let registry = vizz_params::ParamRegistry::builder().build();
        for (w, h) in [(1920.0, 1080.0), (1280.0, 720.0), (1000.0, 1900.0), (820.0, 560.0), (460.0, 900.0), (390.0, 844.0)] {
            let ctx = egui::Context::default();
            for _ in 0..4 {
                ctx.begin_pass(egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(w, h))),
                    ..Default::default()
                });
                let _ = crate::panel::draw(
                    &ctx,
                    &registry,
                    &PanelState::default(),
                    &mut vizz_mod::ModEngine::with_defaults(),
                    &mut Default::default(),
                );
                let _ = ctx.end_pass();
            }
            let room: egui::Rect = ctx.data(|d| d.get_temp(picture_id())).expect("a picture");
            let at = performance::letterbox(room, 16.0 / 9.0);
            let share = at.width() / w;
            assert!(share > 0.5 && at.height() > 180.0, "{w}x{h}: a picture of {at:?}");
            assert!(egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(w, h)).contains_rect(at));
        }
    }
}
