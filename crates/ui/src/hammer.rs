use eframe::egui::{self, pos2, vec2, Color32, CornerRadius, Painter, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2};

const SIZE: Vec2 = vec2(170.0, 134.0);
const SWING_SECONDS: f64 = 0.95;
const RAISED: f32 = -2.0;
const HIT: f32 = 0.42;
// When the hammer starts down and when it lands, as a part of the swing
const DOWN_AT: f32 = 0.6;
const HIT_AT: f32 = 0.74;

const UNIFORM: Color32 = Color32::from_rgb(58, 88, 122);
const UNIFORM_DARK: Color32 = Color32::from_rgb(42, 65, 92);
const VEST: Color32 = Color32::from_rgb(29, 40, 54);
const POUCH: Color32 = Color32::from_rgb(47, 62, 80);
const BLACK: Color32 = Color32::from_rgb(10, 13, 18);
const HELMET: Color32 = Color32::from_rgb(76, 108, 143);
const GOGGLES: Color32 = Color32::from_rgb(140, 214, 255);
const STEEL: Color32 = Color32::from_rgb(190, 200, 210);
const WOOD: Color32 = Color32::from_rgb(166, 110, 58);
const BLOCK: Color32 = Color32::from_rgb(226, 137, 48);
const BLOCK_EDGE: Color32 = Color32::from_rgb(110, 58, 14);
const SPARK: Color32 = Color32::from_rgb(255, 221, 120);

/// A CT hammering a jump block
pub fn show(ui: &mut egui::Ui) {
    let (rect, _) = ui.allocate_exact_size(SIZE, Sense::hover());
    let time = ui.input(|i| i.time);
    let swing = ((time % SWING_SECONDS) / SWING_SECONDS) as f32;
    let canvas = Canvas { painter: ui.painter_at(rect), origin: rect.min + vec2(0.0, 16.0) };

    let angle = hammer_angle(swing);
    let lean = (angle - RAISED) / (HIT - RAISED) * 5.0;
    let since_hit = ((swing - HIT_AT) / (1.0 - HIT_AT)).max(0.0);

    draw_block(&canvas, since_hit);
    draw_body(&canvas, lean);
    draw_hammer(&canvas, pos2(62.0 + lean, 54.0), angle);
    if since_hit > 0.0 {
        draw_sparks(&canvas, since_hit);
    }
}

fn hammer_angle(swing: f32) -> f32 {
    if swing < DOWN_AT {
        let t = swing / DOWN_AT;
        HIT + (RAISED - HIT) * t * t * (3.0 - 2.0 * t)
    } else if swing < HIT_AT {
        let t = (swing - DOWN_AT) / (HIT_AT - DOWN_AT);
        RAISED + (HIT - RAISED) * t * t
    } else {
        HIT
    }
}

struct Canvas {
    painter: Painter,
    origin: Pos2,
}

impl Canvas {
    fn at(&self, p: Pos2) -> Pos2 {
        self.origin + p.to_vec2()
    }

    fn rect(&self, x: f32, y: f32, w: f32, h: f32, radius: u8, color: Color32) {
        let rect = Rect::from_min_size(self.at(pos2(x, y)), vec2(w, h));
        self.painter.rect_filled(rect, CornerRadius::same(radius), color);
    }

    fn circle(&self, center: Pos2, radius: f32, color: Color32) {
        self.painter.circle_filled(self.at(center), radius, color);
    }

    fn line(&self, a: Pos2, b: Pos2, width: f32, color: Color32) {
        self.painter.line_segment([self.at(a), self.at(b)], Stroke::new(width, color));
    }

    fn limb(&self, a: Pos2, b: Pos2, width: f32, color: Color32) {
        self.line(a, b, width, color);
        self.circle(a, width / 2.0, color);
        self.circle(b, width / 2.0, color);
    }
}

