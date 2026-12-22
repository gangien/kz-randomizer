use crate::segment::{IntraSegmentPoint, Segment, SegmentDimension};
use kz_map_il::geometry::{Dimension, Point, WALL_THICKNESS};
use kz_map_il::map_il::{Block, BlockType};
use crate::rng::Rng;
use super::jump_generator::{start_pad, JumpContext, JumpGenerator, JumpRules, PAD_HEIGHT};
use super::jump_physics::{air_time, direction_towards, max_gap, place, run_up_speed, snap, sweep_hits, Rect, GRID};

const WALL_CLEARANCE: i32 = 16;
const MIN_SIZE: i32 = 64;
const MAX_SIZE: i32 = 128;
const MIN_GAP: i32 = 48;

const GAP_SAFETY: f64 = 0.8;
const RISE_SAFETY: f64 = 0.75;
const RISE_NOISE: i32 = 16;
const PACE_SLACK: f64 = 0.35;

// The jump with a wall in the way. Its gap and wall are easy to strafe around, but impossible to jump straight.
const STRAFE_GAP: i32 = 144;
const STRAFE_WALL_HEIGHT: i32 = 112;
const STRAFE_SPACE: i32 = 48;

const SIZES_PER_BLOCK: usize = 10;
const DIRECTIONS_PER_SIZE: usize = 8;
const MAX_DEAD_ENDS: usize = 30;
const ATTEMPTS: usize = 1000;

pub struct WanderGenerator;

impl JumpGenerator for WanderGenerator {
    fn room(&self) -> SegmentDimension {
        SegmentDimension { w: 1, h: 4, d: 1 }
    }

    fn generate_jumps(&self, ctx: &mut JumpContext, segment: Segment) -> Result<IntraSegmentPoint, String> {
        let exit = add_path(ctx, &segment, Floor::Walkable)?;
        Ok(segment.point_inside(exit))
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Floor {
    Walkable,
    // Takes you back to the start, so players begin on a pad (`JumpContext::add_trigger_floor`)
    Trigger,
}

// Adds a path of blocks through a room or level, and returns the middle of the last block's top
pub fn add_path(ctx: &mut JumpContext, room: &Segment, floor: Floor) -> Result<Point, String> {
    let course = Course::new(room, ctx.jump_rules, floor);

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
                block_type: BlockType::Wall,
                origin: Point { x: wall.area.x0, y: wall.area.y0, z: platform.top - WALL_THICKNESS },
                size: Dimension { w: wall.area.w(), h: wall.area.h(), d: WALL_THICKNESS + STRAFE_WALL_HEIGHT },
                group_id: ctx.segment_index.to_string(),
            });
        }
    }

    let Rect { x0, y0, x1, y1 } = course.end.area;
    Ok(Point { x: (x0 + x1) / 2, y: (y0 + y1) / 2, z: course.end.top })
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Platform {
    area: Rect,
    top: i32,
    speed: f64,
    // Stands in the way of the jump to this platform
    wall: Option<Wall>,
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
    floor: Floor,
    floor_top: i32,
    ceiling: i32,
    max_rise: i32,
    start: Platform,
    end: Platform,
    typical_gap: f64,
    fewest_jumps: usize,
}

