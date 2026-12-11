//! El aspecto del launcher: tema oscuro con un color de acento, tarjetas redondeadas y textos algo
//! más grandes que los de egui por defecto.

use eframe::egui::{self, Color32, CornerRadius, FontId, Margin, RichText, Stroke, TextStyle};

pub const BG: Color32 = Color32::from_rgb(0x12, 0x14, 0x19);
pub const SIDEBAR: Color32 = Color32::from_rgb(0x0D, 0x0F, 0x13);
pub const CARD: Color32 = Color32::from_rgb(0x1B, 0x1E, 0x26);
pub const CARD_HI: Color32 = Color32::from_rgb(0x23, 0x27, 0x31);
pub const LINE: Color32 = Color32::from_rgb(0x2B, 0x30, 0x3B);
pub const TEXT: Color32 = Color32::from_rgb(0xE6, 0xE8, 0xEE);
pub const MUTED: Color32 = Color32::from_rgb(0x8B, 0x92, 0xA3);
pub const ACCENT: Color32 = Color32::from_rgb(0x7C, 0x5C, 0xFF);
pub const ACCENT_DIM: Color32 = Color32::from_rgb(0x3A, 0x2F, 0x73);
pub const GOOD: Color32 = Color32::from_rgb(0x3D, 0xD6, 0x8C);
pub const WARN: Color32 = Color32::from_rgb(0xFF, 0xB8, 0x4D);
pub const BAD: Color32 = Color32::from_rgb(0xFF, 0x5C, 0x6C);

pub fn apply(ctx: &egui::Context) {
    ctx.all_styles_mut(|style| {
        style.text_styles = [
            (TextStyle::Heading, FontId::proportional(24.0)),
            (TextStyle::Body, FontId::proportional(15.0)),
            (TextStyle::Button, FontId::proportional(15.0)),
            (TextStyle::Small, FontId::proportional(12.5)),
            (TextStyle::Monospace, FontId::monospace(13.5)),
        ]
        .into();
        style.spacing.item_spacing = egui::vec2(10.0, 8.0);
        style.spacing.button_padding = egui::vec2(14.0, 7.0);
        style.spacing.interact_size.y = 30.0;
        style.spacing.combo_width = 220.0;

        let v = &mut style.visuals;
        v.dark_mode = true;
        v.override_text_color = Some(TEXT);
        v.panel_fill = BG;
        v.window_fill = CARD;
        v.extreme_bg_color = Color32::from_rgb(0x0F, 0x11, 0x16);
        v.faint_bg_color = CARD_HI;
        v.selection.bg_fill = ACCENT_DIM;
        v.selection.stroke = Stroke::new(1.0, ACCENT);
        v.hyperlink_color = ACCENT;
        let r = CornerRadius::same(8);
        for (w, fill) in [
            (&mut v.widgets.noninteractive, CARD),
            (&mut v.widgets.inactive, CARD_HI),
            (&mut v.widgets.hovered, Color32::from_rgb(0x2E, 0x33, 0x40)),
            (&mut v.widgets.active, ACCENT_DIM),
            (&mut v.widgets.open, CARD_HI),
        ] {
            w.corner_radius = r;
            w.bg_fill = fill;
            w.weak_bg_fill = fill;
        }
        v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, LINE);
        v.widgets.inactive.bg_stroke = Stroke::new(1.0, LINE);
        v.widgets.hovered.bg_stroke = Stroke::new(1.0, ACCENT);
    });
}

/// Una tarjeta: fondo algo más claro, borde fino y esquinas redondeadas.
pub fn card<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    egui::Frame::new()
        .fill(CARD)
        .stroke(Stroke::new(1.0, LINE))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::same(18))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
        .inner
}

/// Título de un apartado, con su subtítulo en gris.
pub fn title(ui: &mut egui::Ui, title: &str, subtitle: &str) {
    ui.add_space(4.0);
    ui.label(RichText::new(title).size(26.0).strong());
    ui.label(RichText::new(subtitle).color(MUTED));
    ui.add_space(12.0);
}

/// Título pequeño dentro de una tarjeta.
pub fn section(ui: &mut egui::Ui, text: &str) {
    ui.label(RichText::new(text).size(17.0).strong());
    ui.add_space(2.0);
}

/// Un botón de color de acento.
pub fn primary(text: impl Into<String>, size: f32) -> egui::Button<'static> {
    egui::Button::new(
        RichText::new(text.into())
            .size(size)
            .strong()
            .color(Color32::WHITE),
    )
    .fill(ACCENT)
    .stroke(Stroke::NONE)
    .corner_radius(CornerRadius::same(10))
}

/// Una pastilla de estado (texto corto sobre fondo de color).
pub fn chip(ui: &mut egui::Ui, text: &str, color: Color32) {
    egui::Frame::new()
        .fill(color.gamma_multiply(0.18))
        .corner_radius(CornerRadius::same(20))
        .inner_margin(Margin::symmetric(10, 3))
        .show(ui, |ui| {
            ui.label(RichText::new(text).size(13.0).color(color).strong());
        });
}

/// Una cifra grande con su etiqueta debajo, para las tarjetas de resumen.
pub fn stat(ui: &mut egui::Ui, value: &str, label: &str, color: Color32) {
    ui.vertical(|ui| {
        ui.label(RichText::new(value).size(24.0).strong().color(color));
        ui.label(RichText::new(label).size(12.5).color(MUTED));
    });
}
