//! Small reusable styled widgets (buttons, badges, banners, segmented control).

use super::{ic, il, palette};
use eframe::egui::{self, Color32, CornerRadius, Margin, Stroke};

/// Primary (accent-filled) button.
pub fn primary_button(ui: &mut egui::Ui, text: impl Into<String>, enabled: bool) -> egui::Response {
    let p = palette(ui);
    let fg = if ui.visuals().dark_mode { Color32::from_rgb(0x11, 0x12, 0x18) } else { Color32::WHITE };
    ui.add_enabled(enabled, egui::Button::new(egui::RichText::new(text.into()).color(fg).strong()).fill(p.accent))
}

/// Frameless toolbar button: icon + label, highlighted on hover.
pub fn tool_button(ui: &mut egui::Ui, icon: &str, label: &str, enabled: bool) -> egui::Response {
    ui.add_enabled(enabled, egui::Button::new(il(icon, label)).frame_when_inactive(false))
}

/// Toolbar button that collapses to an icon (with tooltip) when `compact`.
pub fn tool_button_fit(ui: &mut egui::Ui, icon: &str, label: &str, enabled: bool, compact: bool) -> egui::Response {
    if compact { icon_button(ui, icon, label, enabled) } else { tool_button(ui, icon, label, enabled) }
}

/// Lays out an icon-only button as an exact square, as tall as a regular
/// button (`interact_size.y`), with the icon centred.
fn square_button(ui: &mut egui::Ui, button: egui::Button<'_>, enabled: bool) -> egui::Response {
    let side = ui.spacing().interact_size.y;
    ui.scope(|ui| {
        // The square sets the size; padding would only make it wider.
        ui.spacing_mut().button_padding = egui::Vec2::ZERO;
        ui.add_enabled_ui(enabled, |ui| ui.add_sized([side, side], button)).inner
    })
    .inner
}

/// Icon-only frameless button (square).
pub fn icon_button(ui: &mut egui::Ui, icon: &str, tooltip: &str, enabled: bool) -> egui::Response {
    let button = egui::Button::new(egui::RichText::new(icon).size(15.0)).frame_when_inactive(false);
    square_button(ui, button, enabled).on_hover_text(tooltip)
}

/// Icon-only frameless button (square) with a custom icon color / size,
/// e.g. a send button that lights up, or a toggle that shows its state.
pub fn icon_button_rich(ui: &mut egui::Ui, icon: egui::RichText, tooltip: &str, enabled: bool) -> egui::Response {
    square_button(ui, egui::Button::new(icon).frame_when_inactive(false), enabled).on_hover_text(tooltip)
}

/// Icon-only button with a regular frame (square), e.g. pagination arrows.
pub fn icon_button_framed(ui: &mut egui::Ui, icon: &str, tooltip: &str, enabled: bool) -> egui::Response {
    square_button(ui, egui::Button::new(egui::RichText::new(icon).size(14.0)), enabled).on_hover_text(tooltip)
}

/// Horizontal / vertical padding of the action buttons at the bottom of dialogs.
pub const DIALOG_BUTTON_PADDING: egui::Vec2 = egui::vec2(20.0, 6.0);

/// Corner radius of the window's layout cards (side bar, editor, chat).
pub const CARD_RADIUS: u8 = 8;
/// Gap between layout cards, and between a card and the window edge.
pub const CARD_GAP: i8 = 6;

/// A layout card: a rounded, bordered section on the window background.
/// The outer margin leaves [`CARD_GAP`] to its right and below it.
pub fn card_frame(fill: Color32, border: Color32) -> egui::Frame {
    egui::Frame::new().fill(fill).stroke(Stroke::new(1.0, border)).corner_radius(CARD_RADIUS).outer_margin(Margin {
        left: 0,
        right: CARD_GAP,
        top: 0,
        bottom: CARD_GAP,
    })
}

/// Padding inside every dialog, between its border and its content.
pub const DIALOG_MARGIN: i8 = 24;

/// Frame for modal dialogs: the popup look with roomy padding.
pub fn dialog_frame(ctx: &egui::Context) -> egui::Frame {
    egui::Frame::popup(&ctx.global_style()).inner_margin(Margin::same(DIALOG_MARGIN)).corner_radius(10)
}

