//! AI chat, shown as the window's secondary side bar (VS Code chat style).
//! It talks to Claude about the active query tab's connection and editor
//! SQL. SQL in replies gets Insert / Replace / Copy (and Run, for read-only
//! statements) buttons.

use crate::state::ConnState;
use crate::ui::theme::{self, ic};
use eframe::egui::{self, CornerRadius, Key, Margin, Modifiers, RichText, Stroke};
use quarry_core::ai::{self, AiEvent, AiJob, ChatMessage, ChatRequest, MODELS, Role, Segment};
use quarry_core::{AiSettings, Notify};
use std::time::{Duration, Instant};

/// Schema outlines are re-read after this long (or when the database changes).
const SCHEMA_TTL: Duration = Duration::from_secs(600);

/// What the panel asks the app to do.
pub enum AiOutput {
    /// Put SQL in the active query editor (a new tab when there is none).
    Replace(String),
    Insert(String),
    Run(String),
    OpenSettings,
    /// Switch the model (saved in the settings).
    SetModel(String),
}

/// Everything a request needs from the tab and the session.
pub struct AskContext<'a> {
    pub conn: Option<&'a ConnState>,
    pub database: Option<String>,
    pub editor_sql: &'a str,
    /// Where the context comes from, e.g. the active tab's title.
    pub source: String,
    pub settings: &'a AiSettings,
    pub notify: Notify,
}

struct Turn {
    role: Role,
    /// Shown in the chat.
    display: String,
    /// Sent to the API (user turns may carry the editor SQL too).
    content: String,
}

struct SchemaCache {
    conn: u64,
    database: Option<String>,
    at: Instant,
    text: String,
}

#[derive(Default)]
pub struct AiPanel {
    pub open: bool,
    input: String,
    turns: Vec<Turn>,
    job: Option<AiJob>,
    /// Reply text received so far for the running request.
    streaming: String,
    status: String,
    error: Option<String>,
    /// Note under the last reply (cut off, stopped…).
    notice: Option<String>,
    schema: Option<SchemaCache>,
    /// Editor SQL sent with the last message (not re-sent while unchanged).
    last_sent_sql: Option<String>,
    focus_input: bool,
}

impl AiPanel {
    pub fn toggle(&mut self) {
        self.open = !self.open;
        self.focus_input = self.open;
    }

    pub fn show_and_focus(&mut self) {
        self.open = true;
        self.focus_input = true;
    }

    /// A sample exchange for screenshots.
    pub fn demo_conversation(&mut self) {
        let turn = |role, text: &str| Turn { role, display: text.into(), content: text.into() };
        self.turns = vec![
            turn(Role::User, "Which customers spent the most this year? Top 5 with their order count."),
            turn(
                Role::Assistant,
                "This joins customers to their orders from this year and ranks them by total spent:\n\n```sql\nSELECT c.name,\n       COUNT(o.id)  AS orders,\n       SUM(o.total) AS spent\nFROM customers c\nJOIN orders o ON o.customer_id = c.id\nWHERE o.created_at >= DATE('now', 'start of year')\nGROUP BY c.id, c.name\nORDER BY spent DESC\nLIMIT 5;\n```\n\nGrouping by c.id keeps two customers with the same name apart.",
            ),
            turn(Role::User, "Explain this query"),
        ];
        self.streaming = "It adds up each customer's order totals:\n- JOIN pairs every order with its customer\n- GROUP BY c.name gives one row per".into();
        self.status = "Writing…".into();
        // A job that never finishes keeps the "streaming" look.
        let (_tx, rx) = std::sync::mpsc::channel();
        std::mem::forget(_tx);
        self.job = Some(AiJob::idle(rx));
    }

    fn new_chat(&mut self) {
        if let Some(job) = self.job.take() {
            job.cancel();
        }
        self.turns.clear();
        self.streaming.clear();
        self.error = None;
        self.notice = None;
        self.last_sent_sql = None;
        self.focus_input = true;
    }

    /// Takes the last user turn back out (after a failed request) and puts
    /// its text back in the input box, so the conversation keeps alternating.
    fn take_back_last_question(&mut self) {
        if self.turns.last().is_some_and(|t| t.role == Role::User)
            && let Some(t) = self.turns.pop()
        {
            if self.input.trim().is_empty() {
                self.input = t.display;
            }
            self.last_sent_sql = None;
        }
    }

