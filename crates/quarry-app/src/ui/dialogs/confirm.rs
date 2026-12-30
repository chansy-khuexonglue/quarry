//! Generic confirmation / error modal.

use crate::ui::theme::{self, ic};
use eframe::egui::{self, Color32, CornerRadius, Margin, RichText, Stroke};

#[derive(Clone, Copy)]
pub enum ModalKind {
    Danger,
    Warning,
    Error,
}

/// Confirmation modal. Sets `decision` to Some(true/false) when answered.
#[allow(clippy::too_many_arguments)]
pub fn modal(
    ctx: &egui::Context,
    id: &str,
    kind: ModalKind,
    title: &str,
    message: &str,
    sql: Option<&str>,
    ok_label: &str,
    decision: &mut Option<bool>,
) {
    let resp = egui::Modal::new(egui::Id::unique(id)).frame(theme::dialog_frame(ctx)).show(ctx, |ui| {
        let p = theme::palette(ui);
        ui.set_width(440.0);
        let (icon, color) = match kind {
            ModalKind::Danger => (ic::TRASH, p.danger),
            ModalKind::Warning => (ic::WARNING, p.warning),
            ModalKind::Error => (ic::WARNING_CIRCLE, p.danger),
        };
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(egui::vec2(40.0, 40.0), egui::Sense::hover());
            ui.painter().circle_filled(rect.center(), 20.0, color.gamma_multiply(0.15));
            ui.painter().text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                icon,
                egui::FontId::proportional(20.0),
                color,
            );
            ui.add_space(6.0);
            ui.vertical(|ui| {
                ui.label(RichText::new(title).size(17.0).strong());
                ui.add(egui::Label::new(RichText::new(message).color(p.muted)).wrap());
            });
        });
        if let Some(sql) = sql {
            ui.add_space(10.0);
            egui::Frame::new()
                .fill(p.surface)
                .stroke(Stroke::new(1.0, p.border))
                .corner_radius(CornerRadius::same(6))
                .inner_margin(Margin::symmetric(10, 8))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(RichText::new(sql).monospace());
                });
        }
        ui.add_space(16.0);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            theme::dialog_buttons(ui);
            let ok = match kind {
                ModalKind::Error => theme::primary_button(ui, ok_label, true),
                _ => ui.add(egui::Button::new(RichText::new(ok_label).color(Color32::WHITE).strong()).fill(color)),
            };
            if ok.clicked() {
                *decision = Some(true);
            }
            if !matches!(kind, ModalKind::Error) && ui.button("Cancel").clicked() {
                *decision = Some(false);
            }
        });
    });
    if resp.should_close() && decision.is_none() {
        *decision = Some(false);
    }
}
