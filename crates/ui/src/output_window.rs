use std::sync::Arc;

use eframe::egui::{self, TextStyle, ViewportBuilder, ViewportId};

use crate::steam;

/// A window of its own, with everything that a build prints
pub struct OutputWindow {
    title: String,
    icon: Arc<egui::IconData>,
    text: String,
    // How much of the text was there the last time it was drawn
    drawn: usize,
}

impl OutputWindow {
    pub fn new(map_name: &str, icon: Arc<egui::IconData>) -> Self {
        OutputWindow { title: format!("Build output: {map_name}"), icon, text: String::new(), drawn: 0 }
    }

    pub fn add(&mut self, text: &str) {
        self.text.extend(text.chars().filter(|c| *c != '\r'));
    }

    // Something the build does itself, on its own line and with some space above it
    pub fn add_step(&mut self, step: &str) {
        if !self.text.is_empty() {
            self.text.truncate(self.text.trim_end().len());
            self.text += "\n\n";
        }
        self.text += &format!("> {step}\n");
    }

    /// Returns false once someone closes the window
    pub fn show(&mut self, ctx: &egui::Context) -> bool {
        self.follow(ctx);
        let window = ViewportBuilder::default().with_title(&self.title).with_icon(self.icon.clone()).with_inner_size([820.0, 600.0]);
        ctx.show_viewport_immediate(ViewportId::from_hash_of("build output"), window, |ctx, _| {
            self.contents(ctx);
            !ctx.input(|i| i.viewport().close_requested())
        })
    }

    // It takes one more frame to scroll down to new text. After the last of it, nothing else would ask for that.
    fn follow(&mut self, ctx: &egui::Context) {
        if self.drawn != self.text.len() {
            self.drawn = self.text.len();
            ctx.request_repaint();
        }
    }

    fn contents(&self, ctx: &egui::Context) {
        egui::TopBottomPanel::bottom("output buttons").frame(steam::header_frame().inner_margin(8)).show(ctx, |ui| {
            if ui.button("Copy all").clicked() {
                ui.ctx().copy_text(self.text.clone());
            }
        });
        egui::CentralPanel::default().show(ctx, |ui| {
            // Follows the newest line, unless someone scrolls up
            egui::ScrollArea::vertical().auto_shrink(false).stick_to_bottom(true).show(ui, |ui| {
                // This way it can be selected but not changed
                ui.add(egui::TextEdit::multiline(&mut self.text.as_str()).font(TextStyle::Monospace).desired_width(f32::INFINITY));
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn window() -> OutputWindow {
        OutputWindow::new("kz_mine", Arc::default())
    }

    #[test]
    fn steps_stand_apart_from_what_the_tools_print() {
        let mut window = window();
        window.add_step("Generating the map");
        window.add_step("Running CSG");
        // Pieces can stop anywhere
        for text in ["10%...", "20%", "\r", "\nthe end\r\n\r\n\r\n"] {
            window.add(text);
        }
        window.add_step("Done");
        assert_eq!(window.text, "> Generating the map\n\n> Running CSG\n10%...20%\nthe end\n\n> Done\n");
    }

    #[test]
    fn the_window_shows_the_newest_lines() {
        let mut window = window();
        let ctx = egui::Context::default();
        let screen_rect = Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(820.0, 600.0)));
        for i in 0..500 {
            window.add(&format!("line {i}\n"));
        }
        let mut frames = 0;
        loop {
            let output = ctx.run(egui::RawInput { screen_rect, ..Default::default() }, |ctx| {
                window.follow(ctx);
                window.contents(ctx);
            });
            frames += 1;
            let lowest = output.shapes.iter().filter_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.text().contains("line 499") => Some(text.visual_bounding_rect().bottom()),
                _ => None,
            }).next().expect("the text isn't drawn");
            if output.viewport_output[&ViewportId::ROOT].repaint_delay > std::time::Duration::ZERO {
                assert!((300.0..600.0).contains(&lowest), "the last line is at {lowest}");
                break;
            }
            assert!(frames < 20, "it never stops drawing");
        }
    }
}
