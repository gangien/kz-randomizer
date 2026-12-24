use kz_map_il::geometry::{Dimension, Point};
use kz_map_il::map_il::{BhopChain, Block, BlockType, TeleportDestination};
use crate::map_il_generator::{WALL_THICKNESS, ZONE_SIDE};
use crate::rng::Rng;
use crate::segment::{IntraSegmentPoint, Segment, SegmentDimension};
use crate::settings::{GameType, Length};
use super::jump_generator::{JumpContext, JumpGenerator, JumpRules};
use super::jump_physics::{air_time, Rect, GRID};

// A line that visits the whole floor, with blocks on it to hop over. After every few hops there's a platform to rest on,
// where the blocks after it send you back to if you stay on them. You start on the first platform, and there are stairs
// to it from the floor. Every other block is too high to get to from there.

const PLATFORM_THICKNESS: i32 = 24;
const STAIR: i32 = 16;
const STAIRS: i32 = 6;
// Even a block that has sunk (see BhopChain in the writers) leaves enough space to walk under it
const START_HEIGHT: i32 = STAIR * (STAIRS + 1);
const START_SIDE: i32 = 128;
// The free floor before the stairs
const STAIRS_SPACE: i32 = 48;
const MIN_PLATFORM: i32 = 112;
const MAX_PLATFORM: i32 = 144;
const MIN_BLOCK: i32 = 48;
const MAX_BLOCK: i32 = 72;

// The line goes through these points: a grid that starts this far from the walls, with at most this much between them.
// Hops from one part of the line to the next are impossible because of how far that is.
const NODE_INSET: i32 = 80;
const MAX_NODE_SPACING: i32 = 470;
const REROUTES_PER_NODE: usize = 40;
const POINTS_PER_NODE: usize = 160;

// How fast a player with some practice is on average, compared to running. A hop that isn't perfect costs some speed,
// and turning in the air gives some of it back.
const HOP_SPEED: f64 = 1.0;
// How fast nobody is. In CS 1.6, being any faster when you jump makes the game slow you down.
const SKIP_SPEED: f64 = 1.2;
// How fast you'd have to be to leave out one block by cutting a corner, from the last bit of a block to the first bit of
// the other. Turns that are tight enough to fill the floor can't make that impossible, only harder than hopping.
const CORNER_SPEED: f64 = 1.08;
// How far to go, compared to the furthest a player at HOP_SPEED gets
const MIN_HOP: f64 = 0.88;
const MAX_HOP: f64 = 0.96;
// The same for getting on and off a platform. You land anywhere on it, and have some space to run before you leave.
const MIN_LEAVE: f64 = 0.7;
const MAX_LEAVE: f64 = 0.9;
const MIN_LAND: f64 = 0.62;
const MAX_LAND: f64 = 0.9;
// Gaps are this many times as far as you get by jumping from standing still, without strafing
const STANDING_MARGIN: f64 = 1.1;
const MAX_TURN: f64 = 50.0;
// Less than that on the way to a platform, because its middle is further away than where you land
const MAX_LAND_TURN: f64 = 40.0;
// Turning one way and then the other is hard to do without losing speed, so both of those together are at most this much
const MAX_ZIGZAG: f64 = 60.0;
const MAX_ASIDE: i32 = 16;
// Skipping a block is hardest when the course goes up, so it does that in turns, and goes down again after them
const RISES: [i32; 6] = [-8, -4, 0, 4, 8, 12];
// How high the course gets above its first platform
const HIGHEST: i32 = 96;

const TYPICAL_HOPS: f64 = 8.5;
const MIN_BLOCKS: usize = 4;
const MAX_BLOCKS: usize = 9;

const TRIES_PER_HOP: usize = 60;
const MAX_DEAD_ENDS: usize = 400;
const ATTEMPTS: usize = 1000;

// Half as wide as a player
const PLAYER_HALF: i32 = 16;

pub struct BhopGenerator;

impl JumpGenerator for BhopGenerator {
    fn name(&self) -> &'static str {
        "BHop"
    }

    fn room(&self, game_type: GameType, length: Length) -> SegmentDimension {
        let (w, h) = match length {
            Length::Min => (2, 2),
            Length::Medium => (3, 3),
            Length::Long if game_type == GameType::CS16 => (4, 4),
            // Hops are longer in CS2, so there are fewer of them in the same space
            Length::Long => (4, 5),
        };
        SegmentDimension { w, h, d: 1 }
    }

    fn start(&self, segment: Segment) -> (Point, i32) {
        (above(&Stand::start(&segment)), ZONE_SIDE)
    }

    fn generate_jumps(&self, ctx: &mut JumpContext, segment: Segment) -> Result<IntraSegmentPoint, String> {
        let course = Course::new(&segment, ctx.jump_rules);
        let path = (0..ATTEMPTS)
            .find_map(|_| course.build(&mut *ctx.rng))
            .ok_or_else(|| format!("BhopGenerator found no makeable path for room {}", ctx.segment_index))?;

        let group_id = ctx.segment_index.to_string();
        let block = |block_type, area: Rect, bottom: i32, top: i32| Block {
            block_type,
            origin: Point { x: area.x0, y: area.y0, z: bottom },
            size: Dimension { w: area.w(), h: area.h(), d: top - bottom },
            group_id: group_id.clone(),
        };

        // The platforms and stairs are part of the world, because CS 1.6 can't have many more entities with blocks
        for (i, stair) in stairs(&segment).into_iter().enumerate() {
            ctx.map_il.blocks.push(block(BlockType::Structure, stair, course.floor_top, course.floor_top + (i as i32 + 1) * STAIR));
        }
        for platform in path.iter().filter(|stand| stand.rest) {
            ctx.map_il.blocks.push(block(BlockType::Structure, platform.area, platform.top - PLATFORM_THICKNESS, platform.top));
        }

        for (i, chain) in path.split_inclusive(|stand| stand.rest).skip(1).enumerate() {
            let first = path.iter().position(|stand| *stand == chain[0]).unwrap();
            let (dx, dy) = path[first - 1].area.offset_to(&chain[0].area);
            ctx.map_il.bhop_chains.push(BhopChain {
                blocks: chain[..chain.len() - 1].iter()
                    .map(|stand| block(BlockType::Bhop, stand.area, stand.top - PLATFORM_THICKNESS, stand.top)).collect(),
                start: TeleportDestination { name: format!("bhop{}_{i}", ctx.segment_index), origin: above(&path[first - 1]) },
                yaw: (dy.atan2(dx).to_degrees().round() as i32).rem_euclid(360),
            });
        }
        let end = path[path.len() - 1];
        Ok(segment.point_inside(Point { z: end.top, ..above(&end) }))
    }
}

