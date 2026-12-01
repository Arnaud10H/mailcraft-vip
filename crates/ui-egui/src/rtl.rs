// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Right-to-left layout (#1683). One place that mirrors a row (icon, text, controls) when the
//! window's language reads from the right; left-to-right layout is egui's own, unchanged.
//! Every right-to-left check in this crate asks [`is_rtl`], never a language code.

use egui::{Align, InnerResponse, Layout, Ui};

/// Whether the window's language is written from right to left.
pub fn is_rtl() -> bool {
    crate::i18n::current().is_rtl()
}

/// The layout of a row's cells: left to right, or right to left, tops aligned.
pub fn row_layout() -> Layout {
    if is_rtl() { Layout::right_to_left(Align::Min) } else { Layout::left_to_right(Align::Min) }
}

/// The layout of a column's lines: starting at the left, or at the right edge.
pub fn column_layout() -> Layout {
    if is_rtl() { Layout::top_down(Align::Max) } else { Layout::top_down(Align::Min) }
}

/// A row whose first cell is at the reading edge (right in Hebrew, left otherwise), like
/// `ui.horizontal_top`.
pub fn row<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> InnerResponse<R> {
    if is_rtl() { in_row(ui, row_layout(), add) } else { ui.horizontal_top(add) }
}

/// A column whose lines start at the reading edge, like `ui.vertical`.
pub fn column<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> InnerResponse<R> {
    if is_rtl() { ui.with_layout(column_layout(), add) } else { ui.vertical(add) }
}

/// The layout of a row of buttons that ends at the trailing edge (right; left in Hebrew), the
/// first added nearest that edge.
pub fn trailing_layout(cross: Align) -> Layout {
    if is_rtl() { Layout::left_to_right(cross) } else { Layout::right_to_left(cross) }
}

/// The layout of cells from the leading edge (left; right in Hebrew), the first added nearest it.
pub fn leading_layout(cross: Align) -> Layout {
    if is_rtl() { Layout::right_to_left(cross) } else { Layout::left_to_right(cross) }
}

/// Lays out `add` with its lines starting at the reading edge: the right edge in Hebrew, and
/// nothing changes in English.
pub fn body<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    if is_rtl() { ui.with_layout(column_layout(), add).inner } else { add(ui) }
}

/// A line of cells centred on its middle, first cell at the reading edge, like `ui.horizontal`.
pub fn line<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> InnerResponse<R> {
    if is_rtl() { in_row(ui, Layout::right_to_left(Align::Center), add) } else { ui.horizontal(add) }
}

/// `ui.horizontal_centered` mirrored: a row over the whole height left, its cells centred.
pub fn centered<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> InnerResponse<R> {
    if is_rtl() { ui.allocate_ui_with_layout(ui.available_size(), Layout::right_to_left(Align::Center), add) } else { ui.horizontal_centered(add) }
}

/// A line that wraps, like `ui.horizontal_wrapped`.
pub fn line_wrapped<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> InnerResponse<R> {
    if is_rtl() { in_row(ui, Layout::right_to_left(Align::Center).with_main_wrap(true), add) } else { ui.horizontal_wrapped(add) }
}

/// `add` in `layout` over the width left and one line's height, growing with what is in it: what
/// `ui.horizontal` does, so a centred row doesn't take (and centre in) all the height that is left.
fn in_row<R>(ui: &mut Ui, layout: Layout, add: impl FnOnce(&mut Ui) -> R) -> InnerResponse<R> {
    ui.allocate_ui_with_layout(egui::vec2(ui.available_size_before_wrap().x, ui.spacing().interact_size.y), layout, add)
}

/// The x that is `inset` in from `rect`'s reading edge: from the left, or from the right in Hebrew.
pub fn x_at(rect: egui::Rect, inset: f32) -> f32 {
    if is_rtl() { rect.max.x - inset } else { rect.min.x + inset }
}

/// The anchor for text whose reading edge is at the point given to the painter.
pub fn anchor() -> egui::Align2 {
    if is_rtl() { egui::Align2::RIGHT_CENTER } else { egui::Align2::LEFT_CENTER }
}

/// Text anchor for text painted at `rect`'s reading edge: left in English, right in Hebrew.
pub fn start_anchor(rect: egui::Rect) -> (egui::Pos2, egui::Align2) {
    if is_rtl() { (rect.right_center(), egui::Align2::RIGHT_CENTER) } else { (rect.left_center(), egui::Align2::LEFT_CENTER) }
}
