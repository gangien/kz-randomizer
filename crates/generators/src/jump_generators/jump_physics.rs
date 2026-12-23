use super::jump_generator::JumpRules;
use crate::rng::Rng;

pub const GRID: i32 = 8;

pub fn air_time(rules: &JumpRules, rise: i32) -> Option<f64> {
    let under_root = rules.jump_speed * rules.jump_speed - 2.0 * rules.gravity * rise as f64;
    if under_root < 0.0 {
        return None;
    }
    Some((rules.jump_speed + under_root.sqrt()) / rules.gravity)
}

pub fn max_gap(rules: &JumpRules, rise: i32, speed: f64) -> f64 {
    match air_time(rules, rise) {
        Some(time) => speed * time + rules.player_width as f64,
        None => 0.0,
    }
}

pub fn run_up_speed(rules: &JumpRules, runway: f64) -> f64 {
    let tick = 1.0 / rules.tick_rate;
    let mut speed = 0.0_f64;
    let mut travelled = 0.0;
    while travelled < runway {
        let slowed = (speed - speed.max(rules.stop_speed) * rules.friction * tick).max(0.0);
        let faster = (slowed + rules.accelerate * rules.max_speed * tick).min(rules.max_speed);
        if faster <= speed {
            break;
        }
        speed = faster;
        travelled += speed * tick;
    }
    speed
}

pub fn direction_towards(rng: &mut dyn Rng, towards: (f64, f64)) -> (f64, f64) {
    loop {
        let (x, y) = (rng.next_f64() * 2.0 - 1.0, rng.next_f64() * 2.0 - 1.0);
        let length = (x * x + y * y).sqrt();
        if length > 0.1 && length <= 1.0 {
            let side = if x * towards.0 + y * towards.1 < 0.0 { -1.0 } else { 1.0 };
            return (side * x / length, side * y / length);
        }
    }
}

pub fn place(from: &Rect, w: i32, h: i32, direction: (f64, f64), gap: f64) -> Rect {
    let (cx, cy) = from.centre();
    let mut out = gap;
    loop {
        let rect = Rect::centred(cx + out * direction.0, cy + out * direction.1, w, h);
        if from.gap(&rect) >= gap {
            return rect;
        }
        out += GRID as f64;
    }
}

pub fn sweep_hits(a: &Rect, b: &Rect, other: &Rect) -> bool {
    let (mut enter, mut leave) = (0.0_f64, 1.0_f64);
    for (at_a, at_b) in [
        (a.x1 - other.x0, b.x1 - other.x0),
        (other.x1 - a.x0, other.x1 - b.x0),
        (a.y1 - other.y0, b.y1 - other.y0),
        (other.y1 - a.y0, other.y1 - b.y0),
    ] {
        if at_a <= 0 && at_b <= 0 {
            return false;
        }
        if at_a <= 0 || at_b <= 0 {
            let crossing = at_a as f64 / (at_a - at_b) as f64;
            if at_a <= 0 { enter = enter.max(crossing) } else { leave = leave.min(crossing) }
        }
    }
    enter < leave
}

pub fn snap(v: i32) -> i32 {
    v.div_euclid(GRID) * GRID
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    pub x0: i32,
    pub y0: i32,
    pub x1: i32,
    pub y1: i32,
}

impl Rect {
    pub fn centred(cx: f64, cy: f64, w: i32, h: i32) -> Rect {
        let x0 = snap((cx - w as f64 / 2.0).round() as i32 + GRID / 2);
        let y0 = snap((cy - h as f64 / 2.0).round() as i32 + GRID / 2);
        Rect { x0, y0, x1: x0 + w, y1: y0 + h }
    }

    pub fn point(x: i32, y: i32) -> Rect {
        Rect { x0: x, y0: y, x1: x, y1: y }
    }

    pub fn w(&self) -> i32 { self.x1 - self.x0 }
    pub fn h(&self) -> i32 { self.y1 - self.y0 }

    pub fn centre(&self) -> (f64, f64) {
        ((self.x0 + self.x1) as f64 / 2.0, (self.y0 + self.y1) as f64 / 2.0)
    }

    pub fn offset_to(&self, other: &Rect) -> (f64, f64) {
        let (cx, cy) = self.centre();
        let (ox, oy) = other.centre();
        (ox - cx, oy - cy)
    }

    pub fn gap(&self, other: &Rect) -> f64 {
        let dx = (other.x0 - self.x1).max(self.x0 - other.x1).max(0);
        let dy = (other.y0 - self.y1).max(self.y0 - other.y1).max(0);
        ((dx * dx + dy * dy) as f64).sqrt()
    }

    pub fn contains(&self, other: &Rect) -> bool {
        other.x0 >= self.x0 && other.x1 <= self.x1 && other.y0 >= self.y0 && other.y1 <= self.y1
    }

    // Points along the edge, a quarter of a side apart
    pub fn edge(&self) -> Vec<(i32, i32)> {
        (0..4).flat_map(|i| {
            let (x, y) = (self.w() * i / 4, self.h() * i / 4);
            [(self.x0 + x, self.y0), (self.x1, self.y0 + y), (self.x1 - x, self.y1), (self.x0, self.y1 - y)]
        }).collect()
    }

    // How far you can run in this direction before you're at this point
    pub fn runway(&self, (x, y): (i32, i32), (dx, dy): (f64, f64)) -> f64 {
        let back = |d: f64, at: i32, low: i32, high: i32| {
            if d > 0.0 { (at - low) as f64 / d } else if d < 0.0 { (high - at) as f64 / -d } else { f64::INFINITY }
        };
        back(dx, x, self.x0, self.x1).min(back(dy, y, self.y0, self.y1))
    }

    pub fn grown(&self, by: i32) -> Rect {
        Rect { x0: self.x0 - by, y0: self.y0 - by, x1: self.x1 + by, y1: self.y1 + by }
    }

    pub fn pushed_inside(&self, room: &Rect) -> Rect {
        let dx = (room.x0 - self.x0).max(0) - (self.x1 - room.x1).max(0);
        let dy = (room.y0 - self.y0).max(0) - (self.y1 - room.y1).max(0);
        Rect { x0: self.x0 + dx, y0: self.y0 + dy, x1: self.x1 + dx, y1: self.y1 + dy }
    }
}
