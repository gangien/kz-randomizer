use crate::segment::{IntraSegmentPoint, Segment, SegmentDimension};
use kz_map_il::geometry::{Dimension, Point, WALL_THICKNESS};
use kz_map_il::map_il::{Block, BlockType};
use crate::rng::Rng;
use crate::settings::{GameType, Length};
use super::jump_generator::{JumpContext, JumpGenerator, JumpRules};
use super::jump_physics::{air_time, direction_towards, max_gap, place, run_up_speed, snap, sweep_hits, Rect, GRID};

const WALL_CLEARANCE: i32 = 16;
const MIN_SIZE: i32 = 32;
const MAX_SIZE: i32 = 48;
// The blocks on both sides of a wall. Smaller ones leave too little run-up to get around it.
const MIN_WALLED_SIZE: i32 = 48;
const MIN_GAP: i32 = 48;

// Gaps are at least this part of the longest one that can be made
const SHORTEST_GAP: f64 = 0.8;
const RISE_SAFETY: f64 = 0.75;
const RISE_NOISE: i32 = 16;
const PACE_SLACK: f64 = 0.35;

// The jumps with a wall in the way. Their gap and wall are easy to strafe around, but impossible to jump straight.
const STRAFE_GAP: i32 = 144;
// How far one of these jumps gets you on average
const STRAFE_STRIDE: f64 = (STRAFE_GAP + (MIN_SIZE + MAX_SIZE) / 2) as f64;
const STRAFE_WALL_HEIGHT: i32 = 112;
const STRAFE_SPACE: i32 = 48;

// The tall blocks in the way of some of the other jumps. There's always a straight line past them.
// This is how many jumps there are for each one, at most.
const JUMPS_PER_OBSTACLE: usize = 2;
const OBSTACLE_SHIFT: f64 = 32.0;
const OBSTACLE_TRIES: usize = 400;
// Their size across the jump, and along it
const MIN_OBSTACLE: i32 = 96;
const MAX_OBSTACLE: i32 = 160;
const MIN_OBSTACLE_DEPTH: i32 = 32;
const MAX_OBSTACLE_DEPTH: i32 = 64;
const OBSTACLE_HEIGHT: i32 = 112;
const OBSTACLE_OVERLAP: i32 = 4;
// How far a player who takes that line stays away from the obstacle
const OBSTACLE_MARGIN: i32 = 2;

const SIZES_PER_BLOCK: usize = 10;
const DIRECTIONS_PER_SIZE: usize = 8;
const MAX_DEAD_ENDS: usize = 30;
const ATTEMPTS: usize = 1000;

pub struct WanderGenerator;

