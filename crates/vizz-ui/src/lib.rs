//! The vizz control panel: an egui overlay on the preview window.
//!
//! The GUI is a control-thread citizen like OSC — it writes parameter
//! targets into the shared [`ParamRegistry`] and reads health snapshots,
//! and has no privileged access to the renderer. Its draw happens inside
//! the same frame's command encoder, so it costs one extra render pass
//! and never introduces a synchronisation point.

pub mod graph_view;
pub mod help;
pub mod notices;
pub mod grid_view;
pub mod panel;
pub mod theme;
pub mod performance;
pub mod project_bar;
pub mod history;
mod desk;
mod guide;
mod send;
mod reasons;
pub mod stages;
pub mod thumbs;
mod renderer;

/// Exposed for the offscreen panel-preview example; the app uses [`Gui`].
pub use renderer::EguiRenderer as EguiRendererForPreview;

use anyhow::Result;
use vizz_params::ParamRegistry;
use winit::event::WindowEvent;
use winit::window::Window;

pub use graph_view::GraphView;
pub use performance::{PerformanceActions, PerformanceState};
/// Re-exported so callers can name a colour without depending on
/// egui directly — the app already speaks to the UI through this crate.
pub use egui::Color32;

pub use panel::{
    UpdateView, LicenceActions, LicenceView,
    AudioEdits, AudioView, LiveCloudStatus, MidiView, OutputSetup, OutputStatus, PanelActions,
    PanelState, PresetEntry, RecordSetup, RecordingView, VideoSources, VideoStatus,
};

/// Exposed for the offscreen preview, so the overlay is reviewed through
/// the same code the app runs rather than a copy of it.
pub fn draw_shortcuts_for_preview(ctx: &egui::Context, open: &mut bool) {
    shortcuts_overlay(ctx, open);
}

/// As above, for the quit confirmation — which appears over a running set
/// and so is worth looking at rather than only reasoning about.
pub fn draw_quit_prompt_for_preview(ctx: &egui::Context) {
    quit_prompt(ctx);
}

/// And the armed-learn banner, same reasoning.
pub fn draw_learn_banner_for_preview(ctx: &egui::Context, label: &str) {
    learn_banner(ctx, label);
}

/// Keyboard shortcuts, on screen rather than only in the README.
///
/// A shortcut nobody can discover is a shortcut nobody uses, and the
/// number keys in particular are the difference between presets being
/// playable and being a menu.
/// True when the first steps were asked for again.
fn shortcuts_overlay(ctx: &egui::Context, open: &mut bool) -> bool {
    let mut again = false;
    egui::Window::new("shortcuts")
        .open(open)
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .show(ctx, |ui| {
            for (key, what) in [
                ("1 – 9, 0", "fire preset slot 1–10"),
                ("Space", "flash — white out while held · shift latches"),
                ("S · B · F · I", "strobe · black · freeze · invert while held · shift latches"),
                ("Tab", "clear everything but the picture, and bring it back"),
                ("G", "modulation canvas"),
                ("P", "Build or Play"),
                ("V", "watch the output — the controls stand aside (Play)"),
                ("T", "tap the tempo — three taps set it"),
                ("/", "find a control"),
                ("Ctrl/⌘ Z", "undo your last change · with shift, redo it"),
                ("?", "this list"),
                ("F11", "fullscreen"),
                ("Esc", "quit — twice, to mean it · in fullscreen the first Esc only leaves it"),
            ] {
                ui.horizontal(|ui| {
                    ui.add_sized(
                        [96.0, 18.0],
                        egui::Label::new(egui::RichText::new(key).strong().monospace()),
                    );
                    ui.label(what);
                });
            }
            ui.separator();
            // The mouse carries as many gestures as the keyboard, and they
            // were harder to find: none of these appeared anywhere but the
            // README (or nowhere at all) until this block.
            for (gesture, what) in [
                ("right-click", "reset a slider · menus on pads, presets, decks, punches and the canvas"),
                ("shift-click", "latch a punch button until the next click"),
                ("double-click", "rename a pad"),
                ("scroll", "zoom the modulation canvas"),
                ("Delete", "remove the selected canvas node"),
                ("drop a file", "a photo or a scan becomes the shape"),
            ] {
                ui.horizontal(|ui| {
                    ui.add_sized(
                        [96.0, 18.0],
                        egui::Label::new(egui::RichText::new(gesture).strong().monospace()),
                    );
                    ui.label(what);
                });
            }
            ui.separator();
            again = ui.button("Show the first steps again").clicked();
        });
    again
}

/// "Press Escape again to quit."
///
/// Escape used to quit on the first press. On a laptop driving a projector
/// that is one stray keystroke — a hand on the wrong part of the keyboard,
/// a habit from dismissing something — between a running set and a black
/// screen with no way back. Nothing else in the app is destructive on one
/// key, and this was the most destructive thing in it.
///
/// Drawn centre-screen and drawn *whatever else is hidden*, because the
/// press it answers is one that would otherwise have ended the show.
fn quit_prompt(ctx: &egui::Context) {
    egui::Area::new(egui::Id::new("quit-prompt"))
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .order(egui::Order::Foreground)
        .show(ctx, |ui| {
            egui::Frame::NONE
                .fill(vizz_design::feedback::DANGER_BED)
                .stroke(egui::Stroke::new(1.0, vizz_design::feedback::DANGER_EDGE))
                .inner_margin(egui::Margin::symmetric(22, 16))
                .corner_radius(vizz_design::radius::SHEET)
                .show(ui, |ui| {
                    ui.label(
                        egui::RichText::new("press Esc again to quit")
                            .size(20.0)
                            .color(vizz_design::feedback::ON_DANGER),
                    );
                    ui.label(
                        egui::RichText::new("any other key carries on")
                            .size(13.0)
                            .color(vizz_design::feedback::ON_DANGER_DIM),
                    );
                });
        });
}

/// The armed-learn banner: a mode this global deserves an indicator this
/// global.
///
/// An armed learn binds the next control that moves, whichever screen is
/// up and whichever device sends it — armed from the panel, it survived
/// switching to the performance layout, hiding everything, even the
/// controller being unplugged and replugged, all with no on-screen sign
/// anywhere. The first stray knob touch then bound itself to the waiting
/// parameter. Returns true when clicked, which cancels the learn.
fn learn_banner(ctx: &egui::Context, label: &str) -> bool {
    let mut clicked = false;
    let area = egui::Area::new(egui::Id::new("learn-banner"));
    desk::over_picture(area, ctx, egui::Align2::CENTER_BOTTOM, [0.0, -14.0])
        .order(egui::Order::Foreground)
        .show(ctx, |ui| {
            let r = egui::Frame::NONE
                .fill(vizz_design::feedback::LEARN_BED)
                .stroke(egui::Stroke::new(1.0, theme::LEARN))
                .inner_margin(egui::Margin::symmetric(14, 8))
                .corner_radius(6.0)
                .show(ui, |ui| {
                    ui.label(
                        egui::RichText::new(format!(
                            "MIDI learn armed: the next knob or button you move or press binds to {label} — click to cancel"
                        ))
                        .size(13.0)
                        .color(vizz_design::feedback::ON_LEARN_BED),
                    );
                })
                .response
                .interact(egui::Sense::click());
            clicked = r.clicked();
        });
    clicked
}

/// How many frame times the sparkline keeps.
const HISTORY: usize = 240;

/// How long a button must be held before it is worth remarking on.
///
/// Bounded by what a person actually does, not by what is possible: a
/// fader held for thirty seconds is a real gesture and says nothing, one
/// held for five minutes is not.
const STUCK_AFTER: std::time::Duration = std::time::Duration::from_secs(300);

/// What egui has been told is held down, and for how long.
///
/// A lost release is the one input failure that does not announce
/// itself. egui decides "is the button down" from the stream of window
/// events; miss a release and it goes on believing the button is held,
/// so the next pointer move keeps dragging — or keeps extending a text
/// selection — with nothing on screen to say why, and nothing in the log
/// either.
///
/// Kept as its own type rather than three fields on [`Gui`] because
/// `Gui` needs a real window and a GPU device to exist, and this is the
/// part with the logic in it. Here it can be driven by actual
/// `WindowEvent`s in a test.
#[derive(Default)]
struct PointerWatch {
    held: Vec<egui::PointerButton>,
    /// When the oldest of them went down.
    since: Option<std::time::Instant>,
    /// Whether this hold has already been remarked on. Once, not once a
    /// frame.
    warned: bool,
}

impl PointerWatch {
    /// Count a window event that *was forwarded to egui*.
    ///
    /// Only forwarded events, deliberately. A press the gate swallowed
    /// never reached egui, so it cannot have left egui stuck, and
    /// synthesising a release for it later would be inventing input
    /// nobody made.
    fn note(&mut self, event: &WindowEvent) {
        let WindowEvent::MouseInput { state, button, .. } = event else {
            return;
        };
        // Mirrors egui-winit's own mapping, which is private.
        let button = match button {
            winit::event::MouseButton::Left => egui::PointerButton::Primary,
            winit::event::MouseButton::Right => egui::PointerButton::Secondary,
            winit::event::MouseButton::Middle => egui::PointerButton::Middle,
            winit::event::MouseButton::Back => egui::PointerButton::Extra1,
            winit::event::MouseButton::Forward => egui::PointerButton::Extra2,
            winit::event::MouseButton::Other(_) => return,
        };
        if state.is_pressed() {
            if !self.held.contains(&button) {
                self.held.push(button);
            }
            self.since.get_or_insert_with(std::time::Instant::now);
        } else {
            self.held.retain(|b| *b != button);
            if self.held.is_empty() {
                self.since = None;
                self.warned = false;
            }
        }
    }

    fn any_held(&self) -> bool {
        !self.held.is_empty()
    }

    /// Everything believed held, cleared. Empty when nothing is.
    fn take(&mut self) -> Vec<egui::PointerButton> {
        self.since = None;
        self.warned = false;
        std::mem::take(&mut self.held)
    }

    /// How long the hold has lasted, once past `limit` — and only the
    /// first time, so a genuinely stuck pointer says so once rather than
    /// sixty times a second for the rest of the night.
    fn stuck(&mut self, limit: std::time::Duration) -> Option<(std::time::Duration, Vec<egui::PointerButton>)> {
        if self.warned || self.held.is_empty() {
            return None;
        }
        let held_for = self.since?.elapsed();
        if held_for < limit {
            return None;
        }
        self.warned = true;
        Some((held_for, self.held.clone()))
    }
}

/// The five punch gestures, in the order the performance row draws them.
///
/// Each has a key as well as a button, handled in the shell so it works
/// whatever screen is up — including the window sizes at which the row
/// itself has stood down for want of room. Space is the flash; the other
/// four go by their initial, because mnemonic beats row order when a hand
/// is reaching for BLACK without looking.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Punch {
    Flash,
    Strobe,
    Black,
    Freeze,
    Invert,
}

impl Punch {
    pub const ALL: [Punch; 5] =
        [Punch::Flash, Punch::Strobe, Punch::Black, Punch::Freeze, Punch::Invert];

    /// The parameter the gesture writes.
    pub fn addr(self) -> &'static str {
        match self {
            Punch::Flash => "/punch/flash",
            Punch::Strobe => "/punch/strobe",
            Punch::Black => "/punch/black",
            Punch::Freeze => "/punch/freeze",
            Punch::Invert => "/punch/invert",
        }
    }

    /// Which punch a key is, if it is one. Case-insensitive, like G and
    /// P: Caps Lock must not be able to disarm a blackout.
    fn from_key(key: &winit::keyboard::Key) -> Option<Punch> {
        use winit::keyboard::{Key, NamedKey};
        match key.as_ref() {
            Key::Named(NamedKey::Space) => Some(Punch::Flash),
            Key::Character(c) if c.eq_ignore_ascii_case("s") => Some(Punch::Strobe),
            Key::Character(c) if c.eq_ignore_ascii_case("b") => Some(Punch::Black),
            Key::Character(c) if c.eq_ignore_ascii_case("f") => Some(Punch::Freeze),
            Key::Character(c) if c.eq_ignore_ascii_case("i") => Some(Punch::Invert),
            _ => None,
        }
    }
}

/// Where each look is drawn, as its place in the list: those built on the
/// same thing together, in the order that thing first appears, and the ones
/// that do not say at the end.
pub(crate) fn by_source(presets: &[PresetEntry]) -> Vec<usize> {
    let first = |i: usize| {
        let source = presets[i].source.as_deref();
        let at = presets.iter().position(|p| p.source.as_deref() == source);
        (source.is_none(), at)
    };
    let mut order: Vec<usize> = (0..presets.len()).collect();
    order.sort_by_cached_key(|&i| first(i));
    order
}

/// Something to do to the edits so far.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Asked {
    Undo,
    Redo,
    PutBack,
}

