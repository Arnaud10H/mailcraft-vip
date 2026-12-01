// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! The dialogs and File pages that mirror in Hebrew (#1683) draw without a panic (egui refuses a
//! right-aligned layout over an unbounded width with a NaN rectangle) and stay inside the window.

use serde_json::json;

use crate::i18n::RestoreLanguage;
use crate::people_view::testing::{self, Window};

fn window(language: &str, theme: &str) -> Window {
    let mut h = testing::window("view.mail");
    let app = h.state_mut();
    let _ = app.execute("ui.dismissReminder", json!({"all": true}));
    app.execute("ui.language", json!({"language": language})).unwrap();
    app.execute("ui.theme", json!({"value": theme})).unwrap();
    app.run("mail.select", json!({"id": 13})).unwrap();
    h.run_steps(4);
    h
}

/// A dialog (`ui.dialog`) or a File page, and what to call its shot.
const SHOWN: [(&str, &str); 8] = [
    ("addReminder", "reminder"),
    ("folderProperties", "folder-properties"),
    ("viewSource", "view-source"),
    ("goToDate", "go-to-date"),
    ("about", "about-dialog"),
    ("page:info", "file-info"),
    ("page:options", "file-options"),
    ("page:about", "file-about"),
];

fn show(h: &mut Window, what: &str) {
    let app = h.state_mut();
    match what.strip_prefix("page:") {
        Some(page) => app.execute("ui.backstage", json!({"value": true, "page": page})).unwrap(),
        None if what == "viewSource" => app.run("ui.dialog", json!({"name": what, "id": 13})).unwrap(),
        None => app.run("ui.dialog", json!({"name": what})).unwrap(),
    };
    h.run_steps(8);
}

#[test]
fn hebrew_dialogs_and_pages_draw_inside_the_window() {
    let _language = RestoreLanguage::hold();
    for (what, name) in SHOWN {
        for theme in ["light", "dark"] {
            let mut h = window("he", theme);
            show(&mut h, what);
            let screen = h.ctx.content_rect();
            assert!(screen.is_finite() && screen.width() > 0.0, "{name}");
            if let Ok(dir) = std::env::var("MAILCRAFT_SHOTS_DIR") {
                h.render().unwrap().save(std::path::Path::new(&dir).join(format!("{name}-he-{theme}.png"))).unwrap();
            }
        }
    }
}

/// The English shots to compare with, when `MAILCRAFT_SHOTS_DIR` says where.
#[test]
fn english_shots() {
    let Ok(dir) = std::env::var("MAILCRAFT_SHOTS_DIR") else { return };
    let _language = RestoreLanguage::hold();
    for (what, name) in SHOWN {
        for theme in ["light", "dark"] {
            let mut h = window("en", theme);
            show(&mut h, what);
            h.render().unwrap().save(std::path::Path::new(&dir).join(format!("{name}-en-{theme}.png"))).unwrap();
        }
    }
}

/// A wrapped Hebrew tile detail (#1683): every row ends at the origin, give or take a glyph's side bearing (unequal left-aligned rows are many pixels apart).
#[test]
fn a_wrapped_hebrew_detail_ends_every_row_at_the_right_edge() {
    let t = crate::theme::Tokens::light();
    let detail = "שלום עולם זה טקסט ארוך מאוד שנשבר לשתי שורות בגדלים שונים כדי לבדוק יישור";
    let ctx = egui::Context::default();
    let mut ends = vec![];
    let mut frame = ctx.run_ui(egui::RawInput::default(), |ui| {
        let galley = ui.fonts_mut(|f| f.layout_job(crate::backstage::detail_job(detail, 200.0, &t, true)));
        ends = galley.rows.iter().map(|r| r.rect().max.x).collect();
    });
    frame.textures_delta.clear();
    assert!(ends.len() >= 2, "wraps: {ends:?}");
    assert!(ends.iter().all(|x| x.abs() < 1.0), "{ends:?}");
}
