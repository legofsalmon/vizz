//! Sending the picture somewhere: every way out of the app in one place,
//! and the licence question at the moment it matters.
//!
//! The ways out used to be spread over a switch in a folded section, a
//! function key and a launch flag, and the licence stood in front of the
//! picture instead of in front of the door.

use crate::panel::{PanelActions, PanelState};
use vizz_design::{ink, space, text};

/// The door, in the top line of both screens. True when pressed.
pub(crate) fn button(ui: &mut egui::Ui) -> bool {
    let door = ui
        .button(egui::RichText::new("Send out").size(text::BODY))
        .on_hover_text("to a projector, or into another app");
    crate::guide::here(ui.ctx(), crate::guide::Spot::Send, door.rect);
    door.clicked()
}

/// One way out: what it is, who it reaches, and the control for it.
fn way(ui: &mut egui::Ui, name: &str, reaches: &str, control: impl FnOnce(&mut egui::Ui)) {
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.set_width(WORDS_W.min(ui.available_width() * 0.7));
            ui.label(egui::RichText::new(name).size(text::BODY).strong());
            let words = egui::RichText::new(reaches).size(text::LABEL).color(ink::SECONDARY);
            ui.add(egui::Label::new(words).wrap());
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), control);
    });
    ui.add_space(space::INSET);
}

const WORDS_W: f32 = 270.0;

/// The output's name as its receivers see it, and whether frames are going.
fn slot<'a>(state: &'a PanelState, kind: &str) -> Option<(&'a str, bool)> {
    state.outputs.iter().find_map(|o| o.name.strip_prefix(kind).map(|name| (name, o.live)))
}

fn said(ui: &mut egui::Ui, live: bool) {
    let (word, colour) = if live {
        ("sending", ink::PRIMARY)
    } else {
        ("not sending", vizz_design::state::WARN)
    };
    ui.label(egui::RichText::new(word).size(text::LABEL).color(colour));
}

/// Where the picture is going now, in one sentence.
fn going(state: &PanelState) -> String {
    let live: Vec<&str> = state
        .outputs
        .iter()
        .filter(|o| o.live)
        .map(|o| match o.name.split(':').next() {
            Some("syphon") => "Syphon",
            Some("ndi") => "NDI",
            Some("st2110") => "ST 2110",
            _ => o.name.as_str(),
        })
        .collect();
    match live.split_last() {
        None => "The picture is only on this screen.".into(),
        Some((one, [])) => format!("The picture is going out over {one}."),
        Some((last, rest)) => {
            format!("The picture is going out over {} and {last}.", rest.join(", "))
        }
    }
}

/// Draw the sheet. `open` goes false when it is closed.
pub(crate) fn sheet(
    ctx: &egui::Context,
    state: &PanelState,
    open: &mut bool,
    actions: &mut PanelActions,
) {
    let locked = state.licence.as_ref().filter(|l| l.locked);
    let mut done = false;
    let room = ctx.content_rect().size() - egui::vec2(24.0, 80.0);
    egui::Window::new("Send out")
        .open(open)
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .max_height(room.y)
        .show(ctx, |ui| {
            ui.set_width(room.x.min(400.0));
            egui::ScrollArea::vertical().show(ui, |ui| {
                if let Some(licence) = locked {
                    ui.label(
                        "Everything works on this screen. To send the picture anywhere else, \
                         or record it, start a trial or enter a licence key.",
                    );
                    ui.add_space(space::GAP);
                    crate::panel::licence_section(ui, licence, &mut actions.licence);
                    ui.separator();
                } else {
                    ui.label(going(state));
                }
                ui.add_space(space::INSET);
                ui.add_enabled_ui(locked.is_none(), |ui| {
                    ways(ui, state, actions, &mut done);
                });
                ui.separator();
                if ui
                    .button("Size and quality…")
                    .on_hover_text("how large the picture is, for everything that receives it")
                    .clicked()
                {
                    crate::panel::open_setup(ui.ctx(), crate::panel::SETUP_OUTPUTS);
                    actions.open_setup = true;
                    done = true;
                }
            });
        });
    if done {
        *open = false;
    }
}

fn ways(ui: &mut egui::Ui, state: &PanelState, actions: &mut PanelActions, done: &mut bool) {
    way(
        ui,
        "Full screen",
        "The picture alone, for a projector or a second display. Esc brings all this back.",
        |ui| {
            let several = state.displays.len() > 1;
            ui.with_layout(egui::Layout::top_down(egui::Align::Max), |ui| {
                for (i, name) in state.displays.iter().enumerate() {
                    let label = if several { name.as_str() } else { "Fill this screen" };
                    if ui.button(label).clicked() {
                        actions.full_screen = Some(i);
                        *done = true;
                    }
                }
            });
        },
    );
    if let Some((name, live)) = slot(state, "syphon:") {
        way(
            ui,
            "Syphon",
            &format!("To Resolume, VDMX or any other app on this Mac. Look for “{name}” there."),
            |ui| said(ui, live),
        );
    }
    let ndi = slot(state, "ndi:");
    let words = match ndi {
        Some((name, true)) => {
            format!("To any machine on this network. Look for “{name}” there.")
        }
        Some((_, false)) => {
            "NDI has not started. It needs the free NDI runtime from ndi.video, and tries \
             again by itself."
                .into()
        }
        None => "To any machine on this network. Needs the free NDI runtime from ndi.video."
            .to_string(),
    };
    way(ui, "NDI", &words, |ui| {
        // Read off the roster rather than carried separately, so the
        // switch can never disagree with what is said beside it.
        let mut on = ndi.is_some();
        if ui.add(vizz_design::controls::Switch::new(&mut on, "send over NDI")).changed() {
            actions.ndi_output = Some(on);
        }
    });
    if let Some((to, live)) = slot(state, "st2110:") {
        way(ui, "ST 2110", &format!("To {to}."), |ui| said(ui, live));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::OutputStatus;

    fn with(outputs: &[(&str, bool)]) -> PanelState {
        PanelState {
            outputs: outputs
                .iter()
                .map(|(name, live)| OutputStatus { name: (*name).into(), live: *live })
                .collect(),
            ..Default::default()
        }
    }

    /// Only what frames are really going to is said to be receiving them.
    #[test]
    fn it_says_where_the_picture_is_going() {
        assert_eq!(going(&with(&[])), "The picture is only on this screen.");
        assert_eq!(going(&with(&[("ndi:vizz", false)])), "The picture is only on this screen.");
        assert_eq!(
            going(&with(&[("syphon:vizz", true), ("ndi:vizz", true)])),
            "The picture is going out over Syphon and NDI."
        );
    }
}