    /// Applies events from the running request.
    pub fn poll(&mut self) {
        let Some(job) = &self.job else { return };
        let mut finished = None;
        while let Ok(ev) = job.events.try_recv() {
            match ev {
                AiEvent::Status(s) => self.status = s,
                AiEvent::Schema(text) => {
                    if let Some(s) = &mut self.schema {
                        s.text = text;
                        s.at = Instant::now();
                    }
                }
                AiEvent::Text(t) => self.streaming.push_str(&t),
                AiEvent::Done(stop) => finished = Some(Ok(stop)),
                AiEvent::Error(e) => finished = Some(Err(e)),
            }
        }
        let Some(result) = finished else { return };
        self.job = None;
        let text = std::mem::take(&mut self.streaming);
        let keep = |this: &mut Self, text: String| {
            this.turns.push(Turn { role: Role::Assistant, display: text.clone(), content: text });
        };
        match result {
            Ok(stop) => match stop.as_str() {
                "refusal" => {
                    self.take_back_last_question();
                    self.error = Some("Claude declined this request. Try rephrasing it.".into());
                }
                "cancelled" if text.trim().is_empty() => self.take_back_last_question(),
                "cancelled" => {
                    keep(self, text);
                    self.notice = Some("Stopped.".into());
                }
                "max_tokens" => {
                    keep(self, text);
                    self.notice = Some("The reply was cut off because it got too long.".into());
                }
                _ if text.trim().is_empty() => {
                    self.take_back_last_question();
                    self.error = Some("Claude sent an empty reply. Try again.".into());
                }
                _ => keep(self, text),
            },
            Err(e) => {
                self.take_back_last_question();
                // A failed schema read is not worth caching.
                if e.starts_with("Could not read the schema") {
                    self.schema = None;
                }
                self.error = Some(e);
            }
        }
    }

    /// Sends `request` as the next user message.
    pub fn send(&mut self, request: &str, ctx: &AskContext<'_>) {
        let request = request.trim();
        if request.is_empty() || self.job.is_some() {
            return;
        }
        self.error = None;
        self.notice = None;
        let Some(conn) = ctx.conn else {
            self.error =
                Some("Open a query tab and pick a connection first: the assistant works with its schema.".into());
            return;
        };
        if ctx.settings.resolved_key().is_none() {
            self.error = Some("Add your Anthropic API key in AI Settings to start.".into());
            return;
        }

        let sql = ctx.editor_sql.trim();
        let send_sql = (!sql.is_empty() && self.last_sent_sql.as_deref() != Some(sql)).then_some(sql);
        let content = ai::user_message(request, send_sql);
        if send_sql.is_some() {
            self.last_sent_sql = Some(sql.to_string());
        }
        self.turns.push(Turn { role: Role::User, display: request.to_string(), content });

        let fresh = self.schema.as_ref().filter(|s| {
            s.conn == conn.cfg.id && s.database == ctx.database && s.at.elapsed() < SCHEMA_TTL && !s.text.is_empty()
        });
        let schema = fresh.map(|s| s.text.clone());
        if schema.is_none() {
            self.schema = Some(SchemaCache {
                conn: conn.cfg.id,
                database: ctx.database.clone(),
                at: Instant::now(),
                text: String::new(),
            });
        }
        let history = self.turns.iter().map(|t| ChatMessage { role: t.role, content: t.content.clone() }).collect();
        let req = ChatRequest {
            settings: ctx.settings.clone(),
            connection: conn.cfg.clone(),
            database: ctx.database.clone(),
            schema,
            history,
        };
        self.status = "Thinking…".into();
        self.streaming.clear();
        self.job = Some(ai::spawn_chat(req, ctx.notify.clone()));
    }

