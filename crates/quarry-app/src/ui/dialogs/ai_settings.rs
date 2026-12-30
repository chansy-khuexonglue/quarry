//! AI Settings: Anthropic API key, model and effort for the AI assistant.

use crate::ui::theme::{self, ic};
use eframe::egui::{self, Key, RichText};
use quarry_core::AiSettings;
use quarry_core::ai::{EFFORTS, MODELS};

pub enum AiSettingsResult {
    None,
    Cancel,
    Save(AiSettings),
}

pub struct AiSettingsDialog {
    settings: AiSettings,
    show_key: bool,
    focus_set: bool,
}

const FIELD_W: f32 = 300.0;

impl AiSettingsDialog {
    pub fn new(settings: AiSettings) -> Self {
        Self { settings, show_key: false, focus_set: false }
    }

    pub fn show(&mut self, ctx: &egui::Context) -> AiSettingsResult {
        let mut result = AiSettingsResult::None;
        let modal =
            egui::Modal::new(egui::Id::unique("ai_settings_dialog")).frame(theme::dialog_frame(ctx)).show(ctx, |ui| {
                let p = theme::palette(ui);
                ui.set_width(440.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new(ic::SPARKLE).size(22.0).color(p.accent));
                    ui.vertical(|ui| {
                        ui.label(RichText::new("AI Settings").size(18.0).strong());
                        ui.label(RichText::new("Ask Claude to write, explain and fix SQL").small().color(p.muted));
                    });
                });
                ui.add_space(14.0);

                let env_key = std::env::var("ANTHROPIC_API_KEY").is_ok_and(|k| !k.trim().is_empty());
                let mut enter = false;
                egui::Grid::new("ai_form").num_columns(2).spacing([14.0, 10.0]).show(ui, |ui| {
                    let label = |ui: &mut egui::Ui, s: &str| {
                        ui.label(RichText::new(s).color(p.muted));
                    };
                    label(ui, "API key");
                    ui.horizontal(|ui| {
                        let hint = if env_key { "Using ANTHROPIC_API_KEY" } else { "sk-ant-…" };
                        let r = ui.add(
                            egui::TextEdit::singleline(&mut self.settings.api_key)
                                .password(!self.show_key)
                                .hint_text(hint)
                                .desired_width(FIELD_W - 34.0),
                        );
                        if !self.focus_set {
                            if self.settings.api_key.is_empty() {
                                r.request_focus();
                            }
                            self.focus_set = true;
                        }
                        enter = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                        let (icon, tip) =
                            if self.show_key { (ic::EYE_SLASH, "Hide key") } else { (ic::EYE, "Show key") };
                        if theme::icon_button(ui, icon, tip, true).clicked() {
                            self.show_key = !self.show_key;
                        }
                    });
                    ui.end_row();

                    label(ui, "Model");
                    let current = self.settings.model_label().to_string();
                    theme::combo("ai_model").selected_text(current).width(FIELD_W).show_ui(ui, |ui| {
                        theme::prepare_menu(ui);
                        for (id, name) in MODELS {
                            ui.selectable_value(&mut self.settings.model, id.to_string(), *name);
                        }
                    });
                    ui.end_row();

                    label(ui, "Effort");
                    ui.horizontal(|ui| {
                        if !EFFORTS.contains(&self.settings.effort.as_str()) {
                            self.settings.effort = "medium".into();
                        }
                        for e in EFFORTS {
                            let label = capitalize(e);
                            ui.selectable_value(&mut self.settings.effort, e.to_string(), label);
                        }
                    });
                    ui.end_row();
                });
                ui.add_space(4.0);
                ui.label(
                    RichText::new("Higher effort thinks longer: better answers to hard questions, slower replies.")
                        .small()
                        .color(p.muted),
                );

                ui.add_space(12.0);
                egui::Frame::new()
                    .fill(p.accent.gamma_multiply(0.08))
                    .corner_radius(egui::CornerRadius::same(6))
                    .inner_margin(egui::Margin::symmetric(10, 8))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(
                        RichText::new(theme::il(
                            ic::INFO,
                            "When you ask, Quarry sends your message, the SQL in the editor and the names and types \
                             of your tables and columns to Anthropic. Row data is never sent.",
                        ))
                        .small()
                        .color(p.text),
                    );
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new(
                                "Get a key at console.anthropic.com. It is stored in Quarry's settings file \
                             (readable only by you).",
                            )
                            .small()
                            .color(p.muted),
                        );
                    });

                ui.add_space(14.0);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    theme::dialog_buttons(ui);
                    if theme::primary_button(ui, "Save", true).clicked() || enter {
                        let mut s = self.settings.clone();
                        s.api_key = s.api_key.trim().to_string();
                        result = AiSettingsResult::Save(s);
                    }
                    if ui.button("Cancel").clicked() {
                        result = AiSettingsResult::Cancel;
                    }
                });
            });
        if modal.should_close() && matches!(result, AiSettingsResult::None) {
            result = AiSettingsResult::Cancel;
        }
        result
    }
}

fn capitalize(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}