pub struct Gui {
    ctx: egui::Context,
    state: egui_winit::State,
    renderer: renderer::EguiRenderer,
    /// The master output, registered for drawing inside the layout.
    /// `None` until the app hands it over.
    output_texture: Option<egui::TextureId>,
    /// The master's aspect, so the picture can be letterboxed into
    /// whatever rect the layout gives it rather than stretched.
    output_aspect: f32,
    /// Toggled with Tab. Hidden by default is wrong for a first run — you
    /// would not know the panel exists — so it starts visible.
    pub visible: bool,
    /// The node canvas, in its own window. Off by default: patching is an
    /// editing activity, and a live set should not open onto it.
    pub graph_open: bool,
    /// Performance layout: faders and status, nothing else. Off by
    /// default — you arrive wanting to build a look, not play one.
    pub performance: bool,
    /// Keyboard-shortcut overlay, toggled with `?`. Shortcuts that are
    /// only in the README are shortcuts nobody uses.
    pub shortcuts_open: bool,
    /// Escape has been pressed once and is waiting for a second press.
    /// Owned by the app, which holds the timer; this is just told.
    pub quit_armed: bool,
    /// `/` was pressed; the panel focuses its filter next frame.
    pub focus_filter: bool,
    /// A number key was pressed: fire this preset slot.
    pub preset_key: Option<u32>,
    /// Undoing or redoing the opening of a look moved the mark back to
    /// this one, or to none. Taken by the app like `preset_key`.
    pub look_mark: Option<Option<String>>,
    edits: history::History,
    /// Undo or redo was asked for, by key or button; done in [`Self::tick`]
    /// so it is never mistaken for an edit made while drawing.
    asked: Option<Asked>,
    /// The pad a scene was last seen heading for or resting on.
    scene_seen: Option<usize>,
    /// Punch keys that went down or came up this frame — (which,
    /// engaged). Taken by the app like `preset_key`, so there is one path
    /// writing the parameter whether it came from a key, a note or the
    /// button. Held state is tracked here so a release is only reported
    /// for a press this handler saw — a space typed into a text field
    /// must not end as a flash release.
    pub punch_keys: Vec<(Punch, bool)>,
    /// The first steps, while they are up. See [`Self::welcome`].
    guide: Option<guide::Guide>,
    /// The "Send out" sheet is up.
    pub send_open: bool,
    /// The first steps were just finished or skipped, so the app can
    /// remember it. Taken by the app like `preset_key`.
    pub welcome_dismissed: bool,
    /// The performance layout was just entered or left, so the app can
    /// remember which screen to open on. Taken by the app.
    pub face_changed: bool,
    /// "More" is open on Play.
    pub stage_more: bool,
    /// T was pressed: one tap of the tempo. Taken by the app, which
    /// raises /tempo/tap exactly as a note would.
    pub tap_key: bool,
    /// What a key is holding down, per punch, and whether shift latched
    /// it. A latched punch survives the key coming up and the window
    /// losing focus; the next plain press of its key releases it, as a
    /// plain click releases a latched button.
    punch_held: [Option<bool>; 5],
    /// What egui has been told is held down. See [`PointerWatch`].
    pointer: PointerWatch,
    graph_view: graph_view::GraphView,
    macros: vizz_mod::perform::Macros,
    /// Slider working ranges, loaded once and saved when they change.
    ranges: vizz_mod::ranges::Ranges,
    /// Ask the after-a-crash question, about this many waiting reports.
    /// Set by the app once the show is restored; cleared when answered.
    pub crash_prompt: Option<usize>,
    /// The answer, taken by the app like `preset_key`.
    pub crash_answer: Option<help::CrashAnswer>,
    /// On-screen notices — the channel runtime failures report through.
    notices: notices::Notices,
    history: Vec<f32>,
}

/// egui's fonts, with its monospace face as the last resort for text.
///
/// The proportional family is Ubuntu Light and two emoji fonts, and none
/// of the three has an arrow: `→` and `▸` drew as a missing-glyph box in
/// "taller window → …", "kick → size" and "panel ▸ audio ▸ …". Hack,
/// already loaded for monospace, has both, so it goes on the end of the
/// proportional list: a character Ubuntu has is still drawn in Ubuntu,
/// and one it lacks is drawn at all.
pub fn font_definitions() -> egui::FontDefinitions {
    let mut fonts = egui::FontDefinitions::default();
    if let Some(list) = fonts.families.get_mut(&egui::FontFamily::Proportional)
        && !list.iter().any(|name| name == "Hack")
    {
        list.push("Hack".to_owned());
    }
    fonts
}

impl Gui {
    pub fn new(window: &Window, device: &wgpu::Device, target_format: wgpu::TextureFormat) -> Self {
        let ctx = egui::Context::default();
        vizz_design::look::apply(&ctx);
        ctx.set_fonts(font_definitions());
        let state = egui_winit::State::new(
            ctx.clone(),
            egui::ViewportId::ROOT,
            window,
            Some(window.scale_factor() as f32),
            None,
            // Keep atlases within what the adapter accepts.
            Some(device.limits().max_texture_dimension_2d as usize),
        );
        Self {
            ctx,
            state,
            renderer: renderer::EguiRenderer::new(device, target_format),
            output_texture: None,
            output_aspect: 16.0 / 9.0,
            visible: true,
            graph_open: false,
            performance: false,
            shortcuts_open: false,
            quit_armed: false,
            focus_filter: false,
            preset_key: None,
            look_mark: None,
            edits: Default::default(),
            asked: None,
            scene_seen: None,
            punch_keys: Vec::new(),
            guide: None,
            send_open: false,
            welcome_dismissed: false,
            face_changed: false,
            stage_more: false,
            tap_key: false,
            punch_held: [None; 5],
            pointer: PointerWatch::default(),
            graph_view: graph_view::GraphView::default(),
            macros: vizz_mod::perform::Macros::load(),
            ranges: vizz_mod::ranges::Ranges::load(),
            crash_prompt: None,
            crash_answer: None,
            notices: notices::Notices::default(),
            history: Vec::with_capacity(HISTORY),
        }
    }

    /// Something worked and is worth confirming on screen.
    /// The modulation canvas view, for persisting across launches. The
    /// canvas forgetting where you were — pan, zoom, the patch's name —
    /// made every launch start with a scavenger hunt.
    /// Hand over the master texture so the performance layout can draw
    /// the picture rather than leave a hole in its scrim.
    ///
    /// A hole shows whatever part of the full-window render falls behind
    /// it, which is a crop of the output and not a view of it — fine
    /// when the opening is most of the window, wrong the moment the
    /// picture shares the screen with anything.
    ///
    /// Called on creation and resize, not per frame.
    pub fn set_output_texture(
        &mut self,
        device: &wgpu::Device,
        view: &wgpu::TextureView,
        width: u32,
        height: u32,
    ) {
        // A user id, so it cannot collide with the ids egui allocates
        // for its own font and image textures.
        let id = egui::TextureId::User(1);
        self.renderer.set_external(device, id, view);
        self.output_texture = Some(id);
        self.output_aspect = if height > 0 {
            width as f32 / height as f32
        } else {
            16.0 / 9.0
        };
    }

    /// Move the panel onto a new GPU device, after the old one was lost.
    ///
    /// Only the renderer belongs to the device. What the panel remembers —
    /// open sections, typed text, notices, the canvas — is in the egui
    /// context and carries over, which is the point of not building a new
    /// `Gui`.
    ///
    /// egui uploads its font atlas once and then sends only changes, so a
    /// new renderer is handed the whole atlas here or every glyph would
    /// draw from a texture it does not have. The preset pictures are the
    /// only other textures egui holds; they are forgotten, and decode and
    /// upload again as their tiles are drawn. The master output is
    /// re-registered by the caller through [`Gui::set_output_texture`].
    pub fn replace_renderer(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        target_format: wgpu::TextureFormat,
    ) {
        self.renderer = renderer::EguiRenderer::new(device, target_format);
        self.output_texture = None;
        // Before the first pass there is no atlas yet, and the first pass
        // sends all of it anyway.
        if self.ctx.cumulative_pass_nr() > 0 {
            let atlas = self.ctx.fonts(|f| f.image());
            let delta = egui::TexturesDelta {
                // The atlas's own options — see `TextureAtlas::texture_options`.
                set: vec![(
                    egui::TextureId::default(),
                    egui::epaint::ImageDelta::full(atlas, egui::TextureOptions::LINEAR),
                )],
                free: Vec::new(),
            };
            self.renderer.update_textures(device, queue, &delta);
        }
        thumbs::forget(&self.ctx);
    }

    pub fn graph_view_memory(&self) -> graph_view::ViewMemory {
        self.graph_view.memory()
    }

    /// Restore a persisted canvas view. Sanitised inside — see
    /// [`GraphView::restore`].
    pub fn restore_graph_view(&mut self, m: graph_view::ViewMemory) {
        self.graph_view.restore(m);
    }

    pub fn notify_info(&mut self, text: impl Into<String>) {
        self.notices.info(text);
    }

    /// Something failed. This is the loud path: it draws whatever else is
    /// hidden, because a save failing with the panel closed is precisely
    /// the case a log line was silently eating.
    pub fn notify_error(&mut self, text: impl Into<String>) {
        self.notices.error(text);
    }

    /// Will `render` put anything on screen this frame?
    ///
    /// Asked *before* building the state to hand it, because gathering
    /// that state is not free — a health snapshot, the preset listing,
    /// both grids resolved, the MIDI map cloned, one float per parameter —
    /// and `render` returning early after all of it had been assembled
    /// meant paying for a panel nobody could see. Which is the state a set
    /// is actually played in.
    /// Re-read what this crate holds on behalf of a show, after the open
    /// one changed.
    ///
    /// The slider ranges and the fader layout live here rather than in the
    /// app, so the app cannot reload them itself — and both are per-show
    /// files. Leaving them would carry one show's fader assignments into
    /// the next, and then write them there at the first drag.
    pub fn adopt_show(&mut self) {
        self.ranges = vizz_mod::ranges::Ranges::load();
        self.macros = vizz_mod::perform::Macros::load();
        self.graph_view.adopt_show();
    }

    pub fn will_draw(&self) -> bool {
        self.visible
            || self.graph_open
            || self.performance
            || self.shortcuts_open
            || self.send_open
            || self.quit_armed
            || self.crash_prompt.is_some()
            || !self.notices.is_empty()
    }