fn draw_block(canvas: &Canvas, since_hit: f32) {
    let squash = if since_hit > 0.0 { 3.0 * (1.0 - since_hit) } else { 0.0 };
    let (x, y, w, h) = (108.0, 88.0 + squash, 52.0, 26.0 - squash);
    canvas.rect(x, y, w, h, 1, BLOCK);
    for i in 1..4 {
        let line_x = x + w * i as f32 / 4.0;
        canvas.line(pos2(line_x, y), pos2(line_x, y + h), 1.0, Color32::from_rgb(243, 165, 85));
    }
    canvas.line(pos2(x, y + h / 2.0), pos2(x + w, y + h / 2.0), 1.0, Color32::from_rgb(243, 165, 85));
    let rect = Rect::from_min_size(canvas.at(pos2(x, y)), vec2(w, h));
    canvas.painter.rect_stroke(rect, CornerRadius::same(1), Stroke::new(2.0, BLOCK_EDGE), StrokeKind::Inside);
}

fn draw_body(canvas: &Canvas, lean: f32) {
    let hip = pos2(56.0, 80.0);
    canvas.limb(hip, pos2(43.0, 106.0), 11.0, UNIFORM_DARK);
    canvas.limb(hip + vec2(3.0, 0.0), pos2(69.0, 106.0), 11.0, UNIFORM);
    canvas.rect(36.0, 106.0, 17.0, 8.0, 2, BLACK);
    canvas.rect(62.0, 106.0, 17.0, 8.0, 2, BLACK);

    canvas.limb(hip, pos2(57.0 + lean, 55.0), 23.0, UNIFORM);
    canvas.rect(46.0 + lean * 0.7, 49.0, 24.0, 26.0, 4, VEST);
    canvas.rect(49.0 + lean * 0.6, 63.0, 8.0, 9.0, 1, POUCH);
    canvas.rect(59.0 + lean * 0.6, 63.0, 8.0, 9.0, 1, POUCH);
    canvas.rect(45.0 + lean * 0.3, 77.0, 24.0, 4.0, 1, BLACK);

    let head = pos2(60.0 + lean * 1.3, 31.0);
    canvas.rect(head.x - 6.0, head.y + 6.0, 11.0, 12.0, 2, BLACK);
    canvas.circle(head, 12.0, BLACK);
    canvas.circle(head + vec2(-1.0, -3.0), 13.0, HELMET);
    canvas.rect(head.x - 9.0, head.y, 21.0, 11.0, 4, BLACK);
    canvas.rect(head.x + 1.0, head.y - 3.0, 13.0, 7.0, 3, BLACK);
    canvas.rect(head.x + 3.0, head.y - 2.0, 10.0, 5.0, 2, GOGGLES);
    canvas.line(head + vec2(-13.0, 0.5), head + vec2(2.0, 0.5), 2.5, BLACK);
}

fn draw_hammer(canvas: &Canvas, shoulder: Pos2, angle: f32) {
    let along = Vec2::angled(angle);
    let down = vec2(-along.y, along.x);
    let hand = shoulder + along * 21.0;
    let head = shoulder + along * 59.0;

    canvas.line(shoulder + along * 15.0, head, 5.0, WOOD);
    canvas.line(head - down * 9.0, head + down * 10.0, 11.0, STEEL);
    canvas.line(head + down * 8.0, head + down * 12.0, 15.0, STEEL);
    canvas.line(head - down * 7.0, head - down * 15.0 - along * 7.0, 4.0, STEEL);

    canvas.limb(shoulder, hand, 10.0, UNIFORM);
    canvas.circle(hand, 5.5, BLACK);
    canvas.circle(hand + along * 8.0, 5.0, BLACK);
}

fn draw_sparks(canvas: &Canvas, since_hit: f32) {
    let hit = pos2(116.0, 87.0);
    let color = SPARK.gamma_multiply(1.0 - since_hit);
    for angle in [-2.9_f32, -2.4, -1.9, -1.2, -0.7, -0.25] {
        let direction = Vec2::angled(angle);
        let start = hit + direction * (8.0 + 18.0 * since_hit);
        canvas.line(start, start + direction * 7.0, 2.0, color);
    }
}
