//! The field text is typed into: a frameless single-line `TextEdit` floating over the canvas
//! where the text will be, in the annotation's font, size and color (Mac `beginText`).
//!
//! Pinyin and other input methods: egui-winit switches the input method on only while a
//! `TextEdit` has focus, so on the canvas the tool keys stay plain keys. Enter that picks a
//! candidate must not end the text, so Enter commits only when no composition is open.

use super::canvas::Canvas;
use super::view::ViewTransform;
use crate::ui::theme::ANNOTATION_FAMILY;
use egui::{Event, EventFilter, FontFamily, FontId, Id, ImeEvent, Key, Pos2};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TextFieldResult {
    None,
    /// Enter with no composition open, or the field lost focus (Mac `controlTextDidEndEditing`).
    Commit,
    /// Esc.
    Discard,
}

/// What the field keeps between frames, in egui's memory.
#[derive(Clone, Default)]
struct FieldMemory {
    /// Which text the field was showing: (index, origin) of the canvas's `TextEditState`.
    session: Option<(Option<usize>, Pos2)>,
    /// The field has had focus since it opened, so losing it now ends the text.
    had_focus: bool,
    /// An input-method composition is open.
    composing: bool,
}

fn field_id() -> Id {
    Id::unique("editor text field")
}

/// Shows the field for the text being typed, if any, and copies what's typed into the canvas.
/// The caller commits or discards on the answer.
pub fn show(ui: &mut egui::Ui, canvas: &mut Canvas, view: &ViewTransform) -> TextFieldResult {
    let ctx = ui.ctx().clone();
    let id = field_id();
    let memory_id = id.with("memory");
    let mut memory: FieldMemory = ctx.data(|d| d.get_temp(memory_id)).unwrap_or_default();
    let Some(t) = canvas.text_edit().cloned() else {
        if memory.session.is_some() {
            ctx.data_mut(|d| d.remove::<FieldMemory>(memory_id));
            ctx.memory_mut(|m| m.surrender_focus(id));
        }
        return TextFieldResult::None;
    };
    let session = Some((t.index, t.at));
    if memory.session != session {
        // New text: a fresh field (cursor at the end, no undo steps from earlier text).
        memory = FieldMemory { session, ..Default::default() };
        ctx.data_mut(|d| d.remove::<egui::text_edit::TextEditState>(id));
    }
    let keys = keyboard(&ctx.input(|i| i.events.clone()), &mut memory.composing);

    let at = view.image_to_screen(t.at);
    let font = FontId::new(font_points(t.font_size, view), FontFamily::Name(ANNOTATION_FAMILY.into()));
    // As wide as the rest of the image, and never too narrow to type into (Mac `beginText`).
    let width = (view.screen_rect().max.x - at.x).max(160.0);
    let clip = ui.clip_rect();
    let mut text = t.text.clone();
    let response = egui::Area::new(id.with("area"))
        .fixed_pos(at)
        .constrain(false)
        .show(&ctx, |ui| {
            ui.set_clip_rect(clip);
            let edit = egui::TextEdit::singleline(&mut text)
                .id(id)
                .font(font)
                .text_color(t.color)
                .frame(egui::Frame::NONE)
                .desired_width(width)
                .hint_text("Type, then press Enter")
                // Enter and Esc are decided here, after the input method has had its say.
                .return_key(None)
                .event_filter(EventFilter { horizontal_arrows: true, vertical_arrows: true, tab: false, escape: true });
            ui.add(edit)
        })
        .inner;
    if text != t.text {
        canvas.set_text(&text);
    }

    let mut result = keys;
    if response.has_focus() {
        // Focus counts once the click that opened the field is over: its release may land
        // just off the field, which egui takes as a click elsewhere.
        if !ctx.input(|i| i.pointer.any_down()) {
            memory.had_focus = true;
        }
    } else if !memory.had_focus {
        // Until then, keep asking for focus.
        response.request_focus();
        ctx.request_repaint();
    } else if result == TextFieldResult::None {
        // Clicked elsewhere: that ends the text, as on the Mac, except on the palette, whose
        // color and size then apply to the text being typed.
        let on_palette = ctx.input(|i| i.pointer.interact_pos()).and_then(|p| ctx.layer_id_at(p)) == Some(super::palette::layer());
        if on_palette {
            response.request_focus();
        } else {
            result = TextFieldResult::Commit;
        }
    }
    if result != TextFieldResult::None {
        ctx.memory_mut(|m| m.surrender_focus(id));
    }
    ctx.data_mut(|d| d.insert_temp(memory_id, memory));
    result
}

