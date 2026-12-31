//! The controls of the Bench page, drawn as tickwave's viewer draws its own.

use super::*;
use egui::{
    Color32, Galley, Rect, Response, RichText, Sense, StrokeKind, TextWrapMode, WidgetInfo, pos2,
};
use escapement_tickwave_egui::icons::{self, Mark};
use escapement_tickwave_egui::modal;

/// How tall a control at the foot is.
pub(super) const TALL: f32 = 28.0;

/// `words` laid out as wide as they are, or in the `wide` there is, by `wrap`.
pub(super) fn laid(ui: &Ui, words: RichText, wrap: TextWrapMode, wide: f32) -> Arc<Galley> {
    egui::WidgetText::from(words).into_galley(ui, Some(wrap), wide, egui::TextStyle::Body)
}

/// What a control the size of its words has in front of them.
pub(super) enum Sign {
    Dot,
    Square,
}

pub(super) fn named(by: Response, name: &str) -> Response {
    let (enabled, words) = (by.enabled(), name.to_owned());
    by.widget_info(|| WidgetInfo::labeled(egui::Role::Button, enabled, &words));
    by
}

/// [`named`], with what it is set to, which a screen reader says after the name.
pub(super) fn valued(by: Response, name: &str, value: &str) -> Response {
    let enabled = by.enabled();
    by.widget_info(|| {
        let mut info = WidgetInfo::labeled(egui::Role::Button, enabled, name);
        info.current_text_value = Some(value.to_owned());
        info
    });
    by
}

/// A line between two things at the foot.
pub(super) fn apart(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(17.0, TALL), Sense::hover());
    let line = Stroke::new(1.0, style::face(ui.ctx()).hair);
    ui.painter().vline(
        rect.center().x,
        rect.shrink2(vec2(0.0, 5.0)).y_range(),
        line,
    );
}

pub(super) fn wash(ui: &Ui, rect: Rect, by: &Response, open: bool) {
    if open || by.hovered() || by.is_pointer_button_down_on() {
        ui.painter()
            .rect_filled(rect, 6.0, style::face(ui.ctx()).wash());
    }
    if by.has_focus() {
        let ring = Stroke::new(1.5, style::face(ui.ctx()).ink);
        ui.painter()
            .rect_stroke(rect, 6.0, ring, StrokeKind::Inside);
    }
}

pub(super) fn chevron(ui: &Ui, at: egui::Pos2, open: bool) {
    let y = if open { -2.0 } else { 2.0 };
    let points = [at + vec2(-3.5, -y), at + vec2(0.0, y), at + vec2(3.5, -y)];
    let line = Stroke::new(1.4, style::face(ui.ctx()).ink_2);
    ui.painter().add(egui::Shape::line(points.to_vec(), line));
}

/// Words that can be pressed, with no edge until the pointer is on them. `true` beside a bit has it
/// as a figure.
pub(super) fn entry(
    ui: &mut Ui,
    mark: Option<Mark>,
    bits: &[(&str, bool)],
    drops: bool,
    open: bool,
) -> Response {
    let face = style::face(ui.ctx());
    let mut job = egui::text::LayoutJob::default();
    for (k, (words, figure)) in bits.iter().enumerate() {
        let role = if *figure { Role::Figures } else { Role::Body };
        let lead = if k == 0 { 0.0 } else { 7.0 };
        let ink = if *figure || open || bits.len() == 1 {
            face.ink
        } else {
            face.ink_2
        };
        job.append(
            words,
            lead,
            egui::TextFormat {
                font_id: role.font(),
                color: ink,
                valign: egui::Align::Center,
                ..Default::default()
            },
        );
    }
    let before = if mark.is_some() {
        icons::ROOM + 7.0
    } else {
        0.0
    };
    let after = if drops { 16.0 } else { 0.0 };
    let room = (ui.available_width() - before - after - 20.0).max(20.0);
    let words = egui::WidgetText::from(job).into_galley(
        ui,
        Some(TextWrapMode::Truncate),
        room,
        egui::TextStyle::Body,
    );
    let size = vec2(20.0 + before + words.size().x + after, TALL);
    let (rect, by) = ui.allocate_exact_size(size, Sense::click());
    wash(ui, rect, &by, open);
    let mut x = rect.left() + 10.0;
    if let Some(mark) = mark {
        let at = pos2(x + icons::ROOM / 2.0, rect.center().y);
        icons::draw(ui.painter(), mark, at, face.ink_2);
        x += before;
    }
    let at = pos2(x, rect.center().y - words.size().y / 2.0);
    ui.painter().galley(at, words, face.ink);
    if drops {
        chevron(ui, pos2(rect.right() - 12.0, rect.center().y), open);
    }
    let all: Vec<&str> = bits.iter().map(|(words, _)| *words).collect();
    named(by, &all.join(" "))
}