    /// Feed a window event to egui. Returns `true` if egui consumed it,
    /// in which case the caller should not act on it (so dragging a
    /// slider does not also trigger app shortcuts).
    pub fn on_window_event(&mut self, window: &Window, event: &WindowEvent) -> bool {
        // Escape shuts what is open before it means leave or quit.
        if self.send_open
            && let WindowEvent::KeyboardInput { event, .. } = event
            && event.state.is_pressed()
            && event.logical_key == winit::keyboard::Key::Named(winit::keyboard::NamedKey::Escape)
        {
            self.send_open = false;
            return true;
        }
        // Tab is ours whenever nothing is being typed into: the panel
        // must be dismissible even while egui has mouse focus. While a
        // text field IS focused, Tab goes to egui as the focus-next it
        // means there — it used to hide the entire panel mid-way through
        // typing a preset name.
        if let WindowEvent::KeyboardInput { event, .. } = event
            && event.state.is_pressed()
            && !event.repeat
            && event.logical_key == winit::keyboard::Key::Named(winit::keyboard::NamedKey::Tab)
            && !self.ctx.egui_wants_keyboard_input()
        {
            self.visible = !self.visible;
            if !self.visible {
                self.drop_text_focus();
            }
            return true;
        }
        // The punch keys. Press and release both matter — these are the
        // held gestures on the keyboard — so they are handled before the
        // pressed-only block below. Shift on the press latches, exactly
        // as shift-click does on the button, and the next plain press
        // releases it.
        if let WindowEvent::KeyboardInput { event, .. } = event
            && let Some(punch) = Punch::from_key(&event.logical_key)
        {
            let slot = punch as usize;
            if event.state.is_pressed()
                && !event.repeat
                && !self.ctx.egui_wants_keyboard_input()
            {
                match self.punch_held[slot] {
                    Some(true) => {
                        self.punch_held[slot] = None;
                        self.set_row_latch(punch, false);
                        self.punch_keys.push((punch, false));
                    }
                    Some(false) => {}
                    None => {
                        let latch = self.ctx.input(|i| i.modifiers.shift);
                        self.punch_held[slot] = Some(latch);
                        if latch {
                            self.set_row_latch(punch, true);
                        }
                        self.punch_keys.push((punch, true));
                    }
                }
                return true;
            }
            if !event.state.is_pressed() && self.punch_held[slot] == Some(false) {
                self.punch_held[slot] = None;
                self.punch_keys.push((punch, false));
                return true;
            }
        }
        // Pressed once, not held: a key repeat is the OS saying the same
        // thing again, and a toggle that toggles on every repeat flickers
        // the screen it is on and, for Escape, quits the show.
        if let WindowEvent::KeyboardInput { event, .. } = event
            && event.state.is_pressed()
            && !event.repeat
            && !self.ctx.egui_wants_keyboard_input()
        {
            match event.logical_key.as_ref() {
                // Case-insensitive: the ? overlay advertises these as "G"
                // and "P", and Caps Lock — or a Shift held for something
                // else — used to silently kill both.
                winit::keyboard::Key::Character(c) if c.eq_ignore_ascii_case("g") => {
                    self.graph_open = !self.graph_open;
                    return true;
                }
                // Shift is the way forward again; Ctrl Y is Windows's.
                winit::keyboard::Key::Character(c)
                    if self.command_held() && c.eq_ignore_ascii_case("z") =>
                {
                    let redo = self.state.egui_input().modifiers.shift;
                    self.asked = Some(if redo { Asked::Redo } else { Asked::Undo });
                    return true;
                }
                winit::keyboard::Key::Character(c)
                    if self.command_held() && c.eq_ignore_ascii_case("y") =>
                {
                    self.asked = Some(Asked::Redo);
                    return true;
                }
                winit::keyboard::Key::Character(c) if c.eq_ignore_ascii_case("t") => {
                    self.tap_key = true;
                    return true;
                }
                winit::keyboard::Key::Character(c) if c.eq_ignore_ascii_case("p") => {
                    self.performance = !self.performance;
                    self.face_changed = true;
                    if !self.performance {
                        self.drop_text_focus();
                    }
                    return true;
                }
                // `/` jumps to the parameter filter, as it does in every
                // other searchable list. Consumed here so the character
                // does not also land in the field it just focused.
                winit::keyboard::Key::Character("/") => {
                    self.visible = true;
                    self.focus_filter = true;
                    return true;
                }
                winit::keyboard::Key::Character("?") => {
                    self.shortcuts_open = !self.shortcuts_open;
                    return true;
                }
                // Number keys fire preset slots. This is the reason to
                // have presets at all during a set: one keystroke, no
                // pointer, no looking away from the output.
                winit::keyboard::Key::Character(d)
                    if d.len() == 1 && d.as_bytes()[0].is_ascii_digit() =>
                {
                    let n = d.as_bytes()[0] - b'0';
                    // 1..9 are slots 1..9; 0 is slot 10, matching how the
                    // row reads left to right.
                    self.preset_key = Some(if n == 0 { 10 } else { n as u32 });
                    return true;
                }
                _ => {}
            }
        }
        // Leaving the app ends any drag. The release will be delivered to
        // whatever took focus, not to us, so egui has to be told or it
        // keeps believing the button is held.
        if matches!(event, WindowEvent::Focused(false)) {
            self.release_held("the window lost focus");
            // The keys too: switching away with Space down used to leave
            // the output white with no key held anywhere. A latched punch
            // is the exception — a blackout somebody chose to keep has to
            // survive the window losing focus.
            for punch in Punch::ALL {
                if self.punch_held[punch as usize] == Some(false) {
                    self.punch_held[punch as usize] = None;
                    self.punch_keys.push((punch, false));
                }
            }
        }
        // A breadcrumb, deliberately not an action: dragging a fader past
        // the bottom of the window is normal and must keep working, so
        // the pointer leaving is not on its own a reason to end a drag.
        // But if a stuck pointer is ever reported, this line in the log
        // says whether it left first.
        if matches!(event, WindowEvent::CursorLeft { .. }) && self.pointer.any_held() {
            log::debug!("pointer left the window holding {:?}", self.pointer.held);
        }
        // Events flow to egui whenever anything is on screen — not only
        // when the *panel* is. Gating this on `visible` alone meant Tab
        // silently killed all mouse input to the performance layout and
        // the modulation canvas while both kept drawing: every pad,
        // fader and node looked live and responded to nothing.
        if !self.will_draw() {
            // The gate is shut, so the release is about to be dropped on
            // the floor. Every toggle in `will_draw` can flip while a
            // button is down — Tab, P, G and Escape are all one keystroke
            // mid-drag, and a notice expiring on its timer needs no
            // keystroke at all — and egui would resume, whenever
            // something came back on screen, still holding the button.
            self.release_held("the interface stopped taking events");
            return false;
        }
        self.pointer.note(event);
        self.state.on_window_event(window, event).consumed
    }

    /// Ctrl, or the Mac's command key.
    fn command_held(&self) -> bool {
        self.state.egui_input().modifiers.command
    }

    /// Start the first steps.
    pub fn welcome(&mut self) {
        self.guide = Some(guide::Guide::start());
    }

    fn end_guide(&mut self) {
        self.guide = None;
        self.welcome_dismissed = true;
    }

    /// The window holds the picture and none of the controls, which is how
    /// it looks on a projector.
    pub fn picture_alone(&self) -> bool {
        if self.performance { performance::peeking(&self.ctx) } else { !self.visible }
    }

    /// Put the controls away and leave the picture.
    fn stand_aside(&mut self) {
        self.performance = false;
        self.visible = false;
        self.graph_open = false;
        self.drop_text_focus();
    }

    /// Bring the controls back.
    pub fn come_back(&mut self) {
        self.visible = true;
    }

    /// Keep the performance row's latch pip in step with a key latch, so
    /// a blackout latched from the keyboard reads LATCHED on its button
    /// too, and a plain click on that button releases it.
    fn set_row_latch(&self, punch: Punch, latched: bool) {
        let id = egui::Id::new(("punch-latch", punch.addr()));
        self.ctx.data_mut(|d| d.insert_temp(id, latched));
    }

    /// Tell egui every button it thinks is down has come up.
    ///
    /// Called only where the release provably cannot arrive — focus gone,
    /// or the event gate shut. Not on the pointer merely leaving the
    /// window: a drag that continues outside is an ordinary gesture, and
    /// cancelling it there would break dragging a fader past the edge to
    /// reach the bottom of its travel.
    ///
    /// The events are queued on the pending `RawInput`, so they are
    /// delivered on the next pass even if that pass is some seconds away
    /// — which is exactly the case when the gate shut.
    fn release_held(&mut self, why: &str) {
        let held = self.pointer.take();
        if held.is_empty() {
            return;
        }
        log::warn!(
            "pointer release could not reach the interface ({why}) — \
             reporting {held:?} as up so nothing is left dragging"
        );
        let pos = self.ctx.pointer_latest_pos().unwrap_or_default();
        let modifiers = self.ctx.input(|i| i.modifiers);
        let input = self.state.egui_input_mut();
        for button in held {
            input.events.push(egui::Event::PointerButton {
                pos,
                button,
                pressed: false,
                modifiers,
            });
        }
        input.events.push(egui::Event::PointerGone);
    }

    /// Say something when a button has been held implausibly long.
    ///
    /// The point is to catch a stuck pointer *in the act*. Reconstructing
    /// one afterwards means asking somebody what they were doing several
    /// minutes ago, which is how this bug has stayed open: nobody can
    /// remember whether the cursor left the window.
    fn check_stuck_pointer(&mut self) {
        if let Some((held_for, buttons)) = self.pointer.stuck(STUCK_AFTER) {
            log::warn!(
                "the interface has thought {buttons:?} was held down for {:.0}s — \
                 if the pointer is stuck, this is why; please report it with \
                 what you were doing",
                held_for.as_secs_f32()
            );
        }
    }

    /// Take keyboard focus away from whatever text field holds it.
    ///
    /// Called when the screen that field lives on goes away. A field left
    /// focused behind a hidden panel kept `egui_wants_keyboard_input`
    /// true, which silently disabled the number keys and every letter
    /// shortcut — with nothing on screen to say why.
    fn drop_text_focus(&mut self) {
        if let Some(id) = self.ctx.memory(|m| m.focused()) {
            self.ctx.memory_mut(|m| m.surrender_focus(id));
        }
    }

    /// Record a frame time for the sparkline.
    pub fn push_frame_time(&mut self, ms: f32) {
        if self.history.len() == HISTORY {
            self.history.remove(0);
        }
        self.history.push(ms);
    }

    /// Once a frame, whether or not anything of ours is on screen: a
    /// control that "Show me" is moving has to be put back even if the
    /// panel was hidden halfway.
    pub fn tick(&mut self, registry: &ParamRegistry) {
        reasons::tick(&self.ctx, registry);
        if self.asked.is_some() {
            reasons::stop(&self.ctx, registry);
        }
        match self.asked.take() {
            Some(Asked::PutBack) => {
                if let Some(name) = self.edits.put_back(registry) {
                    self.notices.latest(format!("{name} is back as it was"));
                }
            }
            Some(way) => {
                let (did, moved) = if way == Asked::Undo {
                    ("undid", self.edits.undo(registry))
                } else {
                    ("redid", self.edits.redo(registry))
                };
                if let Some(moved) = moved {
                    self.notices.latest(format!("{did} {}", moved.label));
                    if let Some(id) = moved.only {
                        reasons::show(&self.ctx, id);
                    }
                    if moved.look.is_some() {
                        self.look_mark = moved.look;
                    }
                }
            }
            None => {}
        }
        self.edits.settle(self.standing(registry));
    }

    /// Where every control stands. One being shown off still belongs where
    /// it was.
    fn standing(&self, registry: &ParamRegistry) -> Vec<f32> {
        let mut now = history::values(registry);
        if let Some((id, was, _)) = reasons::sweeping(&self.ctx) {
            now[id.index()] = was;
        }
        now
    }

    /// A look was opened or saved, by any route.
    pub fn look_opened(&mut self, registry: &ParamRegistry, name: &str) {
        self.edits.opened(registry, name);
    }

    /// A look has a new name, and it may be the one on screen.
    pub fn look_renamed(&mut self, from: &str, to: &str) {
        self.edits.renamed(from, to);
    }

    /// Run something a press on the panel asked the app to do, so that it
    /// can be undone like what the panel does itself.
    pub fn as_a_step(&mut self, registry: &ParamRegistry, f: impl FnOnce()) {
        let before = history::values(registry);
        f();
        self.edits.drawn(registry, &before, false);
    }

    /// Add what the sheet and the guide asked for to what the screen did.
    fn take_in(&mut self, aside: PanelActions, actions: &mut PanelActions) {
        self.send_open |= actions.open_send;
        if aside.open_setup {
            self.performance = false;
            self.visible = true;
        }
        if aside.full_screen.is_some() {
            self.stand_aside();
            actions.full_screen = aside.full_screen;
        }
        actions.ndi_output = aside.ndi_output.or(actions.ndi_output);
        actions.audio.react = aside.audio.react.or(actions.audio.react);
        let mine = aside.licence;
        let theirs = &mut actions.licence;
        theirs.activate = mine.activate.or(theirs.activate.take());
        theirs.trial = mine.trial.or(theirs.trial.take());
        theirs.offline_token = mine.offline_token.or(theirs.offline_token.take());
        theirs.check_in |= mine.check_in;
        theirs.release |= mine.release;
    }

    /// The screens are drawn: keep what they did to the controls.
    fn keep_edits(&mut self, registry: &ParamRegistry, mut before: Vec<f32>) {
        // Taking hold of a control while it is being shown off is a change
        // from where it was, not from wherever the show had got to.
        if let Some((id, was, last)) = reasons::sweeping(&self.ctx)
            && registry.target(id) != last
        {
            before[id.index()] = was;
        }
        let holding = self.ctx.input(|i| i.pointer.any_down());
        self.edits.drawn(registry, &before, holding);
    }