/// Gives the buttons added to `ui` afterwards (a dialog's action row) roomier
/// horizontal padding than toolbar buttons.
pub fn dialog_buttons(ui: &mut egui::Ui) {
    ui.spacing_mut().button_padding = DIALOG_BUTTON_PADDING;
}

/// Menu entry with a leading icon.
pub fn menu_item(ui: &mut egui::Ui, icon: &str, label: &str) -> bool {
    ui.add(egui::Button::new(il(icon, label)).frame_when_inactive(false)).clicked()
}

/// Rounded "pill" badge.
pub fn badge(ui: &mut egui::Ui, text: &str, color: Color32) {
    egui::Frame::new()
        .fill(color.gamma_multiply(0.18))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::symmetric(8, 2))
        .show(ui, |ui| {
            ui.label(egui::RichText::new(text).small().color(color).strong());
        });
}

/// Inline error banner.
pub fn error_banner(ui: &mut egui::Ui, msg: &str) {
    let p = palette(ui);
    egui::Frame::new()
        .fill(p.danger.gamma_multiply(0.12))
        .stroke(Stroke::new(1.0, p.danger.gamma_multiply(0.5)))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::symmetric(10, 6))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.label(egui::RichText::new(ic::WARNING_CIRCLE).color(p.danger));
                ui.add(egui::Label::new(egui::RichText::new(msg).color(p.danger)).wrap().selectable(true));
            });
        });
}

/// A segmented control (pill group) for switching modes.
pub fn segmented<T: PartialEq + Copy>(ui: &mut egui::Ui, value: &mut T, options: &[(T, &str, &str)]) {
    let p = palette(ui);
    // Fall back to icon-only segments when there is not enough room for labels.
    let compact = ui.available_width() < options.len() as f32 * 108.0;
    egui::Frame::new()
        .fill(ui.visuals().widgets.inactive.bg_fill)
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::same(3))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            // `horizontal` follows the parent's direction; keep visual order left→right.
            let rtl = ui.layout().prefer_right_to_left();
            ui.horizontal(|ui| {
                let ordered: Vec<&(T, &str, &str)> =
                    if rtl { options.iter().rev().collect() } else { options.iter().collect() };
                for (v, icon, label) in ordered {
                    let selected = *value == *v;
                    let text = egui::RichText::new(if compact { icon.to_string() } else { il(icon, label) });
                    let btn = if selected {
                        egui::Button::new(text.color(p.text).strong()).fill(if ui.visuals().dark_mode {
                            Color32::from_rgb(0x44, 0x47, 0x54)
                        } else {
                            Color32::WHITE
                        })
                    } else {
                        egui::Button::new(text.color(p.muted)).frame_when_inactive(false)
                    };
                    let btn = btn.corner_radius(CornerRadius::same(6));
                    // Icon-only segments are square.
                    let r = if compact { square_button(ui, btn, true) } else { ui.add(btn) };
                    let r = if compact { r.on_hover_text(*label) } else { r };
                    if r.clicked() {
                        *value = *v;
                    }
                }
            });
        });
}

/// Section label (small caps style).
pub fn section_label(ui: &mut egui::Ui, text: &str) {
    let p = palette(ui);
    ui.label(egui::RichText::new(text.to_uppercase()).size(10.5).color(p.muted).strong());
}

// ---------------------------------------------------------------------------
// Chevrons (VS Code style) for tree nodes and dropdowns
// ---------------------------------------------------------------------------

/// Paints a thin chevron centred at `center`. `angle` 0 points right (›),
/// a quarter turn points down (⌄).
pub fn paint_chevron(painter: &egui::Painter, center: egui::Pos2, size: f32, angle: f32, color: Color32) {
    let rot = egui::emath::Rot2::from_angle(angle);
    let pts =
        [egui::vec2(-0.45, -1.0), egui::vec2(0.45, 0.0), egui::vec2(-0.45, 1.0)].map(|v| center + rot * (v * size));
    painter.add(egui::Shape::line(pts.to_vec(), Stroke::new(1.4, color)));
}

