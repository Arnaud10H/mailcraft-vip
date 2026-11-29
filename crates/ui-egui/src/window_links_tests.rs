// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! A link followed in a window of its own (a message opened in its own window) reaches the main
//! window's output, where the host takes every link; left in the window's own output, it went to
//! egui's own opener, which is off, and nothing opened.

use std::sync::{Arc, Mutex};

use crate::windows::show_own_window;

const LINK: &str = "https://example.org/page";

/// A backend that makes and draws the windows it is asked for, and keeps what each one's own
/// output asked to open.
fn backend(seen: Arc<Mutex<Vec<String>>>) -> egui::Context {
    let ctx = egui::Context::default();
    ctx.set_embed_viewports(false);
    egui::Context::set_immediate_viewport_renderer(move |ctx, mut viewport| {
        let mut input = egui::RawInput { viewport_id: viewport.ids.this, ..Default::default() };
        input.viewports.insert(viewport.ids.this, egui::ViewportInfo::default());
        let mut out = ctx.run_ui(input, |ui| (viewport.viewport_ui_cb)(ui));
        out.textures_delta.clear();
        seen.lock().unwrap().extend(opened(&out));
    });
    ctx
}

fn opened(out: &egui::FullOutput) -> Vec<String> {
    out.platform_output
        .commands
        .iter()
        .filter_map(|c| match c {
            egui::OutputCommand::OpenUrl(open) => Some(open.url.clone()),
            _ => None,
        })
        .collect()
}

fn frame(ctx: &egui::Context, follow: bool) -> egui::FullOutput {
    let mut input = egui::RawInput::default();
    input.viewports.insert(egui::ViewportId::ROOT, egui::ViewportInfo::default());
    let mut out = ctx.run_ui(input, |ui| {
        let id = egui::ViewportId::from_hash_of("message window");
        show_own_window(ui.ctx(), id, egui::ViewportBuilder::default(), |ui, _| {
            if follow {
                ui.ctx().open_url(egui::OpenUrl::new_tab(LINK));
            }
        });
    });
    out.textures_delta.clear();
    out
}

#[test]
fn a_link_followed_in_a_window_of_its_own_reaches_the_main_window() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let ctx = backend(seen.clone());
    let out = frame(&ctx, true);
    assert_eq!(opened(&out), vec![LINK.to_string()], "the main window's output has the link");
    assert!(seen.lock().unwrap().is_empty(), "the window's own output has none: {:?}", seen.lock().unwrap());
    // Once only: the next frame, with nothing followed, opens nothing.
    assert!(opened(&frame(&ctx, false)).is_empty());
}

#[test]
fn inside_the_main_window_a_link_is_followed_once() {
    // A backend without windows of its own draws the window inside the main one.
    let ctx = egui::Context::default();
    let out = frame(&ctx, true);
    assert_eq!(opened(&out), vec![LINK.to_string()]);
}