    /// Draw the panel into `target` within the current frame's encoder.
    #[allow(clippy::too_many_arguments)]
    pub fn render(
        &mut self,
        window: &Window,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        registry: &ParamRegistry,
        mut state: PanelState,
        modulation: &mut vizz_mod::ModEngine,
        size_px: [u32; 2],
    ) -> Result<PanelActions> {
        // The shortcut list counts as something to draw. Leaving it out
        // meant `?` did nothing with everything hidden — which is exactly
        // the moment you press it, having forgotten how to get the panel
        // back.
        // Callers are expected to check `will_draw` and skip assembling
        // the state entirely; this stays as the backstop that keeps the
        // two from disagreeing.
        if !self.will_draw() {
            return Ok(PanelActions::default());
        }
        state.frame_times_ms = self.history.clone();
        state.focus_filter = std::mem::take(&mut self.focus_filter);
        // A scene on its way in replaces the look, so there is no longer
        // one to count changes from.
        let scene = state.grid.in_flight.map(|(slot, _)| slot).or(state.grid.current);
        if scene.is_some() && scene != self.scene_seen {
            self.edits.left_look();
        }
        self.scene_seen = scene;
        state.picture = self.output_texture.map(|t| (t, self.output_aspect));
        state.edits = self.edits.view(registry, &self.standing(registry));
        let before = history::values(registry);
        self.check_stuck_pointer();

        let input = self.state.take_egui_input(window);
        // begin_pass/end_pass rather than run_ui: the panel builds its own
        // window from the context instead of drawing into a provided Ui.
        self.ctx.begin_pass(input);
        // Before the performance branch, not after: that branch returns
        // early, so an overlay drawn below it never appears in the layout
        // where a shortcut list is most wanted.
        if self.shortcuts_open && shortcuts_overlay(&self.ctx, &mut self.shortcuts_open) {
            self.shortcuts_open = false;
            self.performance = false;
            self.visible = true;
            self.welcome();
        }
        let mut aside = PanelActions::default();
        if self.send_open {
            send::sheet(&self.ctx, &state, &mut self.send_open, &mut aside);
        }
        // Beside the things it points at, so on Build and never over a
        // question or a learn that is waiting for a hand.
        if let Some(guide) = &mut self.guide {
            let mut up = guide.watch(&state, self.send_open);
            let clear = self.visible
                && !self.performance
                && !self.send_open
                && self.crash_prompt.is_none()
                && state.midi.learn_target.is_none();
            if up && clear {
                up = guide.draw(&self.ctx, &state, &mut aside);
            }
            if !up {
                self.end_guide();
            }
        }
        if self.quit_armed {
            quit_prompt(&self.ctx);
        }
        // On every face and whether or not the panel is up: it is asked
        // once, and a question nobody can see is a question never answered.
        if let Some(count) = self.crash_prompt
            && let Some(answer) = help::crash_prompt(&self.ctx, count)
        {
            self.crash_prompt = None;
            self.crash_answer = Some(answer);
        }
        if !self.performance && !self.visible {
            desk::no_picture(&self.ctx);
        }
        drop_hint(&self.ctx);
        self.notices.draw(&self.ctx);
        if self.performance {
            let mut done = self
                .render_performance(window, device, queue, encoder, target, registry, state, modulation, size_px);
            self.keep_edits(registry, before);
            if let Ok(actions) = &mut done {
                self.take_in(aside, actions);
            }
            return done;
        }
        let mut actions = if self.visible {
            panel::draw(&self.ctx, registry, &state, modulation, &mut self.ranges)
        } else {
            PanelActions::default()
        };
        if let Some(target) = &state.midi.learn_target
            && learn_banner(&self.ctx, &target.label)
        {
            actions.set_learn_target = Some(None);
        }
        if actions.ranges_changed && let Err(e) = self.ranges.save() {
            log::error!("could not save slider ranges: {e:#}");
            self.notices.error(format!("could not save the slider ranges: {e}"));
        }
        self.asked = match () {
            _ if actions.undo => Some(Asked::Undo),
            _ if actions.redo => Some(Asked::Redo),
            _ if actions.put_back => Some(Asked::PutBack),
            _ => self.asked,
        };
        self.take_in(aside, &mut actions);
        // The panel's button and the G key take the same door.
        if actions.open_canvas {
            self.graph_open = true;
        }
        if actions.open_performance {
            self.performance = true;
            self.face_changed = true;
            self.drop_text_focus();
        }
        if actions.open_shortcuts {
            self.shortcuts_open = true;
        }
        if self.graph_open {
            let mut open = true;
            // "modulation canvas", not "modulation": the panel already has
            // a section by that name for the LFOs and routes, and the two
            // share nothing but the engine underneath. One word, two
            // unrelated surfaces, is how G "opens the wrong thing".
            egui::Window::new("modulation canvas")
                .open(&mut open)
                .default_pos([420.0, 60.0])
                .default_size([760.0, 520.0])
                .resizable(true)
                .show(&self.ctx, |ui| {
                    self.graph_view.show(ui, &mut modulation.graph, registry);
                });
            self.graph_open = open;
        }
        self.keep_edits(registry, before);
        let output = self.ctx.end_pass();
        self.state
            .handle_platform_output(window, output.platform_output);

        self.renderer.update_textures(device, queue, &output.textures_delta);
        let primitives = self.ctx.tessellate(output.shapes, output.pixels_per_point);
        self.renderer.render(
            device,
            queue,
            encoder,
            target,
            &primitives,
            size_px,
            output.pixels_per_point,
        )?;
        Ok(actions)
    }

    /// The performance layout replaces the panel and canvas entirely
    /// rather than sitting alongside them: its whole value is that nothing
    /// else is competing for the same screen.
    #[allow(clippy::too_many_arguments)]
    fn render_performance(
        &mut self,
        window: &Window,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        registry: &ParamRegistry,
        state: PanelState,
        modulation: &mut vizz_mod::ModEngine,
        size_px: [u32; 2],
    ) -> Result<PanelActions> {
        let health = state.health.as_ref();
        let perf_state = performance::PerformanceState {
            recording: state.recording,
            record_countdown: state.record_countdown,
            outputs: &state.outputs,
            audio: &state.audio,
            fps: health.map(|h| h.fps).unwrap_or(0.0),
            over_budget: health.map(|h| h.over_budget_window_pct > 1.0).unwrap_or(false),
            bpm: state.bpm,
            bar_phase: state.bar_phase,
            presets: &state.presets,
            thumb_revision: state.thumb_revision,
            preset_current: state.preset_current,
            grid: &state.grid,
            // Only shown when the layer is in use.
            gravity: state.gravity_grid.as_ref(),
            midi: &state.midi,
            values: (!state.modulated.is_empty()).then_some(&state.modulated[..]),
            output_texture: self.output_texture,
            output_aspect: self.output_aspect,
            graph: Some(&modulation.graph),
            project: &state.project,
            decks: &state.decks,
            active_deck: state.active_deck,
            follow_columns: state.follow_columns,
            more: self.stage_more,
        };
        let mut perf = performance::draw(&self.ctx, registry, &perf_state, &mut self.macros);
        // The armed-learn banner rides both screens; see the panel path.
        if let Some(target) = &state.midi.learn_target
            && learn_banner(&self.ctx, &target.label)
        {
            perf.set_learn_target = Some(None);
        }
        self.send_open |= perf.open_send;
        if let Some(more) = perf.more {
            self.stage_more = more;
            self.face_changed = true;
        }
        if perf.exit {
            self.performance = false;
            self.face_changed = true;
        }
        // Growing or shrinking the fader set, saved like any other
        // assignment change. Warned about when it costs something: the
        // fader on the end takes its parameter with it, and a set is not
        // a thing to silently edit mid-show.
        if let Some(grew) = perf.fader_count_changed {
            let losing = (!grew).then(|| self.macros.last_assigned().map(str::to_owned)).flatten();
            let changed = if grew { self.macros.grow() } else { self.macros.shrink() };
            if changed {
                if let Some(addr) = losing {
                    self.notices.info(format!("removed the fader holding {addr}"));
                }
                perf.macros_changed = true;
            }
        }
        // Ready-made modulators, applied straight to the graph like the
        // panel's route toggle rather than round-tripped through the
        // app. They *are* graph edits — the shortcut builds the same
        // nodes a hand would — so the canvas is the one place they live.
        if let Some(on) = perf.react.take() {
            let done = vizz_mod::shapes::react(&mut modulation.graph, on);
            self.notices.info(vizz_mod::shapes::react_notice(on, &done));
        }
        if let Some((addr, shape)) = perf.set_mod_shape.take() {
            match shape {
                Some(i) => {
                    vizz_mod::shapes::attach(&mut modulation.graph, i, &addr);
                    self.notices.info(format!(
                        "{} on {addr}",
                        vizz_mod::shapes::SHAPES[i].name
                    ));
                }
                None => {
                    vizz_mod::shapes::detach(&mut modulation.graph, &addr);
                    self.notices.info(format!("modulator off {addr}"));
                }
            }
        }
        if perf.macros_changed && let Err(e) = self.macros.save() {
            self.notices.error(format!("could not save the fader assignments: {e}"));
            log::warn!("could not save macro assignments: {e}");
        }

        let output = self.ctx.end_pass();
        self.state.handle_platform_output(window, output.platform_output);
        self.renderer.update_textures(device, queue, &output.textures_delta);
        let primitives = self.ctx.tessellate(output.shapes, output.pixels_per_point);
        self.renderer.render(
            device,
            queue,
            encoder,
            target,
            &primitives,
            size_px,
            output.pixels_per_point,
        )?;

        // Tap tempo is the one action shared with the panel, so it rides
        // the same path the app already handles.
        let mut actions = PanelActions::default();
        actions.audio.tapped = perf.tapped;
        // The grid on the performance layout drives the same actions the
        // panel's does, so storing a scene mid-set works from either.
        actions.grid = perf.grid;
        actions.gravity = perf.gravity;
        actions.decks = perf.decks;
        actions.project = perf.project;
        // Learn and unbind are handled identically to the panel's, so a
        // controller mapped from the performance layout and one mapped
        // from the parameter list end up in the same map by the same path.
        actions.set_learn_target = perf.set_learn_target;
        actions.clear_binding = perf.clear_binding;
        actions.clear_slot_binding = perf.clear_slot_binding;
        // Photographing a look is the same job wherever it is asked for,
        // so it takes the panel's path rather than growing a second one.
        actions.preset_rephoto = perf.preset_rephoto;
        actions.preset_delete = perf.preset_delete;
        // A rename needs a text field, which a tile cannot hold: the
        // stage hands the name to the panel's field and shows the panel.
        if let Some(name) = perf.preset_rename_start {
            self.performance = false;
            self.face_changed = true;
            panel::begin_rename(&self.ctx, name);
        }
        // The input picked on the stage strip takes the panel's path.
        if let Some(device) = perf.audio_device {
            actions.audio.device = Some(device);
        }
        // Routed through the same one-shot the number keys use, so a
        // click and a keystroke take an identical path to the recall
        // parameter — one way to fire a preset, not two that can drift.
        if let Some(slot) = perf.preset_slot {
            self.preset_key = Some(slot);
        }
        Ok(actions)
    }
}

/// The rim and caption while a file is held over the window. A dragged
/// file used to get nothing until it landed — which is the moment it was
/// too late to learn whether this was the right window, or a file the
/// app could take. The caption says what the drop will do, or why it
/// will do nothing, before the hand lets go.
fn drop_hint(ctx: &egui::Context) {
    let files = ctx.input(|i| i.raw.hovered_files.clone());
    if files.is_empty() {
        return;
    }
    let ext = files
        .iter()
        .filter_map(|f| f.path.as_ref())
        .filter_map(|p| p.extension())
        .filter_map(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .next();
    let caption = match ext.as_deref() {
        Some("ply" | "xyz" | "pts" | "csv" | "obj" | "stl" | "png" | "jpg" | "jpeg") => "drop to load it as a cloud",
        Some("gpl" | "hex" | "txt") => "drop to add the palette",
        Some(_) => {
            "not a file vizz can load — clouds are .ply .xyz .pts .csv .obj .stl .png .jpg, palettes .gpl .hex .txt"
        }
        None => "drop to load — clouds and palettes",
    };
    let rect = ctx.content_rect();
    let p = ctx.layer_painter(egui::LayerId::new(
        egui::Order::Foreground,
        egui::Id::new("drop-hint"),
    ));
    p.rect_stroke(
        rect.shrink(3.0),
        6.0,
        egui::Stroke::new(3.0, theme::CURRENT),
        egui::StrokeKind::Inside,
    );
    let ink = vizz_design::ink::PRIMARY;
    let galley = p.layout_no_wrap(caption.to_string(), egui::FontId::proportional(15.0), ink);
    let size = galley.size() + egui::vec2(28.0, 16.0);
    let card = egui::Rect::from_center_size(
        egui::pos2(rect.center().x, rect.bottom() - 60.0),
        size,
    );
    p.rect_filled(card, 6.0, vizz_design::surface::RAISED);
    p.rect_stroke(card, 6.0, egui::Stroke::new(1.0, theme::CURRENT), egui::StrokeKind::Inside);
    p.galley(card.min + egui::vec2(14.0, 8.0), galley, ink);
}

#[cfg(test)]
mod drop_hint_tests {
    use super::*;

    fn painted(files: Vec<egui::HoveredFile>) -> String {
        let ctx = egui::Context::default();
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::pos2(0.0, 0.0),
                egui::vec2(800.0, 600.0),
            )),
            hovered_files: files,
            ..Default::default()
        };
        ctx.begin_pass(input);
        drop_hint(&ctx);
        let out = ctx.end_pass();
        fn walk(shape: &egui::Shape, out: &mut String) {
            match shape {
                egui::Shape::Text(t) => out.push_str(t.galley.text()),
                egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
                _ => {}
            }
        }
        let mut text = String::new();
        for s in &out.shapes {
            walk(&s.shape, &mut text);
        }
        text
    }

    /// A file held over the window is answered before it lands: a
    /// cloud, a palette, or a refusal with the list — and nothing at all
    /// when nothing is held.
    #[test]
    fn a_hovered_file_gets_a_caption_before_it_lands() {
        let file = |name: &str| egui::HoveredFile { path: Some(name.into()), mime: String::new() };
        assert_eq!(painted(vec![]), "", "a caption with nothing held");
        assert!(painted(vec![file("scan.ply")]).contains("as a cloud"));
        assert!(painted(vec![file("dusk.gpl")]).contains("palette"));
        let refused = painted(vec![file("notes.docx")]);
        assert!(refused.contains("not a file vizz can load"), "{refused}");
        assert!(refused.contains(".ply"), "the refusal should list what is loadable: {refused}");
    }
}

#[cfg(test)]
mod tests {
    /// Every character the UI's own strings use must have a glyph in the
    /// face they are drawn in. Checked against egui's defaults too, so
    /// this fails the day the fallback is dropped rather than passing
    /// because the arrow happened to be somewhere else.
    #[test]
    fn arrows_in_ui_text_have_a_glyph() {
        let has = |fonts: egui::FontDefinitions| {
            let ctx = egui::Context::default();
            ctx.set_fonts(fonts);
            let _ = ctx.run_ui(egui::RawInput::default(), |_| {});
            ctx.fonts_mut(|f| f.has_glyphs(&egui::FontId::proportional(11.0), "→▸—…“”"))
        };
        assert!(!has(egui::FontDefinitions::default()), "egui grew an arrow; the fallback may be unneeded");
        assert!(has(super::font_definitions()), "an arrow in the UI would draw as a box");
    }