    pub fn ui(&mut self, ui: &mut egui::Ui, ctx: &AskContext<'_>) -> Vec<AiOutput> {
        self.poll();
        let mut out = vec![];
        let p = theme::palette(ui);
        let has_key = ctx.settings.resolved_key().is_some();

        // Title row, like VS Code's view headers: "CHAT" and its actions.
        ui.horizontal(|ui| {
            ui.set_height(30.0);
            ui.label(RichText::new("CHAT").size(11.0).strong().color(p.muted));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                if theme::icon_button(ui, ic::X, "Close chat", true).clicked() {
                    self.open = false;
                }
                let more = theme::icon_button(ui, ic::DOTS_THREE, "More actions", true);
                egui::Popup::menu(&more).show(|ui| {
                    theme::prepare_menu(ui);
                    if theme::menu_item(ui, ic::KEY, "AI Settings…") {
                        out.push(AiOutput::OpenSettings);
                        ui.close();
                    }
                    if theme::menu_item(ui, ic::TRASH, "Clear Chat") {
                        self.new_chat();
                        ui.close();
                    }
                });
                let can_reset = !self.turns.is_empty() || self.error.is_some();
                if theme::icon_button(ui, ic::PLUS, "New chat", can_reset).clicked() {
                    self.new_chat();
                }
            });
        });

        let input_id = egui::Id::unique("ai_input");
        let mut send_now = None;
        let busy = self.job.is_some();
        egui::Panel::bottom("ai_input_bar")
            .resizable(false)
            .frame(egui::Frame::new().inner_margin(Margin { left: 0, right: 0, top: 6, bottom: 8 }))
            .show(ui, |ui| {
                if ui.memory(|m| m.has_focus(input_id))
                    && !busy
                    && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter))
                {
                    send_now = Some(self.input.clone());
                }
                let focused = ui.memory(|m| m.has_focus(input_id));
                egui::Frame::new()
                    .fill(ui.visuals().text_edit_bg_color())
                    .stroke(Stroke::new(1.0, if focused { p.accent } else { p.border }))
                    .corner_radius(CornerRadius::same(6))
                    .inner_margin(Margin { left: 8, right: 6, top: 6, bottom: 4 })
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        // Context chip: what the question is about.
                        ui.horizontal(|ui| {
                            let chip = egui::Frame::new()
                                .stroke(Stroke::new(1.0, p.border))
                                .corner_radius(CornerRadius::same(4))
                                .inner_margin(Margin::symmetric(5, 1));
                            chip.show(ui, |ui| {
                                ui.label(
                                    RichText::new(theme::il(ic::FILE_SQL, &context_line(ctx))).small().color(p.muted),
                                );
                            });
                        });
                        let hint = if has_key {
                            "Ask Claude about your data or this query"
                        } else {
                            "Add an API key to start"
                        };
                        let r = ui.add(
                            egui::TextEdit::multiline(&mut self.input)
                                .id(input_id)
                                .hint_text(hint)
                                .frame(egui::Frame::NONE)
                                .desired_rows(2)
                                .desired_width(ui.available_width())
                                .interactive(has_key),
                        );
                        if self.focus_input && has_key {
                            r.request_focus();
                        }
                        self.focus_input = false;
                        // Bottom row: model picker, send / stop.
                        ui.horizontal(|ui| {
                            ui.spacing_mut().button_padding = egui::vec2(6.0, 2.0);
                            let model = ctx.settings.model_label().split(" · ").next().unwrap_or("").to_string();
                            let pick = ui.add(
                                egui::Button::new(
                                    RichText::new(format!("{model} {}", ic::CARET_DOWN)).small().color(p.muted),
                                )
                                .frame_when_inactive(false),
                            );
                            egui::Popup::menu(&pick).show(|ui| {
                                theme::prepare_menu(ui);
                                for (id, label) in MODELS {
                                    if ui.add(egui::Button::selectable(ctx.settings.model == *id, *label)).clicked() {
                                        out.push(AiOutput::SetModel(id.to_string()));
                                        ui.close();
                                    }
                                }
                            });
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if busy {
                                    if theme::icon_button(ui, ic::STOP, "Stop", true).clicked()
                                        && let Some(job) = &self.job
                                    {
                                        job.cancel();
                                    }
                                } else {
                                    let ready = has_key && !self.input.trim().is_empty();
                                    let color = if ready { p.accent } else { p.muted };
                                    let icon = RichText::new(ic::PAPER_PLANE_RIGHT).size(15.0).color(color);
                                    if theme::icon_button_rich(ui, icon, "Send (Enter)", has_key).clicked() {
                                        send_now = Some(self.input.clone());
                                    }
                                }
                            });
                        });
                    });
            });

        egui::ScrollArea::vertical().id_salt("ai_scroll").auto_shrink([false, false]).stick_to_bottom(true).show(
            ui,
            |ui| {
                ui.set_width(ui.available_width());
                if !has_key {
                    setup_card(ui, &p, &mut out);
                } else if self.turns.is_empty()
                    && self.job.is_none()
                    && let Some(q) = welcome(ui, &p, !ctx.editor_sql.trim().is_empty())
                {
                    send_now = Some(q);
                }
                for (i, turn) in self.turns.iter().enumerate() {
                    message_header(ui, &p, turn.role);
                    match turn.role {
                        Role::User => {
                            ui.add(
                                egui::Label::new(RichText::new(&turn.display).color(p.text)).wrap().selectable(true),
                            );
                        }
                        Role::Assistant => reply(ui, &p, &turn.display, i, &mut out),
                    }
                    ui.add_space(8.0);
                    ui.separator();
                }
                if self.job.is_some() {
                    message_header(ui, &p, Role::Assistant);
                    if !self.streaming.is_empty() {
                        reply(ui, &p, &self.streaming, usize::MAX, &mut out);
                    }
                    ui.horizontal(|ui| {
                        ui.add(egui::Spinner::new().size(12.0));
                        ui.label(RichText::new(&self.status).small().color(p.muted));
                    });
                }
                if let Some(n) = &self.notice {
                    ui.label(RichText::new(n).small().color(p.muted));
                }
                if let Some(e) = &self.error {
                    ui.add_space(6.0);
                    theme::error_banner(ui, e);
                }
            },
        );

        if let Some(text) = send_now
            && !text.trim().is_empty()
        {
            self.send(&text, ctx);
            if self.error.is_none() {
                self.input.clear();
            }
        }
        out
    }
}

