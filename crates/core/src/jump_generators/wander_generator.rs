use crate::segment::Segment;
use crate::geometry::{Dimension, Point, WALL_THICKNESS};
use crate::map_il::{Block, BlockType};
use crate::rng::Rng;
use super::jump_generator::{JumpContext, JumpGenerator, JumpRules};

const GRID: i32 = 8;
const WALL_CLEARANCE: i32 = 16;
const MIN_SIZE: i32 = 64;
const MAX_SIZE: i32 = 128;
const MIN_GAP: i32 = 48;

const GAP_SAFETY: f64 = 0.8;
const RISE_SAFETY: f64 = 0.75;
const RISE_NOISE: i32 = 16;
const PACE_SLACK: f64 = 0.35;

const SIZES_PER_BLOCK: usize = 10;
const DIRECTIONS_PER_SIZE: usize = 8;
const MAX_DEAD_ENDS: usize = 30;
const ATTEMPTS: usize = 1000;

pub struct WanderGenerator;

impl JumpGenerator for WanderGenerator {
    fn generate_jumps(&mut self, ctx: &mut JumpContext, segment: Segment) {
        let course = Course::new(&segment, ctx.jump_rules);

        let path = (0..ATTEMPTS)
            .find_map(|_| course.wander(&mut *ctx.rng))
            .expect("WanderGenerator: no makeable path from player_start to player_end fits in this segment");

        for platform in &path[1..] {
            let area = platform.area;
            ctx.map_il.jump_blocks.push(Block {
                block_type: BlockType::Jump,
                origin: Point { x: area.x0, y: area.y0, z: platform.top - WALL_THICKNESS },
                size: Dimension { w: area.w(), h: area.h(), d: WALL_THICKNESS },
                group_id: ctx.segment_index.to_string(),
            });
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Platform {
    area: Rect,
    top: i32,
    speed: f64,
}

struct Course<'a> {
    rules: &'a JumpRules,
    room: Rect,
    floor_top: i32,
    ceiling: i32,
    max_rise: i32,
    start: Platform,
    end: Platform,
    typical_gap: f64,
    fewest_jumps: usize,
}

impl<'a> Course<'a> {
    fn new(seg: &Segment, rules: &'a JumpRules) -> Course<'a> {
        let inset = WALL_THICKNESS + WALL_CLEARANCE;
        let room = Rect {
            x0: seg.origin.x + inset,
            y0: seg.origin.y + inset,
            x1: seg.origin.x + seg.size.w - inset,
            y1: seg.origin.y + seg.size.h - inset,
        };
        let floor_top = seg.origin.z + WALL_THICKNESS;
        let sky_bottom = seg.origin.z + seg.size.d - WALL_THICKNESS;

        let jump_height = rules.jump_height();
        let max_rise = snap((jump_height * RISE_SAFETY) as i32);
        let ceiling = snap(sky_bottom - rules.player_height - jump_height.ceil() as i32);

        let feet = rules.player_width;
        let start = Platform {
            area: Rect::centred(seg.player_start.x as f64, seg.player_start.y as f64, feet, feet),
            top: floor_top,
            speed: rules.max_speed,
        };
        let end = Platform {
            area: Rect::centred(seg.player_end.x as f64, seg.player_end.y as f64, MAX_SIZE, MAX_SIZE).pushed_inside(&room),
            top: snap(seg.player_end.z)
                .min(snap(sky_bottom - rules.player_height))
                .min(ceiling + max_rise)
                .max(floor_top + GRID),
            speed: 0.0,
        };

        let typical_gap = (MIN_GAP as f64 + GAP_SAFETY * max_gap(rules, max_rise, rules.max_speed)) / 2.0;
        let stride = (MIN_SIZE + MAX_SIZE) as f64 / 2.0 + typical_gap;
        let for_the_climb = (end.top - floor_top) as f64 / max_rise as f64;
        let for_the_distance = start.area.gap(&end.area) / stride;

        Course {
            rules,
            room,
            floor_top,
            ceiling,
            max_rise,
            start,
            end,
            typical_gap,
            fewest_jumps: for_the_climb.max(for_the_distance).max(2.0).ceil() as usize,
        }
    }

    fn wander(&self, rng: &mut dyn Rng) -> Option<Vec<Platform>> {
        let jumps = self.fewest_jumps + 1 + rng.range(0, self.fewest_jumps as i32 / 4) as usize;
        let tops = self.heights(rng, jumps);

        let mut path = vec![self.start];
        let mut dead_ends = 0;
        while path.len() < jumps {
            let top = tops[path.len() - 1];
            let jumps_after = jumps - path.len();
            match self.next_block(rng, &path, top, jumps_after) {
                Some(block) => path.push(block),
                None if path.len() > 1 && dead_ends < MAX_DEAD_ENDS => {
                    path.pop();
                    dead_ends += 1;
                }
                None => return None,
            }
        }
        path.push(self.end);
        Some(path)
    }

    fn heights(&self, rng: &mut dyn Rng, jumps: usize) -> Vec<i32> {
        let mut tops = Vec::with_capacity(jumps);
        let mut top = self.floor_top;
        for left in (1..jumps as i32).rev() {
            let lowest = (top - self.max_rise)
                .max(self.end.top - left * self.max_rise)
                .max(self.floor_top + GRID);
            let highest = (top + self.max_rise)
                .min(self.end.top + left * self.max_rise)
                .min(self.ceiling);

            let even = top as f64 + (self.end.top - top) as f64 / (left + 1) as f64;
            let low = (even - RISE_NOISE as f64).max(lowest as f64);
            let high = (even + RISE_NOISE as f64).min(highest as f64);
            let above = rng.next_f64() * (high - low) < even - low;
            let want = if above {
                even + rng.next_f64() * (high - even)
            } else {
                low + rng.next_f64() * (even - low)
            };

            top = snap(want.round() as i32 + GRID / 2).min(highest).max(lowest);
            tops.push(top);
        }
        tops.push(self.end.top);
        tops
    }

    fn next_block(&self, rng: &mut dyn Rng, path: &[Platform], top: i32, jumps_after: usize) -> Option<Platform> {
        let from = &path[path.len() - 1];
        let towards_end = from.area.offset_to(&self.end.area);
        let widest = self.gap_limit(from, top);

        for _ in 0..SIZES_PER_BLOCK {
            let w = rng.range(MIN_SIZE / 16, MAX_SIZE / 16) * 16;
            let h = rng.range(MIN_SIZE / 16, MAX_SIZE / 16) * 16;
            let speed = run_up_speed(self.rules, w.min(h) as f64);

            let gap = MIN_GAP as f64 + rng.next_f64() * (widest - MIN_GAP as f64).max(0.0);

            for _ in 0..DIRECTIONS_PER_SIZE {
                let area = place(&from.area, w, h, direction_towards(rng, towards_end), gap);
                let block = Platform { area, top, speed };
                if self.fits(path, &block, jumps_after) {
                    return Some(block);
                }
            }
        }
        None
    }

    fn fits(&self, path: &[Platform], block: &Platform, jumps_after: usize) -> bool {
        let (from, earlier) = path.split_last().unwrap();

        if !self.room.contains(&block.area) {
            return false;
        }
        if path.iter().chain([&self.end]).any(|other| other.area.gap(&block.area) < MIN_GAP as f64) {
            return false;
        }

        if !self.makeable(from, block) {
            return false;
        }
        if earlier.iter().chain([&self.end]).any(|other| self.in_the_way(other, from, block)) {
            return false;
        }
        if path.windows(2).skip(1).any(|jump| self.in_the_way(block, &jump[0], &jump[1])) {
            return false;
        }

        if earlier.iter().skip(1).any(|other| self.reachable(other, block)) {
            return false;
        }

        if jumps_after == 1 {
            return self.makeable(block, &self.end)
                && !path[1..].iter().any(|other| self.in_the_way(other, block, &self.end));
        }

        let to_go = from.area.gap(&self.end.area);
        let share = (to_go - self.typical_gap) / jumps_after as f64;
        let covered = to_go - block.area.gap(&self.end.area);
        !self.reachable(block, &self.end)
            && covered >= share * (1.0 - PACE_SLACK)
            && covered <= share * (1.0 + PACE_SLACK)
    }

    fn gap_limit(&self, from: &Platform, top: i32) -> f64 {
        GAP_SAFETY * max_gap(self.rules, top - from.top, from.speed)
    }

    fn makeable(&self, from: &Platform, to: &Platform) -> bool {
        from.area.gap(&to.area) <= self.gap_limit(from, to.top)
    }

    fn reachable(&self, from: &Platform, to: &Platform) -> bool {
        let rise = to.top - from.top - self.rules.duck_jump_bonus();
        from.area.gap(&to.area) <= max_gap(self.rules, rise, self.rules.max_speed)
    }

    fn in_the_way(&self, other: &Platform, a: &Platform, b: &Platform) -> bool {
        let clearance = self.rules.player_width;
        other.top > a.top.min(b.top) && sweep_hits(&a.area, &b.area, &other.area.grown(clearance))
    }
}

fn air_time(rules: &JumpRules, rise: i32) -> Option<f64> {
    let under_root = rules.jump_speed * rules.jump_speed - 2.0 * rules.gravity * rise as f64;
    if under_root < 0.0 {
        return None;
    }
    Some((rules.jump_speed + under_root.sqrt()) / rules.gravity)
}

fn max_gap(rules: &JumpRules, rise: i32, speed: f64) -> f64 {
    match air_time(rules, rise) {
        Some(time) => speed * time + rules.player_width as f64,
        None => 0.0,
    }
}

fn run_up_speed(rules: &JumpRules, runway: f64) -> f64 {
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

fn direction_towards(rng: &mut dyn Rng, towards: (f64, f64)) -> (f64, f64) {
    loop {
        let (x, y) = (rng.next_f64() * 2.0 - 1.0, rng.next_f64() * 2.0 - 1.0);
        let length = (x * x + y * y).sqrt();
        if length > 0.1 && length <= 1.0 {
            let side = if x * towards.0 + y * towards.1 < 0.0 { -1.0 } else { 1.0 };
            return (side * x / length, side * y / length);
        }
    }
}

fn place(from: &Rect, w: i32, h: i32, direction: (f64, f64), gap: f64) -> Rect {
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

fn sweep_hits(a: &Rect, b: &Rect, other: &Rect) -> bool {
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

fn snap(v: i32) -> i32 {
    v.div_euclid(GRID) * GRID
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Rect {
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
}

impl Rect {
    fn centred(cx: f64, cy: f64, w: i32, h: i32) -> Rect {
        let x0 = snap((cx - w as f64 / 2.0).round() as i32 + GRID / 2);
        let y0 = snap((cy - h as f64 / 2.0).round() as i32 + GRID / 2);
        Rect { x0, y0, x1: x0 + w, y1: y0 + h }
    }

    fn w(&self) -> i32 { self.x1 - self.x0 }
    fn h(&self) -> i32 { self.y1 - self.y0 }

    fn centre(&self) -> (f64, f64) {
        ((self.x0 + self.x1) as f64 / 2.0, (self.y0 + self.y1) as f64 / 2.0)
    }

    fn offset_to(&self, other: &Rect) -> (f64, f64) {
        let (cx, cy) = self.centre();
        let (ox, oy) = other.centre();
        (ox - cx, oy - cy)
    }

    fn gap(&self, other: &Rect) -> f64 {
        let dx = (other.x0 - self.x1).max(self.x0 - other.x1).max(0);
        let dy = (other.y0 - self.y1).max(self.y0 - other.y1).max(0);
        ((dx * dx + dy * dy) as f64).sqrt()
    }

    fn contains(&self, other: &Rect) -> bool {
        other.x0 >= self.x0 && other.x1 <= self.x1 && other.y0 >= self.y0 && other.y1 <= self.y1
    }

    fn grown(&self, by: i32) -> Rect {
        Rect { x0: self.x0 - by, y0: self.y0 - by, x1: self.x1 + by, y1: self.y1 + by }
    }

    fn pushed_inside(&self, room: &Rect) -> Rect {
        let dx = (room.x0 - self.x0).max(0) - (self.x1 - room.x1).max(0);
        let dy = (room.y0 - self.y0).max(0) - (self.y1 - room.y1).max(0);
        Rect { x0: self.x0 + dx, y0: self.y0 + dy, x1: self.x1 + dx, y1: self.y1 + dy }
    }
}

#[cfg(test)]
mod tests {
    use crate::segment::{SegmentDimension, SegmentPoint};
    use super::*;
    use crate::map_il::MapIL;
    use crate::map_il_generator::{MapGenerator};
    use crate::rng::SplitMix64;
    use crate::settings::{GameType, InputFlags, InputSettings, MapType};

    const SEEDS: u64 = 300;

    fn segment() -> Segment {
        let settings = InputSettings::new(GameType::CS16, MapType::Simple, 0, 1, 1 << InputFlags::EmbedTextures as u32).unwrap();
        let mut map_il = MapIL {
            blocks: vec![],
            jump_blocks: vec![],
            spawns: vec![],
            teleport_trigger: vec![],
            teleport_destination: vec![],
            env_light: Point { x: 0, y: 0, z: 0 },
            timer_clock: None,
            timer_start: None,
            timer_end: None,
            text_blocks: vec![],
        };
        let start = SegmentPoint { x: -1, y: -1, z: -1 };
        MapGenerator::new(settings, 0, String::from("123")).generate_segment(&mut map_il, start, SegmentDimension { w: 1, h: 4, d: 1 }, 0)
    }

    fn paths(course: &Course) -> Vec<Vec<Platform>> {
        (0..SEEDS)
            .map(|seed| {
                let mut rng = SplitMix64::new(seed);
                (0..ATTEMPTS)
                    .find_map(|_| course.wander(&mut rng))
                    .unwrap_or_else(|| panic!("no path for seed {seed}"))
            })
            .collect()
    }

    #[test]
    fn paths_fit_the_room_and_end_under_player_end() {
        let (seg, rules) = (segment(), JumpRules::cs16());
        let course = Course::new(&seg, &rules);
        for path in paths(&course) {
            for (i, block) in path.iter().enumerate().skip(1) {
                let Rect { x0, y0, x1, y1 } = block.area;
                assert!(course.room.contains(&block.area));
                assert!([x0, y0, x1, y1, block.top].iter().all(|v| v % GRID == 0));
                assert!(block.top > course.floor_top);
                assert!(block.top <= course.ceiling || i == path.len() - 1);
                assert!(path[..i].iter().all(|other| other.area.gap(&block.area) >= MIN_GAP as f64));
            }

            let (end, at) = (path.last().unwrap(), seg.player_end);
            assert!(end.area.x0 <= at.x && at.x < end.area.x1 && end.area.y0 <= at.y && at.y < end.area.y1);
            assert!(end.top <= at.z && at.z < end.top + rules.player_height);
        }
    }

    #[test]
    fn every_jump_lands_when_played_tick_by_tick() {
        let seg = segment();
        for rules in [JumpRules::cs16(), JumpRules::cs2()] {
            let course = Course::new(&seg, &rules);
            for path in paths(&course) {
                for (i, jump) in path.windows(2).enumerate() {
                    assert!((jump[1].top - jump[0].top).abs() <= course.max_rise);
                    assert!(plain_jump_lands(&rules, &jump[0], &jump[1], i == 0));
                }
            }
        }
    }

    #[test]
    fn nothing_is_in_the_way_and_no_block_can_be_skipped() {
        let (seg, rules) = (segment(), JumpRules::cs16());
        let course = Course::new(&seg, &rules);
        let half = rules.player_width as f64 / 2.0;
        for path in paths(&course) {
            for i in 2..path.len() {
                let (a, b) = (&path[i - 1], &path[i]);
                for (k, other) in path.iter().enumerate() {
                    if k == i - 1 || k == i || other.top <= a.top.min(b.top) {
                        continue;
                    }
                    let o = other.area;
                    for (sx, sy) in spots(&a.area) {
                        for (ex, ey) in spots(&b.area) {
                            for step in 0..=40 {
                                let t = step as f64 / 40.0;
                                let (x, y) = (sx + (ex - sx) * t, sy + (ey - sy) * t);
                                let touches = x + half > o.x0 as f64 && x - half < o.x1 as f64
                                    && y + half > o.y0 as f64 && y - half < o.y1 as f64;
                                assert!(!touches, "block {k} is in the way of jump {i}");
                            }
                        }
                    }
                }
            }

            for i in 1..path.len() {
                for j in i + 2..path.len() {
                    let rise = path[j].top - path[i].top - rules.duck_jump_bonus();
                    let reach = max_gap(&rules, rise, rules.max_speed);
                    assert!(path[i].area.gap(&path[j].area) > reach, "block {j} can be reached from block {i}");
                }
            }
        }
    }

    fn spots(r: &Rect) -> Vec<(f64, f64)> {
        let across = [r.x0 as f64, (r.x0 + r.x1) as f64 / 2.0, r.x1 as f64];
        let along = [r.y0 as f64, (r.y0 + r.y1) as f64 / 2.0, r.y1 as f64];
        across.iter().flat_map(|&x| along.iter().map(move |&y| (x, y))).collect()
    }

    fn plain_jump_lands(rules: &JumpRules, a: &Platform, b: &Platform, from_floor: bool) -> bool {
        let (ax, bx) = nearest(a.area.x0, a.area.x1, b.area.x0, b.area.x1);
        let (ay, by) = nearest(a.area.y0, a.area.y1, b.area.y0, b.area.y1);
        let gap = ((bx - ax) * (bx - ax) + (by - ay) * (by - ay)).sqrt();
        let (dx, dy) = ((bx - ax) / gap, (by - ay) / gap);
        let back = |d: f64, at: f64, lo: i32, hi: i32| {
            if d > 0.0 { (at - lo as f64) / d } else if d < 0.0 { (hi as f64 - at) / -d } else { f64::INFINITY }
        };
        let runway = if from_floor { 1000.0 } else { back(dx, ax, a.area.x0, a.area.x1).min(back(dy, ay, a.area.y0, a.area.y1)) };

        let tick = 1.0 / rules.tick_rate;
        let (mut at, mut speed) = (-runway, 0.0_f64);
        loop {
            let slowed = (speed - speed.max(rules.stop_speed) * rules.friction * tick).max(0.0);
            let faster = (slowed + rules.accelerate * rules.max_speed * tick).min(rules.max_speed);
            if at + faster * tick > 0.0 {
                break;
            }
            speed = faster;
            at += speed * tick;
        }

        let rise = (b.top - a.top) as f64;
        let (mut height, mut climb) = (0.0, rules.jump_speed - rules.gravity * tick / 2.0);
        loop {
            let (height_before, at_before) = (height, at);
            height += climb * tick;
            at += speed * tick;
            climb -= rules.gravity * tick;
            if climb < 0.0 && height <= rise {
                if height_before < rise {
                    return false;
                }
                let part = (height_before - rise) / (height_before - height);
                let landed_at = at_before + (at - at_before) * part;
                return landed_at >= gap - rules.player_width as f64 / 2.0;
            }
        }
    }

    fn nearest(a0: i32, a1: i32, b0: i32, b1: i32) -> (f64, f64) {
        if b0 > a1 {
            (a1 as f64, b0 as f64)
        } else if b1 < a0 {
            (a0 as f64, b1 as f64)
        } else {
            let middle = (a0.max(b0) + a1.min(b1)) as f64 / 2.0;
            (middle, middle)
        }
    }
}