/// The page's main action, filled with ink. `off` says why it can't be pressed.
pub(super) fn main_button(ui: &mut Ui, words: &str, sign: Sign, off: Option<&str>) -> Response {
    let face = style::face(ui.ctx());
    let galley = laid(ui, text(Role::Action, words), TextWrapMode::Extend, 0.0);
    let size = vec2(galley.size().x + 40.0, TALL);
    let sense = if off.is_none() {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, by) = ui.allocate_exact_size(size, sense);
    let ground = match (off, by.hovered()) {
        (Some(_), _) => face.raised,
        (None, true) => face.ink_2,
        (None, false) => face.ink,
    };
    let ink = if off.is_some() { face.ink_2 } else { face.page };
    ui.painter().rect_filled(rect, 6.0, ground);
    let at = pos2(rect.left() + 17.0, rect.center().y);
    match sign {
        Sign::Dot => {
            ui.painter().circle_filled(at, 4.5, ink);
        }
        Sign::Square => {
            let square = Rect::from_center_size(at, vec2(8.5, 8.5));
            ui.painter().rect_filled(square, 1.0, ink);
        }
    }
    let at = pos2(rect.left() + 28.0, rect.center().y - galley.size().y / 2.0);
    ui.painter()
        .galley_with_override_text_color(at, galley, ink);
    if by.has_focus() {
        let ring = Stroke::new(1.5, face.ink);
        ui.painter()
            .rect_stroke(rect.expand(2.5), 8.0, ring, StrokeKind::Outside);
    }
    let by = named(by, words);
    match off {
        Some(why) => by.on_hover_text(why),
        None => by,
    }
}

/// An on and off switch called `name`.
pub(super) fn switch(ui: &mut Ui, name: &str, on: bool) -> Response {
    let face = style::face(ui.ctx());
    let (rect, by) = ui.allocate_exact_size(vec2(32.0, TALL), Sense::click());
    let track = Rect::from_center_size(rect.center(), vec2(32.0, 18.0));
    let (ground, edge, knob) = if on {
        (face.ink, face.ink, face.page)
    } else {
        (Color32::TRANSPARENT, face.rule, face.ink_2)
    };
    ui.painter().rect(
        track,
        9.0,
        ground,
        Stroke::new(1.0, edge),
        StrokeKind::Inside,
    );
    let x = if on {
        track.right() - 9.0
    } else {
        track.left() + 9.0
    };
    ui.painter()
        .circle_filled(pos2(x, track.center().y), 5.5, knob);
    if by.has_focus() || by.hovered() {
        let ring = Stroke::new(1.0, face.ink_2);
        ui.painter()
            .rect_stroke(track.expand(2.0), 11.0, ring, StrokeKind::Outside);
    }
    by.widget_info(|| WidgetInfo::selected(egui::Role::Switch, ui.is_enabled(), on, name));
    by
}

/// One of a few short choices in a row.
pub(super) fn pill(ui: &mut Ui, words: &str, on: bool) -> Response {
    let face = style::face(ui.ctx());
    let ink = if on { face.page } else { face.ink };
    let galley = laid(ui, text(Role::Body, words), TextWrapMode::Extend, 0.0);
    let (rect, by) = ui.allocate_exact_size(vec2(galley.size().x + 20.0, 24.0), Sense::click());
    if on {
        ui.painter().rect_filled(rect, 12.0, face.ink);
    } else {
        wash(ui, rect, &by, false);
        ui.painter()
            .rect_stroke(rect, 12.0, Stroke::new(1.0, face.hair), StrokeKind::Inside);
    }
    let at = rect.center() - galley.size() / 2.0;
    ui.painter()
        .galley_with_override_text_color(at, galley, ink);
    by.widget_info(|| WidgetInfo::selected(egui::Role::Button, ui.is_enabled(), on, words));
    by
}

/// One of several, with what it means under it.
pub(super) fn option(ui: &mut Ui, p: &Palette, words: &str, says: &str, on: bool) -> Response {
    let radio = egui::Role::RadioButton;
    line(ui, p, (radio, words, says), on, |ui, at, ink| {
        ui.painter().circle_stroke(at, 6.0, Stroke::new(1.3, ink));
        if on {
            ui.painter().circle_filled(at, 3.2, ink);
        }
    })
}

/// Shown or not, with what it is under it.
pub(super) fn tick(ui: &mut Ui, p: &Palette, words: &str, says: &str, on: bool) -> Response {
    let check = egui::Role::CheckBox;
    line(ui, p, (check, words, says), on, |ui, at, ink| {
        let square = Rect::from_center_size(at, vec2(12.0, 12.0));
        ui.painter()
            .rect_stroke(square, 2.0, Stroke::new(1.3, ink), StrokeKind::Inside);
        if on {
            icons::sized(ui.painter(), (Mark::Done, 10.0), at, ink);
        }
    })
}