/// "Query 1 · shop"
fn context_line(ctx: &AskContext<'_>) -> String {
    let mut parts = vec![ctx.source.clone()];
    match ctx.conn {
        Some(c) => parts.push(ctx.database.clone().unwrap_or_else(|| c.cfg.name.clone())),
        None => parts.push("no connection".into()),
    }
    parts.retain(|s| !s.is_empty());
    parts.join(" · ")
}

/// "You" / "Claude" with an avatar, above each message.
fn message_header(ui: &mut egui::Ui, p: &theme::Palette, role: Role) {
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let (icon, name, color) = match role {
            Role::User => (ic::USER, "You", p.muted),
            Role::Assistant => (ic::SPARKLE, "Claude", p.accent),
        };
        let (rect, _) = ui.allocate_exact_size(egui::vec2(20.0, 20.0), egui::Sense::hover());
        ui.painter().circle_filled(rect.center(), 10.0, color.gamma_multiply(0.18));
        ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, icon, egui::FontId::proportional(12.0), color);
        ui.label(RichText::new(name).strong().color(p.text));
    });
    ui.add_space(2.0);
}

fn setup_card(ui: &mut egui::Ui, p: &theme::Palette, out: &mut Vec<AiOutput>) {
    ui.add_space(40.0);
    ui.vertical_centered(|ui| {
        ui.label(RichText::new(ic::SPARKLE).size(34.0).color(p.accent));
        ui.add_space(6.0);
        ui.label(RichText::new("Ask Claude").size(16.0).strong());
        ui.add_space(2.0);
        ui.label(
            RichText::new("Describe what you need in plain words, or ask Claude to explain, fix or speed up a query.")
                .small()
                .color(p.muted),
        );
        ui.add_space(12.0);
        if theme::primary_button(ui, theme::il(ic::KEY, "Add API Key"), true).clicked() {
            out.push(AiOutput::OpenSettings);
        }
    });
}

