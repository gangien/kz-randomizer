use crate::generator::{Segment, WALL_THICKNESS};
use crate::geometry::{Dimension, Point};
use crate::level::{Block, BlockType};
use crate::rng::Rng;
use super::jump_generator::{JumpContext, JumpGenerator, JumpRules};

// A path of blocks that wanders across the room, from the floor at player_start up to a
// platform under player_end. Each block gets a random size, and each jump a random direction,
// gap and rise, kept within what ctx.jump_rules says a plain jump can make: run up, jump,
// no strafing.
//
// The only float maths used is + - * / and sqrt, which give the same answer on every machine,
// so a seed always makes the same map. Keep sin, cos, hypot and the like out of here.

// Layout
const GRID: i32 = 8;
const WALL_CLEARANCE: i32 = 16;    // space between a block and the wall
const MIN_SIZE: i32 = 64;          // each side of a block is picked separately, so not all are square
const MAX_SIZE: i32 = 128;
const MIN_GAP: i32 = 48;           // closest any two blocks get; must stay above the player's width

// Difficulty
const GAP_SAFETY: f64 = 0.8;       // only use 80% of the widest gap a plain jump clears
const RISE_SAFETY: f64 = 0.75;     // highest step up, as a share of the jump height
const RISE_NOISE: i32 = 16;        // how far a rise may stray from an even climb
const PACE_SLACK: f64 = 0.35;      // how far a jump's progress towards the end may stray from an even share

// Search
const SIZES_PER_BLOCK: usize = 10;      // sizes and gaps to try for the next block before calling it a dead end
const DIRECTIONS_PER_SIZE: usize = 8;   // directions to try each of them in
const MAX_DEAD_ENDS: usize = 30;        // times one attempt may step back before it's scrapped
const ATTEMPTS: usize = 1000;           // whole paths to try before giving up on the segment

pub struct WanderGenerator;

impl JumpGenerator for WanderGenerator {
    fn generate_jumps(&mut self, ctx: &mut JumpContext) {
        let course = Course::new(ctx.segment, ctx.jump_rules);

        // An attempt can box itself in for good, so start over until one gets to the end.
        // In a segment with too little floor for its climb none will.
        let path = (0..ATTEMPTS)
            .find_map(|_| course.wander(&mut *ctx.rng))
            .expect("WanderGenerator: no makeable path from player_start to player_end fits in this segment");

        for platform in &path[1..] {   // path[0] is the floor the player starts on
            let area = platform.area;
            ctx.level.jump_blocks.push(Block {
                block_type: BlockType::Jump,
                origin: Point { x: area.x0, y: area.y0, z: course.floor_top },
                size: Dimension { w: area.w(), h: area.h(), d: platform.top - course.floor_top },   // a pillar from the floor
            });
        }
    }
}

/// Somewhere the player stands: the top of a block, or the patch of floor they start on.
#[derive(Clone, Copy)]
struct Platform {
    area: Rect,
    top: i32,
    speed: f64,   // how fast the player can be going by the time they run off it
}

