//! How the window looks: the Escapement Project's face for its desktop apps, which
//! `escapement-tickwave-desktop` shares with tickwave's viewer, and the parts that are Verge's own.

use egui::{Color32, Context, Theme};
use escapement_tickwave_desktop::{DAY, NIGHT, motion};

pub use escapement_tickwave_desktop::{
    FONT_LICENCES, Face, RADIUS, Role, face, focus_ring, space, text,
};

/// Sets the project's look, with buttons that are filled where the shared one draws an outline.
pub fn install(ctx: &Context) {
    escapement_tickwave_desktop::install(ctx);
    for (theme, face) in [(Theme::Light, &DAY), (Theme::Dark, &NIGHT)] {
        ctx.style_mut_of(theme, |style| {
            let widgets = &mut style.visuals.widgets;
            widgets.inactive.weak_bg_fill = face.raised;
            for on in [&mut widgets.hovered, &mut widgets.active, &mut widgets.open] {
                on.weak_bg_fill = face.washed(face.raised);
            }
        });
    }
}

/// A status and its colours. Fault and attention are hard to tell apart by hue alone, so wherever
/// one is drawn, words or a glyph say which.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    /// Something needs a look: the jumper, going back to stock, installing anyway.
    Attention,
    /// Something failed.
    Fault,
}

impl Status {
    /// For text and lines.
    #[must_use]
    pub fn ink(self, face: &Face) -> Color32 {
        match self {
            Status::Attention => face.attention_ink,
            Status::Fault => face.fault_ink,
        }
    }

    /// For areas, with [`Face::on_status`] on them.
    #[must_use]
    pub fn fill(self, face: &Face) -> Color32 {
        match self {
            Status::Attention => face.attention_fill,
            Status::Fault => face.fault_fill,
        }
    }
}

/// An action slab's height.
pub const SLOT_HEIGHT: f32 = 48.0;

/// The licence of the icon, one of the project's marks, for the About view and the distribution.
pub const ICON_LICENCE: &str = include_str!("../icons/CC-BY-4.0.txt");

/// Verge's app icon, beside its name in the strip. At launch it plays the mark's sequence once,
/// on the icon's own pixels, and rests on the icon.
#[derive(Default)]
pub struct Mark {
    /// The texture, its pixels, and whether they are the ones for a fine display.
    icon: Option<(bool, egui::TextureHandle, crate::mark::Icon)>,
    /// When the strip first drew it.
    shown: Option<f64>,
}

impl Mark {
    pub fn show(&mut self, ui: &mut egui::Ui) {
        const SIZE: f32 = 24.0;
        let ppp = ui.ctx().pixels_per_point();
        // The 24 px icon is fitted to whole pixels; a fine display takes the 48.
        let fine = ppp > 1.25;
        if self.icon.as_ref().is_none_or(|(was, _, _)| *was != fine) {
            let png: &[u8] = if fine {
                include_bytes!("../icons/verge-48.png")
            } else {
                include_bytes!("../icons/verge-24.png")
            };
            let icon = eframe::icon_data::from_png_bytes(png).expect("the mark is a PNG");
            let image = egui::ColorImage::from_rgba_unmultiplied(
                [icon.width as usize, icon.height as usize],
                &icon.rgba,
            );
            let texture = ui
                .ctx()
                .load_texture("verge-mark", image, egui::TextureOptions::LINEAR);
            // The icons are drawn in the day face's plate and lume, the same in both faces.
            let pixels =
                crate::mark::Icon::from_rgba(icon.width as usize, &icon.rgba, DAY.plate, DAY.lume);
            self.icon = Some((fine, texture, pixels));
        }
        let (rect, _) = ui.allocate_exact_size(egui::vec2(SIZE, SIZE), egui::Sense::hover());
        // On the physical pixel grid, for the play and the icon alike, so the hand over between them
        // does not shift the mark by part of a pixel.
        let rect = egui::Rect::from_min_size(
            ((rect.min.to_vec2() * ppp).round() / ppp).to_pos2(),
            rect.size(),
        );
        let Some((_, texture, pixels)) = &self.icon else {
            return;
        };
        let now = ui.input(|i| i.time);
        let t = (now - *self.shown.get_or_insert(now)) as f32;
        if motion(ui.ctx()) && t < crate::mark::END {
            let colours = crate::mark::Colours::of(face(ui.ctx()), false);
            let frame = crate::mark::at(t);
            let geometry = if fine {
                &crate::mark::MASTER
            } else {
                &crate::mark::FITTED_24
            };
            // On a display whose pixels do not land on the icon's (a scale of 1.5, say) there is
            // no pixel-exact hand over to make: draw it with shapes.
            if (SIZE * ppp).round() as usize == pixels.side {
                crate::mark::paint_exact(
                    ui.painter(),
                    rect,
                    geometry,
                    &frame,
                    &colours,
                    ppp,
                    pixels,
                );
            } else {
                crate::mark::paint(ui.painter(), rect, geometry, &frame, &colours);
            }
            ui.ctx().request_repaint();
            return;
        }
        egui::Image::new(egui::load::SizedTexture::new(
            texture.id(),
            egui::vec2(SIZE, SIZE),
        ))
        .paint_at(ui, rect);
    }
}