/// Collapsing-header icon: › when closed, rotating smoothly to ⌄ when open.
pub fn chevron_icon(ui: &mut egui::Ui, openness: f32, response: &egui::Response) {
    let p = palette(ui);
    let color = if response.hovered() { p.text } else { p.muted };
    let angle = openness * std::f32::consts::FRAC_PI_2;
    paint_chevron(ui.painter(), response.rect.center(), 3.6, angle, color);
}

/// A collapsing header that uses the chevron icon.
pub fn collapsing<'a>(text: impl egui::IntoAtoms<'a>) -> egui::CollapsingHeader<'a> {
    egui::CollapsingHeader::new(text).icon(chevron_icon)
}

/// A combo box with a chevron-down indicator (flips up while open).
pub fn combo(id_salt: impl egui::AsIdSalt) -> egui::ComboBox<'static> {
    egui::ComboBox::from_id_salt(id_salt).icon(|ui, rect, visuals, is_open| {
        let angle = if is_open { -std::f32::consts::FRAC_PI_2 } else { std::f32::consts::FRAC_PI_2 };
        let color = visuals.fg_stroke.color.gamma_multiply(0.8);
        paint_chevron(ui.painter(), rect.center(), 3.4, angle, color);
    })
}

/// Top-bar menu (File / View / Help): frameless like the toolbar buttons,
/// highlighted only on hover or while its menu is open.
pub fn menu_button<R>(ui: &mut egui::Ui, label: &str, add_contents: impl FnOnce(&mut egui::Ui) -> R) -> egui::Response {
    let button = egui::Button::new(label).frame_when_inactive(false);
    egui::containers::menu::MenuButton::from_button(button)
        .ui(ui, |ui| {
            prepare_menu(ui);
            add_contents(ui)
        })
        .0
}

// ---------------------------------------------------------------------------
// Menus / popups
// ---------------------------------------------------------------------------

/// Minimum width of context menus and dropdown menus.
pub const MENU_MIN_WIDTH: f32 = 200.0;

/// Makes a menu show its labels in full: popups are otherwise sized from the
/// (often narrow) widget that opened them, so items would wrap or be cut off.
pub fn prepare_menu(ui: &mut egui::Ui) {
    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
    // egui's menu style uses 2 px of button padding, so the hover highlight
    // hugs the icon; give menu entries room on both sides.
    ui.spacing_mut().button_padding = MENU_ITEM_PADDING;
    ui.set_min_width(MENU_MIN_WIDTH);
}

/// Padding inside menu / dropdown entries (left & right, top & bottom).
pub const MENU_ITEM_PADDING: egui::Vec2 = egui::vec2(10.0, 4.0);

/// Right-click menu with full-width labels. Use instead of `Response::context_menu`.
pub trait MenuExt {
    fn quarry_menu(&self, add_contents: impl FnOnce(&mut egui::Ui)) -> Option<egui::InnerResponse<()>>;
}

impl MenuExt for egui::Response {
    fn quarry_menu(&self, add_contents: impl FnOnce(&mut egui::Ui)) -> Option<egui::InnerResponse<()>> {
        self.context_menu(|ui| {
            prepare_menu(ui);
            add_contents(ui);
        })
    }
}

#[cfg(test)]
mod menu_tests {
    use super::*;
    use eframe::egui::{Event, Modifiers, PointerButton, Pos2, RawInput, Rect};

    const LABEL: &str = "Close to the Right of this tab";