impl<'a> Course<'a> {
    fn new(seg: &Segment, rules: &'a JumpRules, floor: Floor) -> Course<'a> {
        let inset = WALL_THICKNESS + WALL_CLEARANCE;
        let room = Rect {
            x0: seg.origin.x + inset,
            y0: seg.origin.y + inset,
            x1: seg.origin.x + seg.size.w - inset,
            y1: seg.origin.y + seg.size.h - inset,
        };
        let floor_top = seg.origin.z + WALL_THICKNESS + if floor == Floor::Trigger { PAD_HEIGHT } else { 0 };
        let sky_bottom = seg.origin.z + seg.size.d - WALL_THICKNESS;

        let jump_height = rules.jump_height();
        let max_rise = snap((jump_height * RISE_SAFETY) as i32);
        let ceiling = snap(sky_bottom - rules.player_height - jump_height.ceil() as i32);

        let (start_area, start_speed) = match floor {
            Floor::Walkable => {
                let feet = rules.player_width;
                (Rect::centred(seg.player_start.x as f64, seg.player_start.y as f64, feet, feet), rules.max_speed)
            }
            Floor::Trigger => {
                let Block { origin, size, .. } = start_pad(seg, String::new());
                (Rect { x0: origin.x, y0: origin.y, x1: origin.x + size.w, y1: origin.y + size.h }, run_up_speed(rules, size.w as f64))
            }
        };
        let start = Platform { area: start_area, top: floor_top, speed: start_speed, wall: None };
        let end = Platform {
            area: Rect::centred(seg.player_end.x as f64, seg.player_end.y as f64, MAX_SIZE, MAX_SIZE).pushed_inside(&room),
            top: snap(seg.player_end.z)
                .min(snap(sky_bottom - rules.player_height))
                .min(ceiling + max_rise)
                .max(floor_top + GRID),
            speed: 0.0,
            wall: None,
        };

        let typical_gap = (MIN_GAP as f64 + GAP_SAFETY * max_gap(rules, max_rise, rules.max_speed)) / 2.0;
        let stride = (MIN_SIZE + MAX_SIZE) as f64 / 2.0 + typical_gap;
        let for_the_climb = (end.top - floor_top) as f64 / max_rise as f64;
        let for_the_distance = start.area.gap(&end.area) / stride;

        Course {
            rules,
            room,
            floor,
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
        // Neither the first jump nor one of the last two
        let walled = rng.range(2, jumps as i32 - 2) as usize;
        let tops = self.heights(rng, jumps, walled);
        // Otherwise you could drop down, walk past the wall and jump back up
        if self.floor == Floor::Walkable && tops[walled - 1..].iter().any(|&top| self.reachable_from_floor(top)) {
            return None;
        }

        let mut path = vec![self.start];
        let mut dead_ends = 0;
        while path.len() < jumps {
            let top = tops[path.len() - 1];
            let jumps_after = jumps - path.len();
            let next = if path.len() == walled {
                self.walled_block(rng, &path, top, jumps_after)
            } else {
                self.next_block(rng, &path, top, jumps_after)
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
        self.wall_is_clear(&path, walled).then_some(path)
    }

    // The jump with the wall is level, so the other jumps have to do all the climbing
    fn heights(&self, rng: &mut dyn Rng, jumps: usize, walled: usize) -> Vec<i32> {
        let mut tops = Vec::with_capacity(jumps);
        let mut top = self.floor_top;
        for block in 1..jumps {
            if block == walled {
                tops.push(top);
                continue;
            }
            let left = (jumps - block - (block < walled) as usize) as i32;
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
                let block = Platform { area, top, speed, wall: None };
                if self.fits(path, &block, jumps_after) && self.keeps_pace(from, &block, jumps_after) {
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
            let h = rng.range(MIN_SIZE / 16, MAX_SIZE / 16) * 16;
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

            let speed = run_up_speed(self.rules, area.w().min(h) as f64);
            let block = Platform { area, top, speed, wall: Some(wall) };
            if self.room.contains(&wall.way_round) && self.fits(path, &block, jumps_after) {
                return Some(block);
            }
        }
        None
    }

    // The wall can't be near a block or in the way of another jump, and nothing can be in the way around it
    fn wall_is_clear(&self, path: &[Platform], walled: usize) -> bool {
        let Some(wall) = path[walled].wall else { return false };
        let in_a_jump = wall.area.grown(self.rules.player_width);
        path.iter().all(|block| block.area.gap(&wall.area) >= WALL_CLEARANCE as f64)
            && path.iter().enumerate().all(|(i, block)| i == walled || i == walled - 1 || block.area.gap(&wall.way_round) > 0.0)
            && path.windows(2).enumerate().all(|(i, jump)| i + 1 == walled || !sweep_hits(&jump[0].area, &jump[1].area, &in_a_jump))
    }

    fn fits(&self, path: &[Platform], block: &Platform, jumps_after: usize) -> bool {
        let (from, earlier) = path.split_last().unwrap();
        // You can start from anywhere on a floor, so it doesn't count as a block
        let floor_blocks = (self.floor == Floor::Walkable) as usize;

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
        if path.windows(2).skip(floor_blocks).any(|jump| self.in_the_way(block, &jump[0], &jump[1])) {
            return false;
        }

        if earlier.iter().skip(floor_blocks).any(|other| self.reachable(other, block)) {
            return false;
        }

        if jumps_after == 1 {
            return self.makeable(block, &self.end)
                && !path[1..].iter().any(|other| self.in_the_way(other, block, &self.end));
        }

        !self.reachable(block, &self.end)
    }

    // Whether this jump covers about its share of the way to the end
    fn keeps_pace(&self, from: &Platform, block: &Platform, jumps_after: usize) -> bool {
        if jumps_after == 1 {
            return true;
        }
        let to_go = from.area.gap(&self.end.area);
        let share = (to_go - self.typical_gap) / jumps_after as f64;
        let covered = to_go - block.area.gap(&self.end.area);
        covered >= share * (1.0 - PACE_SLACK) && covered <= share * (1.0 + PACE_SLACK)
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

    fn reachable_from_floor(&self, top: i32) -> bool {
        air_time(self.rules, top - self.floor_top - self.rules.duck_jump_bonus()).is_some()
    }

    fn in_the_way(&self, other: &Platform, a: &Platform, b: &Platform) -> bool {
        let clearance = self.rules.player_width;
        other.top > a.top.min(b.top) && sweep_hits(&a.area, &b.area, &other.area.grown(clearance))
    }
}

#[cfg(test)]
mod tests {
    use crate::segment::SegmentPoint;
    use super::*;
    use kz_map_il::map_il::MapIL;
    use crate::map_il_generator::{MapGenerator};
    use crate::jump_generators::jump_generator::MapRules;
    use crate::rng::SplitMix64;
    use crate::settings::{GameType, InputFlags, InputSettings, MapType};

    const SEEDS: u64 = 300;

    fn segment() -> Segment {
        let settings = InputSettings::new(GameType::CS16, MapType::Simple, 0, 1, 1 << InputFlags::EmbedTextures as u32).unwrap();
        let start = SegmentPoint { x: -1, y: -1, z: -1 };
        MapGenerator::new(settings, 0, String::from("123")).generate_segment(&mut MapIL::default(), start, WanderGenerator.room(), 0)
    }

    // Checks paths through a normal room and through both levels of a room, with every game's rules
    fn check_paths(check: impl Fn(&Segment, &Course, &[Platform]) + Sync) {
        let room = segment();
        let check_room = |seg: Segment, floor: Floor, rules: JumpRules| {
            let course = Course::new(&seg, &rules, floor);
            for seed in 0..SEEDS {
                let mut rng = SplitMix64::new(seed);
                let path = (0..ATTEMPTS)
                    .find_map(|_| course.wander(&mut rng))
                    .unwrap_or_else(|| panic!("no path for seed {seed}"));
                check(&seg, &course, &path);
            }
        };
        std::thread::scope(|scope| {
            for (seg, floor) in [(room, Floor::Walkable), (room.level(0), Floor::Trigger), (room.level(1), Floor::Trigger)] {
                for rules in [JumpRules::cs16(), JumpRules::cs2(), JumpRules::cs2kz()] {
                    let check_room = &check_room;
                    scope.spawn(move || check_room(seg, floor, rules));
                }
            }
        });
    }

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
                assert!(plain_jump_lands(course.rules, &jump[0], &jump[1], i == 0 && course.floor == Floor::Walkable));
            }
        });
    }

    #[test]
    fn nothing_is_in_the_way_and_no_block_can_be_skipped() {
        check_paths(|_, course, path| {
            let rules = course.rules;
            let half = rules.player_width as f64 / 2.0;
            // A floor can be walked on, so the start only counts as a block when it's a pad
            let first = (course.floor == Floor::Walkable) as usize;
            for i in first + 1..path.len() {
                let (a, b) = (&path[i - 1], &path[i]);
                for (k, other) in path.iter().enumerate() {
                    if k == i - 1 || k == i || other.top <= a.top.min(b.top) {
                        continue;
                    }
                    assert!(!straight_lines(a.area, b.area).any(|line| hits(line, half, &other.area)), "block {k} is in the way of jump {i}");
                }
            }

            let walled = walled_jump(path);
            let wall = path[walled].wall.unwrap().area;
            for i in (1..path.len()).filter(|&i| i != walled) {
                let mut lines = straight_lines(path[i - 1].area, path[i].area);
                assert!(!lines.any(|line| hits(line, half, &wall)), "the wall is in the way of jump {i}");
            }

            for i in first..path.len() {
                for j in i + 2..path.len() {
                    let rise = path[j].top - path[i].top - rules.duck_jump_bonus();
                    let reach = max_gap(rules, rise, rules.max_speed);
                    assert!(path[i].area.gap(&path[j].area) > reach, "block {j} can be reached from block {i}");
                }
            }
        });
    }

    #[test]
    fn one_jump_has_to_be_strafed() {
        check_paths(|_, course, path| {
            let rules = course.rules;
            // The player can stand with half their width over the edge
            let half = rules.player_width / 2;
            let walled = walled_jump(path);
            let (from, to) = (&path[walled - 1], &path[walled]);
            let mut lines = straight_lines(from.area.grown(half), to.area.grown(half));
            assert!(lines.all(|line| hits(line, half as f64, &to.wall.unwrap().area)), "jump {walled} can be made in a straight line");
            assert!(turning_jump_lands(rules, from, to), "a turn doesn't get around the wall of jump {walled}");
        });
    }

    // CS2 KZ rooms are made for the plugin's Classic mode, but players can switch to its Vanilla mode
    #[test]
    fn cs2kz_rooms_can_be_played_in_vanilla_mode() {
        let room = segment();
        let check_room = |seg: Segment, floor: Floor| {
            let (classic, vanilla) = (JumpRules::cs2kz(), JumpRules::cs2());
            let course = Course::new(&seg, &classic, floor);
            for seed in 0..SEEDS / 3 {
                let mut rng = SplitMix64::new(seed);
                let path = (0..ATTEMPTS).find_map(|_| course.wander(&mut rng)).unwrap();
                for (i, jump) in path.windows(2).enumerate() {
                    assert!(plain_jump_lands(&vanilla, &jump[0], &jump[1], i == 0 && floor == Floor::Walkable), "jump {i}, seed {seed}");
                }
                let walled = walled_jump(&path);
                assert!(turning_jump_lands(&vanilla, &path[walled - 1], &path[walled]), "the wall, seed {seed}");
            }
        };
        std::thread::scope(|scope| {
            for (seg, floor) in [(room, Floor::Walkable), (room.level(0), Floor::Trigger), (room.level(1), Floor::Trigger)] {
                let check_room = &check_room;
                scope.spawn(move || check_room(seg, floor));
            }
        });
    }

    #[test]
    fn there_is_no_other_way_past_the_wall() {
        check_paths(|seg, course, path| {
            let rules = course.rules;
            let (left, right) = (seg.origin.x + WALL_THICKNESS, seg.origin.x + seg.size.w - WALL_THICKNESS);
            let duck_jump = rules.jump_height() + rules.duck_jump_bonus() as f64;
            let walled = walled_jump(path);
            assert!((2..path.len() - 2).contains(&walled));

            // Along the side of the room, over the top or along the floor
            let wall = path[walled].wall.unwrap();
            assert!(wall.area.x0 == left || wall.area.x1 == right);
            let wall_top = path[walled].top + STRAFE_WALL_HEIGHT;
            assert!(wall_top <= seg.origin.z + seg.size.d - WALL_THICKNESS);
            assert!(path[..walled].iter().all(|block| (wall_top - block.top) as f64 > duck_jump));
            assert!(course.floor == Floor::Trigger || path[walled..].iter().all(|block| (block.top - course.floor_top) as f64 > duck_jump));

            // The way around it is free, even for someone walking back over the floor
            assert!(wall.way_round.x0 >= left && wall.way_round.x1 <= right);
            assert!(wall.way_round.w() > rules.player_width);
            for (i, block) in path.iter().enumerate() {
                assert!(block.area.gap(&wall.area) >= WALL_CLEARANCE as f64);
                assert!(i == walled || i == walled - 1 || block.area.gap(&wall.way_round) > 0.0, "block {i} is in the way around the wall");
            }
        });
    }

    #[test]
    fn the_wall_is_in_the_map() {
        let seg = segment();
        for jump_rules in [JumpRules::cs16(), JumpRules::cs2(), JumpRules::cs2kz()] {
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

            let is_wall = |block: &Block| block.block_type == BlockType::Wall;
            assert_eq!(map_il.jump_blocks.iter().filter(|block| is_wall(block)).count(), 1);
            let at = map_il.jump_blocks.iter().position(is_wall).unwrap();
            let (from, to, wall) = (&map_il.jump_blocks[at - 2], &map_il.jump_blocks[at - 1], &map_il.jump_blocks[at]);
            assert!(from.origin.y + from.size.h < wall.origin.y && wall.origin.y + wall.size.h < to.origin.y);
            assert_eq!([from.origin.z, to.origin.z], [wall.origin.z; 2]);
            assert_eq!(wall.size.d, to.size.d + STRAFE_WALL_HEIGHT);
        }
    }

    fn walled_jump(path: &[Platform]) -> usize {
        let walled: Vec<usize> = (0..path.len()).filter(|&i| path[i].wall.is_some()).collect();
        assert_eq!(walled.len(), 1, "a room should have one wall");
        walled[0]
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

        let tick = 1.0 / rules.tick_rate;
        let (mut at, speed) = run_up(rules, runway);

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