/// What this frame's keys ask of the field. `composing` says whether an input-method
/// composition was open as the frame began, and is left saying whether one is open after it.
/// Enter commits and Esc discards only when no composition was open at the start of the frame
/// or is begun or continued (a non-empty pre-edit) anywhere in it.
pub fn keyboard(events: &[Event], composing: &mut bool) -> TextFieldResult {
    let preedit = |e: &Event| matches!(e, Event::Ime(ImeEvent::Preedit { text, .. }) if !text.is_empty());
    let blocked = *composing || events.iter().any(preedit);
    let mut result = TextFieldResult::None;
    for e in events {
        match e {
            Event::Ime(ImeEvent::Preedit { text, .. }) => *composing = !text.is_empty(),
            Event::Ime(ImeEvent::Commit(_)) => *composing = false,
            // Windows sends nothing when a composition is abandoned by a click, and typed
            // characters can't arrive during one, so one shows any composition is over.
            Event::Text(s) if !s.is_empty() => *composing = false,
            Event::Key { key: Key::Enter, pressed: true, .. } if !blocked && result == TextFieldResult::None => {
                result = TextFieldResult::Commit;
            }
            Event::Key { key: Key::Escape, pressed: true, .. } if !blocked && result == TextFieldResult::None => {
                result = TextFieldResult::Discard;
            }
            _ => {}
        }
    }
    result
}