    /// Right-clicks a narrow widget and returns (menu width, label width).
    fn menu_width(fixed: bool) -> (f32, f32) {
        let ctx = egui::Context::default();
        crate::ui::theme::install(&ctx);
        let input = |events: Vec<Event>| RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(800.0, 600.0))),
            events,
            ..Default::default()
        };
        // One frame; returns the anchor centre and the menu's popup id.
        let run = |events: Vec<Event>| {
            let mut info = (Pos2::ZERO, egui::Id::NULL);
            let mut out = ctx.run_ui(input(events), |ui| {
                let r = ui.add_sized([60.0, 20.0], egui::Button::new("tab"));
                info = (r.rect.center(), egui::Popup::default_response_id(&r));
                let add = |ui: &mut egui::Ui| {
                    menu_item(ui, ic::TABLE, "New Table");
                    menu_item(ui, ic::FOLDER_SIMPLE_PLUS, "New Schema");
                    menu_item(ui, ic::ARROW_LINE_RIGHT, LABEL);
                };
                if fixed {
                    r.quarry_menu(add);
                } else {
                    r.context_menu(add);
                }
            });
            out.textures_delta.clear();
            info
        };
        let (anchor, popup_id) = run(vec![]);
        let click = |pressed| Event::PointerButton {
            pos: anchor,
            button: PointerButton::Secondary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        run(vec![Event::PointerMoved(anchor)]);
        run(vec![click(true)]);
        run(vec![click(false)]);
        for _ in 0..3 {
            run(vec![]);
        }
        let rect = ctx.memory(|m| m.area_rect(popup_id)).expect("menu open");
        let font = egui::TextStyle::Button.resolve(&ctx.global_style());
        let label_w =
            ctx.fonts_mut(|f| f.layout_no_wrap(il(ic::ARROW_LINE_RIGHT, LABEL), font, Color32::WHITE).size().x);
        (rect.width(), label_w)
    }

    #[test]
    fn menu_fits_full_labels() {
        let (default_w, label_w) = menu_width(false);
        let (fixed_w, _) = menu_width(true);
        eprintln!("label {label_w:.0}px, default menu {default_w:.0}px, fixed menu {fixed_w:.0}px");
        assert!(fixed_w >= label_w, "menu ({fixed_w}) narrower than its label ({label_w})");
        assert!(fixed_w >= MENU_MIN_WIDTH);
    }
}

#[cfg(test)]
mod combo_tests {
    use eframe::egui::{self, Event, Modifiers, PointerButton, Pos2, RawInput, Rect};

    const ITEM: &str = "a_really_long_database_name_for_testing";

    /// Opens a narrow combo box and returns (popup width, item width).
    pub fn combo_popup_width(fixed: bool) -> (f32, f32) {
        let ctx = egui::Context::default();
        crate::ui::theme::install(&ctx);
        let input = |events: Vec<Event>| RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(800.0, 600.0))),
            events,
            ..Default::default()
        };
        let run = |events: Vec<Event>| {
            let mut info = (Pos2::ZERO, egui::Id::NULL);
            let mut out = ctx.run_ui(input(events), |ui| {
                let r =
                    egui::ComboBox::from_id_salt("c").selected_text("db").width(96.0).truncate().show_ui(ui, |ui| {
                        if fixed {
                            super::prepare_menu(ui);
                        }
                        let _ = ui.selectable_label(false, ITEM);
                    });
                info = (r.response.rect.center(), egui::Popup::default_response_id(&r.response));
            });
            out.textures_delta.clear();
            info
        };
        let (anchor, id) = run(vec![]);
        let click = |pressed| Event::PointerButton {
            pos: anchor,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        run(vec![Event::PointerMoved(anchor)]);
        run(vec![click(true)]);
        run(vec![click(false)]);
        for _ in 0..3 {
            run(vec![]);
        }
        let rect = ctx.memory(|m| m.area_rect(id)).expect("combo open");
        let font = egui::TextStyle::Button.resolve(&ctx.global_style());
        let w = ctx.fonts_mut(|f| f.layout_no_wrap(ITEM.into(), font, egui::Color32::WHITE).size().x);
        (rect.width(), w)
    }

    #[test]
    fn combo_list_fits_full_items() {
        let (default_w, item_w) = combo_popup_width(false);
        let (fixed_w, _) = combo_popup_width(true);
        eprintln!("item {item_w:.0}px, default list {default_w:.0}px, fixed list {fixed_w:.0}px");
        assert!(fixed_w >= item_w, "list ({fixed_w}) narrower than its item ({item_w})");
    }
}