fn line(
    ui: &mut Ui,
    p: &Palette,
    (role, words, says): (egui::Role, &str, &str),
    on: bool,
    sign: impl FnOnce(&Ui, egui::Pos2, Color32),
) -> Response {
    let wide = ui.available_width();
    let name = match says {
        "" => words.to_owned(),
        says => format!("{words}, {says}"),
    };
    let [words, says] = [text(Role::Body, words), text(Role::Label, says)]
        .map(|rich| laid(ui, rich, TextWrapMode::Wrap, wide - 24.0));
    let tall = words.size().y + says.size().y + 14.0;
    let (rect, by) = ui.allocate_exact_size(vec2(wide, tall), Sense::click());
    wash(ui, rect.expand2(vec2(8.0, 0.0)), &by, false);
    let dim = |ink: Color32| {
        if ui.is_enabled() {
            ink
        } else {
            ink.gamma_multiply(0.5)
        }
    };
    let top = rect.top() + 6.0;
    let at = pos2(rect.left() + 8.0, top + words.size().y / 2.0);
    sign(ui, at, dim(if on { p.ink } else { p.ink_2 }));
    let at = pos2(rect.left() + 24.0, top);
    let under = at + vec2(0.0, words.size().y + 1.0);
    let painter = ui.painter();
    painter.galley_with_override_text_color(at, words, dim(p.ink));
    painter.galley_with_override_text_color(under, says, dim(p.ink_2));
    by.widget_info(|| WidgetInfo::selected(role, ui.is_enabled(), on, &*name));
    by
}

/// A marker in the list: when it came, and what it says.
pub(super) fn marker_line(ui: &mut Ui, at: &str, says: &str, on: bool) -> Response {
    let face = style::face(ui.ctx());
    let (rect, by) = ui.allocate_exact_size(vec2(ui.available_width(), TALL), Sense::click());
    wash(ui, rect.expand2(vec2(8.0, 0.0)), &by, on);
    let piece = |words: &str, role, ink| {
        let (words, wide) = (text(role, words).color(ink), rect.width() - 110.0);
        laid(ui, words, TextWrapMode::Truncate, wide)
    };
    for (x, words) in [
        (0.0, piece(at, Role::Figures, face.ink)),
        (110.0, piece(says, Role::Body, face.ink_2)),
    ] {
        let at = pos2(rect.left() + x, rect.center().y - words.size().y / 2.0);
        ui.painter().galley(at, words, face.ink);
    }
    let name = format!("{at} · {says}");
    by.widget_info(|| WidgetInfo::selected(egui::Role::Button, ui.is_enabled(), on, &name));
    by
}

pub(super) fn quiet(ui: &mut Ui, words: &str) {
    let ink = style::face(ui.ctx()).ink_2;
    ui.add(egui::Label::new(text(Role::Body, words).color(ink)).wrap());
}

/// Words that lead to what they say.
pub(super) fn link(ui: &mut Ui, role: Role, words: &str) -> Response {
    let face = style::face(ui.ctx());
    let rich = text(role, words).color(face.ink);
    let by = ui.add(egui::Label::new(rich).sense(Sense::click()));
    let y = by.rect.bottom() - 0.5;
    let ink = if by.hovered() || by.has_focus() {
        face.ink
    } else {
        face.ink_2
    };
    ui.painter()
        .hline(by.rect.x_range(), y, Stroke::new(1.0, ink));
    by.on_hover_cursor(egui::CursorIcon::PointingHand)
}

pub(super) fn figure(ui: &mut Ui, words: &str) {
    let ink = style::face(ui.ctx()).ink;
    ui.label(text(Role::Figures, words).color(ink));
}

/// 25,000 as "25k".
pub(super) fn thousands(rate: u32) -> String {
    if rate.is_multiple_of(1000) {
        format!("{}k", rate / 1000)
    } else {
        rate.to_string()
    }
}

/// Asks `title` in a dialog. `Some(true)` for `yes`, `Some(false)` for Back.
pub(super) fn ask(ui: &Ui, title: &str, words: &str, yes: &str) -> Option<bool> {
    let p = palette(style::face(ui.ctx()));
    let shown = modal::show(
        ui.ctx(),
        &p,
        egui::Id::unique("bench-question"),
        460.0,
        |ui| {
            modal::title(ui, &p, title);
            ui.add(egui::Label::new(text(Role::Body, words).color(p.ink)).wrap());
            modal::buttons(ui, &["Back", yes], |ui| {
                let back = ui.button("Back").clicked();
                let yes = modal::primary(ui, &p, true, yes);
                crate::app::opened(ui, &yes);
                match (yes.clicked(), back) {
                    (true, _) => Some(true),
                    (_, true) => Some(false),
                    _ => None,
                }
            })
        },
    );
    shown.inner.or(shown.should_close().then_some(false))
}