// Where players arrive on a platform
fn above(stand: &Stand) -> Point {
    let (x, y) = stand.area.centre();
    Point { x: x as i32, y: y as i32, z: stand.top + WALL_THICKNESS / 2 }
}

// From low to high, against the start platform
fn stairs(segment: &Segment) -> Vec<Rect> {
    let start = Stand::start(segment).area;
    (0..STAIRS).map(|i| Rect { y0: start.y0 - (STAIRS - i) * STAIR, y1: start.y0 - (STAIRS - i - 1) * STAIR, ..start }).collect()
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Stand {
    area: Rect,
    top: i32,
    // A platform instead of a block that sends you back
    rest: bool,
}

impl Stand {
    fn start(segment: &Segment) -> Stand {
        let x0 = segment.origin.x + WALL_THICKNESS + NODE_INSET - START_SIDE / 2;
        let y0 = segment.origin.y + WALL_THICKNESS + STAIRS_SPACE + STAIRS * STAIR;
        Stand {
            area: Rect { x0, y0, x1: x0 + START_SIDE, y1: y0 + START_SIDE },
            top: segment.origin.z + WALL_THICKNESS + START_HEIGHT,
            rest: true,
        }
    }
}

// Every point of the line, and how far along it that is
struct Line {
    points: Vec<(f64, f64)>,
    distance: Vec<f64>,
}

impl Line {
    fn length(&self) -> f64 {
        self.distance[self.distance.len() - 1]
    }

    // At the point next to `at`, pointing to the left
    fn aside(&self, at: usize) -> (f64, f64) {
        let (a, b) = (self.points[at.saturating_sub(1)], self.points[(at + 1).min(self.points.len() - 1)]);
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let length = dx.hypot(dy).max(0.001);
        (-dy / length, dx / length)
    }
}

struct Course<'a> {
    rules: &'a JumpRules,
    room: Rect,
    floor_top: i32,
    highest: i32,
    start: Stand,
    // The start platform with its stairs
    start_area: Rect,
    // The lowest and highest jumps while hopping, compared to the first one
    low_hop: JumpRules,
    high_hop: JumpRules,
}

// The rules for a player who jumps again as soon as they land. It takes a few hops before every jump is the same,
// so this returns the lowest and the highest of them.
fn hopping(rules: &JumpRules) -> (JumpRules, JumpRules) {
    let mut speed = rules.jump_speed;
    let (mut low, mut high) = (f64::INFINITY, 0.0_f64);
    for _ in 0..10 {
        let time = 2.0 * speed / rules.gravity;
        let penalty = (rules.jump_penalty_time - time).max(0.0) * rules.jump_penalty;
        let stamina = (speed * rules.stamina_jump_cost - time * rules.stamina_recovery).max(0.0) + speed * rules.stamina_land_cost;
        speed = rules.jump_speed * (1.0 - penalty) * (1.0 - stamina / 100.0);
        (low, high) = (low.min(speed), high.max(speed));
    }
    (JumpRules { jump_speed: low, ..*rules }, JumpRules { jump_speed: high, ..*rules })
}