/// Compact clear (×) button for use inside text inputs: an 18 px circle that
/// fits the input's height, highlighted on hover.
pub fn clear_button(ui: &mut egui::Ui, tooltip: &str) -> egui::Response {
    let p = palette(ui);
    let size = 18.0;
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(size, size), egui::Sense::click());
    let hovered = resp.hovered();
    let painter = ui.painter();
    let center = rect.center();
    if hovered {
        painter.circle_filled(center, size / 2.0, p.muted.gamma_multiply(0.25));
    }
    let r = 3.6;
    let stroke = Stroke::new(1.5, if hovered { p.text } else { p.muted });
    painter.line_segment([center + egui::vec2(-r, -r), center + egui::vec2(r, r)], stroke);
    painter.line_segment([center + egui::vec2(-r, r), center + egui::vec2(r, -r)], stroke);
    resp.on_hover_text(tooltip)
}

/// Typing state of a [`combo_input`].
#[derive(Clone, Default)]
struct ComboState {
    /// The list was opened by typing, so it shows matching options only.
    filtering: bool,
    /// Keyboard-highlighted entry in the filtered list.
    highlight: usize,
}

/// Options matching `text`: names starting with it first, then names containing it.
fn recommended<'a>(options: &[&'a str], text: &str) -> Vec<&'a str> {
    let q = text.trim().to_lowercase();
    if q.is_empty() {
        return options.to_vec();
    }
    let (mut starts, mut contains): (Vec<&str>, Vec<&str>) = (vec![], vec![]);
    for opt in options {
        let lower = opt.to_lowercase();
        if lower.starts_with(&q) {
            starts.push(opt);
        } else if lower.contains(&q) {
            contains.push(opt);
        }
    }
    starts.extend(contains);
    starts
}

/// A text field with a built-in dropdown (editable combo box): type freely or
/// pick from `options`. The chevron sits inside the field's right edge and the
/// list opens under the whole field, at the field's width.
///
/// While typing, the list opens with the matching options (recommendations):
/// ↑/↓ choose, Enter or Tab inserts, Esc closes. The chevron shows them all.
pub fn combo_input(ui: &mut egui::Ui, id: egui::Id, text: &mut String, options: &[&str]) -> egui::Response {
    let p = palette(ui);
    let fill = ui.visuals().text_edit_bg_color.unwrap_or(ui.visuals().extreme_bg_color);
    let state_id = id.with("combo_state");
    let mut state: ComboState = ui.data(|d| d.get_temp(state_id)).unwrap_or_default();
    let mut chevron = None;
    let mut popup_id = egui::Id::NULL;
    let mut accept: Option<String> = None;

    let frame = egui::Frame::new()
        .fill(fill)
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin { left: 8, right: 3, top: 0, bottom: 0 })
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                // Chevron button inside the field.
                let (rect, resp) = ui.allocate_exact_size(egui::vec2(22.0, 22.0), egui::Sense::click());
                popup_id = egui::Popup::default_response_id(&resp);
                let open = egui::Popup::is_id_open(ui.ctx(), popup_id);
                if resp.hovered() || open {
                    ui.painter().rect_filled(rect, CornerRadius::same(4), p.muted.gamma_multiply(0.22));
                }
                let color = if resp.hovered() || open { p.text } else { p.muted };
                let angle = if open { -std::f32::consts::FRAC_PI_2 } else { std::f32::consts::FRAC_PI_2 };
                paint_chevron(ui.painter(), rect.center(), 3.4, angle, color);
                if resp.clicked() {
                    state.filtering = false; // the chevron shows every option
                }
                chevron = Some(resp.on_hover_text("Choose a type"));

                // Keyboard navigation of the recommendation list (before the
                // text field so it doesn't also receive these keys).
                let focused = ui.ctx().memory(|m| m.has_focus(id));
                let mut close_list = false;
                if open && state.filtering && focused {
                    let list = recommended(options, text);
                    ui.input_mut(|i| {
                        if i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown) {
                            state.highlight = (state.highlight + 1).min(list.len().saturating_sub(1));
                        }
                        if i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp) {
                            state.highlight = state.highlight.saturating_sub(1);
                        }
                        if (i.consume_key(egui::Modifiers::NONE, egui::Key::Enter)
                            || i.consume_key(egui::Modifiers::NONE, egui::Key::Tab))
                            && let Some(choice) = list.get(state.highlight)
                        {
                            accept = Some(choice.to_string());
                        }
                        if i.consume_key(egui::Modifiers::NONE, egui::Key::Escape) {
                            close_list = true;
                        }
                    });
                    if close_list {
                        egui::Popup::close_id(ui.ctx(), popup_id);
                        state.filtering = false;
                    }
                }

                let resp = ui.add(
                    egui::TextEdit::singleline(text)
                        .id(id)
                        .frame(egui::Frame::NONE)
                        .font(egui::TextStyle::Monospace)
                        .margin(Margin::symmetric(0, 4))
                        .align(egui::Align2::LEFT_CENTER)
                        .desired_width(ui.available_width()),
                );
                // Typing opens (or narrows) the recommendation list.
                if resp.changed() {
                    state.filtering = true;
                    state.highlight = 0;
                    if recommended(options, text).is_empty() {
                        egui::Popup::close_id(ui.ctx(), popup_id);
                    } else {
                        egui::Popup::open_id(ui.ctx(), popup_id);
                    }
                }
                resp
            })
            .inner
        });
    let field = frame.response.rect;
    let text_resp = frame.inner;

    if let Some(choice) = accept.take() {
        *text = choice;
        state.filtering = false;
        egui::Popup::close_id(ui.ctx(), popup_id);
        ui.ctx().memory_mut(|m| m.request_focus(id));
    }

    if let Some(chevron) = chevron {
        let list = if state.filtering { recommended(options, text) } else { options.to_vec() };
        let highlight = state.highlight;
        let filtering = state.filtering;
        egui::Popup::menu(&chevron).anchor(field).align(egui::RectAlign::BOTTOM_START).gap(3.0).show(|ui| {
            prepare_menu(ui);
            ui.set_min_width(field.width());
            if filtering {
                ui.label(egui::RichText::new("Recommended").small().color(p.muted));
            }
            egui::ScrollArea::vertical().max_height(280.0).show(ui, |ui| {
                for (n, opt) in list.iter().enumerate() {
                    let selected = if filtering { n == highlight } else { text.trim().eq_ignore_ascii_case(opt) };
                    let label = egui::RichText::new(*opt).monospace();
                    let r = ui.add(egui::Button::selectable(selected, label));
                    if selected && filtering {
                        r.scroll_to_me(None);
                    }
                    if r.clicked() {
                        *text = opt.to_string();
                        ui.close();
                    }
                }
            });
        });
    }
    ui.data_mut(|d| d.insert_temp(state_id, state));
    text_resp
}

