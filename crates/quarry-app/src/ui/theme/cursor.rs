//! Pointing-hand cursor for everything clickable.
//!
//! egui only applies `Visuals::interact_cursor` to `Button`, so collapsing
//! headers, combo boxes, checkboxes and clickable labels would keep the
//! arrow. [`apply_pointing_hand`] runs once at the end of each frame and sets
//! the hand for any hovered, enabled widget that senses clicks but not drags
//! (drag-sensing widgets such as text fields, scrollbars, sliders and resize
//! handles manage their own cursors). Widgets can opt out with [`keep_arrow`].

use eframe::egui::{self, CursorIcon, Id, IdSet};

#[derive(Clone, Default)]
struct ArrowIds(IdSet);

fn store_id() -> Id {
    Id::unique("quarry_keep_arrow_cursor")
}

/// Keeps the normal arrow cursor over this widget although it senses clicks
/// (e.g. a grid cell that does nothing when clicked).
pub fn keep_arrow(response: &egui::Response) {
    response.ctx.data_mut(|d| d.get_temp_mut_or_default::<ArrowIds>(store_id()).0.insert(response.id));
}

/// Call once per frame after all widgets have been drawn.
pub fn apply_pointing_hand(ctx: &egui::Context) {
    let opt_out = ctx.data_mut(|d| std::mem::take(&mut d.get_temp_mut_or_default::<ArrowIds>(store_id()).0));
    if ctx.output(|o| o.cursor_icon) != CursorIcon::Default {
        return; // a widget already chose a cursor (text, resize, …)
    }
    let screen = ctx.content_rect();
    let clickable = ctx.viewport(|vp| {
        vp.interact_widgets.hovered.iter().any(|id| {
            let Some(w) = vp.this_pass.widgets.get(*id).or_else(|| vp.prev_pass.widgets.get(*id)) else {
                return false;
            };
            w.enabled
                && w.sense.senses_click()
                && !w.sense.senses_drag()
                && !opt_out.contains(id)
                // Ignore full-screen click catchers such as modal backdrops.
                && w.rect.area() < screen.area() * 0.8
        })
    });
    if clickable {
        ctx.set_cursor_icon(CursorIcon::PointingHand);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{Event, Pos2, RawInput, Rect};

    /// Draws `widget`, hovers its centre, and returns the resulting cursor.
    fn cursor_over(widget: impl FnMut(&mut egui::Ui) -> egui::Response) -> CursorIcon {
        cursor_at(|_| None, widget)
    }

    /// Draws `widget`, hovers the point `at` picks (default: the response's
    /// centre), and returns the resulting cursor.
    fn cursor_at(
        mut at: impl FnMut(&mut egui::Ui) -> Option<Pos2>,
        mut widget: impl FnMut(&mut egui::Ui) -> egui::Response,
    ) -> CursorIcon {
        let ctx = egui::Context::default();
        // Same label setting as the app (see `theme::install`).
        ctx.all_styles_mut(|s| s.interaction.selectable_labels = false);
        let input = |events: Vec<Event>| RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(800.0, 600.0))),
            events,
            ..Default::default()
        };
        let mut center = Pos2::ZERO;
        // Pass 1: lay out to find the widget; passes 2-3: hover it.
        // No GPU here: discard texture uploads instead of applying them.
        ctx.run_ui(input(vec![]), |ui| {
            let r = widget(ui);
            center = at(ui).unwrap_or(r.rect.center());
        })
        .textures_delta
        .clear();
        let mut cursor = CursorIcon::Default;
        for _ in 0..2 {
            let mut out = ctx.run_ui(input(vec![Event::PointerMoved(center)]), |ui| {
                widget(ui);
                apply_pointing_hand(ui.ctx());
            });
            out.textures_delta.clear();
            cursor = out.platform_output.cursor_icon;
        }
        cursor
    }

    #[test]
    fn clickable_widgets_get_pointing_hand() {
        assert_eq!(cursor_over(|ui| ui.button("Save")), CursorIcon::PointingHand);
        assert_eq!(
            cursor_over(|ui| egui::CollapsingHeader::new("Tables").show(ui, |_| {}).header_response),
            CursorIcon::PointingHand
        );
        assert_eq!(cursor_over(|ui| ui.checkbox(&mut false, "SSL")), CursorIcon::PointingHand);
        assert_eq!(
            cursor_over(|ui| egui::ComboBox::from_id_salt("c").selected_text("db").show_ui(ui, |_| {}).response),
            CursorIcon::PointingHand
        );
        assert_eq!(
            cursor_over(|ui| ui.add(egui::Label::new("sort").selectable(false).sense(egui::Sense::click()))),
            CursorIcon::PointingHand
        );
    }

    /// The app's own buttons, also inside scroll areas, menus bars and side panels.
    #[test]
    fn app_buttons_get_pointing_hand() {
        use crate::ui::theme::{self, ic};
        let hand = CursorIcon::PointingHand;
        assert_eq!(cursor_over(|ui| theme::icon_button(ui, ic::PLUS, "add", true)), hand, "icon button");
        assert_eq!(cursor_over(|ui| theme::icon_button_framed(ui, ic::CARET_LEFT, "prev", true)), hand, "framed");
        assert_eq!(
            cursor_over(|ui| theme::icon_button_rich(ui, egui::RichText::new(ic::PAPER_PLANE_RIGHT), "send", true)),
            hand,
            "rich icon button"
        );
        assert_eq!(cursor_over(|ui| theme::primary_button(ui, "Run", true)), hand, "primary");
        assert_eq!(cursor_over(|ui| theme::tool_button(ui, ic::PLAY, "Run", true)), hand, "tool button");
        assert_eq!(cursor_over(|ui| theme::menu_button(ui, "File", |_| {})), hand, "menu bar button");
        assert_eq!(cursor_over(|ui| ui.add(egui::Button::selectable(false, "row"))), hand, "selectable");
        assert_eq!(cursor_over(|ui| theme::clear_button(ui, "clear")), hand, "clear button");
        assert_eq!(
            cursor_over(|ui| egui::ScrollArea::vertical().show(ui, |ui| ui.button("in scroll")).inner),
            hand,
            "button in a scroll area"
        );
        assert_eq!(
            cursor_over(|ui| {
                let mut r = None;
                egui::Panel::right("p").exact_size(200.0).show(ui, |ui| r = Some(ui.button("in panel")));
                r.unwrap()
            }),
            hand,
            "button in a side panel"
        );
    }

    /// Items of popup lists (menus, combo boxes, autocomplete) in their own layer.
    #[test]
    fn popup_list_items_get_pointing_hand() {
        let hand = CursorIcon::PointingHand;
        assert_eq!(
            cursor_over(|ui| {
                egui::Area::new(Id::unique("popup"))
                    .order(egui::Order::Foreground)
                    .fixed_pos(Pos2::new(100.0, 100.0))
                    .show(ui.ctx(), |ui| {
                        egui::Frame::popup(ui.style())
                            .show(ui, |ui| {
                                ui.add(egui::Button::selectable(false, "orders"));
                                ui.add(egui::Button::selectable(true, "customers"))
                            })
                            .inner
                    })
                    .inner
            }),
            hand
        );
    }

    /// Data-grid rows: anywhere in a row, also past the end of a cell's text.
    #[test]
    fn grid_rows_get_pointing_hand_when_clickable() {
        use crate::ui::components::grid::{self, GridSpec};
        let columns = vec!["name".to_string()];
        let cursor = |clickable: bool| {
            let blank = std::cell::Cell::new(None);
            let columns = &columns;
            cursor_at(
                |_| blank.get(),
                |ui| {
                    grid::grid(
                        ui,
                        GridSpec {
                            id_salt: Id::unique("g"),
                            columns,
                            nrows: 3,
                            header_suffix: &|_| String::new(),
                            row_marker: &|r| (r + 1).to_string().into(),
                            row_selected: &|_| false,
                            clickable,
                            sortable: false,
                        },
                        |ui, r, _| {
                            ui.label("Ada");
                            if r == 1 {
                                // Right end of the cell, past the text.
                                let cell = ui.max_rect();
                                blank.set(Some(Pos2::new(cell.right() - 40.0, cell.center().y)));
                            }
                        },
                    );
                    ui.response()
                },
            )
        };
        assert_eq!(cursor(true), CursorIcon::PointingHand);
        assert_eq!(cursor(false), CursorIcon::Default);
    }

    #[test]
    fn non_clickables_keep_their_cursor() {
        assert_eq!(cursor_over(|ui| ui.label("plain")), CursorIcon::Default);
        assert_eq!(cursor_over(|ui| ui.add_enabled(false, egui::Button::new("x"))), CursorIcon::Default);
        assert_eq!(cursor_over(|ui| ui.text_edit_singleline(&mut String::from("abc"))), CursorIcon::Text);
        assert_eq!(
            cursor_over(|ui| {
                let r = ui.add(egui::Label::new("cell").selectable(false).sense(egui::Sense::click()));
                keep_arrow(&r);
                r
            }),
            CursorIcon::Default
        );
    }
}