impl<'a> Course<'a> {
    fn new(segment: &Segment, rules: &'a JumpRules) -> Course<'a> {
        let start = Stand::start(segment);
        let (low_hop, high_hop) = hopping(rules);
        let inset = WALL_THICKNESS + STAIR;
        let sky_bottom = segment.origin.z + segment.size.d - WALL_THICKNESS;
        Course {
            rules,
            room: Rect {
                x0: segment.origin.x + inset,
                y0: segment.origin.y + inset,
                x1: segment.origin.x + segment.size.w - inset,
                y1: segment.origin.y + segment.size.h - inset,
            },
            floor_top: segment.origin.z + WALL_THICKNESS,
            highest: (start.top + HIGHEST).min(sky_bottom - rules.jump_clearance() - STAIR),
            start,
            start_area: Rect { y0: start.area.y0 - STAIRS * STAIR, ..start.area },
            low_hop,
            high_hop,
        }
    }

    // A random way to visit every point of the grid once, like the one of the Column generator, with round corners
    fn line(&self, rng: &mut dyn Rng) -> Line {
        let first = NODE_INSET - STAIR;
        let (w, h) = (self.room.w() - first * 2, self.room.h() - first * 2);
        let (columns, rows) = ((w + MAX_NODE_SPACING - 1) / MAX_NODE_SPACING + 1, (h + MAX_NODE_SPACING - 1) / MAX_NODE_SPACING + 1);
        let mut nodes: Vec<(i32, i32)> = (0..rows).flat_map(|y| (0..columns).map(move |x| (if y % 2 == 0 { x } else { columns - 1 - x }, y))).collect();
        let mut reroutes = 0;
        while reroutes < nodes.len() * REROUTES_PER_NODE || nodes[0] != (0, 0) {
            reroutes += 1;
            nodes.reverse();
            let (x, y) = nodes[nodes.len() - 1];
            let (dx, dy) = [(1, 0), (-1, 0), (0, 1), (0, -1)][rng.range(0, 3) as usize];
            if let Some(neighbour) = nodes.iter().position(|node| *node == (x + dx, y + dy)) {
                nodes[neighbour + 1..].reverse();
            }
        }

        let mut nodes: Vec<(f64, f64)> = nodes.into_iter().map(|(x, y)| (
            (self.room.x0 + first) as f64 + w as f64 * x as f64 / (columns - 1) as f64,
            (self.room.y0 + first) as f64 + h as f64 * y as f64 / (rows - 1) as f64,
        )).collect();
        nodes[0] = self.start.area.centre();

        let middle = |a: (f64, f64), b: (f64, f64)| ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
        let last = nodes.len() - 1;
        let mut points = vec![];
        let straight = |points: &mut Vec<(f64, f64)>, a: (f64, f64), b: (f64, f64)| for i in 0..POINTS_PER_NODE {
            let part = i as f64 / POINTS_PER_NODE as f64;
            points.push((a.0 + (b.0 - a.0) * part, a.1 + (b.1 - a.1) * part));
        };
        straight(&mut points, nodes[0], middle(nodes[0], nodes[1]));
        for corner in nodes.windows(3) {
            // A quarter of an ellipse. When the three points are in a line, so is this.
            let (a, b) = (middle(corner[0], corner[1]), middle(corner[1], corner[2]));
            let o = (a.0 + b.0 - corner[1].0, a.1 + b.1 - corner[1].1);
            for i in 0..POINTS_PER_NODE {
                let (sin, cos) = (i as f64 / POINTS_PER_NODE as f64 * std::f64::consts::FRAC_PI_2).sin_cos();
                points.push((o.0 + (a.0 - o.0) * cos + (b.0 - o.0) * sin, o.1 + (a.1 - o.1) * cos + (b.1 - o.1) * sin));
            }
        }
        straight(&mut points, middle(nodes[last - 1], nodes[last]), nodes[last]);
        points.push(nodes[last]);

        let mut distance = vec![0.0];
        for pair in points.windows(2) {
            distance.push(distance[distance.len() - 1] + (pair[1].0 - pair[0].0).hypot(pair[1].1 - pair[0].1));
        }
        Line { points, distance }
    }

    fn build(&self, rng: &mut dyn Rng) -> Option<Vec<Stand>> {
        let line = self.line(rng);
        let stride = (MIN_HOP + MAX_HOP) / 2.0 * self.reach(false, 0);
        let hops = line.length() / stride;
        let chains = (hops / TYPICAL_HOPS).round().max(2.0) as usize;
        // Where the platforms go, roughly
        let platforms: Vec<f64> = (1..=chains).map(|i| {
            let shift = if i == chains { 0.0 } else { (rng.next_f64() * 2.0 - 1.0) * stride };
            line.length() * i as f64 / chains as f64 + shift
        }).collect();

        // With where each of them is on the line
        let mut path = vec![(self.start, 0)];
        let mut dead_ends = 0;
        loop {
            let at = path[path.len() - 1].1;
            let done = path.iter().filter(|(stand, _)| stand.rest).count() - 1;
            if done == chains {
                break;
            }
            let blocks = path.iter().rev().take_while(|(stand, _)| !stand.rest).count();
            let left = platforms[done] - line.distance[at];
            let last = done + 1 == chains;
            let rest = blocks == MAX_BLOCKS || blocks >= MIN_BLOCKS && left < stride * if last { 1.75 } else { 1.5 };

            match (0..TRIES_PER_HOP).find_map(|_| self.next(rng, &line, &path, rest, rest && last)) {
                Some(next) => path.push(next),
                None if path.len() > 1 && dead_ends < MAX_DEAD_ENDS => {
                    dead_ends += 1;
                    let back = (rng.range(1, 4) as usize).min(path.len() - 1);
                    path.truncate(path.len() - back);
                }
                None => return None,
            }
        }
        Some(path.into_iter().map(|(stand, _)| stand).collect())
    }

    fn next(&self, rng: &mut dyn Rng, line: &Line, path: &[(Stand, usize)], rest: bool, last: bool) -> Option<(Stand, usize)> {
        let (from, at) = path[path.len() - 1];
        let rise = RISES[rng.range(0, RISES.len() as i32 - 1) as usize];
        let top = from.top + rise;
        let (shortest, longest) = match (from.rest, rest) {
            (true, _) => (MIN_LEAVE, MAX_LEAVE),
            (_, true) => (MIN_LAND, MAX_LAND),
            _ => (MIN_HOP, MAX_HOP),
        };
        let reach = self.reach(from.rest, rise);
        let want = reach * (shortest + (longest - shortest) * rng.next_f64());

        let mut size = |min: i32, max: i32| rng.range(min / GRID, max / GRID) * GRID;
        let (w, h) = if rest {
            (size(MIN_PLATFORM, MAX_PLATFORM), size(MIN_PLATFORM, MAX_PLATFORM))
        } else {
            // Small ones fit more often, because they're further apart
            let side = size(MIN_BLOCK, MAX_BLOCK).min(size(MIN_BLOCK, MAX_BLOCK));
            (side, side)
        };
        let aside = if last { 0 } else { rng.range(-MAX_ASIDE, MAX_ASIDE) } as f64;
        let place = |at: usize| {
            let ((x, y), (dx, dy)) = (line.points[at], line.aside(at));
            Stand { area: Rect::centred(x + dx * aside, y + dy * aside, w, h).pushed_inside(&self.room), top, rest }
        };
        let next = if last {
            line.points.len() - 1
        } else {
            // Nothing before this is far enough, because the line is never shorter than going straight
            let first = line.distance.partition_point(|distance| *distance < line.distance[at] + want - (MAX_ASIDE * 2 + GRID) as f64);
            (first..line.points.len()).find(|at| travel(&from, &place(*at)) >= want)?
        };
        let to = place(next);

        let gap = from.area.gap(&to.area);
        let turn_at = |before: &Stand, at: &Stand, after: &Stand| turn(before.area.offset_to(&at.area), at.area.offset_to(&after.area));
        let mut before = path.iter().rev().skip(1).map(|(stand, _)| stand);
        let (second, third) = (before.next(), before.next());
        let new_turn = second.map_or(0.0, |second| turn_at(second, &from, &to));
        let last_turn = second.zip(third).filter(|(second, _)| !second.rest).map_or(0.0, |(second, third)| turn_at(third, second, &from));
        let standing = air_time(self.rules, rise)? * self.rules.air_max_wish_speed * STANDING_MARGIN;
        let fits = (self.start.top..=self.highest).contains(&to.top)
            && (shortest * reach..=longest * reach).contains(&travel(&from, &to))
            && edge_to_edge(&from, &to) >= standing
            && gap > 0.0
            // You can stop on a platform before you turn
            && (from.rest || new_turn.abs() <= if rest { MAX_LAND_TURN } else { MAX_TURN })
            && (from.rest || new_turn * last_turn >= 0.0 || new_turn.abs() + last_turn.abs() <= MAX_ZIGZAG)
            && self.start_area.gap(&to.area) >= self.rules.player_width as f64
            // There's only one way: over every block
            && !path[..path.len() - 1].iter().rev().enumerate().any(|(i, (stand, _))| {
                self.can_skip(stand, &to, if i == 0 && !stand.rest { CORNER_SPEED } else { SKIP_SPEED })
            })
            && (path.len() == 1 || !self.can_skip(&Stand { area: self.start_area, ..self.start }, &to, SKIP_SPEED));
        fits.then_some((to, next))
    }

    // How far a player gets who hops, or runs off a platform
    fn reach(&self, from_platform: bool, rise: i32) -> f64 {
        let rules = if from_platform { self.rules } else { &self.low_hop };
        air_time(rules, rise).unwrap_or(0.0) * HOP_SPEED * self.rules.max_speed
    }

    // Whether even the best player gets from one to the other
    fn can_skip(&self, from: &Stand, to: &Stand, speed: f64) -> bool {
        let rules = if from.rest { self.rules } else { &self.high_hop };
        let rise = to.top - from.top;
        if rise as f64 > rules.jump_height() + rules.duck_jump_bonus() as f64 {
            return false;
        }
        // Ducking gets you on a block that's a bit too high to jump on
        let time = air_time(rules, rise.min(rules.jump_height() as i32 - 1)).unwrap_or(0.0) + 1.0 / rules.tick_rate;
        from.area.gap(&to.area) <= time * speed * rules.max_speed + rules.player_width as f64
    }
}

// How far the middle of the player goes: from the middle of one block to the middle of the next one, because you jump from
// where you landed. On a platform it's the edge, and a player can stand half off it.
fn travel(from: &Stand, to: &Stand) -> f64 {
    let area = |stand: &Stand| if stand.rest { stand.area.grown(PLAYER_HALF) } else {
        let (x, y) = stand.area.centre();
        Rect::point(x as i32, y as i32)
    };
    area(from).gap(&area(to))
}

// The least a player has to move to get from one to the other
fn edge_to_edge(from: &Stand, to: &Stand) -> f64 {
    from.area.grown(PLAYER_HALF).gap(&to.area.grown(PLAYER_HALF))
}

// The angle from one direction to the other, which is negative to the right
fn turn(a: (f64, f64), b: (f64, f64)) -> f64 {
    (a.0 * b.1 - a.1 * b.0).atan2(a.0 * b.0 + a.1 * b.1).to_degrees()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::jump_generators::jump_generator::MapRules;
    use crate::map_il_generator::MapGenerator;
    use crate::rng::SplitMix64;
    use crate::segment::SegmentPoint;
    use crate::settings::{InputFlags, InputSettings, MapType};
    use kz_map_il::map_il::MapIL;
    use std::collections::HashSet;
    use std::sync::OnceLock;
    use super::super::jump_physics::sweep_hits;

    fn room(game_type: GameType, length: Length, seed: u64) -> (MapIL, Segment, Point) {
        let settings = InputSettings::new(game_type, MapType::Simple, 0, 1, 1 << InputFlags::EmbedTextures as u32).unwrap();
        let mut map_il = MapIL::default();
        let segment = MapGenerator::new(settings, seed, String::new())
            .generate_segment(&mut map_il, SegmentPoint { x: -1, y: 2, z: 1 }, BhopGenerator.room(game_type, length), 7);
        let mut ctx = JumpContext {
            rng: &mut SplitMix64::new(seed),
            map_il: &mut map_il,
            jump_rules: &JumpRules::for_game(game_type),
            map_rules: &MapRules::for_game(game_type),
            segments: &mut vec![],
            segment_index: 7,
        };
        let exit = BhopGenerator.generate_jumps(&mut ctx, segment).unwrap_or_else(|e| panic!("{game_type:?} {length:?} {seed}: {e}")).convert(segment);
        (map_il, segment, exit)
    }

    const SEEDS: u64 = 200;
    const THREADS: u64 = 6;

    // Everything a player can stand on after the start, in order. The first one is the platform where you start.
    struct Found {
        stands: Vec<Block>,
        // Which of them are platforms
        platforms: Vec<usize>,
        map_il: MapIL,
        segment: Segment,
    }

    impl Found {
        fn is_platform(&self, stand: usize) -> bool {
            self.platforms.contains(&stand)
        }

        // Every jump, as the places of its blocks in `stands`
        fn hops(&self) -> impl Iterator<Item = (usize, usize)> {
            (1..self.stands.len()).map(|to| (to - 1, to))
        }
    }

    fn top(block: &Block) -> i32 {
        block.origin.z + block.size.d
    }

    fn area(block: &Block) -> Rect {
        Rect { x0: block.origin.x, y0: block.origin.y, x1: block.origin.x + block.size.w, y1: block.origin.y + block.size.h }
    }

    fn block_under(map_il: &MapIL, point: Point) -> Block {
        let under = |block: &&Block| area(block).contains(&Rect::point(point.x, point.y)) && (0..=16).contains(&(point.z - top(block)));
        map_il.blocks.iter().find(under).unwrap_or_else(|| panic!("nothing is under {point:?}")).clone()
    }

    fn find(game_type: GameType, length: Length, seed: u64) -> Found {
        let (map_il, segment, exit) = room(game_type, length, seed);
        let (mut stands, mut platforms) = (vec![], vec![]);
        for chain in &map_il.bhop_chains {
            platforms.push(stands.len());
            stands.push(block_under(&map_il, chain.start.origin));
            stands.extend(chain.blocks.iter().cloned());
        }
        platforms.push(stands.len());
        stands.push(block_under(&map_il, exit));
        Found { stands, platforms, map_il, segment }
    }

    // The same rooms for every test, because making them takes a while
    fn every_room() -> &'static [(GameType, Length, u64, Found)] {
        static ROOMS: OnceLock<Vec<(GameType, Length, u64, Found)>> = OnceLock::new();
        ROOMS.get_or_init(|| std::thread::scope(|scope| {
            let threads: Vec<_> = (0..THREADS).map(|thread| scope.spawn(move || {
                let kinds = GameType::ALL.into_iter().flat_map(|game_type| Length::ALL.map(|length| (game_type, length)));
                kinds.flat_map(|(game_type, length)| (thread..SEEDS).step_by(THREADS as usize)
                    .map(move |seed| (game_type, length, seed, find(game_type, length, seed)))).collect::<Vec<_>>()
            })).collect();
            threads.into_iter().flat_map(|thread| thread.join().unwrap()).collect()
        }))
    }