#[cfg(test)]
mod combo_input_tests {
    use super::*;
    use eframe::egui::{Event, Key, Modifiers, PointerButton, Pos2, RawInput, Rect};

    const TYPES: &[&str] = &["INT", "BIGINT", "VARCHAR(255)", "TEXT", "DATE", "DATETIME", "TIMESTAMP"];

    #[test]
    fn recommended_orders_prefix_first() {
        assert_eq!(recommended(TYPES, "date"), vec!["DATE", "DATETIME"]);
        assert_eq!(recommended(TYPES, "int"), vec!["INT", "BIGINT"], "prefix match before substring match");
        assert_eq!(recommended(TYPES, "").len(), TYPES.len());
        assert!(recommended(TYPES, "zzz").is_empty());
    }

    /// Click the field, type, then use the keyboard to pick a recommendation.
    #[test]
    fn typing_shows_recommendations_and_enter_inserts() {
        let ctx = egui::Context::default();
        let id = egui::Id::unique("test_combo");
        let mut text = String::new();
        let input = |events: Vec<Event>| RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(600.0, 400.0))),
            events,
            ..Default::default()
        };
        let key = |k: Key| Event::Key {
            key: k,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        let mut field = Rect::NOTHING;
        let frame = |events: Vec<Event>, text: &mut String, field: &mut Rect| -> bool {
            let mut open = false;
            let mut out = ctx.run_ui(input(events), |ui| {
                ui.set_width(220.0);
                let r = combo_input(ui, id, text, TYPES);
                *field = r.rect;
                open = egui::Popup::is_any_open(&ctx);
            });
            out.textures_delta.clear();
            open
        };
        frame(vec![], &mut text, &mut field);
        let pos = field.center();
        let click =
            |pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
        frame(vec![Event::PointerMoved(pos), click(true)], &mut text, &mut field);
        frame(vec![click(false)], &mut text, &mut field);
        let open = frame(vec![Event::Text("t".into())], &mut text, &mut field);
        assert!(open, "typing opens the recommendation list");
        // "t" → TEXT, DATETIME, TIMESTAMP … ↓ moves to the 2nd prefix match.
        frame(vec![key(Key::ArrowDown)], &mut text, &mut field);
        frame(vec![key(Key::Enter)], &mut text, &mut field);
        assert_eq!(text, "TIMESTAMP", "↓ then Enter inserts the highlighted recommendation");
    }
}

