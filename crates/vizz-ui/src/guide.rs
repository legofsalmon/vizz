//! The first minute: four things to do, one at a time, on the picture.
//!
//! Each step is done by doing it, not by reading it, so the card is gone as
//! soon as the hand has learned the thing. It shows on the first launch and
//! never again unless it is asked for.

use crate::history::EditsView;
use crate::panel::{PanelActions, PanelState};
use vizz_design::{ink, space, surface, text};

/// What a step points at, by where it was last drawn.
#[derive(Debug, Clone, Copy, PartialEq, Hash)]
pub(crate) enum Spot {
    Looks,
    Controls,
    Send,
}

fn spot_id(spot: Spot) -> egui::Id {
    egui::Id::new(("guide-spot", spot))
}

/// Remember where something a step points at is.
pub(crate) fn here(ctx: &egui::Context, spot: Spot, at: egui::Rect) {
    ctx.data_mut(|d| d.insert_temp(spot_id(spot), at));
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Step {
    Look,
    Music,
    Change,
    Send,
}

const STEPS: [Step; 4] = [Step::Look, Step::Music, Step::Change, Step::Send];

/// The guide, while it is up.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Guide {
    step: usize,
    /// The look that was up when the guide opened, so the one the app
    /// starts with is not taken for a choice.
    look: Option<Option<usize>>,
    /// How many changes there were when "change one thing" began.
    changes: Option<Option<String>>,
    /// The step last drawn.
    led: Option<Step>,
}

impl Guide {
    pub(crate) fn start() -> Self {
        Guide { step: 0, look: None, changes: None, led: None }
    }

    /// Move on from anything that has now been done. False once there is
    /// nothing left.
    pub(crate) fn watch(&mut self, state: &PanelState, sending: bool) -> bool {
        match STEPS.get(self.step) {
            Some(Step::Look) => {
                let first = *self.look.get_or_insert(state.preset_current);
                if state.preset_current.is_some() && state.preset_current != first {
                    self.step += 1;
                }
            }
            Some(Step::Music) if state.audio.connected && state.audio.reacting => self.step += 1,
            Some(Step::Change) => {
                let now = changed(&state.edits);
                let first = self.changes.get_or_insert_with(|| now.clone());
                if now.is_some() && now != *first {
                    self.step += 1;
                }
            }
            Some(Step::Send) if sending => self.step += 1,
            _ => {}
        }
        self.step < STEPS.len()
    }

    /// Draw the step. False when the guide is finished with.
    pub(crate) fn draw(
        &mut self,
        ctx: &egui::Context,
        state: &PanelState,
        actions: &mut PanelActions,
    ) -> bool {
        let Some(step) = STEPS.get(self.step).copied() else { return false };
        // Choosing an input left the settings up, and the sliders this
        // points at are the look's.
        if step == Step::Change && self.led != Some(step) {
            ctx.data_mut(|d| d.insert_temp(crate::panel::setup_id(), false));
        }
        self.led = Some(step);
        let hearing = state.audio.device.as_deref().filter(|_| state.audio.connected);
        let (title, words, spot) = match step {
            Step::Look => {
                ("Pick a look", "Each one is a finished picture. Press any of them.".into(), Some(Spot::Looks))
            }
            Step::Music => (
                "Let it hear the music",
                match hearing {
                    Some(name) => format!("vizz is listening to {name}. Let the picture move with it."),
                    None => "Choose a microphone or a line in. Without one, the picture keeps its own beat.".into(),
                },
                None,
            ),
            Step::Change => (
                "Change one thing",
                "Drag any slider and watch the picture. Undo takes it back.".into(),
                Some(Spot::Controls),
            ),
            Step::Send => (
                "Send it out",
                "To a projector, or into another app. It is here whenever you are ready.".into(),
                Some(Spot::Send),
            ),
        };
        if let Some(at) = spot.and_then(|s| ctx.data(|d| d.get_temp::<egui::Rect>(spot_id(s)))) {
            ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("guide-ring")))
                .rect_stroke(
                    at.shrink(1.0),
                    vizz_design::radius::CONTROL,
                    egui::Stroke::new(2.0, vizz_design::state::CURRENT),
                    egui::StrokeKind::Inside,
                );
        }
        let mut up = true;
        let area = egui::Area::new(egui::Id::new("guide"));
        crate::desk::over_picture(area, ctx, egui::Align2::CENTER_BOTTOM, [0.0, -14.0])
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                egui::Frame::NONE
                    .fill(surface::RAISED)
                    .stroke(egui::Stroke::new(1.0, surface::EDGE))
                    .inner_margin(egui::Margin::same(space::SECTION as i8))
                    .corner_radius(vizz_design::radius::SHEET)
                    .show(ui, |ui| {
                        ui.set_width((ctx.content_rect().width() - 48.0).min(340.0));
                        ui.label(
                            egui::RichText::new(format!("Step {} of {}", self.step + 1, STEPS.len()))
                                .size(text::CAPTION)
                                .color(ink::TERTIARY),
                        );
                        ui.label(egui::RichText::new(title).size(text::BANNER).strong());
                        ui.label(egui::RichText::new(words).size(text::BODY));
                        ui.add_space(space::GAP);
                        ui.horizontal(|ui| {
                            if step == Step::Music {
                                if hearing.is_some() {
                                    if ui.button("Move with the music").clicked() {
                                        actions.audio.react = Some(true);
                                    }
                                } else if ui.button("Choose an input").clicked() {
                                    crate::panel::open_setup(ctx, crate::panel::SETUP_AUDIO);
                                }
                                if ui.button("Keep its own beat").clicked() {
                                    self.step += 1;
                                }
                            }
                            let last = step == Step::Send;
                            if ui.button(if last { "Finish" } else { "Skip the guide" }).clicked() {
                                up = false;
                            }
                        });
                    });
            });
        up
    }
}

/// Something that differs after every change, and only then.
fn changed(edits: &EditsView) -> Option<String> {
    edits.undo.as_ref().map(|what| format!("{what} {:?}", edits.look))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each step waits for the thing it asks for, and takes only that.
    #[test]
    fn a_step_is_done_by_doing_it() {
        let mut guide = Guide::start();
        // The look vizz opened with is not a choice.
        let mut state = PanelState { preset_current: Some(1), ..Default::default() };
        assert!(guide.watch(&state, false) && guide.watch(&state, false));
        assert_eq!(guide.step, 0);
        state.preset_current = Some(4);
        guide.watch(&state, false);
        assert_eq!(guide.step, 1);

        state.audio.connected = true;
        guide.watch(&state, false);
        assert_eq!(guide.step, 1, "an input that nothing listens to is half of it");
        state.audio.reacting = true;
        guide.watch(&state, false);
        assert_eq!(guide.step, 2);

        // Opening the look can be undone, and is not the change asked for.
        state.edits.undo = Some("opening Stage".into());
        guide.watch(&state, false);
        assert_eq!(guide.step, 2);
        state.edits.undo = Some("Shape, Twist".into());
        guide.watch(&state, false);
        assert_eq!(guide.step, 3);

        assert!(guide.watch(&state, false));
        assert!(!guide.watch(&state, true), "sending is the last of it");
    }
}