/// Everything about the segment that stays the same from one attempt to the next.
struct Course<'a> {
    rules: &'a JumpRules,
    room: Rect,            // where blocks may go: inside the walls, less the clearance
    floor_top: i32,
    ceiling: i32,          // highest a block can be and still leave headroom to jump from it
    max_rise: i32,         // biggest step up (or down) from one block to the next
    start: Platform,
    end: Platform,
    typical_gap: f64,      // a middling gap: half way from the smallest to the widest that's makeable at any rise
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

        // A block you jump from needs room under the sky for your head at the top of the jump.
        // The end platform only needs room to stand, so it can be one more jump higher.
        let jump_height = rules.jump_height();
        let max_rise = snap((jump_height * RISE_SAFETY) as i32);
        let ceiling = snap(sky_bottom - rules.player_height - jump_height.ceil() as i32);

        // The player starts on the floor, with all of it to run up on.
        let feet = rules.player_width;
        let start = Platform {
            area: Rect::centred(seg.player_start.x as f64, seg.player_start.y as f64, feet, feet),
            top: floor_top,
            speed: rules.max_speed,
        };
        // They finish on a platform of the largest size under player_end, as near its height as
        // standing room and one last jump allow.
        let end = Platform {
            area: Rect::centred(seg.player_end.x as f64, seg.player_end.y as f64, MAX_SIZE, MAX_SIZE).pushed_inside(&room),
            top: snap(seg.player_end.z)
                .min(snap(sky_bottom - rules.player_height))
                .min(ceiling + max_rise)
                .max(floor_top + GRID),
            speed: 0.0,   // nobody jumps from it
        };

        // The fewest jumps that get there: enough to make the climb at the biggest rise, and
        // enough to cover the distance with middling jumps (a middling block and gap each).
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

    /// One go at laying out a path: the start, every block in order, then the end platform.
    /// None if it boxes itself in.
    fn wander(&self, rng: &mut dyn Rng) -> Option<Vec<Platform>> {
        // A few more jumps than strictly needed leaves slack to wander and to vary the rises.
        let jumps = self.fewest_jumps + 1 + rng.range(0, self.fewest_jumps as i32 / 4) as usize;
        let tops = self.heights(rng, jumps);

        let mut path = vec![self.start];
        let mut dead_ends = 0;
        while path.len() < jumps {
            let top = tops[path.len() - 1];
            let jumps_after = jumps - path.len();   // still to come after this block, the one onto the end platform included
            match self.next_block(rng, &path, top, jumps_after) {
                Some(block) => path.push(block),
                // Dead end: take back the last block and carry on from the one before.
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

    /// Top heights for the blocks of a path with this many jumps; the last is the end platform's.
    /// Each is within max_rise of the one before, and all but the last stay under the ceiling.
    fn heights(&self, rng: &mut dyn Rng, jumps: usize) -> Vec<i32> {
        let mut tops = Vec::with_capacity(jumps);
        let mut top = self.floor_top;
        for left in (1..jumps as i32).rev() {   // jumps still to come after this block
            // How far this block can go and still leave the jumps after it a possible climb.
            let lowest = (top - self.max_rise)
                .max(self.end.top - left * self.max_rise)
                .max(self.floor_top + GRID);
            let highest = (top + self.max_rise)
                .min(self.end.top + left * self.max_rise)
                .min(self.ceiling);

            // Aim for an even climb, give or take the noise. Whether it goes above or below is
            // weighted by the room on the other side, so the rises still average out even
            // instead of the big ones all piling up at the end.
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

    /// A random block that fits next on `path`: random size, random gap from the block before,
    /// in a random direction that isn't away from the end platform. None if nothing tried fits.
    fn next_block(&self, rng: &mut dyn Rng, path: &[Platform], top: i32, jumps_after: usize) -> Option<Platform> {
        let from = &path[path.len() - 1];
        let towards_end = from.area.offset_to(&self.end.area);
        let widest = self.gap_limit(from, top);

        for _ in 0..SIZES_PER_BLOCK {
            let w = rng.range(MIN_SIZE / 16, MAX_SIZE / 16) * 16;   // multiples of 16, so half a side stays on the grid
            let h = rng.range(MIN_SIZE / 16, MAX_SIZE / 16) * 16;
            let speed = run_up_speed(self.rules, w.min(h) as f64);

            // How big a jump: anything from the smallest gap up to the widest that's makeable.
            let gap = MIN_GAP as f64 + rng.next_f64() * (widest - MIN_GAP as f64).max(0.0);

            // Each size and gap gets a few directions before it's given up on. Otherwise the
            // big ones, which fit in fewer places, would lose out to the small ones.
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

    /// Whether `block` can go next on `path`, with `jumps_after` jumps still to follow it.
    fn fits(&self, path: &[Platform], block: &Platform, jumps_after: usize) -> bool {
        let (from, earlier) = path.split_last().unwrap();

        // Inside the room, and not crowding any other block or the spot the player starts on.
        if !self.room.contains(&block.area) {
            return false;
        }
        if path.iter().chain([&self.end]).any(|other| other.area.gap(&block.area) < MIN_GAP as f64) {
            return false;
        }

        // A makeable jump from the block before, with nothing in its way...
        if !self.makeable(from, block) {
            return false;
        }
        if earlier.iter().chain([&self.end]).any(|other| self.in_the_way(other, from, block)) {
            return false;
        }
        // ...and not in the way of an earlier jump itself. (The first jump is off the floor,
        // where the player can walk round anything.)
        if path.windows(2).skip(1).any(|jump| self.in_the_way(block, &jump[0], &jump[1])) {
            return false;
        }

        // No skipping: only the block before may have this one within reach. Blocks low enough
        // to hop onto straight from the floor can't be helped.
        if earlier.iter().skip(1).any(|other| self.reachable(other, block)) {
            return false;
        }

        if jumps_after == 1 {
            // Next comes the end platform, so that has to be a makeable jump from here.
            return self.makeable(block, &self.end)
                && !path[1..].iter().any(|other| self.in_the_way(other, block, &self.end));
        }

        // Otherwise the end platform has to be out of reach for now, and the path on pace to
        // arrive with its last jump. The jumps before the last share out the ground from here
        // to the end platform, less a gap for the last one to cross; this one has to cover about
        // its share. More, and the rest are left with nowhere to go. Less, and they can't get there.
        let to_go = from.area.gap(&self.end.area);
        let share = (to_go - self.typical_gap) / jumps_after as f64;
        let covered = to_go - block.area.gap(&self.end.area);
        !self.reachable(block, &self.end)
            && covered >= share * (1.0 - PACE_SLACK)
            && covered <= share * (1.0 + PACE_SLACK)
    }

    /// Widest gap that still counts as makeable when jumping off `from` onto a top at height `top`.
    fn gap_limit(&self, from: &Platform, top: i32) -> f64 {
        GAP_SAFETY * max_gap(self.rules, top - from.top, from.speed)
    }

    fn makeable(&self, from: &Platform, to: &Platform) -> bool {
        from.area.gap(&to.area) <= self.gap_limit(from, to.top)
    }

    /// True if a jump off `from` could land on `to` at all: at full speed, with no safety
    /// margin, and ducking in the air to get the feet up onto a higher block.
    fn reachable(&self, from: &Platform, to: &Platform) -> bool {
        let rise = to.top - from.top - self.rules.duck_jump_bonus();
        from.area.gap(&to.area) <= max_gap(self.rules, rise, self.rules.max_speed)
    }

    /// True if `other` stands in the way of a jump from `a` to `b`. Blocks are pillars, so
    /// only ones taller than the lower end of the jump can: the player never drops below that.
    fn in_the_way(&self, other: &Platform, a: &Platform, b: &Platform) -> bool {
        // The player's hull can hang half off the side of a block; allow as much again to spare.
        let clearance = self.rules.player_width;
        other.top > a.top.min(b.top) && sweep_hits(&a.area, &b.area, &other.area.grown(clearance))
    }
}

/// Seconds in the air for a jump that lands `rise` units above where it took off (below, if
/// negative). None if a jump doesn't get that high.
fn air_time(rules: &JumpRules, rise: i32) -> Option<f64> {
    let under_root = rules.jump_speed * rules.jump_speed - 2.0 * rules.gravity * rise as f64;
    if under_root < 0.0 {
        return None;
    }
    Some((rules.jump_speed + under_root.sqrt()) / rules.gravity)   // later root: landing on the way down
}

/// Widest gap, edge to edge, that a plain jump clears: leave the ground at `speed`, gain nothing
/// from strafing, land `rise` units higher. 0 if the rise is out of reach.
fn max_gap(rules: &JumpRules, rise: i32, speed: f64) -> f64 {
    match air_time(rules, rise) {
        Some(time) => speed * time + rules.player_width as f64,   // hull can hang half off takeoff and land half on
        None => 0.0,
    }
}

/// Speed reached by running `runway` units in a straight line from a standstill.
/// Follows the engine's ground movement a tick at a time: friction first, then acceleration.
fn run_up_speed(rules: &JumpRules, runway: f64) -> f64 {
    let tick = 1.0 / rules.tick_rate;
    let mut speed = 0.0_f64;
    let mut travelled = 0.0;
    while travelled < runway {
        let slowed = (speed - speed.max(rules.stop_speed) * rules.friction * tick).max(0.0);
        let faster = (slowed + rules.accelerate * rules.max_speed * tick).min(rules.max_speed);
        if faster <= speed {
            break;   // already as fast as running gets
        }
        speed = faster;
        travelled += speed * tick;
    }
    speed
}

/// A random direction, as a vector of length 1, within a quarter turn either side of `towards`.
fn direction_towards(rng: &mut dyn Rng, towards: (f64, f64)) -> (f64, f64) {
    loop {
        // A point picked evenly from inside a circle points in an evenly spread direction.
        let (x, y) = (rng.next_f64() * 2.0 - 1.0, rng.next_f64() * 2.0 - 1.0);
        let length = (x * x + y * y).sqrt();
        if length > 0.1 && length <= 1.0 {
            let side = if x * towards.0 + y * towards.1 < 0.0 { -1.0 } else { 1.0 };   // turn it round if it points away
            return (side * x / length, side * y / length);
        }
    }
}

/// A `w` by `h` block out from `from` in `direction`, slid just far enough along that the gap
/// between the two is at least `gap`.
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

/// True if `other` overlaps the ground covered by a rectangle that slides and reshapes
/// from `a` into `b`. That ground takes in every straight line between the two.
fn sweep_hits(a: &Rect, b: &Rect, other: &Rect) -> bool {
    // Part-way along (t from 0 at `a` to 1 at `b`) the moving rectangle overlaps `other` while
    // all four of these margins are positive. Each one changes steadily from its value at `a`
    // to its value at `b`, so narrow down the stretch of t where all four are.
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

/// A rectangle seen from above.
#[derive(Clone, Copy)]
struct Rect {
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
}

impl Rect {
    /// The `w` by `h` rectangle centred as near (cx, cy) as the grid allows.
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

    /// How far, in x and in y, from this rectangle's centre to `other`'s.
    fn offset_to(&self, other: &Rect) -> (f64, f64) {
        let (cx, cy) = self.centre();
        let (ox, oy) = other.centre();
        (ox - cx, oy - cy)
    }

    /// Shortest distance between the two rectangles, edge to edge. 0 if they touch or overlap.
    fn gap(&self, other: &Rect) -> f64 {
        let dx = (other.x0 - self.x1).max(self.x0 - other.x1).max(0);
        let dy = (other.y0 - self.y1).max(self.y0 - other.y1).max(0);
        ((dx * dx + dy * dy) as f64).sqrt()
    }

    fn contains(&self, other: &Rect) -> bool {
        other.x0 >= self.x0 && other.x1 <= self.x1 && other.y0 >= self.y0 && other.y1 <= self.y1
    }

    /// This rectangle with `by` added on every side.
    fn grown(&self, by: i32) -> Rect {
        Rect { x0: self.x0 - by, y0: self.y0 - by, x1: self.x1 + by, y1: self.y1 + by }
    }

    /// This rectangle moved the least it takes to be inside `room`.
    fn pushed_inside(&self, room: &Rect) -> Rect {
        let dx = (room.x0 - self.x0).max(0) - (self.x1 - room.x1).max(0);
        let dy = (room.y0 - self.y0).max(0) - (self.y1 - room.y1).max(0);
        Rect { x0: self.x0 + dx, y0: self.y0 + dy, x1: self.x1 + dx, y1: self.y1 + dy }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::generator::MapGenerator;
    use crate::rng::SplitMix64;

    const SEEDS: u64 = 300;

    /// The segment the map generator builds.
    fn segment() -> Segment {
        let mut map = MapGenerator::new(String::from("0"));
        map.generate_map();
        map.segments.remove(0)
    }

    /// The path each seed gives: the start, the blocks, then the end platform.
    fn paths(course: &Course) -> Vec<Vec<Platform>> {
        (0..SEEDS)
            .map(|seed| {
                let mut rng = SplitMix64::new(seed.to_string());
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
                // Not crowding any platform before it, the spot the player starts on included.
                assert!(path[..i].iter().all(|other| other.area.gap(&block.area) >= MIN_GAP as f64));
            }

            // Standing on the end platform puts player_end inside the player.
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
            // Fly the player's hull along straight lines between the two blocks of every jump
            // (the first is off the floor), and see that it never touches a taller block.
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

            // No block reaches one further on than the next, even with a duck jump at full speed.
            for i in 1..path.len() {
                for j in i + 2..path.len() {
                    let rise = path[j].top - path[i].top - rules.duck_jump_bonus();
                    let reach = max_gap(&rules, rise, rules.max_speed);
                    assert!(path[i].area.gap(&path[j].area) > reach, "block {j} can be reached from block {i}");
                }
            }
        }
    }

    /// The corners, edge middles and centre of a rectangle.
    fn spots(r: &Rect) -> Vec<(f64, f64)> {
        let across = [r.x0 as f64, (r.x0 + r.x1) as f64 / 2.0, r.x1 as f64];
        let along = [r.y0 as f64, (r.y0 + r.y1) as f64 / 2.0, r.y1 as f64];
        across.iter().flat_map(|&x| along.iter().map(move |&y| (x, y))).collect()
    }

    /// Plays the jump from `a` to `b` a tick at a time, the plain way: from a standstill at the
    /// far side of `a`, run straight at `b`, jump on the last tick with the player's centre still
    /// over `a`, and hold forward. True if the player is over `b` by the time their feet come
    /// back down to its top.
    ///
    /// This is stricter than max_gap, which lets the player hang half off the edge before
    /// jumping. GAP_SAFETY is what leaves the room for it.
    fn plain_jump_lands(rules: &JumpRules, a: &Platform, b: &Platform, from_floor: bool) -> bool {
        // The straight line across the gap where it's narrowest, and how far back along it `a` goes.
        let (ax, bx) = nearest(a.area.x0, a.area.x1, b.area.x0, b.area.x1);
        let (ay, by) = nearest(a.area.y0, a.area.y1, b.area.y0, b.area.y1);
        let gap = ((bx - ax) * (bx - ax) + (by - ay) * (by - ay)).sqrt();
        let (dx, dy) = ((bx - ax) / gap, (by - ay) / gap);
        let back = |d: f64, at: f64, lo: i32, hi: i32| {
            if d > 0.0 { (at - lo as f64) / d } else if d < 0.0 { (hi as f64 - at) / -d } else { f64::INFINITY }
        };
        let runway = if from_floor { 1000.0 } else { back(dx, ax, a.area.x0, a.area.x1).min(back(dy, ay, a.area.y0, a.area.y1)) };

        // On the ground: friction, then acceleration, then move. `at` is how far past the edge of `a`.
        let tick = 1.0 / rules.tick_rate;
        let (mut at, mut speed) = (-runway, 0.0_f64);
        loop {
            let slowed = (speed - speed.max(rules.stop_speed) * rules.friction * tick).max(0.0);
            let faster = (slowed + rules.accelerate * rules.max_speed * tick).min(rules.max_speed);
            if at + faster * tick > 0.0 {
                break;   // one more tick on the ground would run off the edge: jump instead
            }
            speed = faster;
            at += speed * tick;
        }

        // In the air: steady speed along the ground, gravity in two halves either side of each move.
        let rise = (b.top - a.top) as f64;
        let (mut height, mut climb) = (0.0, rules.jump_speed - rules.gravity * tick / 2.0);
        loop {
            let (height_before, at_before) = (height, at);
            height += climb * tick;
            at += speed * tick;
            climb -= rules.gravity * tick;
            if climb < 0.0 && height <= rise {
                if height_before < rise {
                    return false;   // never got that high
                }
                let part = (height_before - rise) / (height_before - height);   // of this tick, before touching down
                let landed_at = at_before + (at - at_before) * part;
                return landed_at >= gap - rules.player_width as f64 / 2.0;   // the hull reaches half its width ahead
            }
        }
    }

    /// Where two spans come closest along one axis: a point on the first, and one on the second.
    fn nearest(a0: i32, a1: i32, b0: i32, b1: i32) -> (f64, f64) {
        if b0 > a1 {
            (a1 as f64, b0 as f64)
        } else if b1 < a0 {
            (a0 as f64, b1 as f64)
        } else {
            let middle = (a0.max(b0) + a1.min(b1)) as f64 / 2.0;   // they overlap: go straight across
            (middle, middle)
        }
    }
}