/// The field's font size in points: the annotation's pixels at the current zoom.
pub fn font_points(font_size: f32, view: &ViewTransform) -> f32 {
    font_size * view.points_per_pixel()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::annotations::model::Tool;
    use crate::editor::canvas::tests::canvas;
    use egui::{Id, ImeEvent, Key, Modifiers, RawInput, pos2};

    fn key(key: Key) -> Event {
        Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE }
    }
    fn preedit(s: &str) -> Event {
        Event::Ime(ImeEvent::Preedit { text: s.into(), active_range_chars: None })
    }
    fn commit(s: &str) -> Event {
        Event::Ime(ImeEvent::Commit(s.into()))
    }

    #[test]
    fn ime_off_without_text_field() {
        // egui-winit calls set_ime_allowed(platform_output.ime.is_some()), so this checks the input that decides it.
        let ctx = egui::Context::default();
        let mut s = String::new();
        let id = Id::unique("t");
        let mut out = ctx.run_ui(Default::default(), |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                ui.label("canvas");
            });
        });
        out.textures_delta.clear(); // egui 0.37 asserts that uploads aren't dropped unapplied
        assert!(out.platform_output.ime.is_none());
        ctx.memory_mut(|m| m.request_focus(id));
        let mut out = ctx.run_ui(Default::default(), |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                ui.add(egui::TextEdit::singleline(&mut s).id(id));
            });
        });
        out.textures_delta.clear();
        assert!(out.platform_output.ime.is_some());
    }

    // Beyond the brief's list.

    #[test]
    fn enter_commits_and_escape_discards_without_a_composition() {
        let mut composing = false;
        assert_eq!(keyboard(&[Event::Text("a".into()), key(Key::Enter)], &mut composing), TextFieldResult::Commit);
        assert_eq!(keyboard(&[key(Key::Escape)], &mut composing), TextFieldResult::Discard);
        assert_eq!(keyboard(&[key(Key::A)], &mut composing), TextFieldResult::None);
    }
    #[test]
    fn enter_in_the_same_frame_as_a_preedit_does_not_commit() {
        for events in [vec![preedit("ni"), key(Key::Enter)], vec![key(Key::Enter), preedit("ni")]] {
            let mut composing = false;
            assert_eq!(keyboard(&events, &mut composing), TextFieldResult::None, "{events:?}");
            assert!(composing);
        }
        // The pre-edit ends with the candidate picked, and Enter arrives in the same frame.
        let mut composing = false;
        let events = [preedit("nihao"), preedit(""), commit("你好"), key(Key::Enter)];
        assert_eq!(keyboard(&events, &mut composing), TextFieldResult::None);
        assert!(!composing);
    }
    #[test]
    fn enter_or_escape_while_composing_does_nothing() {
        let mut composing = true;
        assert_eq!(keyboard(&[key(Key::Enter)], &mut composing), TextFieldResult::None);
        assert_eq!(keyboard(&[key(Key::Escape)], &mut composing), TextFieldResult::None);
        assert!(composing);
    }
    #[test]
    fn enter_after_the_composition_ends_commits() {
        let mut composing = true;
        assert_eq!(keyboard(&[preedit(""), commit("你好")], &mut composing), TextFieldResult::None);
        assert!(!composing);
        assert_eq!(keyboard(&[key(Key::Enter)], &mut composing), TextFieldResult::Commit);
    }
    #[test]
    fn a_typed_character_ends_a_stale_composition() {
        // Windows sends nothing when a composition is abandoned by a click; plain typing can't
        // happen during one, so it shows the composition is over.
        let mut composing = true;
        keyboard(&[Event::Text("a".into())], &mut composing);
        assert!(!composing);
    }
    #[test]
    fn font_follows_the_zoom_in_points() {
        let view = ViewTransform { zoom_px: 2.0, origin: pos2(0., 0.), region: egui::Rect::ZERO, pixels_per_point: 1.25 };
        assert_eq!(font_points(20.0, &view), 32.0);
    }

    /// The field over a canvas with new text at (20, 20), in a context with Cropmark's fonts.
    struct Rig {
        ctx: egui::Context,
        canvas: Canvas,
        view: ViewTransform,
    }
    impl Rig {
        fn new() -> Rig {
            let ctx = egui::Context::default();
            crate::ui::theme::install(&ctx);
            let mut canvas = canvas(1.);
            canvas.set_tool(Tool::Text);
            canvas.press(pos2(20., 20.), 1, 1.);
            let view = ViewTransform { zoom_px: 1.0, origin: pos2(10., 10.), region: canvas.region(), pixels_per_point: 1.0 };
            Rig { ctx, canvas, view }
        }
        /// One frame; returns the field's answer and whether the input method was allowed.
        fn frame(&mut self, events: Vec<Event>) -> (TextFieldResult, bool) {
            let mut result = TextFieldResult::None;
            let input = RawInput { events, ..Default::default() };
            let mut out = self.ctx.run_ui(input, |ui| result = show(ui, &mut self.canvas, &self.view));
            out.textures_delta.clear();
            (result, out.platform_output.ime.is_some())
        }
        /// One frame with a canvas under the field that takes clicks and drags, as in the editor.
        fn frame_over_canvas(&mut self, events: Vec<Event>) -> TextFieldResult {
            let mut result = TextFieldResult::None;
            let input = RawInput { events, ..Default::default() };
            let mut out = self.ctx.run_ui(input, |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    ui.allocate_rect(ui.max_rect(), egui::Sense::click_and_drag());
                    result = show(ui, &mut self.canvas, &self.view);
                });
            });
            out.textures_delta.clear();
            result
        }
        /// One frame with the palette shown after the field, as in the editor. Returns the
        /// field's answer and the palette's rect.
        fn frame_with_palette(&mut self, events: Vec<Event>) -> (TextFieldResult, egui::Rect) {
            let (mut result, mut palette) = (TextFieldResult::None, egui::Rect::NOTHING);
            let input = RawInput { events, ..Default::default() };
            let mut out = self.ctx.run_ui(input, |ui| {
                result = show(ui, &mut self.canvas, &self.view);
                palette = crate::editor::palette::palette(ui, &mut self.canvas, &mut None);
            });
            out.textures_delta.clear();
            (result, palette)
        }
        /// A click at `p` over three frames; returns the field's answer to each.
        fn click(&mut self, p: egui::Pos2) -> Vec<TextFieldResult> {
            let button = |pressed| Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
            [vec![Event::PointerMoved(p)], vec![button(true)], vec![button(false)]].into_iter().map(|e| self.frame_with_palette(e).0).collect()
        }
    }

    #[test]
    fn the_click_that_opened_the_field_does_not_close_it() {
        // The press began the text; even if its release lands off the field (the worst case),
        // it isn't a click elsewhere.
        let mut rig = Rig::new();
        let p = pos2(5., 5.);
        let button = |pressed| Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
        assert_eq!(rig.frame(vec![Event::PointerMoved(p), button(true)]).0, TextFieldResult::None);
        assert_eq!(rig.frame(vec![button(false)]).0, TextFieldResult::None);
        assert_eq!(rig.frame(vec![]).0, TextFieldResult::None);
        assert_eq!(rig.frame(vec![Event::Text("ok".into())]), (TextFieldResult::None, true));
        assert_eq!(rig.canvas.text_edit().unwrap().text, "ok");
    }
    #[test]
    fn a_release_just_off_new_text_does_not_close_it() {
        // The press began the text at its own position; frames run while the button is held;
        // the release lands 1 px up and left, on the canvas rather than the field.
        let mut rig = Rig::new();
        let at = rig.view.image_to_screen(pos2(20., 20.));
        let button = |pos, pressed| Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
        assert_eq!(rig.frame_over_canvas(vec![Event::PointerMoved(at), button(at, true)]), TextFieldResult::None);
        assert_eq!(rig.frame_over_canvas(vec![]), TextFieldResult::None);
        assert_eq!(rig.frame_over_canvas(vec![]), TextFieldResult::None);
        let off = at - egui::vec2(1., 1.);
        assert_eq!(rig.frame_over_canvas(vec![Event::PointerMoved(off), button(off, false)]), TextFieldResult::None);
        assert_eq!(rig.frame_over_canvas(vec![]), TextFieldResult::None);
        assert_eq!(rig.frame_over_canvas(vec![Event::Text("x".into())]), TextFieldResult::None);
        assert_eq!(rig.canvas.text_edit().map(|t| t.text.as_str()), Some("x"), "still open and typing");
    }
    #[test]
    fn a_click_on_the_palette_keeps_typing_and_a_click_elsewhere_commits() {
        let mut rig = Rig::new();
        rig.frame_with_palette(vec![]);
        let (_, palette) = rig.frame_with_palette(vec![]);
        // The palette's rounded end, clear of its buttons.
        let on_palette = egui::pos2(palette.min.x + 4.0, palette.center().y);
        assert!(rig.click(on_palette).iter().all(|r| *r == TextFieldResult::None));
        assert_eq!(rig.frame_with_palette(vec![]).0, TextFieldResult::None);
        assert!(rig.canvas.text_edit().is_some(), "still typing");
        let elsewhere = egui::pos2(palette.center().x, palette.min.y - 300.0);
        assert_eq!(rig.click(elsewhere).last(), Some(&TextFieldResult::Commit));
    }

    #[test]
    fn the_field_takes_focus_and_types_into_the_canvas() {
        let mut rig = Rig::new();
        rig.frame(vec![]);
        let (result, ime) = rig.frame(vec![Event::Text("hi ".into())]);
        assert_eq!(result, TextFieldResult::None);
        assert!(ime, "the input method is on while typing");
        assert_eq!(rig.canvas.text_edit().unwrap().text, "hi ");
    }
    #[test]
    fn pinyin_enter_picks_the_candidate_and_a_later_enter_commits() {
        let mut rig = Rig::new();
        rig.frame(vec![]);
        rig.frame(vec![Event::Text("hi ".into())]);
        assert_eq!(rig.frame(vec![preedit("nihao")]).0, TextFieldResult::None);
        assert_eq!(rig.frame(vec![preedit(""), commit("你好"), key(Key::Enter)]).0, TextFieldResult::None);
        assert_eq!(rig.canvas.text_edit().unwrap().text, "hi 你好");
        assert_eq!(rig.frame(vec![key(Key::Enter)]).0, TextFieldResult::Commit);
    }
    #[test]
    fn escape_discards_and_losing_focus_commits() {
        let mut rig = Rig::new();
        rig.frame(vec![]);
        rig.frame(vec![]);
        assert_eq!(rig.frame(vec![key(Key::Escape)]).0, TextFieldResult::Discard);
        let mut rig = Rig::new();
        rig.frame(vec![]);
        rig.frame(vec![]);
        let focused = rig.ctx.memory(|m| m.focused()).expect("the field has focus");
        rig.ctx.memory_mut(|m| m.surrender_focus(focused));
        assert_eq!(rig.frame(vec![]).0, TextFieldResult::Commit);
    }
    #[test]
    fn no_field_and_no_input_method_without_text() {
        let mut rig = Rig::new();
        rig.canvas.discard_text();
        assert_eq!(rig.frame(vec![]), (TextFieldResult::None, false));
        assert_eq!(rig.frame(vec![]), (TextFieldResult::None, false));
    }
}