impl JumpGenerator for WanderGenerator {
    fn name(&self) -> &'static str {
        "Wander"
    }

    fn room(&self, game_type: GameType, length: Length) -> SegmentDimension {
        let h = match length {
            // Jumps are lower in CS 1.6, so it needs more blocks to get to the top, and they don't fit in 2
            Length::Min if game_type == GameType::CS16 => 3,
            Length::Min => 2,
            Length::Medium => 4,
            Length::Long => 8,
            Length::Max => 12,
        };
        let w = match length {
            Length::Min => 1,
            Length::Medium => 1,
            Length::Long => 2,
            Length::Max => 3,
        };
        SegmentDimension { w: w, h, d: 1 }
    }

    fn generate_jumps(&self, ctx: &mut JumpContext, segment: Segment) -> Result<IntraSegmentPoint, String> {
        let course = Course::new(&segment, ctx.jump_rules);

        let path = (0..ATTEMPTS)
            .find_map(|_| course.wander(&mut *ctx.rng))
            .ok_or_else(|| format!("WanderGenerator found no makeable path for room {}", ctx.segment_index))?;

        for platform in &path[1..] {
            let area = platform.area;
            ctx.map_il.jump_blocks.push(Block {
                block_type: BlockType::Jump,
                origin: Point { x: area.x0, y: area.y0, z: platform.top - WALL_THICKNESS },
                size: Dimension { w: area.w(), h: area.h(), d: WALL_THICKNESS },
                group_id: ctx.segment_index.to_string(),
            });
            if let Some(wall) = platform.wall {
                ctx.map_il.jump_blocks.push(Block {
                    block_type: BlockType::Structure,
                    origin: Point { x: wall.area.x0, y: wall.area.y0, z: platform.top - WALL_THICKNESS },
                    size: Dimension { w: wall.area.w(), h: wall.area.h(), d: WALL_THICKNESS + STRAFE_WALL_HEIGHT },
                    group_id: ctx.segment_index.to_string(),
                });
            }
        }

        for obstacle in path.iter().filter_map(|platform| platform.obstacle) {
            let area = obstacle.area;
            ctx.map_il.jump_blocks.push(Block {
                block_type: BlockType::Structure,
                origin: Point { x: area.x0, y: area.y0, z: obstacle.bottom },
                size: Dimension { w: area.w(), h: area.h(), d: obstacle.top - obstacle.bottom },
                group_id: ctx.segment_index.to_string(),
            });
        }

        let Rect { x0, y0, x1, y1 } = course.end.area;
        Ok(segment.point_inside(Point { x: (x0 + x1) / 2, y: (y0 + y1) / 2, z: course.end.top }))
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Platform {
    area: Rect,
    top: i32,
    speed: f64,
    // Stands in the way of the jump to this platform
    wall: Option<Wall>,
    obstacle: Option<Obstacle>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Obstacle {
    area: Rect,
    bottom: i32,
    top: i32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Wall {
    area: Rect,
    // The space beside it, where the player gets around it
    way_round: Rect,
}

struct Course<'a> {
    rules: &'a JumpRules,
    room: Rect,
    floor_top: i32,
    ceiling: i32,
    sky_bottom: i32,
    max_rise: i32,
    start: Platform,
    end: Platform,
    typical_gap: f64,
    stride: f64,
    climbs: f64,
    min_walls: i32,
    max_walls: i32,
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
            wall: None,
            obstacle: None,
        };
        let end = Platform {
            area: Rect::centred(seg.player_end.x as f64, seg.player_end.y as f64, MAX_SIZE, MAX_SIZE).pushed_inside(&room),
            top: snap(seg.player_end.z)
                .min(snap(sky_bottom - rules.player_height))
                .min(ceiling + max_rise)
                .max(floor_top + GRID),
            speed: 0.0,
            wall: None,
            obstacle: None,
        };

        let typical_gap = (1.0 + SHORTEST_GAP) / 2.0 * longest_gap(rules, max_rise, run_up_speed(rules, MIN_SIZE as f64));
        let stride = (MIN_SIZE + MAX_SIZE) as f64 / 2.0 + typical_gap;
        let climbs = (end.top - floor_top) as f64 / max_rise as f64;

        let (min_walls, max_walls) = match seg.segment_dimension.h {
            ..=3 => (1, 2),
            4..=7 => (3, 4),
            8..=11 => (5, 6),
            _ => (7, 8),
        };

        Course {
            rules,
            room,
            floor_top,
            ceiling,
            sky_bottom,
            max_rise,
            start,
            end,
            typical_gap,
            stride,
            climbs,
            min_walls,
            max_walls,
        }
    }

    fn wander(&self, rng: &mut dyn Rng) -> Option<Vec<Platform>> {
        let walls = rng.range(self.min_walls, self.max_walls) as usize;
        let distance = self.start.area.gap(&self.end.area) - walls as f64 * STRAFE_STRIDE;
        let fewest_plain = self.climbs.max(distance / self.stride).max(2.0).ceil() as usize;
        let jumps = walls + fewest_plain + rng.range(0, fewest_plain as i32 / 4) as usize;
        let walled = Self::walled_jumps(rng, walls, jumps);
        let tops = self.heights(rng, jumps, &walled);
        // Otherwise you could drop down, walk past the wall and jump back up
        if tops[walled[0] - 1..].iter().any(|&top| self.reachable_from_floor(top)) {
            return None;
        }

        let mut path = vec![self.start];
        let mut dead_ends = 0;
        while path.len() < jumps {
            let top = tops[path.len() - 1];
            let jumps_after = jumps - path.len();
            let walls_after = walled.iter().filter(|&&jump| jump > path.len()).count();
            let next = if walled.contains(&path.len()) {
                self.walled_block(rng, &path, top, jumps_after)
            } else {
                let smallest = if walled.contains(&(path.len() + 1)) { MIN_WALLED_SIZE } else { MIN_SIZE };
                self.next_block(rng, &path, top, smallest, jumps_after, walls_after)
            };
            match next {
                Some(block) => path.push(block),
                None if path.len() > 1 && dead_ends < MAX_DEAD_ENDS => {
                    path.pop();
                    dead_ends += 1;
                }
                None => return None,
            }
        }
        path.push(self.end);
        if !self.walls_are_clear(&path) {
            return None;
        }
        self.add_obstacles(rng, &mut path).then_some(path)
    }

    // Not for the first jump, because you can walk around on the floor, and not for the last one.
    // Returns whether there was space for any.
    fn add_obstacles(&self, rng: &mut dyn Rng, path: &mut [Platform]) -> bool {
        let mut free: Vec<usize> = (2..path.len() - 1).filter(|&jump| path[jump].wall.is_none()).collect();
        let mut left = path.len() / JUMPS_PER_OBSTACLE;
        while left > 0 && !free.is_empty() {
            let jump = free.swap_remove(rng.range(0, free.len() as i32 - 1) as usize);
            path[jump].obstacle = (0..OBSTACLE_TRIES).find_map(|_| self.obstacle(rng, path, jump));
            left -= path[jump].obstacle.is_some() as usize;
        }
        path.iter().any(|block| block.obstacle.is_some())
    }

    fn obstacle(&self, rng: &mut dyn Rng, path: &[Platform], jump: usize) -> Option<Obstacle> {
        let (from, to) = (&path[jump - 1], &path[jump]);
        let ((ax, ay), (bx, by)) = (from.area.centre(), to.area.centre());
        let across = rng.range(MIN_OBSTACLE / 16, MAX_OBSTACLE / 16) * 16;
        let along = rng.range(MIN_OBSTACLE_DEPTH / 16, MAX_OBSTACLE_DEPTH / 16) * 16;
        // It sticks out to one side, with an end near the middle of the jump
        let mut shift = || (rng.next_f64() * 2.0 - 1.0) * OBSTACLE_SHIFT;
        let aside = (across as f64 / 2.0 + shift()).copysign(shift());
        let area = if (bx - ax).abs() > (by - ay).abs() {
            Rect::centred((ax + bx) / 2.0 + shift(), (ay + by) / 2.0 + aside, along, across)
        } else {
            Rect::centred((ax + bx) / 2.0 + aside, (ay + by) / 2.0 + shift(), across, along)
        };
        // If a higher block is close enough to land on top of it, it goes up to the ceiling
        let mut top = from.top.max(to.top) + OBSTACLE_HEIGHT;
        if path.iter().chain([&self.end]).any(|block| self.reachable(block, &Platform { area, top, ..self.end })) {
            top = self.sky_bottom;
        }
        let obstacle = Obstacle { area, bottom: from.top.min(to.top) - WALL_THICKNESS, top };

        // More than just touching the line from middle to middle
        let blocks = area.grown(self.rules.player_width / 2 - OBSTACLE_OVERLAP);
        let in_the_way = sweep_hits(&Rect::point(ax as i32, ay as i32), &Rect::point(bx as i32, by as i32), &blocks);

        (in_the_way && self.room.contains(&area) && self.obstacle_is_clear(path, jump, &area) && self.line_past(from, to, &area).is_some())
            .then_some(obstacle)
    }

    // It can't be near a block or a wall, or in the way of another jump
    fn obstacle_is_clear(&self, path: &[Platform], jump: usize, area: &Rect) -> bool {
        let in_a_jump = area.grown(self.rules.player_width);
        path[0].area.gap(area) >= MIN_GAP as f64
            && path.iter().all(|block| block.area.gap(area) >= WALL_CLEARANCE as f64)
            && path.iter().filter_map(|block| block.wall).all(|wall| wall.area.gap(area) >= WALL_CLEARANCE as f64 && wall.way_round.gap(area) > 0.0)
            && path.iter().filter_map(|block| block.obstacle).all(|other| other.area.gap(area) >= self.rules.player_width as f64)
            && path.windows(2).enumerate().all(|(i, pair)| i + 1 == jump || !sweep_hits(&pair[0].area, &pair[1].area, &in_a_jump))
    }

    // A straight jump from the edge of one block to the edge of the other that misses the obstacle
    fn line_past(&self, from: &Platform, to: &Platform, obstacle: &Rect) -> Option<((i32, i32), (i32, i32))> {
        let in_a_line = obstacle.grown(self.rules.player_width / 2 + OBSTACLE_MARGIN);
        let ends = to.area.edge();
        from.area.edge().into_iter().flat_map(|start| ends.iter().map(move |&end| (start, end))).find(|&(start, end)| {
            let (dx, dy) = ((end.0 - start.0) as f64, (end.1 - start.1) as f64);
            let gap = (dx * dx + dy * dy).sqrt();
            let runway = from.area.runway(start, (dx / gap, dy / gap));
            let speed = self.run_up_speed(runway);
            gap <= longest_gap(self.rules, to.top - from.top, speed) && !sweep_hits(&Rect::point(start.0, start.1), &Rect::point(end.0, end.1), &in_a_line)
        })
    }

    // Never the first jump, one of the last two, or two in a row
    fn walled_jumps(rng: &mut dyn Rng, walls: usize, jumps: usize) -> Vec<usize> {
        let mut free: Vec<usize> = (2..jumps - walls).collect();
        let mut walled: Vec<usize> = (0..walls).map(|_| free.swap_remove(rng.range(0, free.len() as i32 - 1) as usize)).collect();
        walled.sort();
        walled.iter().enumerate().map(|(earlier, jump)| jump + earlier).collect()
    }

    // The jumps with a wall are level, so the other jumps have to do all the climbing
    fn heights(&self, rng: &mut dyn Rng, jumps: usize, walled: &[usize]) -> Vec<i32> {
        let mut tops = Vec::with_capacity(jumps);
        let mut top = self.floor_top;
        for block in 1..jumps {
            if walled.contains(&block) {
                tops.push(top);
                continue;
            }
            let left = (jumps - block - walled.iter().filter(|&&jump| jump > block).count()) as i32;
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

    fn next_block(&self, rng: &mut dyn Rng, path: &[Platform], top: i32, smallest: i32, jumps_after: usize, walls_after: usize) -> Option<Platform> {
        let from = &path[path.len() - 1];
        let towards_end = from.area.offset_to(&self.end.area);
        let widest = self.gap_limit(from, top);

        for _ in 0..SIZES_PER_BLOCK {
            let w = rng.range(smallest / 16, MAX_SIZE / 16) * 16;
            let h = rng.range(smallest / 16, MAX_SIZE / 16) * 16;
            let speed = self.run_up_speed(w.min(h) as f64);

            let shortest = (SHORTEST_GAP * widest).max(MIN_GAP as f64);
            let gap = shortest + rng.next_f64() * (widest - shortest).max(0.0);

            for _ in 0..DIRECTIONS_PER_SIZE {
                let area = place(&from.area, w, h, direction_towards(rng, towards_end), gap);
                let block = Platform { area, top, speed, wall: None, obstacle: None };
                if self.fits(path, &block, jumps_after) && self.keeps_pace(from, &block, jumps_after, walls_after) && self.walls_are_clear(&[path, &[block]].concat()) {
                    return Some(block);
                }
            }
        }
        None
    }

    // Places a block straight ahead, with a wall in between that sticks out past both blocks on the side with the
    // most space. Both blocks are equally wide, so every straight line from one to the other hits the wall.
    fn walled_block(&self, rng: &mut dyn Rng, path: &[Platform], top: i32, jumps_after: usize) -> Option<Platform> {
        let from = path[path.len() - 1].area;
        let wall_y0 = from.y1 + (STRAFE_GAP - WALL_THICKNESS) / 2;
        let wall_y1 = wall_y0 + WALL_THICKNESS;

        for _ in 0..SIZES_PER_BLOCK {
            let h = rng.range(MIN_WALLED_SIZE / 16, MAX_SIZE / 16) * 16;
            let sticks_out = rng.range(2, 3) * 4;

            let area = Rect { y0: from.y1 + STRAFE_GAP, y1: from.y1 + STRAFE_GAP + h, ..from };
            let (y0, y1) = (from.y0, area.y1);
            let wall = if self.room.x1 - from.x1 >= from.x0 - self.room.x0 {
                let edge = from.x1 + sticks_out;
                Wall {
                    area: Rect { x0: self.room.x0 - WALL_CLEARANCE, y0: wall_y0, x1: edge, y1: wall_y1 },
                    way_round: Rect { x0: edge, y0, x1: edge + STRAFE_SPACE, y1 },
                }
            } else {
                let edge = from.x0 - sticks_out;
                Wall {
                    area: Rect { x0: edge, y0: wall_y0, x1: self.room.x1 + WALL_CLEARANCE, y1: wall_y1 },
                    way_round: Rect { x0: edge - STRAFE_SPACE, y0, x1: edge, y1 },
                }
            };

            let speed = self.run_up_speed(area.w().min(h) as f64);
            let block = Platform { area, top, speed, wall: Some(wall), obstacle: None };
            if self.room.contains(&wall.way_round) && self.fits(path, &block, jumps_after) && self.walls_are_clear(&[path, &[block]].concat()) {
                return Some(block);
            }
        }
        None
    }

    // A wall can't be near a block or in the way of another jump, and nothing can be in the way around it
    fn walls_are_clear(&self, path: &[Platform]) -> bool {
        path.iter().enumerate().filter_map(|(i, block)| Some((i, block.wall?))).all(|(walled, wall)| {
            let in_a_jump = wall.area.grown(self.rules.player_width);
            path.iter().all(|block| block.area.gap(&wall.area) >= WALL_CLEARANCE as f64)
                && path.iter().enumerate().all(|(i, block)| i == walled || i == walled - 1 || block.area.gap(&wall.way_round) > 0.0)
                && path.windows(2).enumerate().all(|(i, jump)| i + 1 == walled || !sweep_hits(&jump[0].area, &jump[1].area, &in_a_jump))
        })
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

        !self.reachable(block, &self.end)
    }

    // Whether this jump covers about its share of the way to the end
    fn keeps_pace(&self, from: &Platform, block: &Platform, jumps_after: usize, walls_after: usize) -> bool {
        if jumps_after == 1 {
            return true;
        }
        let to_go = from.area.gap(&self.end.area);
        let share = (to_go - self.typical_gap - walls_after as f64 * STRAFE_STRIDE) / (jumps_after - walls_after) as f64;
        let covered = to_go - block.area.gap(&self.end.area);
        covered >= share * (1.0 - PACE_SLACK) && covered <= share * (1.0 + PACE_SLACK)
    }

    // CS2 KZ players speed up slower if they switch to the plugin's Vanilla mode
    fn run_up_speed(&self, runway: f64) -> f64 {
        let slowest = JumpRules { accelerate: self.rules.accelerate.min(JumpRules::cs2().accelerate), ..*self.rules };
        run_up_speed(&slowest, runway - one_tick(self.rules))
    }

    fn gap_limit(&self, from: &Platform, top: i32) -> f64 {
        longest_gap(self.rules, top - from.top, from.speed)
    }

    fn makeable(&self, from: &Platform, to: &Platform) -> bool {
        from.area.gap(&to.area) <= self.gap_limit(from, to.top)
    }

    fn reachable(&self, from: &Platform, to: &Platform) -> bool {
        let rise = to.top - from.top - self.rules.duck_jump_bonus();
        from.area.gap(&to.area) <= max_gap(self.rules, rise, self.rules.max_speed)
    }

    fn reachable_from_floor(&self, top: i32) -> bool {
        air_time(self.rules, top - self.floor_top - self.rules.duck_jump_bonus()).is_some()
    }

    fn in_the_way(&self, other: &Platform, a: &Platform, b: &Platform) -> bool {
        let clearance = self.rules.player_width;
        other.top > a.top.min(b.top) && sweep_hits(&a.area, &b.area, &other.area.grown(clearance))
    }
}

// The longest gap for a straight jump without strafing, by a player who jumps with their middle up to a tick before
// the edge and lands with half their width on the next block
fn longest_gap(rules: &JumpRules, rise: i32, speed: f64) -> f64 {
    max_gap(rules, rise, speed) - rules.player_width as f64 / 2.0 - one_tick(rules)
}

fn one_tick(rules: &JumpRules) -> f64 {
    rules.max_speed / rules.tick_rate
}

#[cfg(test)]
mod tests {
    use std::sync::LazyLock;
    use crate::segment::SegmentPoint;
    use super::*;
    use kz_map_il::map_il::MapIL;
    use crate::map_il_generator::{MapGenerator};
    use crate::jump_generators::jump_generator::MapRules;
    use crate::rng::SplitMix64;
    use crate::settings::{InputFlags, InputSettings, MapType};

    const SEEDS: u64 = 100;

    fn segment(game_type: GameType, length: Length) -> Segment {
        let settings = InputSettings::new(game_type, MapType::Simple, 0, 1, 1 << InputFlags::EmbedTextures as u32).unwrap();
        let start = SegmentPoint { x: -1, y: -1, z: -1 };
        MapGenerator::new(settings, 0, String::from("123")).generate_segment(&mut MapIL::default(), start, WanderGenerator.room(game_type, length), 0)
    }

    fn every_room() -> impl Iterator<Item = (GameType, Length)> {
        GameType::ALL.into_iter().flat_map(|game_type| Length::ALL.map(|length| (game_type, length)))
    }

    // Checks paths through rooms of every length, with every game's rules
    fn check_paths(check: impl Fn(&Segment, &Course, &[Platform]) + Sync) {
        std::thread::scope(|scope| {
            for (game_type, length, paths) in PATHS.iter() {
                let check = &check;
                scope.spawn(move || {
                    let (room, rules) = (segment(*game_type, *length), JumpRules::for_game(*game_type));
                    let course = Course::new(&room, &rules);
                    paths.iter().for_each(|path| check(&room, &course, path));
                });
            }
        });
    }

    // Made once for all the tests, because it's the slow part
    static PATHS: LazyLock<Vec<(GameType, Length, Vec<Vec<Platform>>)>> = LazyLock::new(|| {
        let make_paths = |game_type: GameType, length: Length, seeds: std::ops::Range<u64>| -> Vec<Vec<Platform>> {
            let (room, rules) = (segment(game_type, length), JumpRules::for_game(game_type));
            let course = Course::new(&room, &rules);
            seeds.map(|seed| {
                let mut rng = SplitMix64::new(seed);
                (0..ATTEMPTS).find_map(|_| course.wander(&mut rng)).unwrap_or_else(|| panic!("no path for {game_type:?}, {length:?}, seed {seed}"))
            }).collect()
        };
        std::thread::scope(|scope| {
            let make_paths = &make_paths;
            let makers: Vec<_> = every_room().map(|(game_type, length)| {
                let parts: Vec<_> = (0..SEEDS).step_by(25).map(|first| scope.spawn(move || make_paths(game_type, length, first..first + 25))).collect();
                (game_type, length, parts)
            }).collect();
            makers.into_iter().map(|(game_type, length, parts)| (game_type, length, parts.into_iter().flat_map(|part| part.join().unwrap()).collect())).collect()
        })
    });

    #[test]
    fn paths_fit_the_room_and_end_under_player_end() {
        check_paths(|seg, course, path| {
            let rules = course.rules;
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
        });
    }

    #[test]
    fn every_jump_lands_when_played_tick_by_tick() {
        check_paths(|_, course, path| {
            for (i, jump) in path.windows(2).enumerate() {
                assert!((jump[1].top - jump[0].top).abs() <= course.max_rise);
                assert!(plain_jump_lands(course.rules, &jump[0], &jump[1], i == 0));
            }
        });
    }

    #[test]
    fn nothing_is_in_the_way_and_no_block_can_be_skipped() {
        check_paths(|_, course, path| {
            let rules = course.rules;
            let half = rules.player_width as f64 / 2.0;
            // The start is the floor, which can be walked on, so it doesn't count as a block
            for i in 2..path.len() {
                let (a, b) = (&path[i - 1], &path[i]);
                for (k, other) in path.iter().enumerate() {
                    if k == i - 1 || k == i || other.top <= a.top.min(b.top) {
                        continue;
                    }
                    assert!(!straight_lines(a.area, b.area).any(|line| hits(line, half, &other.area)), "block {k} is in the way of jump {i}");
                }
            }

            for walled in walled_jumps(course, path) {
                let wall = path[walled].wall.unwrap().area;
                for i in (1..path.len()).filter(|&i| i != walled) {
                    let mut lines = straight_lines(path[i - 1].area, path[i].area);
                    assert!(!lines.any(|line| hits(line, half, &wall)), "the wall of jump {walled} is in the way of jump {i}");
                }
            }

            for i in 1..path.len() {
                for j in i + 2..path.len() {
                    let rise = path[j].top - path[i].top - rules.duck_jump_bonus();
                    let reach = max_gap(rules, rise, rules.max_speed);
                    assert!(path[i].area.gap(&path[j].area) > reach, "block {j} can be reached from block {i}");
                }
            }
        });
    }

    #[test]
    fn jumps_with_a_wall_have_to_be_strafed() {
        check_paths(|_, course, path| {
            let rules = course.rules;
            // The player can stand with half their width over the edge
            let half = rules.player_width / 2;
            for walled in walled_jumps(course, path) {
                let (from, to) = (&path[walled - 1], &path[walled]);
                let mut lines = straight_lines(from.area.grown(half), to.area.grown(half));
                assert!(lines.all(|line| hits(line, half as f64, &to.wall.unwrap().area)), "jump {walled} can be made in a straight line");
                assert!(turning_jump_lands(rules, from, to), "a turn doesn't get around the wall of jump {walled}");
            }
        });
    }

    // CS2 KZ rooms are made for the plugin's Classic mode, but players can switch to its Vanilla mode
    #[test]
    fn cs2kz_rooms_can_be_played_in_vanilla_mode() {
        let vanilla = JumpRules::cs2();
        check_paths(|_, course, path| {
            if *course.rules != JumpRules::cs2kz() {
                return;
            }
            for (i, jump) in path.windows(2).enumerate() {
                assert!(plain_jump_lands(&vanilla, &jump[0], &jump[1], i == 0), "jump {i}");
            }
            for walled in walled_jumps(course, path) {
                assert!(turning_jump_lands(&vanilla, &path[walled - 1], &path[walled]), "the wall of jump {walled}");
            }
        });
    }

    #[test]
    fn jumps_with_an_obstacle_have_a_line_past_it() {
        let vanilla = JumpRules::cs2();
        check_paths(|_, course, path| {
            let half = course.rules.player_width as f64 / 2.0;
            assert!(path.iter().any(|block| block.obstacle.is_some()));
            for (i, obstacle) in obstacles(path) {
                let (from, to) = (&path[i - 1], &path[i]);
                assert!(to.wall.is_none() && i > 1 && i < path.len() - 1);
                assert!(hits((from.area.centre(), to.area.centre()), half, &obstacle.area), "the obstacle of jump {i} isn't in the way");

                let ((ax, ay), (bx, by)) = course.line_past(from, to, &obstacle.area).unwrap();
                let (start, end) = ((ax as f64, ay as f64), (bx as f64, by as f64));
                assert!(spans(&from.area, start) && spans(&to.area, end));
                assert!(!hits((start, end), half, &obstacle.area), "the line past the obstacle of jump {i} isn't free");

                let (dx, dy) = (end.0 - start.0, end.1 - start.1);
                let gap = (dx * dx + dy * dy).sqrt();
                let runway = from.area.runway((ax, ay), (dx / gap, dy / gap));
                let rise = (to.top - from.top) as f64;
                assert!(jump_lands(course.rules, gap, runway, rise), "jump {i} can't be made past its obstacle");
                // Players of CS2 KZ maps can switch to the Vanilla mode
                assert!(*course.rules != JumpRules::cs2kz() || jump_lands(&vanilla, gap, runway, rise), "jump {i} can't be made in the Vanilla mode");
            }
        });
    }

    #[test]
    fn nobody_gets_onto_or_over_an_obstacle() {
        check_paths(|seg, course, path| {
            let rules = course.rules;
            let sky = seg.origin.z + seg.size.d - WALL_THICKNESS;
            let duck_jump = rules.jump_height() + rules.duck_jump_bonus() as f64;
            for (i, obstacle) in obstacles(path) {
                assert!(obstacle.top <= sky && obstacle.bottom < path[i - 1].top.min(path[i].top));
                assert!((obstacle.top - path[i - 1].top.max(path[i].top)) as f64 > duck_jump);
                for block in path {
                    let reach = max_gap(rules, obstacle.top - block.top - rules.duck_jump_bonus(), rules.max_speed);
                    assert!(obstacle.top == sky || block.area.gap(&obstacle.area) > reach, "someone can land on the obstacle of jump {i}");
                }
            }
        });
    }

    #[test]
    fn obstacles_are_only_in_the_way_of_their_own_jump() {
        check_paths(|_, course, path| {
            let half = course.rules.player_width as f64 / 2.0;
            for (i, obstacle) in obstacles(path) {
                assert!(course.room.contains(&obstacle.area));
                for (k, block) in path.iter().enumerate() {
                    assert!(block.area.gap(&obstacle.area) >= WALL_CLEARANCE as f64);
                    if k > 0 && k != i {
                        let mut lines = straight_lines(path[k - 1].area, block.area);
                        assert!(!lines.any(|line| hits(line, half, &obstacle.area)), "the obstacle of jump {i} is in the way of jump {k}");
                    }
                    if let Some(wall) = block.wall {
                        assert!(wall.area.gap(&obstacle.area) >= WALL_CLEARANCE as f64 && wall.way_round.gap(&obstacle.area) > 0.0);
                    }
                    if let Some(other) = block.obstacle.filter(|_| k != i) {
                        assert!(other.area.gap(&obstacle.area) >= course.rules.player_width as f64);
                    }
                }
            }
        });
    }

    fn obstacles(path: &[Platform]) -> impl Iterator<Item = (usize, Obstacle)> {
        path.iter().enumerate().filter_map(|(i, block)| Some((i, block.obstacle?)))
    }

    fn spans(area: &Rect, (x, y): Spot) -> bool {
        (area.x0 as f64..=area.x1 as f64).contains(&x) && (area.y0 as f64..=area.y1 as f64).contains(&y)
    }

    #[test]
    fn there_is_no_other_way_past_a_wall() {
        check_paths(|seg, course, path| {
            let rules = course.rules;
            let (left, right) = (seg.origin.x + WALL_THICKNESS, seg.origin.x + seg.size.w - WALL_THICKNESS);
            let duck_jump = rules.jump_height() + rules.duck_jump_bonus() as f64;
            for walled in walled_jumps(course, path) {
                assert!((2..path.len() - 2).contains(&walled));

                // Along the side of the room, over the top or along the floor
                let wall = path[walled].wall.unwrap();
                assert!(wall.area.x0 == left || wall.area.x1 == right);
                let wall_top = path[walled].top + STRAFE_WALL_HEIGHT;
                assert!(wall_top <= seg.origin.z + seg.size.d - WALL_THICKNESS);
                assert!(path[..walled].iter().all(|block| (wall_top - block.top) as f64 > duck_jump));
                assert!(path[walled..].iter().all(|block| (block.top - course.floor_top) as f64 > duck_jump));

                // The way around it is free, even for someone walking back over the floor
                assert!(wall.way_round.x0 >= left && wall.way_round.x1 <= right);
                assert!(wall.way_round.w() > rules.player_width);
                for (i, block) in path.iter().enumerate() {
                    assert!(block.area.gap(&wall.area) >= WALL_CLEARANCE as f64);
                    assert!(i == walled || i == walled - 1 || block.area.gap(&wall.way_round) > 0.0, "block {i} is in the way around the wall");
                }
            }
        });
    }

    #[test]
    fn the_walls_are_in_the_map() {
        for (game_type, length) in every_room() {
            let (seg, jump_rules) = (segment(game_type, length), JumpRules::for_game(game_type));
            let mut map_il = MapIL::default();
            let mut ctx = JumpContext {
                rng: &mut SplitMix64::new(1),
                map_il: &mut map_il,
                jump_rules: &jump_rules,
                map_rules: &MapRules::cs16(),
                segments: &mut vec![],
                segment_index: 0,
            };
            WanderGenerator.generate_jumps(&mut ctx, seg).unwrap();

            // The obstacles come after all the platforms and walls
            let last_platform = map_il.jump_blocks.iter().rposition(|block| block.block_type == BlockType::Jump).unwrap();
            let structures = (0..map_il.jump_blocks.len()).filter(|&i| map_il.jump_blocks[i].block_type == BlockType::Structure);
            let (walls, obstacles): (Vec<usize>, Vec<usize>) = structures.partition(|&i| i < last_platform);
            let obstacles = obstacles.len();
            assert!((1..=map_il.jump_blocks.len() / JUMPS_PER_OBSTACLE).contains(&obstacles));
            let course = Course::new(&seg, &jump_rules);
            assert!((course.min_walls..=course.max_walls).contains(&(walls.len() as i32)));
            for at in walls {
                let (from, to, wall) = (&map_il.jump_blocks[at - 2], &map_il.jump_blocks[at - 1], &map_il.jump_blocks[at]);
                assert!(from.origin.y + from.size.h < wall.origin.y && wall.origin.y + wall.size.h < to.origin.y);
                assert_eq!([from.origin.z, to.origin.z], [wall.origin.z; 2]);
                assert_eq!(wall.size.d, to.size.d + STRAFE_WALL_HEIGHT);
            }
        }
    }

    fn walled_jumps(course: &Course, path: &[Platform]) -> Vec<usize> {
        let walled: Vec<usize> = (0..path.len()).filter(|&i| path[i].wall.is_some()).collect();
        assert!((course.min_walls..=course.max_walls).contains(&(walled.len() as i32)), "a room has {} walls", walled.len());
        assert!(walled.windows(2).all(|pair| pair[1] > pair[0] + 1), "two walls in a row");
        walled
    }

    type Spot = (f64, f64);

    fn straight_lines(a: Rect, b: Rect) -> impl Iterator<Item = (Spot, Spot)> {
        let ends = spots(&b);
        spots(&a).into_iter().flat_map(move |start| ends.clone().into_iter().map(move |end| (start, end)))
    }

    // Whether a player that is twice `half` wide touches `other` on this line
    fn hits((start, end): (Spot, Spot), half: f64, other: &Rect) -> bool {
        (0..=40).any(|step| {
            let t = step as f64 / 40.0;
            let (x, y) = (start.0 + (end.0 - start.0) * t, start.1 + (end.1 - start.1) * t);
            x + half > other.x0 as f64 && x - half < other.x1 as f64 && y + half > other.y0 as f64 && y - half < other.y1 as f64
        })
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

        jump_lands(rules, gap, runway, (b.top - a.top) as f64)
    }

    fn jump_lands(rules: &JumpRules, gap: f64, runway: f64, rise: f64) -> bool {
        let tick = 1.0 / rules.tick_rate;
        let (mut at, speed) = run_up(rules, runway);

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

    // Runs for as long as there's room, and returns the speed and how far past the end of the runway that is
    fn run_up(rules: &JumpRules, runway: f64) -> (f64, f64) {
        let tick = 1.0 / rules.tick_rate;
        let (mut at, mut speed) = (-runway, 0.0_f64);
        loop {
            let slowed = (speed - speed.max(rules.stop_speed) * rules.friction * tick).max(0.0);
            let faster = (slowed + rules.accelerate * rules.max_speed * tick).min(rules.max_speed);
            if at + faster * tick > 0.0 {
                return (at, speed);
            }
            speed = faster;
            at += speed * tick;
        }
    }

    // Jumps off the corner next to the way around the wall, and turns back 120 degrees a second while strafing
    fn turning_jump_lands(rules: &JumpRules, a: &Platform, b: &Platform) -> bool {
        let wall = b.wall.unwrap();
        let on_the_right = wall.way_round.x0 == wall.area.x1;
        let sticks_out = if on_the_right { wall.area.x1 - a.area.x1 } else { a.area.x0 - wall.area.x0 } as f64;
        let half = rules.player_width as f64 / 2.0;
        let (width, length) = (a.area.w() as f64, a.area.h() as f64);
        let (near, far) = ((wall.area.y0 - a.area.y1) as f64 - half, (wall.area.y1 - a.area.y1) as f64 + half);
        let gap = a.area.gap(&b.area);
        let tick = 1.0 / rules.tick_rate;

        // `out` is how far the middle of the player is past the side of the blocks, `along` how far past the edge
        (0..90).step_by(2).any(|degrees| {
            let mut direction = (degrees as f64).to_radians();
            let (_, speed) = run_up(rules, (length / direction.cos()).min(width / direction.sin()));
            let (mut out, mut along) = (half - 0.01, half - 0.01);
            let mut velocity = (speed * direction.sin(), speed * direction.cos());
            let (mut height, mut climb) = (0.0, rules.jump_speed - rules.gravity * tick / 2.0);
            loop {
                direction -= 120.0_f64.to_radians() * tick;
                let sideways = (-direction.cos(), direction.sin());
                let missing = rules.air_max_wish_speed - (velocity.0 * sideways.0 + velocity.1 * sideways.1);
                let push = (rules.air_accelerate * rules.max_speed * tick).min(missing).max(0.0);
                velocity = (velocity.0 + push * sideways.0, velocity.1 + push * sideways.1);

                out += velocity.0 * tick;
                along += velocity.1 * tick;
                height += climb * tick;
                climb -= rules.gravity * tick;
                let touches_wall = along > near && along < far && out < sticks_out + half;
                if touches_wall || out + half > sticks_out + STRAFE_SPACE as f64 {
                    return false;
                }
                if climb < 0.0 && height <= 0.0 {
                    return (gap - half..=gap + b.area.h() as f64 + half).contains(&along) && (-width - half..=half).contains(&out);
                }
            }
        })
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