    /// Every punch answers to one key, and the letters are the row's
    /// initials whatever the case — Caps Lock must not disarm a blackout.
    /// Nothing else on the keyboard is a punch, so G and P keep their
    /// own meanings.
    #[test]
    fn every_punch_has_a_key_and_the_letters_ignore_case() {
        use super::Punch;
        use winit::keyboard::{Key, NamedKey};
        let key = |c: &str| Key::Character(c.into());
        assert_eq!(Punch::from_key(&Key::Named(NamedKey::Space)), Some(Punch::Flash));
        for (lower, upper, want) in [
            ("s", "S", Punch::Strobe),
            ("b", "B", Punch::Black),
            ("f", "F", Punch::Freeze),
            ("i", "I", Punch::Invert),
        ] {
            assert_eq!(Punch::from_key(&key(lower)), Some(want), "{lower}");
            assert_eq!(Punch::from_key(&key(upper)), Some(want), "{upper}");
        }
        for other in ["g", "p", "v", "1", "/", "?"] {
            assert_eq!(Punch::from_key(&key(other)), None, "{other} is not a punch");
        }
        assert_eq!(Punch::from_key(&Key::Named(NamedKey::Escape)), None);
        // The order the row draws them in, so `punch as usize` indexes
        // the held-state array the way the row reads left to right.
        assert_eq!(Punch::ALL.map(|p| p as usize), [0, 1, 2, 3, 4]);
        assert_eq!(Punch::ALL.map(Punch::addr), [
            "/punch/flash",
            "/punch/strobe",
            "/punch/black",
            "/punch/freeze",
            "/punch/invert",
        ]);
    }

    use super::*;
    use vizz_params::ParamDef;

    /// A release that reaches egui leaves nothing behind.
    ///
    /// The baseline: if this failed, every drag would be reported stuck.
    #[test]
    fn an_ordinary_click_leaves_nothing_held() {
        let mut w = PointerWatch::default();
        w.note(&mouse(winit::event::MouseButton::Left, true));
        assert!(w.any_held());
        w.note(&mouse(winit::event::MouseButton::Left, false));
        assert!(!w.any_held(), "a completed click stayed held");
        assert!(w.take().is_empty());
    }

    /// A release that never arrives is caught and reported as up.
    ///
    /// This is the bug: `will_draw` can go false between the press and
    /// the release — Tab, P, G and Escape are each one keystroke
    /// mid-drag, and a notice expiring on its own timer needs no
    /// keystroke at all — and the release is then dropped before egui
    /// sees it. egui resumes, whenever something comes back on screen,
    /// still holding the button, and the next pointer move carries on
    /// dragging.
    #[test]
    fn a_release_that_never_arrives_is_reported_as_up() {
        let mut w = PointerWatch::default();
        w.note(&mouse(winit::event::MouseButton::Left, true));
        // The gate shuts here. `take` is what the caller sends to egui.
        assert_eq!(w.take(), vec![egui::PointerButton::Primary]);
        assert!(!w.any_held(), "the button was reported up and still held");
        // And the real release, if it ever does arrive, is not a second
        // event — egui has already been told, and telling it twice would
        // read as a click.
        w.note(&mouse(winit::event::MouseButton::Left, false));
        assert!(w.take().is_empty(), "the late release produced a phantom");
    }

    /// A release with no press behind it invents nothing.
    ///
    /// The press may have been swallowed by the gate before egui saw it.
    /// Reporting a release for it would be manufacturing input.
    #[test]
    fn a_release_without_a_press_is_not_invented() {
        let mut w = PointerWatch::default();
        w.note(&mouse(winit::event::MouseButton::Left, false));
        assert!(w.take().is_empty());
    }

    /// Two buttons at once are both accounted for, and independently.
    #[test]
    fn buttons_are_tracked_separately() {
        let mut w = PointerWatch::default();
        w.note(&mouse(winit::event::MouseButton::Left, true));
        w.note(&mouse(winit::event::MouseButton::Right, true));
        w.note(&mouse(winit::event::MouseButton::Left, false));
        assert!(w.any_held(), "releasing one button cleared the other");
        assert_eq!(w.take(), vec![egui::PointerButton::Secondary]);
    }

    /// A long hold is remarked on once, not once a frame.
    ///
    /// `stuck` runs every frame. Warning per frame would put sixty lines
    /// a second in the log for the rest of the night, which is the same
    /// as no log at all.
    #[test]
    fn a_stuck_pointer_is_reported_once() {
        let mut w = PointerWatch::default();
        w.note(&mouse(winit::event::MouseButton::Left, true));
        let zero = std::time::Duration::ZERO;
        let (_, buttons) = w.stuck(zero).expect("a held button was not noticed");
        assert_eq!(buttons, vec![egui::PointerButton::Primary]);
        assert!(w.stuck(zero).is_none(), "it was reported a second time");

        // A fresh hold can be reported again.
        w.note(&mouse(winit::event::MouseButton::Left, false));
        w.note(&mouse(winit::event::MouseButton::Left, true));
        assert!(w.stuck(zero).is_some(), "a new hold was never reported");
    }

    /// Nothing held is never stuck, and a hold inside the limit is not
    /// either — otherwise every ordinary drag would warn.
    #[test]
    fn an_ordinary_drag_is_not_reported_as_stuck() {
        let mut w = PointerWatch::default();
        assert!(w.stuck(std::time::Duration::ZERO).is_none(), "nothing held reported stuck");
        w.note(&mouse(winit::event::MouseButton::Left, true));
        assert!(
            w.stuck(STUCK_AFTER).is_none(),
            "a drag was called stuck before the limit"
        );
    }

    fn mouse(button: winit::event::MouseButton, pressed: bool) -> WindowEvent {
        WindowEvent::MouseInput {
            // A synthetic id: `note` never reads it, and constructing a
            // real one needs a window.
            device_id: winit::event::DeviceId::dummy(),
            state: if pressed {
                winit::event::ElementState::Pressed
            } else {
                winit::event::ElementState::Released
            },
            button,
        }
    }


    fn registry() -> ParamRegistry {
        let mut b = ParamRegistry::builder();
        b.add(ParamDef::new("/particles/count", 0.0, 100.0, 25.0));
        b.add(ParamDef::new("/master/dim", 0.0, 1.0, 1.0));
        b.build()
    }

    /// A stepped parameter must read as its position's name. `mode 5.000`
    /// is legible and still tells you nothing; `mode Lorenz` tells you
    /// what is on screen, which in a dark room is the whole difference.
    #[test]
    fn stepped_parameters_read_as_names_not_numbers() {
        let mut b = ParamRegistry::builder();
        let mode = b.add(
            ParamDef::new("/shape/mode", 0.0, 7.0, 0.0)
                .labels(&["sphere", "torus", "knot", "grid", "shell", "Lorenz", "Aizawa", "cloud"]),
        );
        let reg = b.build();
        reg.set(mode, 5.0);
        let ctx = egui::Context::default();
        let state = PanelState {
            project: "Show 1".into(),
            local_address: Some("192.168.1.42".into()),
            takes_root: None,
            record_countdown: None,
            decks: Vec::new(),
            active_deck: 0,
            follow_columns: None,
            recording: None,
            preset_current: None,
            update_available: None,
            update: None,
            licence: None,
            help: None,
            health: None,
            outputs: Vec::new(),
            frame_times_ms: Vec::new(),
            frame_budget_ms: 16.67,
            midi: MidiView::default(),
            audio: AudioView::default(),
            video: None,
            live_cloud: None,
            video_sources: Default::default(),
            record: Default::default(),
            audio_bands: vizz_audio::default_bands(),
            audio_auto_bpm: false,
            modulated: Vec::new(),
            facts: Vec::new(),
            edits: Default::default(),
            picture: None,
            displays: Vec::new(),
            clouds: Vec::new(),
            palettes: Vec::new(),
            gravity_grid: None,
            output: Default::default(),
            bpm: 120.0,
            presets: Vec::new(),
            thumb_revision: 0,
            focus_filter: false,
            grid: Default::default(),
            expand_sections: true,
            bar_phase: 0.0,
        };
        let text = run_panel(&ctx, &reg, &state);
        assert!(text.contains("Lorenz"), "stepped value not named: {text}");
        assert!(!text.contains("5.000"), "raw number still shown: {text}");
    }

    /// The preset list has to render, including the slot numbers — they
    /// are what `/preset/recall` and therefore a MIDI button address, and
    /// without them you would count rows to work out what to bind.
    ///
    /// Built-ins must not offer a delete button: they are the "put it back
    /// how it shipped" path, and a starting point you can destroy is not a
    /// starting point.
    #[test]
    fn the_panel_lists_presets_with_slot_numbers() {
        let reg = registry();
        let ctx = egui::Context::default();
        let state = PanelState {
            // Distinct from every preset name below, so the assertion
            // that the panel names its show cannot be satisfied by one of
            // the looks it happens to be listing.
            project: "Basement".into(),
            local_address: Some("192.168.1.42".into()),
            takes_root: None,
            record_countdown: None,
            decks: Vec::new(),
            active_deck: 0,
            follow_columns: None,
            recording: None,
            preset_current: None,
            update_available: None,
            update: None,
            licence: None,
            help: None,
            health: None,
            outputs: Vec::new(),
            frame_times_ms: Vec::new(),
            frame_budget_ms: 16.67,
            midi: MidiView::default(),
            audio: AudioView::default(),
            video: None,
            live_cloud: None,
            video_sources: Default::default(),
            record: Default::default(),
            audio_bands: vizz_audio::default_bands(),
            audio_auto_bpm: false,
            modulated: Vec::new(),
            facts: Vec::new(),
            edits: Default::default(),
            picture: None,
            displays: Vec::new(),
            clouds: Vec::new(),
            palettes: Vec::new(),
            gravity_grid: None,
            output: Default::default(),
            bpm: 120.0,
            focus_filter: false,
            grid: Default::default(),
            expand_sections: true,
        thumb_revision: 0,
        presets: vec![
                PresetEntry { name: "Slow bloom".into(), builtin: true, about: Some("opener".into()) , source: None},
                PresetEntry { name: "Warehouse 2".into(), builtin: false, about: None , source: None},
            ],
            bar_phase: 0.0,
        };
        let text = run_panel(&ctx, &reg, &state);
        // Every look, patch and slider range in this window belongs to a
        // show, and a panel that will not say which is a panel you have
        // to guess about after a set change. Presence, not absence: egui
        // culls what does not fit, so a chip that failed to lay out would
        // simply not arrive.
        assert!(
            text.contains("Basement"),
            "the panel does not say which show is open: {text}"
        );
        assert!(text.contains("Looks"), "no row of looks: {text}");
        assert!(text.contains("Slow bloom"), "built-in missing: {text}");
        assert!(text.contains("Warehouse 2"), "user preset missing: {text}");
        assert!(text.contains("save"), "no way to store a preset: {text}");
        // Slots are 1-based; slot 0 means nothing selected.
        assert!(text.contains(" 1"), "slot numbers missing: {text}");
        assert!(text.contains(" 2"), "slot numbers missing: {text}");
    }

    /// The panel must be buildable from nothing but the registry — this is
    /// what keeps it in sync with the OSC surface automatically.
    #[test]
    fn panel_renders_a_control_for_every_registered_param() {
        let reg = registry();
        let ctx = egui::Context::default();
        let state = PanelState {
            project: "Show 1".into(),
            local_address: Some("192.168.1.42".into()),
            takes_root: None,
            record_countdown: None,
            decks: Vec::new(),
            active_deck: 0,
            follow_columns: None,
            recording: None,
            preset_current: None,
            update_available: None,
            update: None,
            licence: None,
            help: None,
            health: None,
            outputs: vec![OutputStatus { name: "syphon:vizz".into(), live: true }],
            frame_times_ms: vec![16.0, 17.0, 15.5],
            frame_budget_ms: 16.67,
            midi: MidiView::default(),
            audio: AudioView::default(),
            video: None,
            live_cloud: None,
            video_sources: Default::default(),
            record: Default::default(),
            audio_bands: vizz_audio::default_bands(),
            audio_auto_bpm: false,
            modulated: Vec::new(),
            facts: Vec::new(),
            edits: Default::default(),
            picture: None,
            displays: Vec::new(),
            clouds: Vec::new(),
            palettes: Vec::new(),
            gravity_grid: None,
            output: Default::default(),
            bpm: 120.0,
            presets: Vec::new(),
            thumb_revision: 0,
            focus_filter: false,
            grid: Default::default(),
            expand_sections: true,
            bar_phase: 0.0,
        };

        let text = run_panel(&ctx, &reg, &state);

        // Every parameter must have a control, by the name it goes by,
        // under the headings that make sense of that name.
        for (_, def) in reg.iter() {
            let e = crate::stages::entry(&def.addr).unwrap_or_else(|| panic!("{} has no place", def.addr));
            for part in [Some(e.name), Some(e.stage), e.fold, e.one_of].into_iter().flatten() {
                assert!(text.contains(part), "{}: no {part:?} drawn; got: {text}", def.addr);
            }
        }
        assert!(text.contains("syphon:vizz"), "output status missing: {text}");
    }