/// Empty chat: a short intro and starter prompts. Returns the one clicked.
fn welcome(ui: &mut egui::Ui, p: &theme::Palette, has_sql: bool) -> Option<String> {
    let mut picked = None;
    ui.add_space(30.0);
    ui.vertical_centered(|ui| {
        ui.label(RichText::new(ic::SPARKLE).size(34.0).color(p.accent));
        ui.add_space(6.0);
        ui.label(RichText::new("Ask Claude").size(16.0).strong());
        ui.label(RichText::new("Claude knows your tables and the SQL in the editor.").small().color(p.muted));
    });
    ui.add_space(16.0);
    let mut items = vec![];
    if has_sql {
        items.push((ic::LIGHTBULB, "Explain this query"));
        items.push((ic::LIGHTNING, "Make this query faster"));
        items.push((ic::WRENCH, "Find mistakes in this query"));
    }
    items.push((ic::TABLE, "What tables are in this database?"));
    items.push((ic::MAGIC_WAND, "Show the 10 most recent rows of the main table"));
    for (icon, text) in items {
        let b = egui::Button::new((RichText::new(icon).color(p.accent), RichText::new(text).color(p.text)))
            .frame_when_inactive(false)
            .min_size(egui::vec2(ui.available_width(), 26.0));
        if ui.add(b).clicked() {
            picked = Some(text.to_string());
        }
    }
    picked
}

/// An assistant reply: prose, and SQL blocks with action buttons.
fn reply(ui: &mut egui::Ui, p: &theme::Palette, text: &str, turn: usize, out: &mut Vec<AiOutput>) {
    for (n, seg) in ai::segments(text).into_iter().enumerate() {
        match seg {
            Segment::Text(t) => {
                ui.add(egui::Label::new(RichText::new(plain(&t)).color(p.text)).wrap().selectable(true));
            }
            Segment::Code { lang, code, complete } => {
                code_block(ui, p, &lang, &code, complete, egui::Id::unique(("ai_code", turn, n)), out)
            }
        }
        ui.add_space(4.0);
    }
}

/// A code block with a VS Code–style toolbar: language on the left,
/// icon actions on the right.
fn code_block(
    ui: &mut egui::Ui,
    p: &theme::Palette,
    lang: &str,
    code: &str,
    complete: bool,
    id: egui::Id,
    out: &mut Vec<AiOutput>,
) {
    let is_sql = lang.is_empty() || lang == "sql" || lang.ends_with("sql");
    egui::Frame::new()
        .fill(ui.visuals().extreme_bg_color)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(CornerRadius::same(4))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 0.0;
            egui::Frame::new().inner_margin(Margin { left: 8, right: 4, top: 2, bottom: 2 }).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.set_height(24.0);
                    ui.label(RichText::new(if lang.is_empty() { "sql" } else { lang }).small().color(p.muted));
                    if !complete || !is_sql {
                        return;
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;
                        if ai::is_read_only(code)
                            && theme::icon_button(ui, ic::PLAY, "Run in the editor (read-only query)", true).clicked()
                        {
                            out.push(AiOutput::Run(code.to_string()));
                        }
                        if theme::icon_button(ui, ic::COPY, "Copy", true).clicked() {
                            ui.ctx().copy_text(code.to_string());
                        }
                        if theme::icon_button(ui, ic::ARROW_SQUARE_IN, "Replace the editor's SQL", true).clicked() {
                            out.push(AiOutput::Replace(code.to_string()));
                        }
                        if theme::icon_button(ui, ic::TEXT_INDENT, "Insert at cursor", true).clicked() {
                            out.push(AiOutput::Insert(code.to_string()));
                        }
                    });
                });
            });
            let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 1.0), egui::Sense::hover());
            ui.painter().rect_filled(rect, 0.0, p.border);
            egui::Frame::new().inner_margin(Margin::symmetric(10, 8)).show(ui, |ui| {
                egui::ScrollArea::horizontal().id_salt(id).show(ui, |ui| {
                    ui.add(egui::Label::new(RichText::new(code).monospace().color(p.text)).extend().selectable(true));
                });
            });
        });
}

/// Light clean-up of Markdown the model may still use in prose.
fn plain(text: &str) -> String {
    text.lines()
        .map(|l| {
            let t = l.trim_start();
            let t = t.trim_start_matches('#').trim_start();
            let l = if t.len() != l.trim_start().len() { t } else { l };
            l.replace("**", "").replacen("* ", "• ", usize::from(l.trim_start().starts_with("* ")))
        })
        .map(|l| match l.trim_start().strip_prefix("- ") {
            Some(rest) => format!("• {rest}"),
            None => l,
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_strips_markdown() {
        assert_eq!(plain("## Result\n- **one**\n* two\nkeep 2 * 3"), "Result\n• one\n• two\nkeep 2 * 3");
    }
}