    fn for_every_room(check: impl Fn(&Found, &JumpRules, &str)) {
        for (game_type, length, seed, found) in every_room() {
            check(found, &JumpRules::for_game(*game_type), &format!("{game_type:?}, {length:?}, seed {seed}"));
        }
    }

    fn rooms_of(game_type: GameType, length: Length) -> impl Iterator<Item = &'static Found> {
        every_room().iter().filter(move |room| (room.0, room.1) == (game_type, length)).map(|room| &room.3)
    }

    // Plays the game one tick at a time
    struct Player<'a> {
        rules: &'a JumpRules,
        at: (f64, f64),
        z: f64,
        direction: (f64, f64),
        speed: f64,
        // Since the last jump
        time: f64,
        stamina: f64,
        // How much of the best possible gain in speed this player gets out of a tick in the air
        strafing: f64,
    }

    const AIM: f64 = 16.0;

    impl Player<'_> {
        fn tick(&self) -> f64 {
            1.0 / self.rules.tick_rate
        }

        fn penalty(&self) -> f64 {
            1.0 - (self.rules.jump_penalty_time - self.time).max(0.0) * self.rules.jump_penalty
        }

        fn feet(&self) -> Rect {
            Rect::point(self.at.0.round() as i32, self.at.1.round() as i32).grown(16)
        }

        fn is_over(&self, block: &Block) -> bool {
            let area = area(block);
            (area.x0 as f64 - 16.0..area.x1 as f64 + 16.0).contains(&self.at.0) && (area.y0 as f64 - 16.0..area.y1 as f64 + 16.0).contains(&self.at.1)
        }

        fn move_on(&mut self) {
            self.at.0 += self.direction.0 * self.speed * self.tick();
            self.at.1 += self.direction.1 * self.speed * self.tick();
            self.time += self.tick();
            self.stamina = (self.stamina - self.rules.stamina_recovery * self.tick()).max(0.0);
        }

        fn run(&mut self) {
            let JumpRules { friction, stop_speed, accelerate, max_speed, .. } = *self.rules;
            self.speed = (self.speed - self.speed.max(stop_speed) * friction * self.tick()).max(0.0);
            self.speed = (self.speed + accelerate * max_speed * self.tick()).min(max_speed.max(self.speed)) * self.penalty();
            self.move_on();
        }

        fn turn_to(&mut self, (x, y): (f64, f64), degrees: f64) {
            let (dx, dy) = (x - self.at.0, y - self.at.1);
            let wanted = dy.atan2(dx);
            let now = self.direction.1.atan2(self.direction.0);
            let turn = (wanted - now + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU) - std::f64::consts::PI;
            let to = now + turn.clamp(-degrees.to_radians(), degrees.to_radians());
            self.direction = (to.cos(), to.sin());
        }

        // Jumps towards the middle of a block. Returns the block that was landed on, which is one of these.
        fn jump_to<'b>(&mut self, target: (f64, f64), blocks: &'b [Block]) -> Option<&'b Block> {
            let rules = self.rules;
            if rules.bhop_speed_cap.is_some_and(|cap| self.speed > cap) {
                self.speed = rules.bhop_speed_cap.unwrap() * 0.8;
            }
            let mut up = rules.jump_speed * self.penalty() * (1.0 - self.stamina / 100.0);
            self.stamina += up * rules.stamina_jump_cost;
            self.time = 0.0;
            loop {
                let left = (target.0 - self.at.0).hypot(target.1 - self.at.1);
                // Nobody turns faster than this while keeping their speed
                if left > AIM {
                    self.turn_to(target, 200.0 * self.tick());
                }
                let accelerate = rules.air_accelerate * rules.max_speed * self.tick();
                let gain = rules.air_max_wish_speed.powi(2) - (rules.air_max_wish_speed - accelerate).max(0.0).powi(2);
                self.speed = (self.speed * self.speed + gain * self.strafing).sqrt();
                // Slower, if this would go too far. Landing past the middle is good, because it makes the next hop shorter.
                let fall_time = (up + (up * up + 2.0 * rules.gravity * (self.z - self.lowest(blocks))).max(0.0).sqrt()) / rules.gravity;
                if self.speed * fall_time > left + AIM {
                    self.speed = (self.speed - 8.0).max((left + AIM) / fall_time);
                }
                let before = self.z;
                self.z += (up - rules.gravity * self.tick() / 2.0) * self.tick();
                up -= rules.gravity * self.tick();
                self.move_on();
                if let Some(block) = blocks.iter().find(|block| self.z <= top(block) as f64 && before >= top(block) as f64 && self.is_over(block)) {
                    self.z = top(block) as f64;
                    self.stamina += -up * rules.stamina_land_cost;
                    return Some(block);
                }
                if up < 0.0 && self.z < self.lowest(blocks) {
                    return None;
                }
            }
        }

        fn lowest(&self, blocks: &[Block]) -> f64 {
            blocks.iter().map(top).min().unwrap() as f64
        }
    }

    fn middle(block: &Block) -> (f64, f64) {
        area(block).centre()
    }

    // Someone who starts a chain from standing still on its platform, and returns how many hops they made. `ground_ticks`
    // is how many ticks they stay on each block, one after the other.
    fn hop(found: &Found, rules: &JumpRules, platform: usize, strafing: f64, ground_ticks: &[usize]) -> usize {
        let first = middle(&found.stands[platform + 1]);
        let from = &found.stands[platform];
        let mut player = Player {
            rules, at: middle(from), z: top(from) as f64, direction: (1.0, 0.0), speed: 0.0, time: 10.0, stamina: 0.0, strafing,
        };
        player.turn_to(first, 360.0);
        // A step back, as far as there's still floor under the middle of the player
        while area(from).contains(&player.feet().grown(-16)) {
            player.at.0 -= player.direction.0;
            player.at.1 -= player.direction.1;
        }
        loop {
            player.run();
            let next = (player.at.0 + player.direction.0 * 4.0, player.at.1 + player.direction.1 * 4.0);
            if !(Player { at: next, ..player }).is_over(from) {
                break;
            }
        }
        for (hops, to) in (platform + 1..found.stands.len()).enumerate() {
            let area = area(&found.stands[to]);
            // The middle of a block, but only as far onto a platform as is safe
            let target = if found.is_platform(to) {
                (player.at.0.clamp(area.x0 as f64 + 24.0, area.x1 as f64 - 24.0), player.at.1.clamp(area.y0 as f64 + 24.0, area.y1 as f64 - 24.0))
            } else {
                area.centre()
            };
            if player.jump_to(target, &found.stands[to..=to]).is_none() {
                return hops;
            }
            if found.is_platform(to) {
                return hops + 1;
            }
            // The first tick is the one of the landing, which has no friction
            for _ in 1..ground_ticks[hops % ground_ticks.len()] {
                player.run();
            }
        }
        unreachable!("the last one is a platform")
    }

    fn chains(found: &Found) -> impl Iterator<Item = (usize, usize)> + '_ {
        found.platforms.windows(2).map(|pair| (pair[0], pair[1] - pair[0]))
    }

    // The part of the floor, in squares of about 240 units, that has something to stand on in it or right beside it
    fn covered(found: &Found) -> f64 {
        const SQUARE: f64 = 240.0;
        const BESIDE: i32 = 48;
        let (x0, y0) = (found.segment.origin.x + WALL_THICKNESS, found.segment.origin.y + WALL_THICKNESS);
        let (w, h) = (found.segment.size.w - WALL_THICKNESS * 2, found.segment.size.h - WALL_THICKNESS * 2);
        let (columns, rows) = ((w as f64 / SQUARE).round() as i32, (h as f64 / SQUARE).round() as i32);
        let squares: Vec<Rect> = (0..rows).flat_map(|y| (0..columns).map(move |x| Rect {
            x0: x0 + w * x / columns, y0: y0 + h * y / rows, x1: x0 + w * (x + 1) / columns, y1: y0 + h * (y + 1) / rows,
        })).collect();
        let has_block = |square: &&Rect| found.stands.iter().any(|stand| square.gap(&area(stand)) <= BESIDE as f64);
        squares.iter().filter(has_block).count() as f64 / squares.len() as f64
    }

    // The part of all chains that this player makes
    fn chains_made(game_type: GameType, rules: &JumpRules, strafing: f64, ground_ticks: &[usize]) -> f64 {
        let made: Vec<bool> = Length::ALL.into_iter().flat_map(|length| rooms_of(game_type, length))
            .flat_map(|found| chains(found).map(move |(platform, hops)| hop(found, rules, platform, strafing, ground_ticks) == hops)).collect();
        made.iter().filter(|made| **made).count() as f64 / made.len() as f64
    }

    // Every other hop is one tick late, and strafing only gives a third of the speed that it could
    #[test]
    fn a_player_who_keeps_their_speed_makes_the_chains() {
        for game_type in GameType::ALL {
            let made = chains_made(game_type, &JumpRules::for_game(game_type), 0.33, &[1, 2]);
            assert!(made > 0.99, "{game_type:?}: {made}");
        }
        for_every_room(|found, rules, room| for (platform, hops) in chains(found) {
            let makes_it = |(strafing, ticks): (f64, &[usize])| hop(found, rules, platform, strafing, ticks) == hops;
            assert!([(0.33, &[1, 2][..]), (0.33, &[2, 1]), (0.4, &[1]), (0.5, &[1, 2])].into_iter().any(makes_it), "{room}: the chain from {platform}");
        });
    }

    #[test]
    fn a_slow_player_does_not_make_the_chains() {
        for game_type in GameType::ALL {
            let rules = JumpRules::for_game(game_type);
            let made = chains_made(game_type, &JumpRules { max_speed: rules.max_speed * 0.8, ..rules }, 0.0, &[1, 2]);
            assert!(made < 0.05, "{game_type:?}: {made}");
        }
        // Landing late slows you down a lot in CS 1.6
        assert!(chains_made(GameType::CS16, &JumpRules::cs16(), 0.1, &[3]) < 0.05);
    }

    #[test]
    fn a_standing_jump_is_too_short() {
        for_every_room(|found, rules, room| for (from, to) in found.hops() {
            let rise = top(&found.stands[to]) - top(&found.stands[from]);
            // Forward from the edge that's closest to the other block. Without strafing, that's all the speed there is in the air.
            let distance = flight(rules, rules.jump_speed, rise) * rules.air_max_wish_speed;
            let gap = area(&found.stands[from]).grown(16).gap(&area(&found.stands[to]).grown(16));
            assert!(gap > distance * 1.05, "{room}: {from} to {to} is only {gap}");
        });
    }

    #[test]
    fn hops_have_the_right_length_and_direction() {
        for_every_room(|found, rules, room| {
            let middles: Vec<(f64, f64)> = found.stands.iter().map(middle).collect();
            let ups = jump_speeds(rules);
            for (from, to) in found.hops() {
                let rise = top(&found.stands[to]) - top(&found.stands[from]);
                assert!((-8..=12).contains(&rise), "{room}: {from} to {to} goes up {rise}");
                let gap = area(&found.stands[from]).gap(&area(&found.stands[to]));
                assert!((40.0..190.0).contains(&gap), "{room}: the gap from {from} to {to} is {gap}");

                if found.is_platform(from) || found.is_platform(to) {
                    continue;
                }
                let distance = (middles[to].0 - middles[from].0).hypot(middles[to].1 - middles[from].1);
                let speed = distance / flight(rules, ups[2], rise);
                assert!((205.0..250.0).contains(&speed), "{room}: {from} to {to} needs a speed of {speed}");
                if !found.is_platform(from - 1) {
                    let offset = |a: usize, b: usize| (middles[b].0 - middles[a].0, middles[b].1 - middles[a].1);
                    let turn = turn(offset(from - 1, from), offset(from, to)).abs();
                    assert!(turn <= 50.0, "{room}: a turn of {turn} at {from}");
                }
            }
        });
    }

    // How long you're in the air, one tick at a time
    fn flight(rules: &JumpRules, up: f64, rise: i32) -> f64 {
        let (mut z, mut up, mut time) = (0.0, up, 0.0);
        while up > 0.0 || z > rise as f64 {
            z += (up - rules.gravity / rules.tick_rate / 2.0) / rules.tick_rate;
            up -= rules.gravity / rules.tick_rate;
            time += 1.0 / rules.tick_rate;
        }
        time
    }

    // How fast the first few jumps go up, when each one is right after landing
    fn jump_speeds(rules: &JumpRules) -> Vec<f64> {
        let mut speeds = vec![rules.jump_speed];
        for i in 0..6 {
            let time = flight(rules, speeds[i], 0);
            let tired = (rules.jump_penalty_time - time).max(0.0) * rules.jump_penalty;
            let stamina = (speeds[i] * rules.stamina_jump_cost - rules.stamina_recovery * time).max(0.0) + speeds[i] * rules.stamina_land_cost;
            speeds.push(rules.jump_speed * (1.0 - tired) * (1.0 - stamina / 100.0));
        }
        speeds
    }

    #[test]
    fn hopping_makes_jumps_lower() {
        let last = |rules: JumpRules| *jump_speeds(&rules).last().unwrap() / rules.jump_speed;
        // About 33 units high in CS 1.6, instead of 45
        assert!((0.85..0.87).contains(&last(JumpRules::cs16())));
        assert!((0.86..0.88).contains(&last(JumpRules::cs2())));
        assert_eq!(last(JumpRules::cs2kz()), 1.0);
        for game_type in GameType::ALL {
            let rules = JumpRules::for_game(game_type);
            let (low, high) = hopping(&rules);
            for speed in &jump_speeds(&rules)[1..] {
                assert!((low.jump_speed - 2.0..=high.jump_speed + 2.0).contains(speed), "{game_type:?}: {speed}");
            }
        }
    }

    // Whether a player who's this fast the whole time gets from one to the other
    fn gets_there(rules: &JumpRules, up: f64, speed: f64, from: (Rect, i32), to: (Rect, i32)) -> bool {
        let rise = to.1 - from.1;
        // Ducking lifts your feet a bit
        if rise as f64 > up * up / 2.0 / rules.gravity + rules.duck_jump_bonus() as f64 {
            return false;
        }
        let time = flight(rules, up, rise.min((up * up / 2.0 / rules.gravity) as i32 - 1));
        from.0.gap(&to.0) <= speed * time + 32.0
    }

    #[test]
    fn nothing_can_be_skipped() {
        for_every_room(|found, rules, room| {
            let floor = found.segment.origin.z + WALL_THICKNESS;
            let ups = jump_speeds(rules);
            let highest_hop = ups[1..].iter().copied().fold(0.0, f64::max);
            let places: Vec<(Rect, i32)> = found.stands.iter().map(|stand| (area(stand), top(stand))).collect();
            for (i, from) in places.iter().enumerate() {
                assert!(i == 0 || from.1 - floor > rules.jump_height() as i32 + rules.duck_jump_bonus() + 8, "{room}: {i} is too close to the floor");
                let up = if found.is_platform(i) { rules.jump_speed } else { highest_hop };
                for (j, to) in places.iter().enumerate().skip(i + 2) {
                    // The most you can have in CS 1.6 without being slowed down. Leaving out one block of a turn is also harder
                    // than hopping, but not that hard.
                    let speed = if j == i + 2 && !found.is_platform(i) { 265.0 } else { 295.0 };
                    assert!(!gets_there(rules, up, speed, *from, *to), "{room}: from {i} to {j}");
                }
            }

            // The stairs are the only way up, and they only lead to the first platform
            let stairs: Vec<&Block> = found.map_il.blocks.iter()
                .filter(|block| block.block_type == BlockType::Structure && block.origin.z == floor).collect();
            assert_eq!(stairs.len(), 6);
            for (i, stair) in stairs.iter().enumerate() {
                assert_eq!(top(stair) - floor, (i as i32 + 1) * 16);
                assert!(places[2..].iter().all(|to| !gets_there(rules, rules.jump_speed, 295.0, (area(stair), top(stair)), *to)), "{room}: from stair {i}");
            }
            assert_eq!(places[0].1 - top(stairs[5]), 16);
            assert_eq!(area(stairs[5]).gap(&places[0].0), 0.0);
        });
    }

    #[test]
    fn nothing_is_in_the_way() {
        for_every_room(|found, rules, room| {
            let floor = found.segment.origin.z + WALL_THICKNESS;
            let everything: Vec<&Block> = found.map_il.blocks.iter().chain(found.map_il.bhop_chains.iter().flat_map(|chain| &chain.blocks)).collect();
            for (from, to) in found.hops() {
                let (a, b) = (&found.stands[from], &found.stands[to]);
                // As wide as a player, with some space for strafing
                let body = |block: &Block| {
                    let (x, y) = middle(block);
                    Rect::point(x as i32, y as i32).grown(16 + 12)
                };
                let (low, high) = (top(a).min(top(b)), top(a).max(top(b)) + rules.jump_clearance());
                let in_the_way = everything.iter().find(|block| **block != a && **block != b
                    && block.origin.z < high && top(block) > low && sweep_hits(&body(a), &body(b), &area(block)));
                assert_eq!(in_the_way, None, "{room}: {from} to {to}");
                // A block goes down 16 units in CS 1.6, and there's still someone below it then
                assert!(b.origin.z - 16 - floor >= rules.player_height, "{room}: {to} is too low to walk under");
            }
        });
    }

    #[test]
    fn hops_fill_the_floor() {
        for (game_type, length) in GameType::ALL.into_iter().flat_map(|game_type| Length::ALL.map(|length| (game_type, length))) {
            let parts: Vec<f64> = rooms_of(game_type, length).map(covered).collect();
            let average = parts.iter().sum::<f64>() / parts.len() as f64;
            assert!(average >= 0.9, "{game_type:?}, {length:?}: {average}");
            assert!(parts.iter().all(|part| *part >= 0.8), "{game_type:?}, {length:?}");
        }
    }

    #[test]
    fn chains_and_rooms_have_the_right_number_of_hops() {
        for_every_room(|found, _, room| {
            assert!(chains(found).all(|(_, hops)| (5..=10).contains(&hops)), "{room}");
            for (i, stand) in found.stands.iter().enumerate() {
                let sides = if found.is_platform(i) { 112..=144 } else { 48..=72 };
                assert!(sides.contains(&stand.size.w) && sides.contains(&stand.size.h), "{room}: {stand:?}");
            }
        });
        for game_type in GameType::ALL {
            let hops = |length, expected: std::ops::RangeInclusive<usize>| {
                let counts: Vec<usize> = rooms_of(game_type, length).map(|found| found.hops().count()).collect();
                assert_eq!(counts.len(), SEEDS as usize);
                assert!(counts.iter().all(|count| expected.contains(count)), "{game_type:?}, {length:?}: {counts:?}");
            };
            hops(Length::Min, 12..=20);
            hops(Length::Medium, 25..=45);
            hops(Length::Long, 50..=80);
        }
    }

    #[test]
    fn every_block_sends_you_back_to_the_platform_before_its_chain() {
        for_every_room(|found, _, room| {
            let names: HashSet<&str> = found.map_il.bhop_chains.iter().map(|chain| chain.start.name.as_str()).collect();
            assert_eq!(names.len(), found.map_il.bhop_chains.len(), "{room}");
            assert!(names.iter().all(|name| name.starts_with("bhop7_")));

            for (chain, (platform, hops)) in found.map_il.bhop_chains.iter().zip(chains(found)) {
                assert_eq!(chain.blocks, found.stands[platform + 1..platform + hops], "{room}");
                assert!(chain.blocks.iter().all(|block| block.block_type == BlockType::Bhop));
                // It's a normal block, with space for the whole player
                let start = chain.start.origin;
                assert_eq!(found.stands[platform].block_type, BlockType::Structure);
                assert_eq!(start.z - top(&found.stands[platform]), 16);
                assert!(area(&found.stands[platform]).contains(&Rect::point(start.x, start.y).grown(16)));

                let (x, y) = middle(&chain.blocks[0]);
                let to_first = (x - start.x as f64, y - start.y as f64);
                let looks = ((chain.yaw as f64).to_radians().cos(), (chain.yaw as f64).to_radians().sin());
                assert!((0..360).contains(&chain.yaw) && turn(looks, to_first).abs() < 1.0, "{room}: {}", chain.yaw);
            }
            // The room's own start is the first one of them
            let (start, free) = BhopGenerator.start(found.segment);
            assert_eq!((start, free), (found.map_il.bhop_chains[0].start.origin, ZONE_SIDE));
        });
    }

    #[test]
    fn seeds_give_different_rooms_but_always_the_same_ones() {
        for (game_type, length) in GameType::ALL.into_iter().flat_map(|game_type| Length::ALL.map(|length| (game_type, length))) {
            let places: HashSet<Vec<(i32, i32, i32)>> = rooms_of(game_type, length)
                .map(|found| found.stands.iter().map(|stand| (stand.origin.x, stand.origin.y, stand.origin.z)).collect()).collect();
            assert_eq!(places.len(), SEEDS as usize);
            assert_eq!(room(game_type, length, 5).0, room(game_type, length, 5).0);
        }
    }
}