    #[test]
    fn panel_tolerates_missing_health_and_no_outputs() {
        let reg = registry();
        let ctx = egui::Context::default();
        // First frames have no health snapshot yet and no senders; the
        // panel must still draw rather than panic on unwrapping.
        let state = PanelState {
            project: "Show 1".into(),
            local_address: Some("192.168.1.42".into()),
            takes_root: None,
            record_countdown: None,
            decks: Vec::new(),
            active_deck: 0,
            follow_columns: None,
            recording: None,
            preset_current: None,
            update_available: None,
            update: None,
            licence: None,
            help: None,
            health: None,
            outputs: vec![],
            frame_times_ms: vec![],
            frame_budget_ms: 16.67,
            midi: MidiView::default(),
            audio: AudioView::default(),
            video: None,
            live_cloud: None,
            video_sources: Default::default(),
            record: Default::default(),
            audio_bands: vizz_audio::default_bands(),
            audio_auto_bpm: false,
            modulated: Vec::new(),
            facts: Vec::new(),
            edits: Default::default(),
            picture: None,
            displays: Vec::new(),
            clouds: Vec::new(),
            palettes: Vec::new(),
            gravity_grid: None,
            output: Default::default(),
            bpm: 120.0,
            presets: Vec::new(),
            thumb_revision: 0,
            focus_filter: false,
            grid: Default::default(),
            expand_sections: true,
            bar_phase: 0.0,
        };
        let text = run_panel(&ctx, &reg, &state);
        assert!(text.contains("collecting health data"), "got: {text}");
        assert!(text.contains("preview only"), "got: {text}");
    }

    /// The audio section has to show the device, the band edges the user
    /// can retune, and the detected tempo — without those the gain and
    /// filter controls are unusable, because there is nothing to set them
    /// against.
    #[test]
    fn panel_shows_audio_bands_and_detected_tempo() {
        let reg = registry();
        let ctx = egui::Context::default();
        let mut state = PanelState {
            project: "Show 1".into(),
            local_address: Some("192.168.1.42".into()),
            takes_root: None,
            record_countdown: None,
            decks: Vec::new(),
            active_deck: 0,
            follow_columns: None,
            recording: None,
            preset_current: None,
            update_available: None,
            update: None,
            licence: None,
            help: None,
            health: None,
            outputs: vec![],
            frame_times_ms: vec![],
            frame_budget_ms: 16.67,
            midi: MidiView::default(),
            audio: AudioView {
                connected: true,
                device: Some("Scarlett 2i2".into()),
                bands: [0.8, 0.4, 0.2, 0.1],
                raw: [0.13, 0.1, 0.05, 0.01],
                raw_peak: [0.21, 0.16, 0.08, 0.02],
                level: 0.2,
                detected_bpm: 128.0,
                confidence: 0.7,
                dropped: 0,
                clock_midi: false,
                clock_ticking: false,
                reacting: false,
                tap_count: 0,
                auto_bpm: false,
            },
            video: None,
            live_cloud: None,
            video_sources: Default::default(),
            record: Default::default(),
            audio_bands: vizz_audio::default_bands(),
            audio_auto_bpm: true,
            modulated: Vec::new(),
            facts: Vec::new(),
            edits: Default::default(),
            picture: None,
            displays: Vec::new(),
            clouds: Vec::new(),
            palettes: Vec::new(),
            gravity_grid: None,
            output: Default::default(),
            bpm: 128.0,
            presets: Vec::new(),
            thumb_revision: 0,
            focus_filter: false,
            grid: Default::default(),
            expand_sections: true,
            bar_phase: 0.05,
        };
        let text = run_panel(&ctx, &reg, &state);
        assert!(text.contains("Scarlett 2i2"), "device missing: {text}");
        assert!(text.contains("128.0 bpm"), "detected tempo missing: {text}");
        assert!(text.contains("tap"), "tap tempo missing: {text}");
        // Band edges are the filter control; they must be editable numbers.
        // The value and its unit are separate glyph runs, so they are
        // matched separately rather than as one string.
        assert!(text.contains("30") && text.contains("110"), "band edges missing: {text}");
        assert!(text.contains("Hz"), "band edge unit missing: {text}");
        // Sensitivity reads in decibels, at the value the band actually
        // carries. "×10" is not a quantity anyone can act on, and it was
        // the thing that made the gain control look like it meant nothing.
        // Asserting the number as well as the unit ties this to the
        // shipped defaults, so raising one without the other is caught.
        //
        // Whitespace is collapsed first: egui emits a spin box's number
        // and its suffix as separate galleys, so the collected text has
        // them a couple of spaces apart rather than as one string.
        let squashed = text.split_whitespace().collect::<Vec<_>>().join(" ");
        let first_band_db = format!("{:.1} dB", vizz_audio::default_bands()[0].gain_db());
        assert!(
            squashed.contains(&first_band_db),
            "gain is not shown as {first_band_db}: {text}"
        );
        assert!(text.contains("fit"), "no way to set the gains from the input: {text}");

        // Disconnected must say so and explain the fix rather than showing
        // four dead meters. The fix used to be a command-line flag, which
        // meant quitting and restarting to change soundcard; it is a
        // picker now, so the panel points at that instead.
        state.audio = AudioView::default();
        let text = run_panel(&ctx, &reg, &state);
        assert!(text.contains("no input"), "got: {text}");
        assert!(
            text.contains("pick an input"),
            "no hint about finding a device: {text}"
        );
        assert!(
            text.contains("not capturing"),
            "a dead input must not look live: {text}"
        );
    }

    /// A learned binding must be visible on its slider, and learn mode
    /// must announce itself — otherwise there is no way to tell whether
    /// the controller is being heard at all.
    #[test]
    fn panel_shows_midi_bindings_and_learn_state() {
        let reg = registry();
        let ctx = egui::Context::default();
        let mut map = vizz_midi::MidiMap::default();
        map.bind(
            vizz_midi::Source::ControlChange { channel: 0, controller: 7 },
            "/master/dim",
        );
        let state = PanelState {
            project: "Show 1".into(),
            local_address: Some("192.168.1.42".into()),
            takes_root: None,
            record_countdown: None,
            decks: Vec::new(),
            active_deck: 0,
            follow_columns: None,
            recording: None,
            preset_current: None,
            update_available: None,
            update: None,
            licence: None,
            help: None,
            health: None,
            outputs: vec![],
            frame_times_ms: vec![],
            frame_budget_ms: 16.67,
            midi: MidiView {
                revision: 0,
                available: true,
                connected: vec!["Launch Control XL".into()],
                map,
                learn_target: Some(vizz_midi::LearnTarget::param("/particles/count")),
                last_source: Some(vizz_midi::Source::Note { channel: 9, note: 36 }),
                clock_bpm: None,
                clock_started: false,
            },
            audio: AudioView::default(),
            video: None,
            live_cloud: None,
            video_sources: Default::default(),
            record: Default::default(),
            audio_bands: vizz_audio::default_bands(),
            audio_auto_bpm: false,
            modulated: Vec::new(),
            facts: Vec::new(),
            edits: Default::default(),
            picture: None,
            displays: Vec::new(),
            clouds: Vec::new(),
            palettes: Vec::new(),
            gravity_grid: None,
            output: Default::default(),
            bpm: 120.0,
            presets: Vec::new(),
            thumb_revision: 0,
            focus_filter: false,
            grid: Default::default(),
            expand_sections: true,
            bar_phase: 0.0,
        };
        let text = run_panel(&ctx, &reg, &state);
        assert!(text.contains("Launch Control XL"), "device missing: {text}");
        // 1-based channel, matching what controllers display.
        assert!(text.contains("ch1 cc7"), "binding label missing: {text}");
        assert!(text.contains("learning /particles/count"), "learn prompt missing: {text}");
        assert!(text.contains("ch10 note36"), "learn feedback missing: {text}");
    }

    /// The update banner must appear only when there is something to
    /// report, and must link out rather than imply an in-place install.
    #[test]
    fn update_banner_appears_only_when_a_newer_version_exists() {
        let reg = registry();
        let base = |update: Option<String>| PanelState {
            project: "Show 1".into(),
            local_address: Some("192.168.1.42".into()),
            takes_root: None,
            record_countdown: None,
            decks: Vec::new(),
            active_deck: 0,
            follow_columns: None,
            recording: None,
            preset_current: None,
            update_available: update,
            update: None,
            licence: None,
            help: None,
            health: None,
            outputs: vec![],
            frame_times_ms: vec![],
            frame_budget_ms: 16.67,
            midi: MidiView::default(),
            audio: AudioView::default(),
            video: None,
            live_cloud: None,
            video_sources: Default::default(),
            record: Default::default(),
            audio_bands: vizz_audio::default_bands(),
            audio_auto_bpm: false,
            modulated: Vec::new(),
            facts: Vec::new(),
            edits: Default::default(),
            picture: None,
            displays: Vec::new(),
            clouds: Vec::new(),
            palettes: Vec::new(),
            gravity_grid: None,
            output: Default::default(),
            bpm: 120.0,
            presets: Vec::new(),
            thumb_revision: 0,
            focus_filter: false,
            grid: Default::default(),
            expand_sections: true,
            bar_phase: 0.0,
        };

        let quiet = run_panel(&egui::Context::default(), &reg, &base(None));
        // Match the banner's own words: a bare "available" also matches
        // the MIDI section's "unavailable".
        assert!(!quiet.contains("download"), "banner shown with no update: {quiet}");
        assert!(!quiet.contains("vizz 0.2.0"), "banner shown with no update: {quiet}");

        let loud = run_panel(&egui::Context::default(), &reg, &base(Some("0.2.0".into())));
        assert!(loud.contains("vizz 0.2.0 available"), "banner missing: {loud}");
        assert!(loud.contains("download"), "no link to the release: {loud}");
    }