#[cfg(test)]
mod square_tests {
    use super::*;

    /// Icon-only buttons are exact squares (as tall as regular buttons), in
    /// left-to-right and right-to-left rows, enabled or not, framed or not.
    #[test]
    fn icon_buttons_are_square() {
        let ctx = egui::Context::default();
        super::super::install(&ctx);
        let mut rects = vec![];
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(600.0, 300.0))),
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| {
            ui.horizontal(|ui| {
                for icon in [ic::PLUS, ic::FLOPPY_DISK, ic::DOTS_THREE, ic::CARET_DOUBLE_RIGHT] {
                    rects.push(icon_button(ui, icon, "tip", true).rect);
                }
                rects.push(icon_button(ui, ic::X, "disabled", false).rect);
                rects.push(icon_button_framed(ui, ic::CARET_LEFT, "framed", true).rect);
                let send = egui::RichText::new(ic::PAPER_PLANE_RIGHT).size(15.0).color(Color32::GREEN);
                rects.push(icon_button_rich(ui, send, "rich", true).rect);
                rects.push(icon_button_rich(ui, egui::RichText::new(ic::SIDEBAR_SIMPLE).size(15.0), "t", false).rect);
                let mut v = 0;
                let options = [(0, ic::TABLE, "Data"), (1, ic::WRENCH, "Structure"), (2, ic::CODE, "DDL")];
                // Narrow: segments collapse to icons.
                ui.allocate_ui(egui::vec2(120.0, 40.0), |ui| {
                    ui.horizontal(|ui| segmented(ui, &mut v, &options));
                });
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                rects.push(icon_button(ui, ic::EXPORT, "rtl", true).rect);
                rects.push(icon_button_framed(ui, ic::CARET_RIGHT, "rtl framed", false).rect);
            });
        });
        out.textures_delta.clear();
        let side = ctx.global_style().spacing.interact_size.y;
        for r in rects {
            assert!((r.width() - r.height()).abs() < 0.5, "not square: {r:?}");
            assert!((r.height() - side).abs() < 0.5, "height {} != {side}", r.height());
        }
    }
}

#[cfg(test)]
mod menu_padding_tests {
    use super::*;

    /// Menu entries leave room between the hover highlight's edge and the icon.
    #[test]
    fn menu_items_are_padded() {
        let ctx = egui::Context::default();
        super::super::install(&ctx);
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(600.0, 400.0))),
            ..Default::default()
        };
        let mut found = None;
        let mut out = ctx.run_ui(input, |ui| {
            // What egui's menus do to the style before our contents run.
            ui.spacing_mut().button_padding = egui::vec2(2.0, 0.0);
            prepare_menu(ui);
            found = Some(ui.spacing().button_padding);
            let r = ui.add(egui::Button::new(il(ic::WRENCH, "Structure")).frame_when_inactive(false));
            let text_w = ui.fonts_mut(|f| {
                f.layout_no_wrap(
                    il(ic::WRENCH, "Structure"),
                    egui::TextStyle::Button.resolve(ui.style()),
                    egui::Color32::WHITE,
                )
                .size()
                .x
            });
            assert!(
                r.rect.width() >= text_w + 2.0 * MENU_ITEM_PADDING.x - 0.5,
                "entry {} vs text {text_w}",
                r.rect.width()
            );
        });
        out.textures_delta.clear();
        assert_eq!(found, Some(MENU_ITEM_PADDING));
    }
}
