use eframe::egui::{self, Color32, CornerRadius, Margin, RichText, Stroke};

const HEADER: Color32 = Color32::from_rgb(23, 26, 33);
const BACKGROUND: Color32 = Color32::from_rgb(27, 40, 56);
const PANEL: Color32 = Color32::from_rgb(22, 32, 45);
const FIELD: Color32 = Color32::from_rgb(14, 20, 28);
const BUTTON: Color32 = Color32::from_rgb(42, 71, 94);
const BUTTON_HOVER: Color32 = Color32::from_rgb(62, 103, 134);
const ACCENT: Color32 = Color32::from_rgb(102, 192, 244);
const TEXT: Color32 = Color32::from_rgb(199, 213, 224);
const ERROR: Color32 = Color32::from_rgb(255, 123, 107);
const GOOD: Color32 = Color32::from_rgb(164, 208, 7);
const GREEN: Color32 = Color32::from_rgb(92, 126, 16);
const GREEN_HOVER: Color32 = Color32::from_rgb(121, 163, 24);
const GREEN_TEXT: Color32 = Color32::from_rgb(229, 246, 201);

pub fn apply_style(ctx: &egui::Context) {
    ctx.set_theme(egui::Theme::Dark);
    ctx.all_styles_mut(|style| {
        style.spacing.item_spacing = egui::vec2(8.0, 6.0);
        style.spacing.button_padding = egui::vec2(12.0, 4.0);
        style.spacing.slider_width = 220.0;

        let visuals = &mut style.visuals;
        visuals.panel_fill = BACKGROUND;
        visuals.window_fill = PANEL;
        visuals.extreme_bg_color = FIELD;
        visuals.error_fg_color = ERROR;
        visuals.hyperlink_color = ACCENT;
        visuals.selection.bg_fill = Color32::from_rgb(46, 110, 150);
        visuals.selection.stroke = Stroke::new(1.0, ACCENT);
        visuals.slider_trailing_fill = true;

        let widgets = &mut visuals.widgets;
        for (widget, fill, border, text) in [
            (&mut widgets.noninteractive, PANEL, BUTTON, TEXT),
            (&mut widgets.inactive, BUTTON, BUTTON, TEXT),
            (&mut widgets.hovered, BUTTON_HOVER, ACCENT, Color32::WHITE),
            (&mut widgets.active, ACCENT, ACCENT, Color32::WHITE),
        ] {
            widget.bg_fill = fill;
            widget.weak_bg_fill = fill;
            widget.bg_stroke = Stroke::new(1.0, border);
            widget.fg_stroke = Stroke::new(1.5, text);
            widget.corner_radius = CornerRadius::same(2);
        }
    });
}

pub fn header_frame() -> egui::Frame {
    egui::Frame::new().fill(HEADER).inner_margin(Margin { left: 8, right: 16, top: 8, bottom: 0 })
}

pub fn title(text: &str) -> RichText {
    RichText::new(text).size(20.0).strong().color(Color32::WHITE)
}

pub fn version(text: &str) -> RichText {
    RichText::new(text).size(12.0).color(TEXT)
}

pub fn section<R>(ui: &mut egui::Ui, title: &str, contents: impl FnOnce(&mut egui::Ui) -> R) -> R {
    ui.label(RichText::new(title).size(12.0).strong().color(ACCENT));
    let frame = egui::Frame::new().fill(PANEL).corner_radius(3).inner_margin(Margin::same(12));
    let result = frame.show(ui, |ui| {
        ui.set_width(ui.available_width());
        contents(ui)
    }).inner;
    ui.add_space(8.0);
    result
}

// The row of tabs. They stand on a line that only the open one interrupts, because it's part of the page below.
pub fn tab_bar(ui: &mut egui::Ui, contents: impl FnOnce(&mut egui::Ui)) {
    let line = ui.painter().add(egui::Shape::Noop);
    let row = ui.with_layout(egui::Layout::left_to_right(egui::Align::Max), |ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        contents(ui);
    }).response.rect;
    let across = ui.clip_rect().x_range();
    ui.painter().set(line, egui::Shape::hline(across, row.bottom() - 0.5, Stroke::new(1.0, BUTTON)));
}

pub fn tab(ui: &mut egui::Ui, text: &str, open: bool) -> egui::Response {
    ui.scope(|ui| {
        ui.spacing_mut().button_padding.x = 18.0;
        let widgets = &mut ui.visuals_mut().widgets;
        for (widget, fill, color) in [
            (&mut widgets.inactive, PANEL, TEXT.gamma_multiply(0.75)),
            (&mut widgets.hovered, BUTTON, Color32::WHITE),
            (&mut widgets.active, BUTTON, Color32::WHITE),
        ] {
            widget.weak_bg_fill = if open { BACKGROUND } else { fill };
            widget.fg_stroke.color = if open { Color32::WHITE } else { color };
            widget.bg_stroke = Stroke::new(1.0, BUTTON);
            widget.corner_radius = CornerRadius { nw: 5, ne: 5, sw: 0, se: 0 };
            widget.expansion = 0.0;
        }
        // The open one is a bit higher
        let height = if open { 34.0 } else { 30.0 };
        let tab = ui.add(egui::Button::new(RichText::new(text).size(14.0)).min_size(egui::vec2(0.0, height)));
        if open {
            let inside = tab.rect.shrink2(egui::vec2(1.0, 0.0));
            ui.painter().rect_filled(inside.with_min_y(inside.bottom() - 2.0), 0.0, BACKGROUND);
            ui.painter().hline(tab.rect.shrink(4.0).x_range(), tab.rect.top() + 1.0, Stroke::new(2.0, ACCENT));
        }
        tab
    }).inner
}

pub fn small(text: &str) -> RichText {
    RichText::new(text).size(11.0).color(TEXT.gamma_multiply(0.75))
}

pub fn good(text: &str) -> RichText {
    RichText::new(text).color(GOOD)
}

pub fn bad(ui: &egui::Ui, text: &str) -> RichText {
    RichText::new(text).color(ui.visuals().error_fg_color)
}

pub fn build_button(ui: &mut egui::Ui, enabled: bool) -> egui::Response {
    green_button(ui, "▶  BUILD MAP", enabled)
}

pub fn save_button(ui: &mut egui::Ui, enabled: bool) -> egui::Response {
    green_button(ui, "SAVE", enabled)
}

pub fn launch_button(ui: &mut egui::Ui) -> egui::Response {
    green_button(ui, "LAUNCH GAME", true)
}

fn green_button(ui: &mut egui::Ui, text: &str, enabled: bool) -> egui::Response {
    ui.scope(|ui| {
        let widgets = &mut ui.visuals_mut().widgets;
        for (widget, fill) in [
            (&mut widgets.inactive, GREEN),
            (&mut widgets.hovered, GREEN_HOVER),
            (&mut widgets.active, GREEN),
        ] {
            widget.weak_bg_fill = fill;
            widget.bg_stroke = Stroke::NONE;
        }
        let text = RichText::new(text).size(16.0).strong().color(GREEN_TEXT);
        ui.add_enabled(enabled, egui::Button::new(text).min_size(egui::vec2(170.0, 40.0)))
    }).inner
}