    /// Drive the panel and return every string it drew.
    ///
    /// Three details this has to get right, all learned the hard way.
    /// Without a `screen_rect` egui clips the whole window away and emits
    /// nothing. The first pass over a freshly-created Window only measures
    /// it — real shapes appear on the second; the live app renders
    /// continuously so it never notices, but a one-shot test does. And the
    /// screen has to be tall enough for the whole panel with every section
    /// open at once, which no real window ever is: an egui window sizes to
    /// its content and anything past the bottom edge is not drawn at all,
    /// so a short screen here reports controls as missing that merely sit
    /// below the fold. The number therefore has to grow when the panel
    /// does — sections and their captions added roughly two hundred
    /// points, and the first sign was the last group's row arriving
    /// half-drawn.
    fn run_panel(ctx: &egui::Context, reg: &ParamRegistry, state: &PanelState) -> String {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::pos2(0.0, 0.0),
                egui::vec2(900.0, 1400.0),
            )),
            ..Default::default()
        };
        let mut text = String::new();
        // Several passes with the clock advancing, like every other
        // harness in this workspace. Two passes with a frozen clock are
        // enough for a flat list and not enough for one with sections:
        // a ScrollArea culls using the previous pass's geometry, so
        // content below the first screenful needs a pass to settle
        // before it is laid out at all. The live app renders
        // continuously and never notices; a two-shot test reports the
        // tail of the list as missing.
        for i in 0..6 {
            let mut input = input.clone();
            input.time = Some(i as f64 * 0.05);
            ctx.begin_pass(input);
            let _ = panel::draw(ctx, reg, state, &mut vizz_mod::ModEngine::with_defaults(), &mut Default::default());
            text = collect_text(&ctx.end_pass().shapes);
        }
        text
    }

    fn collect_text(shapes: &[egui::epaint::ClippedShape]) -> String {
        fn walk(shape: &egui::Shape, out: &mut String) {
            match shape {
                egui::Shape::Text(t) => {
                    // The painted glyphs, not the string the galley was
                    // given: an elided label reports its full text
                    // through Galley::text(), so a `contains` check
                    // passes whether or not the words reached the eye.
                    out.extend(t.galley.rows.iter().flat_map(|r| r.glyphs.iter().map(|g| g.chr)));
                }
                egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
                _ => {}
            }
            out.push(' ');
        }
        let mut out = String::new();
        for s in shapes {
            walk(&s.shape, &mut out);
        }
        out
    }

    /// Every rect-stroke colour the panel painted. The clock advances
    /// across passes because a fresh Window fades in, and mid-fade every
    /// colour is alpha-scaled into something no equality check knows.
    ///
    /// The window is tall enough to hold the whole panel, and has to be
    /// kept that way. egui culls what falls outside it, so a panel that
    /// has grown past the harness renders with its tail simply absent —
    /// and this then reports "the recalled preset is not marked" when the
    /// truth is that the preset list was never drawn. It has said exactly
    /// that twice while the panel gained rows, both times about a stroke
    /// that was perfectly fine. The height is incidental to what this
    /// asserts; in the app the panel is resizable and scrolls.
    fn panel_stroke_colours(reg: &ParamRegistry, state: &PanelState) -> Vec<egui::Color32> {
        let ctx = egui::Context::default();
        let mut out = Vec::new();
        for i in 0..6 {
            ctx.begin_pass(egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::pos2(0.0, 0.0),
                    egui::vec2(900.0, 1600.0),
                )),
                time: Some(i as f64 * 0.2),
                ..Default::default()
            });
            let _ = panel::draw(
                &ctx,
                reg,
                state,
                &mut vizz_mod::ModEngine::with_defaults(),
                &mut Default::default(),
            );
            fn walk(shape: &egui::Shape, out: &mut Vec<egui::Color32>) {
                match shape {
                    egui::Shape::Rect(r) if !r.stroke.is_empty() => out.push(r.stroke.color),
                    egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
                    _ => {}
                }
            }
            out.clear();
            for s in &ctx.end_pass().shapes {
                walk(&s.shape, &mut out);
            }
        }
        out
    }

    /// The panel's preset list marks the recalled slot the same way the
    /// stage row does — same question ("where did the look on screen come
    /// from"), same blue. It used to be marked on one screen and not the
    /// other, which read as the panel forgetting.
    #[test]
    fn the_recalled_preset_is_outlined_in_the_panel_list_too() {
        let reg = registry();
        let state = |current: Option<usize>| PanelState {
            project: "Show 1".into(),
            local_address: Some("192.168.1.42".into()),
            takes_root: None,
            record_countdown: None,
            decks: Vec::new(),
            active_deck: 0,
            follow_columns: None,
            recording: None,
            preset_current: current,
            update_available: None,
            update: None,
            licence: None,
            help: None,
            health: None,
            outputs: Vec::new(),
            frame_times_ms: Vec::new(),
            frame_budget_ms: 16.67,
            midi: MidiView::default(),
            audio: AudioView::default(),
            video: None,
            live_cloud: None,
            video_sources: Default::default(),
            record: Default::default(),
            audio_bands: vizz_audio::default_bands(),
            audio_auto_bpm: false,
            modulated: Vec::new(),
            facts: Vec::new(),
            edits: Default::default(),
            picture: None,
            displays: Vec::new(),
            clouds: Vec::new(),
            palettes: Vec::new(),
            gravity_grid: None,
            output: Default::default(),
            bpm: 120.0,
            focus_filter: false,
            grid: Default::default(),
            expand_sections: true,
            thumb_revision: 0,
            presets: vec![
                PresetEntry { name: "Slow bloom".into(), builtin: true, about: None , source: None},
                PresetEntry { name: "Warehouse 2".into(), builtin: false, about: None , source: None},
            ],
            bar_phase: 0.0,
        };
        assert!(
            !panel_stroke_colours(&reg, &state(None)).contains(&theme::CURRENT),
            "nothing recalled, yet something wears the current-preset stroke"
        );
        assert!(
            panel_stroke_colours(&reg, &state(Some(2))).contains(&theme::CURRENT),
            "the recalled preset is not marked in the panel list"
        );
    }

    /// A panel state with nothing interesting in it, for tests that only
    /// care about one field. Sections expanded, because most of what is
    /// worth asserting about lives inside one.
    fn a_panel_state() -> PanelState {
        PanelState {
            project: "Show 1".into(),
            local_address: None,
            takes_root: None,
            record_countdown: None,
            decks: Vec::new(),
            active_deck: 0,
            follow_columns: None,
            recording: None,
            preset_current: None,
            update_available: None,
            update: None,
            licence: None,
            help: None,
            health: None,
            outputs: Vec::new(),
            frame_times_ms: Vec::new(),
            frame_budget_ms: 16.67,
            midi: MidiView::default(),
            audio: AudioView::default(),
            video: None,
            live_cloud: None,
            video_sources: Default::default(),
            record: Default::default(),
            audio_bands: vizz_audio::default_bands(),
            audio_auto_bpm: false,
            modulated: Vec::new(),
            facts: Vec::new(),
            edits: Default::default(),
            picture: None,
            displays: Vec::new(),
            clouds: Vec::new(),
            palettes: Vec::new(),
            gravity_grid: None,
            output: Default::default(),
            bpm: 120.0,
            focus_filter: false,
            grid: Default::default(),
            expand_sections: true,
            presets: Vec::new(),
            thumb_revision: 0,
            bar_phase: 0.0,
        }
    }

    /// The stream field says where to send to.
    ///
    /// The hover text has always told you to point the sender at "this
    /// Mac's address on port 9848" without saying what that address is,
    /// which leaves the one setup step this feature needs to a trip
    /// through System Settings.
    #[test]
    fn the_stream_field_says_which_address_to_send_to() {
        let reg = registry();
        let ctx = egui::Context::default();
        let mut state = a_panel_state();
        state.local_address = Some("192.168.1.42".into());
        let text = run_panel(&ctx, &reg, &state);
        assert!(
            text.contains("192.168.1.42:9848"),
            "the panel does not say where to send a stream: {text}"
        );
    }

    /// And says nothing when there is nothing true to say. A machine off
    /// the network has no address to offer, and inventing one — or
    /// printing `0.0.0.0` — is worse than silence, because it looks like
    /// an answer and somebody will type it in.
    #[test]
    fn no_address_is_offered_when_there_is_none() {
        let reg = registry();
        let ctx = egui::Context::default();
        let mut state = a_panel_state();
        state.local_address = None;
        let text = run_panel(&ctx, &reg, &state);
        assert!(
            !text.contains("send to"),
            "an address was offered with none known: {text}"
        );
    }

    /// The status strip only mentions video once a source is configured:
    /// a permanent "no video" dot would alarm about an absence nobody
    /// chose. With one configured, its name and its health belong on the
    /// strip exactly as audio's do.
    #[test]
    fn the_status_strip_shows_video_only_when_a_source_exists() {
        let reg = registry();
        let ctx = egui::Context::default();
        let mut state = PanelState {
            project: "Show 1".into(),
            local_address: Some("192.168.1.42".into()),
            takes_root: None,
            record_countdown: None,
            decks: Vec::new(),
            active_deck: 0,
            follow_columns: None,
            recording: None,
            preset_current: None,
            update_available: None,
            update: None,
            licence: None,
            help: None,
            health: None,
            outputs: Vec::new(),
            frame_times_ms: Vec::new(),
            frame_budget_ms: 16.67,
            midi: MidiView::default(),
            audio: AudioView::default(),
            video: None,
            live_cloud: None,
            video_sources: Default::default(),
            record: Default::default(),
            audio_bands: vizz_audio::default_bands(),
            audio_auto_bpm: false,
            modulated: Vec::new(),
            facts: Vec::new(),
            edits: Default::default(),
            picture: None,
            displays: Vec::new(),
            clouds: Vec::new(),
            palettes: Vec::new(),
            gravity_grid: None,
            output: Default::default(),
            bpm: 120.0,
            focus_filter: false,
            grid: Default::default(),
            expand_sections: false,
            presets: Vec::new(),
            thumb_revision: 0,
            bar_phase: 0.0,
        };
        let without = run_panel(&ctx, &reg, &state);
        assert!(
            !without.contains("ndi:cam"),
            "a video label appeared with no source configured: {without}"
        );
        state.video = Some(VideoStatus { connected: true, label: "ndi:cam".into() });
        let ctx = egui::Context::default();
        let with = run_panel(&ctx, &reg, &state);
        assert!(with.contains("ndi:cam"), "the video source is not on the strip: {with}");
    }

    /// The video section must list what was found and offer a way in.
    ///
    /// This is the fix for "I can't see how I can take in a live input":
    /// every source vizz can receive from was command-line-only, so the
    /// feature existed and the door did not. A section that draws but
    /// lists nothing would pass a weaker test, so this checks the names
    /// themselves reach the screen — and that the test pattern, the
    /// thing to reach for when nothing appears, is always offered.
    #[test]
    fn the_video_section_lists_every_kind_of_source() {
        let reg = registry();
        let ctx = egui::Context::default();
        let state = PanelState {
            project: "Show 1".into(),
            local_address: Some("192.168.1.42".into()),
            takes_root: None,
            record_countdown: None,
            decks: Vec::new(),
            active_deck: 0,
            follow_columns: None,
            recording: None,
            preset_current: None,
            update_available: None,
            update: None,
            licence: None,
            help: None,
            health: None,
            outputs: Vec::new(),
            frame_times_ms: Vec::new(),
            frame_budget_ms: 16.67,
            midi: MidiView::default(),
            audio: AudioView::default(),
            video: None,
            live_cloud: None,
            record: Default::default(),
            video_sources: VideoSources {
                ndi: vec!["STUDIO-PC (OBS)".into()],
                syphon: vec!["Resolume Arena".into()],
                cameras: vec!["FaceTime HD Camera".into()],
                notes: vec!["NDI: runtime not installed".into()],
            },
            audio_bands: vizz_audio::default_bands(),
            audio_auto_bpm: false,
            modulated: Vec::new(),
            facts: Vec::new(),
            edits: Default::default(),
            picture: None,
            displays: Vec::new(),
            clouds: Vec::new(),
            palettes: Vec::new(),
            gravity_grid: None,
            output: Default::default(),
            bpm: 120.0,
            focus_filter: false,
            grid: Default::default(),
            expand_sections: true,
            presets: Vec::new(),
            thumb_revision: 0,
            bar_phase: 0.0,
        };
        let text = run_panel(&ctx, &reg, &state);
        assert!(text.contains("test pattern"), "no test pattern offered: {text}");
        assert!(text.contains("STUDIO-PC"), "NDI sender not listed: {text}");
        assert!(text.contains("Resolume"), "Syphon server not listed: {text}");
        assert!(text.contains("FaceTime"), "camera not listed: {text}");
        assert!(text.contains("rescan"), "no way to look again: {text}");
        // A missing runtime must not read as an empty network.
        assert!(text.contains("runtime not installed"), "the note is not shown: {text}");
    }

    /// A loaded cloud must offer a way onto the screen — and it must be
    /// the *only* way, now that the morph pair belongs to transitions.
    ///
    /// The mechanism existed and was three parameters apart: /shape/mode
    /// set to 'cloud', /cloud/a pointed at the slot, /cloud/morph taken
    /// to that end. Dropping a file did all three and said so — but only
    /// at the moment of the drop, so a cloud restored on the next launch,
    /// or one displaced by a preset recall, sat in the list looking
    /// inert with nothing to click.
    ///
    /// The second half of this is what the section must no longer say. A
    /// "b" button and a caption about the two ends of a morph described a
    /// control that is not the user's any more, and a caption describing
    /// a control nobody has is worse than no caption.
    #[test]
    fn a_cloud_row_offers_a_way_onto_the_screen() {
        let reg = registry();
        let ctx = egui::Context::default();
        let state = PanelState {
            project: "Show 1".into(),
            local_address: Some("192.168.1.42".into()),
            takes_root: None,
            record_countdown: None,
            decks: Vec::new(),
            active_deck: 0,
            follow_columns: None,
            recording: None,
            preset_current: None,
            update_available: None,
            update: None,
            licence: None,
            help: None,
            health: None,
            outputs: Vec::new(),
            frame_times_ms: Vec::new(),
            frame_budget_ms: 16.67,
            midi: MidiView::default(),
            audio: AudioView::default(),
            video: None,
            live_cloud: None,
            video_sources: Default::default(),
            record: Default::default(),
            audio_bands: vizz_audio::default_bands(),
            audio_auto_bpm: false,
            modulated: Vec::new(),
            facts: Vec::new(),
            edits: Default::default(),
            picture: None,
            displays: Vec::new(),
            clouds: vec!["torso-scan".into(), "logo.png".into()],
            palettes: Vec::new(),
            gravity_grid: None,
            output: Default::default(),
            bpm: 120.0,
            focus_filter: false,
            grid: Default::default(),
            expand_sections: true,
            presets: Vec::new(),
            thumb_revision: 0,
            bar_phase: 0.0,
        };
        let text = run_panel(&ctx, &reg, &state);
        assert!(text.contains("torso-scan"), "the cloud is not listed: {text}");
        // Clicking a name is the gesture, and it is stated: an affordance
        // nobody can see is an affordance nobody uses.
        assert!(
            text.contains("click a cloud"),
            "nothing says how to put a cloud up: {text}"
        );
        // And the morph is gone from here. It is the transition's.
        assert!(
            !text.contains("two ends") && !text.contains("both ends"),
            "the panel still explains a morph pair the user no longer has: {text}"
        );
        assert!(
            !text.contains("far end"),
            "the far-end control outlived the morph pair: {text}"
        );
    }

    /// Receiving a stream must be reachable from the panel, and must
    /// report whether anything is arriving.
    ///
    /// The engine for this existed for versions behind `--live-cloud`,
    /// which is not a flow: it can only be chosen before launch, by
    /// someone who already knows the flag exists, and it says nothing
    /// afterwards. A VJ whose stream drops mid-set could not tell
    /// whether the sender had stopped or vizz had.
    #[test]
    fn a_live_cloud_stream_can_be_started_and_read_from_the_panel() {
        let reg = registry();
        let ctx = egui::Context::default();
        let mut state = PanelState {
            project: "Show 1".into(),
            local_address: Some("192.168.1.42".into()),
            takes_root: None,
            record_countdown: None,
            decks: Vec::new(),
            active_deck: 0,
            follow_columns: None,
            recording: None,
            preset_current: None,
            update_available: None,
            update: None,
            licence: None,
            help: None,
            health: None,
            outputs: Vec::new(),
            frame_times_ms: Vec::new(),
            frame_budget_ms: 16.67,
            midi: MidiView::default(),
            audio: AudioView::default(),
            video: None,
            live_cloud: None,
            video_sources: Default::default(),
            record: Default::default(),
            audio_bands: vizz_audio::default_bands(),
            audio_auto_bpm: false,
            modulated: Vec::new(),
            facts: Vec::new(),
            edits: Default::default(),
            picture: None,
            displays: Vec::new(),
            clouds: vec!["torso-scan".into()],
            palettes: Vec::new(),
            gravity_grid: None,
            output: Default::default(),
            bpm: 120.0,
            focus_filter: false,
            grid: Default::default(),
            expand_sections: true,
            presets: Vec::new(),
            thumb_revision: 0,
            bar_phase: 0.0,
        };
        // Idle: there is a way in, and the default address is offered
        // rather than left as an empty field to guess at.
        let text = run_panel(&ctx, &reg, &state);
        assert!(text.contains("receive"), "no way to start a stream: {text}");
        // The video input has a rescan button of its own, so counting
        // against an empty slot is what isolates the stream's.
        let rescans_idle = text.matches("rescan").count();
        assert!(
            text.contains("9848"),
            "the default streaming port is not offered: {text}"
        );

        // Running but with nobody sending yet — the state that used to be
        // indistinguishable from a working stream showing nothing.
        state.live_cloud = Some(LiveCloudStatus {
            label: "tcp://127.0.0.1:9848".into(),
            connected: false,
            points: 0,
            dropped: 0,
            simulation: None,
        });
        let text = run_panel(&ctx, &reg, &state);
        assert!(
            text.contains("waiting"),
            "a stream with no sender does not say so: {text}"
        );

        // Receiving: the point count is what proves frames are arriving,
        // not merely that a socket is open.
        state.live_cloud = Some(LiveCloudStatus {
            label: "tcp://127.0.0.1:9848".into(),
            connected: true,
            points: 40_000,
            dropped: 3,
            simulation: None,
        });
        let text = run_panel(&ctx, &reg, &state);
        assert!(text.contains("40000 pts"), "no point count: {text}");
        assert!(text.contains("stop"), "no way to stop the stream: {text}");
        assert_eq!(
            text.matches("rescan").count(),
            rescans_idle + 1,
            "a stream does not offer rescan: {text}"
        );

        // A running simulation still offers the menu. The app brings the
        // last simulation back on launch, so this is the state the panel
        // is most often in, and the way to pick another one used to be
        // hidden behind stopping the one playing.
        state.live_cloud = Some(LiveCloudStatus {
            label: "cyclic — simulation".into(),
            connected: true,
            points: 65_536,
            dropped: 0,
            simulation: Some("cyclic".into()),
        });
        let text = run_panel(&ctx, &reg, &state);
        assert!(
            text.contains("simulate"),
            "a running simulation hides the way to run another: {text}"
        );
        assert!(text.contains("stop"), "no way to stop the simulation: {text}");
        // A simulation has no sender, and rescan listened on the address
        // in the stream field — which swapped the simulation for a
        // network listener.
        assert_eq!(
            text.matches("rescan").count(),
            rescans_idle,
            "rescan is offered for a simulation, which has no sender to \
             drop — it listened on the stream address instead, quietly \
             replacing the simulation: {text}"
        );
    }

    /// Looks are grouped by what they were built on.
    ///
    /// A list of looks is searched by material — "the ones I made on the
    /// stream", "the text ones" — and flat alphabetical order makes you
    /// read every name to find the three that belong together.
    ///
    /// The group has to be recorded at save time, which is the point of
    /// the field: a preset keeps `/cloud/a = 2`, a slot index, and what
    /// that slot held is runtime state. Two looks built on entirely
    /// different material are byte-identical if they point at the same
    /// slot.
    #[test]
    fn presets_are_grouped_by_what_they_were_built_on() {
        let reg = registry();
        let ctx = egui::Context::default();
        let entry = |name: &str, source: Option<&str>| PresetEntry {
            name: name.into(),
            builtin: false,
            about: None,
            source: source.map(|s| s.to_string()),
        };
        let mut state = base_state();
        // Three, not four: the list is a fixed-height scroll area, and
        // group captions are rows too — a fourth look scrolls below the
        // fold, where it is reachable in the app and invisible to a
        // test that reads what was drawn.
        state.presets = vec![
            entry("Warehouse", Some("torso-scan.ply")),
            entry("Warehouse 2", Some("torso-scan.ply")),
            // Saved before presets carried a source.
            entry("Old one", None),
        ];
        let text = run_panel(&ctx, &reg, &state);
        // Each source names its group once, not once per look.
        assert_eq!(
            text.matches("torso-scan.ply").count(),
            1,
            "the group caption is repeated per look: {text}"
        );

        // A look with nothing to say about itself still appears, under a
        // group that says so rather than being hidden.
        assert!(text.contains("Old one"), "a sourceless look vanished: {text}");
        assert!(text.contains("other"), "no group for sourceless looks: {text}");
        // And every look is still listed.
        for name in ["Warehouse", "Warehouse 2"] {
            assert!(text.contains(name), "{name} went missing: {text}");
        }
    }

    #[test]
    fn grouping_moves_a_look_and_not_its_number() {
        let looks = ["built in", "built in", "sand", "", "Lorenz", "sand"].map(|source| PresetEntry {
            name: "x".into(),
            builtin: false,
            about: None,
            source: (!source.is_empty()).then(|| source.into()),
        });
        assert_eq!(by_source(&looks), [0, 1, 2, 5, 4, 3]);
    }

    /// The palette list is a picker, not a legend: clicking a name sets
    /// `/color/palette` to its row.
    #[test]
    fn clicking_a_palette_uses_it() {
        let mut b = ParamRegistry::builder();
        let palette = b.add(ParamDef::new("/color/palette", 0.0, 15.0, 0.0));
        let reg = b.build();
        let state = PanelState {
            palettes: ["one hue", "warm", "ember", "ice", "neon"].map(String::from).to_vec(),
            ..base_state()
        };
        let ctx = egui::Context::default();
        let screen = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(900.0, 1400.0));
        // Where a word was painted, from the shapes of the last pass.
        fn find(shapes: &[egui::epaint::ClippedShape], word: &str) -> Option<egui::Pos2> {
            fn walk(shape: &egui::Shape, word: &str) -> Option<egui::Pos2> {
                match shape {
                    egui::Shape::Text(t) if t.galley.text() == word => {
                        Some(t.pos + t.galley.rect.center().to_vec2())
                    }
                    egui::Shape::Vec(v) => v.iter().find_map(|s| walk(s, word)),
                    _ => None,
                }
            }
            shapes.iter().find_map(|s| walk(&s.shape, word))
        }
        let mut at = None;
        for i in 0..8 {
            let mut input = egui::RawInput {
                screen_rect: Some(screen),
                time: Some(i as f64 * 0.05),
                ..Default::default()
            };
            // Settle the layout first, then press and release on the name.
            if i == 6
                && let Some(pos) = at
            {
                input.events.push(egui::Event::PointerMoved(pos));
                for pressed in [true, false] {
                    input.events.push(egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: Default::default(),
                    });
                }
            }
            ctx.begin_pass(input);
            let _ = panel::draw(&ctx, &reg, &state, &mut vizz_mod::ModEngine::with_defaults(), &mut Default::default());
            let out = ctx.end_pass();
            // Where it settled, not where it was first painted.
            if i < 6 {
                at = find(&out.shapes, "ember");
            }
        }
        assert!(at.is_some(), "the palette list was not drawn");
        assert_eq!(reg.target(palette), 2.0, "clicking ember did not pick it");
    }

    /// A believable panel, for tests that only vary one thing.
    fn base_state() -> PanelState {
        PanelState {
            project: "Show 1".into(),
            local_address: Some("192.168.1.42".into()),
            takes_root: None,
            record_countdown: None,
            decks: Vec::new(),
            active_deck: 0,
            follow_columns: None,
            recording: None,
            preset_current: None,
            update_available: None,
            update: None,
            licence: None,
            help: None,
            health: None,
            outputs: Vec::new(),
            frame_times_ms: Vec::new(),
            frame_budget_ms: 16.67,
            midi: MidiView::default(),
            audio: AudioView::default(),
            video: None,
            live_cloud: None,
            video_sources: Default::default(),
            record: Default::default(),
            audio_bands: vizz_audio::default_bands(),
            audio_auto_bpm: false,
            modulated: Vec::new(),
            facts: Vec::new(),
            edits: Default::default(),
            picture: None,
            displays: Vec::new(),
            clouds: Vec::new(),
            palettes: Vec::new(),
            gravity_grid: None,
            output: Default::default(),
            bpm: 120.0,
            presets: Vec::new(),
            thumb_revision: 0,
            focus_filter: false,
            grid: Default::default(),
            expand_sections: true,
            bar_phase: 0.0,
        }
    }

    fn licence(status: vizz_licence::Status, text: &str, locked: bool, marked: bool) -> LicenceView {
        LicenceView {
            snapshot: vizz_licence::Snapshot {
                status,
                headline: vizz_licence::Headline { text: text.into(), tone: vizz_licence::Tone::Bad },
                details: Vec::new(),
                has_key: status != vizz_licence::Status::Invalid,
                key: None,
                busy: None,
                message: None,
                request_code: Some("9E5B4C1A-0000-4000-8000-ABCDEF012345".into()),
                machine: "8b9dd6da".into(),
                key_configured: true,
            },
            marked,
            locked,
        }
    }

    /// What the "Send out" sheet says.
    fn sheet(ctx: &egui::Context, state: &PanelState) -> String {
        let mut text = String::new();
        for _ in 0..2 {
            ctx.begin_pass(egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900.0, 900.0))),
                ..Default::default()
            });
            send::sheet(ctx, state, &mut true, &mut PanelActions::default());
            text = collect_text(&ctx.end_pass().shapes);
        }
        text
    }

    /// A copy without a licence works like any other until somebody sends
    /// the picture out, and that is where it is asked for one.
    #[test]
    fn a_locked_copy_asks_only_where_the_picture_goes_out() {
        let ctx = egui::Context::default();
        let mut state = PanelState {
            licence: Some(licence(vizz_licence::Status::Invalid, "Unlicensed", true, false)),
            displays: vec!["Projector".into()],
            ..Default::default()
        };
        let text = run_panel(&ctx, &registry(), &state);
        assert!(!text.contains("Unlicensed"), "the licence is in front of the look: {text}");
        assert!(text.contains("Send out"), "no way out: {text}");

        let text = sheet(&egui::Context::default(), &state);
        assert!(text.contains("activate"), "no way to enter a key: {text}");
        assert!(text.contains("start 30-day trial"), "no way to start a trial: {text}");
        assert!(text.contains("Full screen") && text.contains("NDI"), "for what? {text}");

        state.licence = None;
        let text = sheet(&egui::Context::default(), &state);
        assert!(!text.contains("activate"), "asked for a licence it has: {text}");
        assert!(text.contains("only on this screen"), "{text}");
    }

    /// Licensed, the section folds away among the machine settings and the
    /// top of the panel says nothing about it.
    #[test]
    fn a_licensed_copy_keeps_the_licence_out_of_the_way() {
        let ctx = egui::Context::default();
        let mut view = licence(vizz_licence::Status::Active, "Licensed to Test Buyer", false, false);
        view.snapshot.headline.tone = vizz_licence::Tone::Good;
        let state = PanelState { licence: Some(view), ..Default::default() };
        let text = run_panel(&ctx, &registry(), &state);
        assert!(!text.contains("licence"), "in the way of the look: {text}");
        ctx.data_mut(|d| d.insert_temp(panel::setup_id(), true));
        let text = run_panel(&ctx, &registry(), &state);
        assert!(text.contains("licence"), "no licence section at all: {text}");
        assert!(!text.contains("Licensed to Test Buyer"), "folded section drew its contents");
        assert!(!text.contains("nothing is being sent") && !text.contains("VIZZ mark"));
        // Opened, it has the controls a licensed machine needs.
        let state = PanelState { expand_sections: true, ..state };
        let text = run_panel(&egui::Context::default(), &registry(), &state);
        assert!(text.contains("Licensed to Test Buyer"), "{text}");
        assert!(text.contains("release this machine"), "{text}");
        assert!(!text.contains("start 30-day trial"), "a trial offered to a licensed machine");
    }

    #[test]
    fn a_marked_output_is_named_at_the_top() {
        let ctx = egui::Context::default();
        let state = PanelState {
            licence: Some(licence(vizz_licence::Status::Expired, "Trial ended", false, true)),
            ..Default::default()
        };
        let text = run_panel(&ctx, &registry(), &state);
        assert!(text.contains("Trial ended") && text.contains("VIZZ mark"), "{text}");
    }

    /// A key for another of the vendor's apps gets a sentence before the
    /// round trip, not after it.
    #[test]
    fn a_key_for_another_product_is_named_as_it_is_typed() {
        let ctx = egui::Context::default();
        ctx.data_mut(|d| d.insert_temp(egui::Id::new("licence-key-draft"), "lt-ligh-aaaa-bbbb-cccc".to_string()));
        let state = PanelState {
            licence: Some(licence(vizz_licence::Status::Invalid, "Unlicensed", true, false)),
            ..Default::default()
        };
        let text = sheet(&ctx, &state);
        assert!(text.contains("a key for Light"), "{text}");
    }
}
