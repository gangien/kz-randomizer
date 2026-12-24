use kz_map_il::geometry::{Dimension, Point};
use kz_map_il::map_il::{Block, BlockType, Direction, Ladder};
use crate::map_il_generator::WALL_THICKNESS;
use crate::rng::Rng;
use crate::segment::{IntraSegmentPoint, Segment, SegmentDimension};
use crate::settings::{GameType, Length};
use super::jump_generator::{JumpContext, JumpGenerator, JumpRules};
use super::jump_physics::{air_time, sweep_hits, Rect};

const WALL_CLEARANCE: i32 = 16;
const LADDER_THICKNESS: i32 = 4;

// How hard a jump is: the gap of an equally hard one that is flat, straight and not off a high edge
const PLAIN: (i32, i32) = (165, 212);
const DUCK: (i32, i32) = (172, 213);
const LONG: (i32, i32) = (215, 235);
// Every room has at least one of these
const HARD_LONG: (i32, i32) = (225, 235);
// At most one in a room, and not in every room
const HARDEST_LONG: (i32, i32) = (236, 240);
const HARDEST_LONG_CHANCE: f64 = 0.04;
// Past an edge with a deep drop, the game slows players down in the last steps before they jump
const EDGE_FRICTION: i32 = 10;
const DEEP_DROP: i32 = 70;
const EDGE: i32 = 32;
// A deck is less than that below the platforms, but too far down to get back up
const DECK_DROP: i32 = 68;
const DECK_THICKNESS: i32 = 16;
// Whatever is easier than this could be used to skip a part of the course. Good players can get to 250.
const REACHABLE: f64 = 252.0;
// The first jump, and jumps onto a ladder, may be easier
const LADDER_ENTRY: (f64, f64) = (90.0, 175.0);

const MIN_DUCK_RISE: i32 = 48;
const MAX_DUCK_RISE: i32 = 60;
// Falling further hurts
const MAX_DROP: i32 = 96;
const LONG_RUNWAY: i32 = 96;
const LONG_LANDING: i32 = 48;
const LONG_OVERLAP: i32 = 32;

const STRAFE: (i32, i32) = (144, 176);
const STRAFE_WALL_HEIGHT: i32 = 120;
// How far a wall sticks out on the side where the player gets around it, and on the other side
const STRAFE_OPEN: (i32, i32) = (8, 20);
// Jumps off a high edge are shorter, so there's less time to turn back
const STRAFE_OPEN_HIGH: i32 = 12;
const STRAFE_CLOSED: i32 = 128;
const STRAFE_SPACE: i32 = 80;

// The part of the way to the furthest point you can reach from a ladder
const LADDER_GAP: (f64, f64) = (0.785, 0.875);
const LADDER_DROP: (i32, i32) = (64, 128);
const LADDER_PUSH: f64 = 270.0;
// How much faster than the push a player gets by strafing very well
const LADDER_STRAFE: f64 = 1.17;

// Everything after the first platform is too high to get onto from the floor, and so is every ladder
const FLOOR_REACH: i32 = 64;
const LADDER_FLOOR_REACH: i32 = 128;
// A fall from this height hurts, but doesn't kill a healthy player. Ladders go a bit higher than the platforms.
const MAX_HEIGHT: i32 = 550;
const MAX_LADDER_HEIGHT: i32 = 620;
// The course climbs evenly to about this height, so it doesn't have to go on below itself
const CLIMB: i32 = 420;
const CLIMB_SLACK: i32 = 170;
// Higher platforms float, because pillars that long would only be in the way
const MAX_SUPPORT: i32 = 256;

const TELEPORTER_SIDE: i32 = 64;
const START_SIDE: i32 = 96;

const ATTEMPTS: usize = 200;
const MAX_DEAD_ENDS: usize = 60;
// After this many dead ends, it goes back one piece more each time
const DEAD_ENDS_PER_STEP: usize = 15;
const MAX_USES: usize = 2;
const MAX_IN_A_ROW: usize = 3;
// How often each piece is tried in each direction
const TRIES: usize = 2;

type Side = usize;
const NORTH: Side = 0;
const EAST: Side = 1;
const SOUTH: Side = 2;
const WEST: Side = 3;
const DIRECTIONS: [Direction; 4] = [Direction::North, Direction::East, Direction::South, Direction::West];

// Joins set pieces like the ones on hand-made maps: each one starts on the platform where the last one ended.
// The idea is from "Procedural Level Generation Using Occupancy-Regulated Extension" by Mawhorter and Mateas.
pub struct ChunksGenerator;

impl JumpGenerator for ChunksGenerator {
    fn name(&self) -> &'static str {
        "Chunks"
    }

    fn game_types(&self) -> &'static [GameType] {
        &[GameType::CS16]
    }

    fn room(&self, _game_type: GameType, length: Length) -> SegmentDimension {
        let (side, d) = match length {
            Length::Min => (2, 1),
            Length::Medium => (3, 2),
            Length::Long => (4, 2),
        };
        SegmentDimension { w: side, h: side, d }
    }

    fn generate_jumps(&self, ctx: &mut JumpContext, segment: Segment) -> Result<IntraSegmentPoint, String> {
        let course = Course::new(&segment, ctx.jump_rules);
        let route = (0..ATTEMPTS)
            .find_map(|_| course.build(&mut *ctx.rng))
            .ok_or_else(|| format!("ChunksGenerator found no way to join its pieces in room {}", ctx.segment_index))?;

        let block = |block_type, body: &Body| Block {
            block_type,
            origin: Point { x: body.area.x0, y: body.area.y0, z: body.bottom },
            size: Dimension { w: body.area.w(), h: body.area.h(), d: body.top - body.bottom },
            group_id: ctx.segment_index.to_string(),
        };
        let platforms = route.stops[1..].iter().filter(|stop| stop.ladder.is_none());
        ctx.map_il.jump_blocks.extend(platforms.map(|stop| block(BlockType::Jump, &stop.body)));
        for structure in &route.structures {
            let made = block(BlockType::Structure, &structure.body);
            match structure.ladder {
                Some(side) => ctx.map_il.ladders.push(Ladder { block: made, direction: DIRECTIONS[side] }),
                None => ctx.map_il.jump_blocks.push(made),
            }
        }

        let end = route.stops[route.stops.len() - 1].body;
        let (x, y) = ((end.area.x0 + end.area.x1) / 2, (end.area.y0 + end.area.y1) / 2);
        Ok(segment.point_inside(Point { x, y, z: end.top }))
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Jump {
    First,
    Plain,
    Long,
    Duck,
    Strafe,
    ToLadder,
    FromLadder,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Body {
    area: Rect,
    bottom: i32,
    top: i32,
}

impl Body {
    fn overlaps(&self, other: &Body) -> bool {
        self.bottom < other.top && other.bottom < self.top && overlap(&self.area, &other.area)
    }
}

// What stands under a platform, if there's space for it
#[derive(Debug, Clone, Copy, PartialEq)]
enum Support {
    Nothing,
    Pillar,
    // One at each end, for long and narrow platforms
    Legs,
}

// Where the player is between two jumps: on a platform, or on a ladder
#[derive(Debug, Clone, Copy, PartialEq)]
struct Stop {
    // Only the part of a ladder that can be climbed
    body: Body,
    // The way a ladder faces
    ladder: Option<Side>,
    // The jump that gets you here
    jump: Jump,
    // The space beside a strafe wall, where the player gets around it
    way_round: Option<Rect>,
    // How far each side can still move out without changing the jump that gets you here
    spare: [i32; 4],
    support: Support,
}

impl Stop {
    // Makes a platform big enough for the piece that starts here and leaves it on this side
    fn widened(&self, side: Side, runway: i32, width: i32) -> Option<Stop> {
        if self.ladder.is_some() {
            return None;
        }
        let mut stop = *self;
        let along_y = side % 2 == NORTH;
        let (length, across) = if along_y { (stop.body.area.h(), stop.body.area.w()) } else { (stop.body.area.w(), stop.body.area.h()) };
        for (missing, first) in [(runway - length, side), (width - across, (side + 1) % 4)] {
            let mut missing = missing.max(0);
            for side in [first, (first + 2) % 4] {
                let by = missing.min(stop.spare[side]);
                stop.spare[side] -= by;
                missing -= by;
                // The space beside a wall goes on for as long as the platform. Those only grow away from their wall.
                for area in [Some(&mut stop.body.area), stop.way_round.as_mut()].into_iter().flatten() {
                    match side {
                        NORTH => area.y1 += by,
                        EAST => area.x1 += by,
                        SOUTH => area.y0 -= by,
                        _ => area.x0 -= by,
                    }
                }
            }
            if missing > 0 {
                return None;
            }
        }
        Some(stop)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Structure {
    body: Body,
    // The way its ladder faces
    ladder: Option<Side>,
    // The jumps it's allowed to be in the way of, by where they end: a wall for its strafe jump, or a pillar for its ladder
    jumps: (usize, usize),
    // There's no space to stand on top, because something else is there
    covered: bool,
    is_wall: bool,
    // It goes on to the floor if there's space
    to_floor: bool,
    // You can stand on it, but there's nowhere to go from there
    is_deck: bool,
}

impl Structure {
    fn new(body: Body) -> Structure {
        Structure { body, ladder: None, jumps: (0, 0), covered: false, is_wall: false, to_floor: false, is_deck: false }
    }

    // For checking where someone who stands on it could get
    fn as_stop(&self) -> Stop {
        Stop { body: self.body, ladder: None, jump: Jump::Plain, way_round: None, spare: [0; 4], support: Support::Nothing }
    }
}

// The space that a jump goes through, from one area to the other, and this far to every side of them
struct Flight {
    from: Rect,
    to: Rect,
    low: i32,
    high: i32,
    margin: i32,
}

impl Flight {
    fn hits(&self, body: &Body) -> bool {
        body.top > self.low && body.bottom < self.high && sweep_hits(&self.from, &self.to, &body.area.grown(self.margin))
    }
}

#[derive(Debug, Clone)]
struct Route {
    stops: Vec<Stop>,
    structures: Vec<Structure>,
    pieces: Vec<usize>,
    // How many jumps are enough
    length: i32,
}

impl Route {
    // The first stop is the floor, so there's one jump less than there are stops
    fn jumps(&self) -> i32 {
        self.stops.len() as i32 - 1
    }

    fn count(&self, jump: Jump) -> i32 {
        self.stops.iter().filter(|stop| stop.jump == jump).count() as i32
    }

    fn end(&self) -> &Stop {
        &self.stops[self.stops.len() - 1]
    }

    // Everything that's solid: the platforms and the structures, but not the climbable part of a ladder
    fn bodies(&self) -> impl Iterator<Item = &Body> {
        self.stops[1..].iter().filter(|stop| stop.ladder.is_none()).map(|stop| &stop.body).chain(self.structures.iter().map(|structure| &structure.body))
    }
}

// What a room needs, depending on how long it is
struct Goal {
    jumps: (i32, i32),
    // A ladder counts when you jump off it
    kinds: [(Jump, i32); 4],
    // Whether all of them have to be in both halves of the room. The shortest rooms have too few jumps for that.
    in_both_halves: bool,
}

impl Goal {
    fn new(room: SegmentDimension) -> Goal {
        let (jumps, [longs, ducks, strafes, ladders]) = match room.w {
            ..=2 => ((10, 14), [2, 1, 1, 1]),
            3 => ((30, 36), [5, 3, 3, 2]),
            _ => ((46, 54), [8, 5, 5, 3]),
        };
        let kinds = [(Jump::Long, longs), (Jump::Duck, ducks), (Jump::Strafe, strafes), (Jump::FromLadder, ladders)];
        Goal { jumps, kinds, in_both_halves: room.w > 2 }
    }

    // Also counts one of each kind for the second half of the room, so nothing is only at the start
    fn missing(&self, route: &Route) -> [(Jump, i32); 4] {
        let half = (self.jumps.1 / 2 + 1) as usize;
        self.kinds.map(|(jump, wanted)| {
            let is_late = !self.in_both_halves || route.stops.iter().skip(half).any(|stop| stop.jump == jump);
            (jump, (wanted - route.count(jump)).max(!is_late as i32))
        })
    }

    // How many jumps it takes at least to get everything that's still missing
    fn jumps_needed(&self, route: &Route) -> i32 {
        self.missing(route).iter().map(|&(jump, missing)| if jump == Jump::FromLadder { 2 * missing } else { missing }).sum()
    }

    // Whether every kind is in the first half of the room, once that's done
    fn starts_well(&self, route: &Route) -> bool {
        let half = route.length as usize / 2;
        !self.in_both_halves || route.stops.len() <= half || self.kinds.iter().all(|(jump, _)| route.stops[..=half].iter().any(|stop| stop.jump == *jump))
    }
}

struct Course<'a> {
    rules: &'a JumpRules,
    room: Rect,
    floor: i32,
    sky: i32,
    start: Rect,
    goal: Goal,
}

impl<'a> Course<'a> {
    fn new(seg: &Segment, rules: &'a JumpRules) -> Course<'a> {
        let inset = WALL_THICKNESS + WALL_CLEARANCE;
        Course {
            rules,
            room: Rect {
                x0: seg.origin.x + inset,
                y0: seg.origin.y + inset,
                x1: seg.origin.x + seg.size.w - inset,
                y1: seg.origin.y + seg.size.h - inset,
            },
            floor: seg.origin.z + WALL_THICKNESS,
            sky: seg.origin.z + seg.size.d - WALL_THICKNESS,
            start: Rect { x0: seg.player_start.x, y0: seg.player_start.y, x1: seg.player_start.x, y1: seg.player_start.y }.grown(START_SIDE / 2),
            goal: Goal::new(seg.segment_dimension),
        }
    }

    fn build(&self, rng: &mut dyn Rng) -> Option<Route> {
        // Every node is a route so far, with the pieces that haven't been tried after it
        let mut nodes = vec![(self.first_platform(rng)?, (0..PIECES.len()).collect::<Vec<usize>>())];
        let mut dead_ends = 0;
        while let Some((route, untried)) = nodes.last_mut() {
            let Some(piece) = self.pick_piece(rng, route, untried) else {
                dead_ends += 1;
                if dead_ends > MAX_DEAD_ENDS {
                    return None;
                }
                nodes.truncate(nodes.len().saturating_sub(1 + dead_ends / DEAD_ENDS_PER_STEP));
                continue;
            };
            untried.retain(|&other| other != piece);
            let Some(next) = self.join(rng, route, piece) else {
                continue;
            };
            if self.is_done(&next) {
                if let Some(finished) = self.finish(&next) {
                    return Some(finished);
                }
                continue;
            }
            nodes.push((next, (0..PIECES.len()).collect()));
        }
        None
    }

    fn is_done(&self, route: &Route) -> bool {
        route.jumps() >= route.length && self.goal.jumps_needed(route) == 0
    }

    // You can walk up to it from the start, so it can be anywhere near that
    fn first_platform(&self, rng: &mut dyn Rng) -> Option<Route> {
        let floor = Stop {
            body: Body { area: self.start, bottom: self.floor - WALL_THICKNESS, top: self.floor },
            ladder: None,
            jump: Jump::First,
            way_round: None,
            spare: [0; 4],
            support: Support::Nothing,
        };
        let (x, y) = (self.start.x0 + rng.range(0, 30) * 16, self.start.y0 + rng.range(0, 30) * 16);
        let (w, h) = (rng.range(4, 5) * 16, rng.range(4, 5) * 16);
        let platform = Stop {
            body: Body { area: Rect { x0: x, y0: y, x1: x + w, y1: y + h }, bottom: self.floor, top: self.floor + rng.range(5, 7) * 8 },
            spare: [48; 4],
            ..floor
        };
        let length = rng.range(self.goal.jumps.0, self.goal.jumps.1);
        let mut route = Route { stops: vec![floor, platform], structures: vec![], pieces: vec![], length };
        (platform.body.area.gap(&self.start) >= START_SIDE as f64 && self.fits(&mut route, 1, 0)).then_some(route)
    }

    // Prefers pieces with kinds of jumps that are due by now, and ones that aren't used yet
    fn pick_piece(&self, rng: &mut dyn Rng, route: &Route, untried: &[usize]) -> Option<usize> {
        let missing = self.goal.missing(route);
        let left = self.goal.jumps.1 - route.jumps();
        let weights: Vec<f64> = untried.iter().map(|&piece| {
            let jumps = PIECES[piece].jumps;
            let uses = route.pieces.iter().filter(|&&used| used == piece).count();
            if uses >= MAX_USES || route.pieces.last() == Some(&piece) {
                return 0.0;
            }
            let count = |jump: Jump| jumps.iter().filter(|other| **other == jump).count() as i32;
            let helps: i32 = missing.iter().map(|&(jump, missing)| count(jump).min(missing)).sum();
            // The jumps that don't bring the end closer. A ladder needs two jumps, so the one onto it does.
            let extra = jumps.len() as i32 - helps - jumps.contains(&Jump::ToLadder) as i32;
            if jumps.len() as i32 > left || self.goal.jumps_needed(route) + extra > left {
                return 0.0;
            }
            let part = ((route.jumps() + jumps.len() as i32) as f64 / route.length as f64).min(1.0);
            let due: f64 = self.goal.kinds.iter().filter(|(jump, _)| count(*jump) > 0).map(|&(jump, wanted)| {
                let behind = wanted as f64 * part - route.count(jump) as f64;
                if behind > 0.0 { 1.0 + 2.0 * behind.min(count(jump) as f64) } else { 1.0 / (1.0 - behind) }
            }).product();
            // The other pieces have kinds that are always needed, so without this there would be few with only plain jumps
            let plain = if jumps.iter().all(|&jump| jump == Jump::Plain) { 2.0 } else { 1.0 };
            due * plain / (1 + 3 * uses) as f64
        }).collect();
        pick_weighted(rng, &weights).map(|i| untried[i])
    }

    // Turns and mirrors the piece in every way, and prefers the ones that leave room to go on
    fn join(&self, rng: &mut dyn Rng, route: &Route, piece: usize) -> Option<Route> {
        let longs = self.long_skills(route);
        let mut found = vec![];
        for (side, mirrored) in (0..4).flat_map(|side| [(side, false), (side, true)]) {
            for _ in 0..TRIES {
                let Some(next) = self.extend(rng, route, piece, side, mirrored, &longs) else { continue };
                let ways_on = self.ways_on(&next);
                if ways_on > 0 || self.is_done(&next) {
                    let off = (next.end().body.top - self.even_height(&next)) as f64 / CLIMB_SLACK as f64;
                    found.push(((1 + ways_on) as f64 * (1.2 - off.abs()), next));
                }
            }
        }
        let weights: Vec<f64> = found.iter().map(|(weight, _)| *weight).collect();
        pick_weighted(rng, &weights).map(|i| found.swap_remove(i).1)
    }

    // Where the end of the route would be if the course climbed evenly
    fn even_height(&self, route: &Route) -> i32 {
        let highest = self.sky - self.rules.jump_clearance() - self.floor - FLOOR_REACH;
        self.floor + FLOOR_REACH + CLIMB.min(highest) * route.jumps() / route.length
    }

    fn extend(&self, rng: &mut dyn Rng, route: &Route, piece: usize, side: Side, mirrored: bool, longs: &[f64]) -> Option<Route> {
        let design = &PIECES[piece];
        let joint = route.stops.len() - 1;
        let entry = route.stops[joint].widened(side, design.runway, design.width)?;

        let frame = Frame::new(&entry.body, side, mirrored);
        let mut sketch = Sketch::new(self, longs, &entry, side);
        (design.draw)(&mut sketch, rng);

        let mut next = route.clone();
        next.pieces.push(piece);
        next.stops[joint] = entry;
        next.stops.extend(sketch.stops[1..].iter().map(|stop| frame.stop(stop)));
        let off = next.end().body.top - self.even_height(&next);
        let in_a_row = next.stops[joint.saturating_sub(MAX_IN_A_ROW - 1)..].windows(MAX_IN_A_ROW + 1).any(|stops| stops.iter().all(|stop| stop.jump == stops[0].jump));
        if off.abs() > CLIMB_SLACK || in_a_row || !self.goal.starts_well(&next) || next.jumps() + self.goal.jumps_needed(&next) > self.goal.jumps.1 {
            return None;
        }

        next.structures.extend(sketch.structures.iter().map(|structure| {
            let mut placed = frame.structure(structure);
            placed.jumps = (structure.jumps.0 + joint, structure.jumps.1 + joint);
            if placed.is_wall {
                // What's left between it and the wall of the room is too narrow for a player
                placed.body.area = cut_off(&placed.body.area, &self.room);
            }
            if placed.body.top > self.sky || structure.body.top == TO_THE_SKY {
                placed.body.top = self.sky;
            }
            placed
        }));
        self.fits(&mut next, joint, route.structures.len()).then_some(next)
    }

    // Makes the end wide enough for the teleporter, and puts something under the platforms
    fn finish(&self, route: &Route) -> Option<Route> {
        let mut route = route.clone();
        let last = route.stops.len() - 1;
        route.stops[last] = route.stops[last].widened(NORTH, TELEPORTER_SIDE, TELEPORTER_SIDE)?;
        let structures = route.structures.len();
        if !self.fits(&mut route, last, structures) {
            return None;
        }
        let Body { area, top, .. } = route.stops[last].body;
        let teleporter = Body { area, bottom: top, top: top + self.rules.jump_clearance() };
        if (1..last).any(|i| self.flights(&route, i).iter().flatten().any(|flight| flight.hits(&teleporter))) {
            return None;
        }

        for i in 0..structures {
            let structure = route.structures[i];
            let below = Body { bottom: self.floor, top: structure.body.bottom, ..structure.body };
            let above = Body { bottom: structure.body.top, top: self.sky, ..structure.body };
            if !structure.to_floor || below.top == below.bottom {
                continue;
            }
            if !self.is_free(&route, &below) {
                // Then it hangs from the sky, if it can
                if !structure.covered && above.top > above.bottom && self.is_free(&route, &above) {
                    route.structures[i].body.top = self.sky;
                }
            } else if structure.ladder.is_some() {
                // Climbable all the way, if it were the same block
                route.structures.push(Structure { body: below, ladder: None, covered: true, to_floor: false, ..structure });
            } else {
                route.structures[i].body.bottom = self.floor;
            }
        }
        let decks = route.structures.iter().filter(|structure| structure.is_deck).map(|deck| (deck.body, Support::Legs));
        let supported: Vec<(Body, Support)> = route.stops[1..].iter().map(|stop| (stop.body, stop.support)).chain(decks).collect();
        for (above, support) in supported {
            for area in supports(&above.area, support) {
                let body = Body { area, bottom: self.floor, top: above.bottom };
                if (1..=MAX_SUPPORT).contains(&(body.top - body.bottom)) && self.is_free(&route, &body) {
                    route.structures.push(Structure { covered: true, ..Structure::new(body) });
                }
            }
        }
        // What was added could be just below an edge
        (1..route.stops.len()).all(|i| self.is_right(&route, i)).then_some(route)
    }

    fn is_free(&self, route: &Route, body: &Body) -> bool {
        !route.stops[1..].iter().any(|stop| stop.body.overlaps(body))
            && !route.structures.iter().any(|structure| structure.body.overlaps(body))
            && !(1..route.stops.len()).any(|i| self.flights(route, i).iter().flatten().any(|flight| flight.hits(body)))
    }

    // How many places there are for a platform after the last one
    fn ways_on(&self, route: &Route) -> usize {
        let (end, last) = (route.end(), route.stops.len() - 1);
        let Body { area, top, .. } = end.body;
        (0..4).flat_map(|side| [(side, 0), (side, 40)]).filter(|&(side, rise)| {
            let top = top + rise;
            let to = Stop { body: Body { area: beside(&area, side, 64, 64, 0, 190), bottom: top - WALL_THICKNESS, top }, ladder: None, way_round: None, ..*end };
            let flight = Flight { from: area, to: to.body.area, low: top - WALL_THICKNESS, high: top + self.rules.jump_clearance(), margin: 16 };
            self.is_in_place(&to, last + 1)
                && !route.stops[1..last].iter().any(|stop| flight.hits(&stop.body))
                && !route.structures.iter().any(|structure| flight.hits(&structure.body))
                && !route.stops[..last].iter().any(|stop| self.reaches(stop, &to))
        }).count()
    }

    // Checks everything that's new: the stops from the joint on, and the structures from `first_structure` on.
    // Structures that someone could stand on go on up to the sky.
    fn fits(&self, route: &mut Route, joint: usize, first_structure: usize) -> bool {
        let stops = &route.stops;
        if !(joint..stops.len()).all(|i| self.is_in_place(&stops[i], i)) {
            return false;
        }
        if (joint..stops.len()).any(|to| stops[..to.saturating_sub(1)].iter().any(|from| self.reaches(from, &stops[to]))) {
            return false;
        }

        let mut is_new: Vec<bool> = (0..route.structures.len()).map(|i| i >= first_structure).collect();
        let decks: Vec<Stop> = route.structures.iter().filter(|structure| structure.is_deck).map(Structure::as_stop).collect();
        for (i, structure) in route.structures.iter_mut().enumerate() {
            if structure.covered || structure.is_deck || structure.body.top >= self.sky {
                continue;
            }
            let top = structure.as_stop();
            let first = if is_new[i] { 0 } else { joint };
            if stops[first..].iter().chain(&decks).any(|from| self.reaches(from, &top)) {
                structure.body.top = self.sky;
                is_new[i] = true;
            }
        }

        let structures = &route.structures;
        for (i, structure) in structures.iter().enumerate() {
            let body = &structure.body;
            if is_new[i] && (!self.is_in_room(&body.area) || body.bottom < self.floor || body.bottom >= body.top) {
                return false;
            }
            if is_new[i] && structures.iter().enumerate().any(|(other, it)| other != i && it.body.overlaps(body)) {
                return false;
            }
            let first = if is_new[i] { 1 } else { joint };
            if stops[first..].iter().any(|stop| stop.body.overlaps(body)) {
                return false;
            }
        }

        let is_clear = (1..stops.len()).all(|i| {
            let flights = self.flights(route, i);
            let clear = |body: &Body| !flights.iter().flatten().any(|flight| flight.hits(body));
            let is_new_jump = i >= joint;
            stops.iter().enumerate().skip(if is_new_jump { 1 } else { joint }).all(|(other, stop)| other == i || other + 1 == i || clear(&stop.body))
                && structures.iter().enumerate().all(|(other, structure)| {
                    !(is_new_jump || is_new[other]) || (structure.jumps.0..structure.jumps.1).contains(&i) || clear(&structure.body)
                })
        });
        is_clear
            && self.jumps_are_right(route, joint, &is_new)
            && self.decks_lead_nowhere(stops, &decks)
    }

    // Whoever falls onto a deck can't get any further from there, also not by way of another deck
    fn decks_lead_nowhere(&self, stops: &[Stop], decks: &[Stop]) -> bool {
        let mut first: Vec<usize> = decks.iter().map(|deck| stops.iter().position(|stop| self.reaches(stop, deck)).unwrap_or(stops.len())).collect();
        for _ in 1..decks.len() {
            for (i, deck) in decks.iter().enumerate() {
                for (other, next) in decks.iter().enumerate() {
                    if first[i] < first[other] && self.reaches(deck, next) {
                        first[other] = first[i];
                    }
                }
            }
        }
        decks.iter().zip(first).all(|(deck, first)| !stops.iter().skip(first + 1).any(|stop| self.reaches(deck, stop)))
    }

    // Also checks older jumps, if there's something new just below the edge they start from
    fn jumps_are_right(&self, route: &Route, joint: usize, is_new: &[bool]) -> bool {
        let new_structures = || route.structures.iter().zip(is_new).filter(|(_, is_new)| **is_new).map(|(structure, _)| &structure.body);
        (1..route.stops.len()).all(|i| {
            let from = &route.stops[i - 1].body;
            let is_near = |body: &Body| body.top <= from.top && body.top > from.top - DEEP_DROP && overlap(&body.area, &from.area.grown(EDGE));
            let has_changed = i >= joint || route.stops[joint..].iter().map(|stop| &stop.body).chain(new_structures()).any(is_near);
            !has_changed || self.is_right(route, i)
        })
    }

    // How hard a long jump in the route is, as far as that's known by now
    fn long_skills(&self, route: &Route) -> Vec<f64> {
        (1..route.stops.len()).filter(|&i| route.stops[i].jump == Jump::Long).filter_map(|i| {
            let (a, b) = (&route.stops[i - 1].body, &route.stops[i].body);
            let friction = if self.drops(route, i).0 { EDGE_FRICTION as f64 } else { 0.0 };
            Some(difficulty(self.rules, &a.area, &b.area, b.top - a.top)? + friction)
        }).collect()
    }

    // What's just past the edge that this jump starts from: whether some of it is a deep drop, and whether some of it isn't
    fn drops(&self, route: &Route, i: usize) -> (bool, bool) {
        let (from, to) = (&route.stops[i - 1].body, &route.stops[i].body.area);
        if from.top - self.floor < DEEP_DROP {
            return (false, true);
        }
        let Rect { x0, y0, x1, y1 } = from.area;
        let (mut deep, mut shallow) = (false, false);
        for (is_past, strip, along_x) in [
            (to.y0 >= y1, Rect { x0, y0: y1, x1, y1: y1 + EDGE }, true),
            (to.y1 <= y0, Rect { x0, y0: y0 - EDGE, x1, y1: y0 }, true),
            (to.x0 >= x1, Rect { x0: x1, y0, x1: x1 + EDGE, y1 }, false),
            (to.x1 <= x0, Rect { x0: x0 - EDGE, y0, x1: x0, y1 }, false),
        ] {
            if !is_past {
                continue;
            }
            let is_close = |body: &&Body| body.top <= from.top && body.top > from.top - DEEP_DROP && overlap(&body.area, &strip);
            let (start, end) = if along_x { (x0, x1) } else { (y0, y1) };
            let mut covered: Vec<(i32, i32)> = route.bodies().filter(is_close).map(|body| if along_x { (body.area.x0, body.area.x1) } else { (body.area.y0, body.area.y1) }).collect();
            covered.sort();
            shallow |= !covered.is_empty();
            let reached = covered.iter().fold(start, |reached, &(low, high)| if low <= reached { reached.max(high) } else { reached });
            deep |= reached < end;
        }
        (deep, shallow)
    }

    fn is_in_place(&self, stop: &Stop, i: usize) -> bool {
        let Body { area, bottom, top } = stop.body;
        let height = match stop.ladder {
            Some(_) => bottom >= self.floor + LADDER_FLOOR_REACH && top <= (self.sky - self.rules.player_height).min(self.floor + MAX_LADDER_HEIGHT),
            None => (i < 2 || top > self.floor + FLOOR_REACH) && bottom >= self.floor
                && top <= (self.sky - self.rules.jump_clearance()).min(self.floor + MAX_HEIGHT),
        };
        height && self.is_in_room(&area) && stop.way_round.is_none_or(|way| self.room.contains(&way))
    }

    // Nothing hangs above the start either
    fn is_in_room(&self, area: &Rect) -> bool {
        self.room.contains(area) && !overlap(area, &self.start)
    }

    // Whether the jump to this stop is as hard as it should be
    fn is_right(&self, route: &Route, i: usize) -> bool {
        let (from, to) = (&route.stops[i - 1], &route.stops[i]);
        let (a, b) = (from.body.area, to.body.area);
        let rise = to.body.top - from.body.top;
        let is_within = |difficulty: Option<f64>, (low, high): (i32, i32)| {
            let is_in = |skill: f64| (low as f64..=high as f64).contains(&skill);
            let (deep, shallow) = self.drops(route, i);
            // The player picks where to run, so if the edge is different in places, both have to be right
            difficulty.is_some_and(|difficulty| (!deep || is_in(difficulty + EDGE_FRICTION as f64)) && (!shallow || is_in(difficulty)))
        };
        let difficulty = difficulty(self.rules, &a, &b, rise);
        let is_platform_jump = rise >= -MAX_DROP && from.ladder.is_none();
        match to.jump {
            Jump::First => true,
            Jump::Plain => is_platform_jump && rise < MIN_DUCK_RISE && is_within(difficulty, PLAIN),
            Jump::Duck => is_platform_jump && (MIN_DUCK_RISE..=MAX_DUCK_RISE).contains(&rise) && is_within(difficulty, DUCK),
            Jump::Long => {
                let (dx, dy) = gaps(&a, &b);
                let (runway, landing, sideways) = if dx > 0 { (a.w(), b.w(), a.y1.min(b.y1) - a.y0.max(b.y0)) } else { (a.h(), b.h(), a.x1.min(b.x1) - a.x0.max(b.x0)) };
                let is_straight = dx.min(dy) == 0 && runway >= LONG_RUNWAY && landing >= LONG_LANDING && sideways >= LONG_OVERLAP;
                is_platform_jump && is_straight && is_within(difficulty, (LONG.0, HARDEST_LONG.1))
            }
            Jump::Strafe => is_platform_jump && rise == 0 && is_within(Some(a.gap(&b)), STRAFE),
            Jump::ToLadder => ladder_entry(self.rules, from, to).is_some_and(|difficulty| (LADDER_ENTRY.0..=LADDER_ENTRY.1).contains(&difficulty)),
            Jump::FromLadder => {
                let part = a.gap(&b) / ladder_reach(self.rules, -rise);
                (LADDER_DROP.0..=LADDER_DROP.1).contains(&-rise) && (0.78..=0.88).contains(&part)
            }
        }
    }

    // Whether a good player could get to this stop, even if something is in the way
    fn reaches(&self, from: &Stop, to: &Stop) -> bool {
        // On a ladder, it's enough to touch the bottom of it with your head
        let height = if to.ladder.is_some() { to.body.bottom - self.rules.player_height } else { to.body.top };
        if from.body.top == self.floor {
            return if to.ladder.is_some() { to.body.bottom < self.floor + LADDER_FLOOR_REACH } else { to.body.top <= self.floor + FLOOR_REACH };
        }
        let rise = height - from.body.top;
        if from.ladder.is_some() {
            let feet = self.rules.player_width as f64;
            return travel(self.rules, &from.body.area, &to.body.area) <= (ladder_reach(self.rules, -rise) - feet) * LADDER_STRAFE;
        }
        difficulty(self.rules, &from.body.area, &to.body.area, rise).is_some_and(|difficulty| difficulty <= REACHABLE)
    }

    // The space that has to be free for the jump to this stop, and for climbing if it's a ladder
    fn flights(&self, route: &Route, i: usize) -> [Option<Flight>; 3] {
        let (from, to) = (&route.stops[i - 1], &route.stops[i]);
        let (height, clearance, width) = (self.rules.player_height, self.rules.jump_clearance(), self.rules.player_width);
        let (low, high) = match (from.ladder, to.ladder) {
            (None, None) => (from.body.top.min(to.body.top), from.body.top.max(to.body.top) + clearance),
            (None, Some(_)) => (from.body.top, from.body.top + clearance),
            _ => (to.body.top, (from.body.top + height).max(to.body.top + clearance)),
        };
        let area = to.body.area;
        [
            Some(Flight { from: from.body.area, to: area, low, high, margin: width }),
            to.ladder.map(|_| Flight { from: area, to: area, low: to.body.bottom, high: to.body.top + height, margin: width + WALL_CLEARANCE }),
            to.way_round.map(|way| Flight { from: way, to: way, low, high, margin: 0 }),
        ]
    }
}

fn pick_weighted(rng: &mut dyn Rng, weights: &[f64]) -> Option<usize> {
    let total: f64 = weights.iter().sum();
    if total <= 0.0 {
        return None;
    }
    let mut at = rng.next_f64() * total;
    let picked = weights.iter().position(|weight| {
        at -= weight;
        at < 0.0
    });
    picked.or_else(|| weights.iter().rposition(|&weight| weight > 0.0))
}

fn supports(area: &Rect, support: Support) -> Vec<Rect> {
    let Rect { x0, y0, x1, y1 } = *area;
    match support {
        Support::Nothing => vec![],
        Support::Pillar => vec![area.grown(-8)],
        Support::Legs if area.w() > area.h() => vec![Rect { x0: x0 + 8, y0: y0 + 8, x1: x0 + 24, y1: y1 - 8 }, Rect { x0: x1 - 24, y0: y0 + 8, x1: x1 - 8, y1: y1 - 8 }],
        Support::Legs => vec![Rect { x0: x0 + 8, y0: y0 + 8, x1: x1 - 8, y1: y0 + 24 }, Rect { x0: x0 + 8, y0: y1 - 24, x1: x1 - 8, y1: y1 - 8 }],
    }
}

fn overlap(a: &Rect, b: &Rect) -> bool {
    a.x0 < b.x1 && b.x0 < a.x1 && a.y0 < b.y1 && b.y0 < a.y1
}

fn cut_off(area: &Rect, room: &Rect) -> Rect {
    Rect { x0: area.x0.max(room.x0), y0: area.y0.max(room.y0), x1: area.x1.min(room.x1), y1: area.y1.min(room.y1) }
}

fn gaps(a: &Rect, b: &Rect) -> (i32, i32) {
    ((b.x0 - a.x1).max(a.x0 - b.x1).max(0), (b.y0 - a.y1).max(a.y0 - b.y1).max(0))
}

// How far the middle of the player moves, because their feet can hang over both edges
fn travel(rules: &JumpRules, a: &Rect, b: &Rect) -> f64 {
    let (dx, dy) = gaps(a, b);
    let feet = rules.player_width;
    ((dx - feet).max(0) as f64).hypot((dy - feet).max(0) as f64)
}

// How long a jump takes compared to a flat one, for a player who ducks before landing
fn time_in_the_air(rules: &JumpRules, rise: i32) -> Option<f64> {
    Some(air_time(rules, rise - rules.duck_jump_bonus())? / air_time(rules, -rules.duck_jump_bonus())?)
}

fn difficulty(rules: &JumpRules, a: &Rect, b: &Rect, rise: i32) -> Option<f64> {
    Some(rules.player_width as f64 + travel(rules, a, b) / time_in_the_air(rules, rise)?)
}

fn ladder_entry(rules: &JumpRules, from: &Stop, ladder: &Stop) -> Option<f64> {
    difficulty(rules, &from.body.area, &ladder.body.area, (ladder.body.bottom - from.body.top).max(0))
}

// How far you get from the top of a ladder. You're pushed away from it, but not up.
fn ladder_reach(rules: &JumpRules, drop: i32) -> f64 {
    let falls = (drop + rules.duck_jump_bonus()).max(0) as f64;
    LADDER_PUSH * (2.0 * falls / rules.gravity).sqrt() + rules.player_width as f64
}

// Next to `from` on this side, moved to the right by `shift` for someone who looks that way
fn beside(from: &Rect, side: Side, across: i32, along: i32, shift: i32, gap: i32) -> Rect {
    let (cx, cy) = ((from.x0 + from.x1) / 2, (from.y0 + from.y1) / 2);
    let (x, y) = (cx - across / 2, cy - across / 2);
    match side {
        NORTH => Rect { x0: x + shift, y0: from.y1 + gap, x1: x + shift + across, y1: from.y1 + gap + along },
        EAST => Rect { x0: from.x1 + gap, y0: y - shift, x1: from.x1 + gap + along, y1: y - shift + across },
        SOUTH => Rect { x0: x - shift, y0: from.y0 - gap - along, x1: x - shift + across, y1: from.y0 - gap },
        _ => Rect { x0: from.x0 - gap - along, y0: y + shift, x1: from.x0 - gap, y1: y + shift + across },
    }
}

// Where a piece goes in the room. The pieces are drawn as if they leave their entry platform to the north,
// with the middle of its north side at 0 0 and its top at 0.
struct Frame {
    x: i32,
    y: i32,
    z: i32,
    side: Side,
    mirrored: bool,
}

impl Frame {
    fn new(entry: &Body, side: Side, mirrored: bool) -> Frame {
        let edge = beside(&entry.area, side, 0, 0, 0, 0);
        Frame { x: edge.x0, y: edge.y0, z: entry.top, side, mirrored }
    }

    fn side(&self, side: Side) -> Side {
        (if self.mirrored { 4 - side } else { side } + self.side) % 4
    }

    fn point(&self, x: i32, y: i32) -> (i32, i32) {
        let x = if self.mirrored { -x } else { x };
        let (x, y) = match self.side {
            NORTH => (x, y),
            EAST => (y, -x),
            SOUTH => (-x, -y),
            _ => (-y, x),
        };
        (self.x + x, self.y + y)
    }

    fn area(&self, area: &Rect) -> Rect {
        let ((ax, ay), (bx, by)) = (self.point(area.x0, area.y0), self.point(area.x1, area.y1));
        Rect { x0: ax.min(bx), y0: ay.min(by), x1: ax.max(bx), y1: ay.max(by) }
    }

    fn body(&self, body: &Body) -> Body {
        Body { area: self.area(&body.area), bottom: self.z + body.bottom, top: self.z.saturating_add(body.top) }
    }

    fn stop(&self, stop: &Stop) -> Stop {
        let mut spare = [0; 4];
        for side in 0..4 {
            spare[self.side(side)] = stop.spare[side];
        }
        Stop {
            body: self.body(&stop.body),
            ladder: stop.ladder.map(|side| self.side(side)),
            way_round: stop.way_round.map(|way| self.area(&way)),
            spare,
            ..*stop
        }
    }

    fn structure(&self, structure: &Structure) -> Structure {
        Structure { body: self.body(&structure.body), ladder: structure.ladder.map(|side| self.side(side)), ..*structure }
    }
}

const TO_THE_SKY: i32 = i32::MAX / 2;

// A piece while it's being drawn
struct Sketch<'a> {
    rules: &'a JumpRules,
    // Starts with the entry platform
    stops: Vec<Stop>,
    structures: Vec<Structure>,
    floor: i32,
    // The stop and the side with a deck below its edge
    low_edge: Option<(usize, Side)>,
    has_hard_long: bool,
    has_hardest_long: bool,
}

impl<'a> Sketch<'a> {
    fn new(course: &Course<'a>, longs: &[f64], entry: &Stop, side: Side) -> Sketch<'a> {
        let area = entry.body.area;
        let (length, width) = if side % 2 == NORTH { (area.h(), area.w()) } else { (area.w(), area.h()) };
        Sketch {
            rules: course.rules,
            stops: vec![Stop {
                body: Body { area: Rect { x0: -width / 2, y0: -length, x1: width / 2, y1: 0 }, bottom: -WALL_THICKNESS, top: 0 },
                ..*entry
            }],
            structures: vec![],
            floor: course.floor - entry.body.top,
            low_edge: None,
            has_hard_long: longs.iter().any(|&skill| skill >= HARD_LONG.0 as f64),
            has_hardest_long: longs.iter().any(|&skill| skill > LONG.1 as f64),
        }
    }

    fn last(&self) -> Body {
        self.stops[self.stops.len() - 1].body
    }

    // How much harder a jump off this side of the last platform is
    fn friction(&self, side: Side) -> i32 {
        let is_low = self.last().top - self.floor < DEEP_DROP || self.low_edge == Some((self.stops.len(), side));
        if is_low { 0 } else { EDGE_FRICTION }
    }

    // The gap of a jump off this side that's as hard as this
    fn gap(&self, rng: &mut dyn Rng, side: Side, (low, high): (i32, i32), rise: i32) -> i32 {
        let feet = self.rules.player_width as f64;
        let time = time_in_the_air(self.rules, rise).unwrap_or(0.0);
        let gap = |skill: i32| (feet + ((skill - self.friction(side)) as f64 - feet) * time) / 2.0;
        let (low, high) = (gap(low).ceil() as i32, gap(high).floor() as i32);
        rng.range(low, high.max(low)) * 2
    }

    fn long_gap(&mut self, rng: &mut dyn Rng, side: Side, rise: i32) -> i32 {
        let skill = if !self.has_hard_long {
            HARD_LONG
        } else if !self.has_hardest_long && rng.chance(HARDEST_LONG_CHANCE) {
            self.has_hardest_long = true;
            HARDEST_LONG
        } else {
            LONG
        };
        self.has_hard_long = true;
        self.gap(rng, side, skill, rise)
    }

    // A deck just below this side of the last platform, so the edge isn't a high one. Without it, jumps would be harder.
    fn deck(&mut self, side: Side, along: i32) {
        let Body { area, top, .. } = self.last();
        let top = top - DECK_DROP;
        if top <= self.floor {
            return;
        }
        let across = if side % 2 == NORTH { area.w() } else { area.h() };
        self.put(beside(&area, side, across, along, 0, 0), (top - DECK_THICKNESS).max(self.floor), top).is_deck = true;
        self.low_edge = Some((self.stops.len(), side));
    }

    // Adds a platform that you get to by jumping off this side of the last one
    fn land(&mut self, jump: Jump, side: Side, area: Rect, rise: i32, support: Support) {
        let top = self.last().top + rise;
        let mut spare = [32; 4];
        spare[side] = 64;
        spare[(side + 2) % 4] = 0;
        // A support has to stay below the jump that gets you here, so high steps are thicker
        let thickness = if support == Support::Nothing { WALL_THICKNESS } else { WALL_THICKNESS.max(rise) };
        self.stops.push(Stop { body: Body { area, bottom: top - thickness, top }, ladder: None, jump, way_round: None, spare, support });
    }

    fn step(&mut self, rng: &mut dyn Rng, jump: Jump, side: Side, (across, along): (i32, i32), shift: i32, rise: i32, support: Support) {
        let gap = match jump {
            Jump::Long => self.long_gap(rng, side, rise),
            Jump::Duck => self.gap(rng, side, DUCK, rise),
            _ => self.gap(rng, side, PLAIN, rise),
        };
        let area = beside(&self.last().area, side, across, along, shift, gap);
        self.land(jump, side, area, rise, support);
    }

    fn put(&mut self, area: Rect, bottom: i32, top: i32) -> &mut Structure {
        self.structures.push(Structure::new(Body { area, bottom, top }));
        self.structures.last_mut().unwrap()
    }

    // Off this side of the last platform, with a wall in between that the player gets around on the right, or on the left if it's mirrored
    fn strafe(&mut self, rng: &mut dyn Rng, side: Side, mirrored: bool, along: i32) {
        let from = self.last();
        let across = if side % 2 == NORTH { from.area.w() } else { from.area.h() };
        let length = if side % 2 == NORTH { from.area.h() } else { from.area.w() };
        let friction = self.friction(side);
        let gap = rng.range(STRAFE.0 / 2, STRAFE.1 / 2) * 2 - friction;
        self.land(Jump::Strafe, side, beside(&from.area, side, across, along, 0, gap), 0, Support::Nothing);

        // As if it goes to the north
        let frame = Frame::new(&from, side, mirrored);
        let furthest = if friction > 0 { STRAFE_OPEN_HIGH } else { STRAFE_OPEN.1 };
        let (half, edge) = (across / 2, across / 2 + step_range(rng, (STRAFE_OPEN.0, furthest), 4));
        let wall_y = (gap - WALL_THICKNESS) / 2;
        let stop = self.stops.len() - 1;
        let area = frame.area(&Rect { x0: -half - STRAFE_CLOSED, y0: wall_y, x1: edge, y1: wall_y + WALL_THICKNESS });
        let wall = self.put(area, from.top - WALL_THICKNESS, from.top + STRAFE_WALL_HEIGHT);
        wall.is_wall = true;
        wall.jumps = (stop, stop + 1);

        let platform = &mut self.stops[stop];
        platform.way_round = Some(frame.area(&Rect { x0: edge, y0: -length, x1: edge + STRAFE_SPACE, y1: gap + along }));
        // If it were wider on this side than the platform before it, there would be a straight line past the wall
        platform.spare[frame.side(EAST)] = 0;
        platform.spare[frame.side(WEST)] = 0;
    }

    // A pillar with a ladder on this side of it. The ladder is `area`, and it starts as low as it can.
    fn ladder(&mut self, area: Rect, faces: Side, depth: i32, height: i32) {
        // A player in a jump reaches it with their head
        let bottom = (self.last().top - WALL_CLEARANCE).max(self.floor + LADDER_FLOOR_REACH);
        let top = self.last().top + height;
        let across = area.w().max(area.h());
        self.stops.push(Stop {
            body: Body { area, bottom, top },
            ladder: Some(faces),
            jump: Jump::ToLadder,
            way_round: None,
            spare: [0; 4],
            support: Support::Nothing,
        });
        let stop = self.stops.len() - 1;
        let behind = beside(&area, (faces + 2) % 4, across, depth, 0, 0);
        let block = self.put(behind, bottom, top);
        (block.ladder, block.jumps, block.covered, block.to_floor) = (Some(faces), (stop, stop + 2), true, true);
        // Without this, you could stand on the ladder and jump from there
        self.put(behind, top, TO_THE_SKY).jumps = (stop, stop + 2);
    }

    // How far from the ladder the platform is, for someone who falls this far
    fn ladder_gap(&self, rng: &mut dyn Rng, drop: i32) -> i32 {
        let reach = ladder_reach(self.rules, drop) / 2.0;
        // The wall behind the ladder is a bit further away, and the gap should be right from there too
        rng.range((LADDER_GAP.0 * reach).ceil() as i32, (LADDER_GAP.1 * reach).floor() as i32 - LADDER_THICKNESS / 2) * 2
    }
}

fn step_range(rng: &mut dyn Rng, (low, high): (i32, i32), step: i32) -> i32 {
    rng.range(low / step, high / step) * step
}

// A little challenge of one to four jumps
struct Piece {
    jumps: &'static [Jump],
    // How long and wide the platform has to be that it starts on
    runway: i32,
    width: i32,
    draw: fn(&mut Sketch, &mut dyn Rng),
}

const PIECES: [Piece; 25] = [
    Piece { jumps: &[Jump::Long], runway: LONG_RUNWAY, width: 64, draw: gate },
    Piece { jumps: &[Jump::Long, Jump::Plain], runway: LONG_RUNWAY, width: 48, draw: beam },
    Piece { jumps: &[Jump::Plain, Jump::Long], runway: 48, width: 48, draw: runway },
    Piece { jumps: &[Jump::Long, Jump::Long], runway: LONG_RUNWAY, width: 48, draw: corner },
    Piece { jumps: &[Jump::Duck, Jump::Duck], runway: 48, width: 48, draw: stairs },
    Piece { jumps: &[Jump::Duck, Jump::Long], runway: 48, width: 48, draw: lookout },
    Piece { jumps: &[Jump::Strafe, Jump::Strafe], runway: 64, width: 64, draw: zigzag },
    Piece { jumps: &[Jump::Strafe, Jump::Duck], runway: 64, width: 64, draw: hideout },
    Piece { jumps: &[Jump::ToLadder, Jump::FromLadder], runway: 48, width: 64, draw: switchback },
    Piece { jumps: &[Jump::ToLadder, Jump::FromLadder], runway: 48, width: 48, draw: chimney },
    Piece { jumps: &[Jump::Plain, Jump::Plain], runway: 48, width: 48, draw: column },
    Piece { jumps: &[Jump::Plain, Jump::Plain, Jump::Plain], runway: 48, width: 48, draw: stones },
    Piece { jumps: &[Jump::Plain, Jump::Plain], runway: 48, width: 48, draw: cascade },
    Piece { jumps: &[Jump::Long, Jump::Long], runway: LONG_RUNWAY, width: 48, draw: trench },
    Piece { jumps: &[Jump::Strafe, Jump::Long], runway: 64, width: 64, draw: wings },
    Piece { jumps: &[Jump::Duck, Jump::Plain, Jump::Long], runway: 48, width: 48, draw: dock },
    Piece { jumps: &[Jump::Duck, Jump::Plain, Jump::Duck, Jump::Duck], runway: 48, width: 48, draw: spiral },
    Piece { jumps: &[Jump::Duck, Jump::Plain, Jump::Duck, Jump::Plain], runway: 48, width: 64, draw: hurdles },
    Piece { jumps: &[Jump::Plain, Jump::Long, Jump::Duck], runway: 48, width: 48, draw: bridge },
    Piece { jumps: &[Jump::Plain, Jump::Long, Jump::Plain], runway: 48, width: 48, draw: cliff },
    Piece { jumps: &[Jump::Long, Jump::Duck, Jump::Long, Jump::Duck], runway: LONG_RUNWAY, width: 64, draw: ramparts },
    Piece { jumps: &[Jump::Strafe, Jump::Plain, Jump::Strafe], runway: 64, width: 64, draw: detour },
    Piece { jumps: &[Jump::Duck, Jump::Strafe, Jump::Plain], runway: 48, width: 48, draw: loft },
    Piece { jumps: &[Jump::ToLadder, Jump::FromLadder, Jump::Long], runway: 48, width: 48, draw: nest },
    Piece { jumps: &[Jump::Plain, Jump::ToLadder, Jump::FromLadder, Jump::Plain], runway: 48, width: 48, draw: watchtower },
];

// A long jump out of a gate
fn gate(sketch: &mut Sketch, rng: &mut dyn Rng) {
    let half = sketch.last().area.w() / 2;
    let (shift, rise) = (rng.range(-2, 2) * 8, rng.range(-3, 2) * 8);
    sketch.step(rng, Jump::Long, NORTH, (64, 64), shift, rise, Support::Nothing);

    let (inner, outer, over) = (half + 40, half + 72, 144);
    for x0 in [-outer, inner] {
        let post = sketch.put(Rect { x0, y0: -56, x1: x0 + outer - inner, y1: -24 }, -WALL_THICKNESS, over);
        (post.covered, post.to_floor) = (true, true);
    }
    sketch.put(Rect { x0: -outer, y0: -56, x1: outer, y1: -24 }, over, over + 24);
}

// A long jump down onto a narrow beam, and one more off the end of it
fn beam(sketch: &mut Sketch, rng: &mut dyn Rng) {
    let (width, length, shift) = (rng.range(4, 5) * 8, rng.range(6, 9) * 16, rng.range(-1, 1) * 8);
    let drop = rng.range(2, 6) * 8;
    sketch.step(rng, Jump::Long, NORTH, (width, length), shift, -drop, Support::Legs);
    sketch.stops[1].spare = [0; 4];
    let (shift, rise) = (rng.range(-3, 3) * 8, rng.range(1, 5) * 8);
    sketch.step(rng, Jump::Plain, NORTH, (64, 64), shift, rise, Support::Nothing);
}

// A jump onto a long and narrow runway, straight on or across, and a long jump off the end of it
fn runway(sketch: &mut Sketch, rng: &mut dyn Rng) {
    let (width, length, rise) = (rng.range(6, 7) * 8, rng.range(9, 11) * 16, rng.range(0, 4) * 8);
    let off_it = if rng.chance(0.5) {
        sketch.step(rng, Jump::Plain, NORTH, (width, length), 0, rise, Support::Legs);
        NORTH
    } else {
        sketch.step(rng, Jump::Plain, NORTH, (length, width), length / 2 - 32, rise, Support::Legs);
        EAST
    };
    let (shift, rise) = (rng.range(-2, 2) * 8, rng.range(-2, 1) * 8);
    sketch.step(rng, Jump::Long, off_it, (64, 64), shift, rise, Support::Nothing);
}

// Two long jumps with a corner in between
fn corner(sketch: &mut Sketch, rng: &mut dyn Rng) {
    let (shift, rise) = (rng.range(0, 2) * 8, rng.range(-2, 2) * 8);
    sketch.step(rng, Jump::Long, NORTH, (LONG_RUNWAY, LONG_RUNWAY), shift, rise, Support::Pillar);
    let has_deck = rng.chance(0.3);
    if has_deck {
        sketch.deck(EAST, 64);
    }
    // From a deck, it has to be too high to get up there
    let (shift, rise) = (rng.range(-2, 2) * 8, rng.range(if has_deck { 0 } else { -4 }, 1) * 8);
    sketch.step(rng, Jump::Long, EAST, (64, 64), shift, rise, Support::Nothing);
}

// Steps that are too high for a plain jump, and turn on the way up
fn stairs(sketch: &mut Sketch, rng: &mut dyn Rng) {
    let last = if rng.chance(0.5) { NORTH } else { SOUTH };
    let steps = rng.range(2, 3) as usize;
    for side in [NORTH, EAST, last].into_iter().take(steps) {
        let (size, shift, rise) = (rng.range(6, 8) * 8, rng.range(-2, 2) * 8, step_range(rng, (MIN_DUCK_RISE, 56), 4));
        sketch.step(rng, Jump::Duck, side, (size, size), shift, rise, Support::Pillar);
    }
}

// Up onto a high platform, and a long jump down from there
fn lookout(sketch: &mut Sketch, rng: &mut dyn Rng) {
    let (length, rise) = (rng.range(6, 7) * 16, step_range(rng, (MIN_DUCK_RISE, MAX_DUCK_RISE), 4));
    let (size, shift, off_it) = if rng.chance(0.5) { ((64, length), 0, NORTH) } else { ((length, 64), length / 2 - 32, EAST) };
    sketch.step(rng, Jump::Duck, NORTH, size, shift, rise, Support::Pillar);
    let (shift, drop) = (rng.range(-2, 2) * 8, rng.range(4, 9) * 8);
    sketch.step(rng, Jump::Long, off_it, (64, 64), shift, -drop, Support::Nothing);
}

// Around two walls, on different sides
fn zigzag(sketch: &mut Sketch, rng: &mut dyn Rng) {
    for mirrored in [false, true] {
        let length = rng.range(4, 5) * 16;
        sketch.strafe(rng, NORTH, mirrored, length);
    }
}

// Around a wall, and then up onto a platform behind it
fn hideout(sketch: &mut Sketch, rng: &mut dyn Rng) {
    sketch.strafe(rng, NORTH, false, 64);
    let (shift, rise) = (rng.range(3, 6) * 8, step_range(rng, (MIN_DUCK_RISE, 56), 4));
    sketch.step(rng, Jump::Duck, WEST, (64, 64), shift, rise, Support::Pillar);
}

// A ladder straight ahead, and a jump back over the platform you came from
fn switchback(sketch: &mut Sketch, rng: &mut dyn Rng) {
    let (half, gap, depth) = (rng.range(4, 6) * 8, rng.range(12, 17) * 8, rng.range(2, 3) * 16);
    let (rise, drop) = (rng.range(19, 23) * 8, step_range(rng, LADDER_DROP, 8));
    sketch.ladder(Rect { x0: -half, y0: gap, x1: half, y1: gap + LADDER_THICKNESS }, SOUTH, depth, rise + drop);
    let gap = sketch.ladder_gap(rng, drop);
    let area = beside(&sketch.last().area, SOUTH, 64, 64, rng.range(-2, 2) * 8, gap);
    sketch.land(Jump::FromLadder, SOUTH, area, -drop, Support::Nothing);
}

// A ladder on the side of a pillar ahead, and a jump off to the other side
fn chimney(sketch: &mut Sketch, rng: &mut dyn Rng) {
    let (across, gap, depth) = (rng.range(8, 11) * 8, rng.range(12, 17) * 8, rng.range(2, 4) * 16);
    let (rise, drop) = (rng.range(9, 14) * 8, step_range(rng, LADDER_DROP, 8));
    let face = sketch.last().area.x0;
    sketch.ladder(Rect { x0: face - LADDER_THICKNESS, y0: gap, x1: face, y1: gap + across }, EAST, depth, rise + drop);
    let gap = sketch.ladder_gap(rng, drop);
    let area = beside(&sketch.last().area, EAST, 64, 64, rng.range(-2, 2) * 8, gap);
    sketch.land(Jump::FromLadder, EAST, area, -drop, Support::Nothing);
}

// Up around a tall column in the middle, from corner to corner
fn column(sketch: &mut Sketch, rng: &mut dyn Rng) {
    let (size, half, away) = (rng.range(7, 8) * 8, 32, rng.range(21, 24) * 8);
    let steps = rng.range(2, 3) as usize;
    let middle = away - size / 2;
    for (x, y, side) in [(away, middle, EAST), (0, middle + away, NORTH), (-away, middle, WEST)].into_iter().take(steps) {
        // Three steps have to be too high to jump up from the first platform
        let rise = rng.range(if steps == 3 { 3 } else { 1 }, 4) * 8;
        let around = Rect::point(x, y).grown(size / 2);
        sketch.land(Jump::Plain, side, around, rise, Support::Pillar);
        // The jumps are diagonal, so the platforms can only grow away from the last one
        let stop = sketch.stops.len() - 1;
        sketch.stops[stop].spare = [0; 4];
        sketch.stops[stop].spare[side] = 48;
    }
    let top = sketch.last().top + 128;
    sketch.put(Rect::point(0, middle).grown(half), -WALL_THICKNESS, top).to_floor = true;
}

// Small platforms on posts, to the left and the right
fn stones(sketch: &mut Sketch, rng: &mut dyn Rng) {
    for i in 0..3 {
        let (size, shift, rise) = (rng.range(5, 6) * 8, rng.range(3, 7) * 8, rng.range(0, 4) * 8);
        sketch.step(rng, Jump::Plain, NORTH, (size, size), if i % 2 == 0 { shift } else { -2 * shift }, rise, Support::Pillar);
        // If it grew to the side, it could get closer to the last one
        let stop = sketch.stops.len() - 1;
        sketch.stops[stop].spare = [64, 0, 0, 0];
    }
}

// Two jumps down, to the left and the right
fn cascade(sketch: &mut Sketch, rng: &mut dyn Rng) {
    for side in [1, -1] {
        let (size, shift, drop) = (rng.range(6, 8) * 8, side * rng.range(3, 7) * 8, rng.range(4, 10) * 8);
        sketch.step(rng, Jump::Plain, NORTH, (size, size), shift, -drop, Support::Pillar);
    }
}

// Two long jumps straight on, with a deck below the edge of each, so they can be longer
fn trench(sketch: &mut Sketch, rng: &mut dyn Rng) {
    for along in [rng.range(6, 8) * 16, 64] {
        let (shift, rise) = (rng.range(-1, 1) * 8, rng.range(0, 1) * 8);
        let out = rng.range(3, 6) * 16;
        sketch.deck(NORTH, out);
        sketch.step(rng, Jump::Long, NORTH, (64, along), shift, rise, Support::Nothing);
    }
}

// Around a wall onto a runway, and a long jump off the end of it or off the side
fn wings(sketch: &mut Sketch, rng: &mut dyn Rng) {
    let length = rng.range(6, 7) * 16;
    sketch.strafe(rng, NORTH, false, length);
    if rng.chance(0.5) {
        sketch.deck(NORTH, 64);
    }
    let (shift, rise) = (rng.range(-2, 2) * 8, rng.range(0, 2) * 8);
    sketch.step(rng, Jump::Long, NORTH, (64, 64), shift, rise, Support::Nothing);
}

// Up, across, and a long jump over a deck
fn dock(sketch: &mut Sketch, rng: &mut dyn Rng) {
    let (shift, rise) = (rng.range(-2, 2) * 8, step_range(rng, (MIN_DUCK_RISE, MAX_DUCK_RISE), 4));
    sketch.step(rng, Jump::Duck, NORTH, (56, 56), shift, rise, Support::Pillar);
    let (length, shift, drop) = (rng.range(6, 8) * 16, -rng.range(1, 5) * 8, rng.range(0, 5) * 8);
    sketch.step(rng, Jump::Plain, EAST, (64, length), shift, -drop, Support::Legs);
    sketch.deck(EAST, rng.range(4, 8) * 16);
    let shift = rng.range(-2, 2) * 8;
    sketch.step(rng, Jump::Long, EAST, (64, 64), shift, 0, Support::Nothing);
}

// Once around a post, until it's above the platform where it started
fn spiral(sketch: &mut Sketch, rng: &mut dyn Rng) {
    let entry = sketch.last().area;
    for side in [NORTH, EAST, SOUTH, WEST] {
        let (jump, rise) = if side == EAST { (Jump::Plain, 40) } else { (Jump::Duck, 56) };
        let (size, shift) = (rng.range(6, 7) * 8, rng.range(-1, 1) * 8);
        sketch.step(rng, jump, side, (size, size), shift, rise, Support::Nothing);
    }
    let (first, second) = (sketch.stops[1].body.area, sketch.stops[2].body.area);
    let middle = Rect::point((first.x1 + second.x0) / 2, (entry.y1 + first.y0) / 2).grown(16);
    let top = sketch.last().top + 96;
    sketch.put(middle, -WALL_THICKNESS, top).to_floor = true;
}

// Up and down over a row of narrow walls
fn hurdles(sketch: &mut Sketch, rng: &mut dyn Rng) {
    for i in 0..4 {
        let (width, length, shift) = (rng.range(6, 9) * 16, rng.range(4, 5) * 8, rng.range(-2, 2) * 8);
        let (jump, rise) = if i % 2 == 0 { (Jump::Duck, step_range(rng, (MIN_DUCK_RISE, 56), 4)) } else { (Jump::Plain, -rng.range(2, 6) * 8) };
        sketch.step(rng, jump, NORTH, (width, length), shift, rise, Support::Pillar);
    }
}

// A bridge with the middle missing, or lying further down, and a tower next to the end of it
fn bridge(sketch: &mut Sketch, rng: &mut dyn Rng) {
    let (width, first, second) = (rng.range(5, 6) * 8, rng.range(7, 9) * 16, rng.range(5, 8) * 16);
    let rise = rng.range(-2, 3) * 8;
    sketch.step(rng, Jump::Plain, NORTH, (width, first), 0, rise, Support::Legs);
    if rng.chance(0.6) {
        let fallen = rng.range(5, 8) * 16;
        sketch.deck(NORTH, fallen);
    }
    sketch.step(rng, Jump::Long, NORTH, (width, second), 0, 0, Support::Legs);
    sketch.stops[2].spare = [0; 4];
    let rise = step_range(rng, (MIN_DUCK_RISE, 56), 4);
    sketch.step(rng, Jump::Duck, EAST, (56, 56), 32 - second / 2, rise, Support::Pillar);
}

// Down in three jumps, and the one in the middle is a long one
fn cliff(sketch: &mut Sketch, rng: &mut dyn Rng) {
    let (length, drop) = (rng.range(6, 7) * 16, rng.range(4, 9) * 8);
    sketch.step(rng, Jump::Plain, NORTH, (64, length), 0, -drop, Support::Pillar);
    let (shift, drop) = (rng.range(-2, 2) * 8, rng.range(2, 6) * 8);
    sketch.step(rng, Jump::Long, NORTH, (64, 64), shift, -drop, Support::Pillar);
    let (shift, drop) = (-rng.range(0, 4) * 8, rng.range(2, 6) * 8);
    sketch.step(rng, Jump::Plain, EAST, (56, 56), shift, -drop, Support::Pillar);
}

// There and back between high walls, and up at each end
fn ramparts(sketch: &mut Sketch, rng: &mut dyn Rng) {
    let rise = rng.range(1, 2) * 8;
    sketch.step(rng, Jump::Long, NORTH, (64, 64), 0, rise, Support::Pillar);
    // Everything together is too high to jump up from the first platform
    let rise = step_range(rng, (56, MAX_DUCK_RISE), 4);
    sketch.step(rng, Jump::Duck, EAST, (LONG_RUNWAY, 64), 0, rise, Support::Pillar);
    let (shift, rise) = (rng.range(-1, 1) * 8, rng.range(0, 1) * 8);
    sketch.step(rng, Jump::Long, SOUTH, (64, 64), shift, rise, Support::Pillar);
    let (shift, rise) = (rng.range(-2, 2) * 8, step_range(rng, (MIN_DUCK_RISE, 56), 4));
    sketch.step(rng, Jump::Duck, EAST, (56, 56), shift, rise, Support::Pillar);
}

// Around a wall, over to the side, and around another one
fn detour(sketch: &mut Sketch, rng: &mut dyn Rng) {
    sketch.strafe(rng, NORTH, true, 64);
    // Too high and too far away to get there without the first wall
    let (shift, rise) = (-rng.range(2, 5) * 8, rng.range(3, 5) * 8);
    sketch.step(rng, Jump::Plain, EAST, (64, 64), shift, rise, Support::Nothing);
    let mirrored = rng.chance(0.5);
    sketch.strafe(rng, NORTH, mirrored, 64);
}

// Up onto a tower, around a wall to the next one, and down from there
fn loft(sketch: &mut Sketch, rng: &mut dyn Rng) {
    let (shift, rise) = (rng.range(-2, 2) * 8, step_range(rng, (MIN_DUCK_RISE, MAX_DUCK_RISE), 4));
    sketch.step(rng, Jump::Duck, NORTH, (64, 64), shift, rise, Support::Pillar);
    let mirrored = rng.chance(0.5);
    sketch.strafe(rng, EAST, mirrored, 64);
    let (side, shift, drop) = (if rng.chance(0.5) { EAST } else { NORTH }, rng.range(2, 6) * 8, rng.range(3, 9) * 8);
    sketch.step(rng, Jump::Plain, side, (56, 56), shift, -drop, Support::Pillar);
}

// Up a ladder to a high runway, and a long jump down from it
fn nest(sketch: &mut Sketch, rng: &mut dyn Rng) {
    let (across, gap, depth) = (rng.range(8, 10) * 8, rng.range(12, 16) * 8, rng.range(2, 3) * 16);
    let (rise, drop) = (rng.range(9, 13) * 8, step_range(rng, LADDER_DROP, 8));
    let face = sketch.last().area.x0;
    sketch.ladder(Rect { x0: face - LADDER_THICKNESS, y0: gap, x1: face, y1: gap + across }, EAST, depth, rise + drop);
    let gap = sketch.ladder_gap(rng, drop);
    let area = beside(&sketch.last().area, EAST, 64, LONG_RUNWAY, 0, gap);
    sketch.land(Jump::FromLadder, EAST, area, -drop, Support::Legs);
    let (shift, drop) = (rng.range(-2, 2) * 8, rng.range(2, 8) * 8);
    sketch.step(rng, Jump::Long, EAST, (64, 64), shift, -drop, Support::Nothing);
}

// Over to a tower with a ladder, back above the platform before it, and down to the side
fn watchtower(sketch: &mut Sketch, rng: &mut dyn Rng) {
    let (shift, rise) = (rng.range(-3, 3) * 8, rng.range(-4, 2) * 8);
    sketch.step(rng, Jump::Plain, NORTH, (64, 64), shift, rise, Support::Pillar);
    let (gap, half) = (rng.range(12, 16) * 8, rng.range(4, 5) * 8);
    let (rise, drop) = (rng.range(19, 21) * 8, step_range(rng, LADDER_DROP, 8));
    let across = sketch.last().area;
    let middle = (across.x0 + across.x1) / 2;
    sketch.ladder(Rect { x0: middle - half, y0: across.y1 + gap, x1: middle + half, y1: across.y1 + gap + LADDER_THICKNESS }, SOUTH, 32, rise + drop);
    let gap = sketch.ladder_gap(rng, drop);
    let area = beside(&sketch.last().area, SOUTH, 64, 64, 0, gap);
    sketch.land(Jump::FromLadder, SOUTH, area, -drop, Support::Nothing);
    let (shift, drop) = (rng.range(2, 6) * 8, rng.range(7, 11) * 8);
    sketch.step(rng, Jump::Plain, EAST, (56, 56), shift, -drop, Support::Pillar);
}

#[cfg(test)]
mod tests {
    use std::sync::LazyLock;
    use super::*;
    use kz_map_il::map_il::MapIL;
    use crate::jump_generators::jump_generator::MapRules;
    use crate::map_il_generator::MapGenerator;
    use crate::rng::SplitMix64;
    use crate::segment::SegmentPoint;
    use crate::settings::{InputFlags, InputSettings, MapType};

    const SEEDS: u64 = 40;
    const PLAYER: i32 = 32;
    const STANDING: i32 = 72;
    // A standing player who jumps
    const HEADROOM: i32 = 117;

    // A finished room, read back from the blocks in its map
    struct Room {
        name: String,
        length: Length,
        inner: Rect,
        floor: i32,
        sky: i32,
        start: Point,
        exit: Point,
        platforms: Vec<Body>,
        structures: Vec<Body>,
        // The solid part, the part that can be climbed, and the way it faces
        ladders: Vec<(Body, Body, Direction)>,
        route: Vec<Leg>,
    }

    #[derive(Debug, Clone, Copy, PartialEq)]
    struct Leg {
        jump: Jump,
        from: Body,
        to: Body,
        wall: Option<Body>,
    }

    impl Leg {
        fn rise(&self) -> i32 {
            self.to.top - self.from.top
        }

        fn difficulty(&self) -> f64 {
            difficulty_of(&self.from.area, &self.to.area, self.rise())
        }

        // How far it is down to the highest thing in the 32 units past the edge, for every part of the edge
        fn drops(&self, solids: &[Body], floor: i32) -> Vec<i32> {
            let (from, to) = (self.from.area, self.to.area);
            let mut drops = vec![];
            let strips = [
                (to.y0 >= from.y1, Rect { y0: from.y1, y1: from.y1 + 32, ..from }, true),
                (to.y1 <= from.y0, Rect { y0: from.y0 - 32, y1: from.y0, ..from }, true),
                (to.x0 >= from.x1, Rect { x0: from.x1, x1: from.x1 + 32, ..from }, false),
                (to.x1 <= from.x0, Rect { x0: from.x0 - 32, x1: from.x0, ..from }, false),
            ];
            for (_, strip, along_x) in strips.into_iter().filter(|(is_past, _, _)| *is_past) {
                let below: Vec<&Body> = solids.iter().filter(|body| body.top <= self.from.top && overlap(&body.area, &strip)).collect();
                let part = |start: i32| if along_x { Rect { x0: start, x1: start + 1, ..strip } } else { Rect { y0: start, y1: start + 1, ..strip } };
                let (start, end) = if along_x { (strip.x0, strip.x1) } else { (strip.y0, strip.y1) };
                drops.extend((start..end).map(|start| {
                    self.from.top - below.iter().filter(|body| overlap(&body.area, &part(start))).map(|body| body.top).max().unwrap_or(floor)
                }));
            }
            drops
        }

        // The lowest and the highest, depending on where the player jumps off
        fn skills(&self, solids: &[Body], floor: i32) -> (f64, f64) {
            let drops = self.drops(solids, floor);
            let skill = |drop: Option<&i32>| self.difficulty() + if drop.is_some_and(|&drop| drop >= 70) { 10.0 } else { 0.0 };
            (skill(drops.iter().min()), skill(drops.iter().max()))
        }
    }

    fn body(block: &Block) -> Body {
        let Point { x, y, z } = block.origin;
        let Dimension { w, h, d } = block.size;
        Body { area: Rect { x0: x, y0: y, x1: x + w, y1: y + h }, bottom: z, top: z + d }
    }

    // The rule from the KZ room this is made for: how long a flat, straight jump would be that's equally hard
    fn difficulty_of(a: &Rect, b: &Rect, rise: i32) -> f64 {
        let time = |rise: i32| (268.328 + (72000.0 - 1600.0 * (rise - 18) as f64).sqrt()) / 800.0;
        let dx = (b.x0 - a.x1).max(a.x0 - b.x1).max(0) as f64;
        let dy = (b.y0 - a.y1).max(a.y0 - b.y1).max(0) as f64;
        // Too high to get onto at all
        if rise > 63 {
            return f64::INFINITY;
        }
        32.0 + (dx - 32.0).max(0.0).hypot((dy - 32.0).max(0.0)) * time(0) / time(rise)
    }

    fn reach_from_ladder(drop: i32) -> f64 {
        270.0 * (2.0 * (drop + 18).max(0) as f64 / 800.0).sqrt() + 32.0
    }

    fn try_room(length: Length, seed: u64, size: SegmentDimension) -> Result<(Segment, MapIL, Point), String> {
        let settings = InputSettings::new(GameType::CS16, MapType::Simple, 0, 1, 1 << InputFlags::EmbedTextures as u32).unwrap();
        let mut map_il = MapIL::default();
        let corner = SegmentPoint { x: seed as i32 % 3 - 2, y: -1, z: 1 };
        let segment = MapGenerator::new(settings, seed, String::new()).generate_segment(&mut map_il, corner, size, length as usize);
        let mut ctx = JumpContext {
            rng: &mut SplitMix64::new(seed),
            map_il: &mut map_il,
            jump_rules: &JumpRules::cs16(),
            map_rules: &MapRules::cs16(),
            segments: &mut vec![],
            segment_index: length as usize,
        };
        let exit = ChunksGenerator.generate_jumps(&mut ctx, segment)?.convert(segment);
        Ok((segment, map_il, exit))
    }

    fn make_room(length: Length, seed: u64) -> Room {
        let name = format!("{length:?}, seed {seed}");
        let (segment, map_il, exit) = try_room(length, seed, ChunksGenerator.room(GameType::CS16, length)).unwrap_or_else(|e| panic!("{name}: {e}"));
        let group_id = segment.index.to_string();
        assert!(map_il.jump_blocks.iter().chain(map_il.ladders.iter().map(|ladder| &ladder.block)).all(|block| block.group_id == group_id));
        read_room(name, length, &segment, &map_il, exit)
    }

    fn read_room(name: String, length: Length, segment: &Segment, map_il: &MapIL, exit: Point) -> Room {
        let group_id = segment.index.to_string();
        let find = |block_type| map_il.blocks.iter().find(|b| b.group_id == group_id && b.block_type == block_type).map(body).unwrap();
        let of_type = |block_type| map_il.jump_blocks.iter().filter(|b| b.group_id == group_id && b.block_type == block_type).map(body).collect::<Vec<Body>>();
        let (floor, sky) = (find(BlockType::Floor), find(BlockType::Sky));
        let mut room = Room {
            name,
            length,
            inner: floor.area,
            floor: floor.top,
            sky: sky.bottom,
            start: ChunksGenerator.start(*segment).0,
            exit,
            platforms: of_type(BlockType::Jump),
            structures: of_type(BlockType::Structure),
            ladders: map_il.ladders.iter().filter(|l| l.block.group_id == group_id).map(|l| (body(&l.block), body(&l.climbable()), l.direction)).collect(),
            route: vec![],
        };
        room.route = room.find_route();
        room
    }

    impl Room {
        // Every platform leads to the next one, straight or over a ladder
        fn find_route(&self) -> Vec<Leg> {
            let floor = Body { area: self.inner, bottom: self.floor - WALL_THICKNESS, top: self.floor };
            let solids = self.solids();
            let mut route = vec![Leg { jump: Jump::First, from: floor, to: self.platforms[0], wall: None }];
            for pair in self.platforms.windows(2) {
                let (from, to) = (pair[0], pair[1]);
                let wall = self.structures.iter().copied().find(|wall| in_the_way(&from, &to, wall));
                let direct = Leg { jump: Jump::Plain, from, to, wall };
                if direct.difficulty() <= 245.0 {
                    let jump = match () {
                        _ if wall.is_some() => Jump::Strafe,
                        _ if direct.skills(&solids, self.floor).0 >= 214.9 => Jump::Long,
                        _ if direct.rise() >= 48 => Jump::Duck,
                        _ => Jump::Plain,
                    };
                    route.push(Leg { jump, ..direct });
                    continue;
                }
                let leads_on = |ladder: &&Body| {
                    let part = ladder.area.gap(&to.area) / reach_from_ladder(ladder.top - to.top);
                    (0.7..1.0).contains(&part) && difficulty_of(&from.area, &ladder.area, (ladder.bottom - from.top).max(0)) < 215.0
                };
                let ladder = self.ladders.iter().map(|(_, climbable, _)| climbable).find(leads_on);
                let ladder = *ladder.unwrap_or_else(|| panic!("{}: there's no way from {from:?} to {to:?}", self.name));
                route.push(Leg { jump: Jump::ToLadder, from, to: ladder, wall: None });
                route.push(Leg { jump: Jump::FromLadder, from: ladder, to, wall: None });
            }
            route
        }

        fn legs(&self, jump: Jump) -> impl Iterator<Item = &Leg> {
            self.route.iter().filter(move |leg| leg.jump == jump)
        }

        fn skills(&self, leg: &Leg) -> (f64, f64) {
            leg.skills(&self.solids(), self.floor)
        }

        fn solids(&self) -> Vec<Body> {
            self.platforms.iter().chain(&self.structures).chain(self.ladders.iter().map(|(block, _, _)| block)).copied().collect()
        }

        // The pillar that a ladder is on
        fn pillar(&self, climbable: &Body) -> Vec<Body> {
            let (block, _, _) = self.ladders.iter().find(|(_, other, _)| other == climbable).unwrap();
            self.solids().into_iter().filter(|body| body.area == block.area).collect()
        }

        // The ladders are thin, so the player is never really in them
        fn is_ladder(&self, body: &Body) -> bool {
            self.ladders.iter().any(|(_, climbable, _)| climbable == body)
        }
    }

    // Made once for all the tests, because it's the slow part
    static ROOMS: LazyLock<Vec<Room>> = LazyLock::new(|| {
        std::thread::scope(|scope| {
            let makers: Vec<_> = Length::ALL.into_iter().flat_map(|length| (0..SEEDS).step_by(SEEDS as usize / 4).map(move |first| (length, first)))
                .map(|(length, first)| scope.spawn(move || (first..first + SEEDS / 4).map(|seed| make_room(length, seed)).collect::<Vec<Room>>()))
                .collect();
            makers.into_iter().flat_map(|maker| maker.join().unwrap()).collect()
        })
    });

    fn check_rooms(check: impl Fn(&Room) + Sync) {
        std::thread::scope(|scope| {
            for rooms in ROOMS.chunks(SEEDS as usize) {
                let check = &check;
                scope.spawn(move || rooms.iter().for_each(check));
            }
        });
    }

    type Spot = (f64, f64);

    fn spots(area: &Rect) -> Vec<Spot> {
        let across = |low: i32, high: i32| [low as f64, (low + high) as f64 / 2.0, high as f64];
        across(area.x0, area.x1).into_iter().flat_map(|x| across(area.y0, area.y1).map(|y| (x, y))).collect()
    }

    // Every straight line for the middle of a player, who can hang over the edges with half their width
    fn lines(from: &Rect, to: &Rect) -> Vec<(Spot, Spot)> {
        lines_between(&from.grown(PLAYER / 2), &to.grown(PLAYER / 2))
    }

    fn lines_between(from: &Rect, to: &Rect) -> Vec<(Spot, Spot)> {
        let ends = spots(to);
        spots(from).into_iter().flat_map(|start| ends.iter().map(move |&end| (start, end))).collect()
    }

    fn line_hits((start, end): (Spot, Spot), area: &Rect) -> bool {
        let half = PLAYER as f64 / 2.0;
        (0..=60).any(|step| {
            let t = step as f64 / 60.0;
            let (x, y) = (start.0 + (end.0 - start.0) * t, start.1 + (end.1 - start.1) * t);
            x + half > area.x0 as f64 && x - half < area.x1 as f64 && y + half > area.y0 as f64 && y - half < area.y1 as f64
        })
    }

    // Whether a player on some straight line between these touches it, somewhere between their feet and their head
    fn in_the_way(from: &Body, to: &Body, other: &Body) -> bool {
        in_a_jump(from, to, (from.top.min(to.top), from.top.max(to.top) + HEADROOM), other)
    }

    fn in_the_way_of(leg: &Leg, other: &Body) -> bool {
        let heights = match leg.jump {
            // You get onto a ladder at about the height you jump from, and there's no lift when you jump off it
            Jump::ToLadder => (leg.from.top, leg.from.top + HEADROOM),
            Jump::FromLadder => (leg.to.top, (leg.from.top + STANDING).max(leg.to.top + HEADROOM)),
            _ => return in_the_way(&leg.from, &leg.to, other),
        };
        in_a_jump(&leg.from, &leg.to, heights, other)
    }

    fn in_a_jump(from: &Body, to: &Body, (low, high): (i32, i32), other: &Body) -> bool {
        // Nobody gets further to the side than this
        let around = Rect {
            x0: from.area.x0.min(to.area.x0), y0: from.area.y0.min(to.area.y0),
            x1: from.area.x1.max(to.area.x1), y1: from.area.y1.max(to.area.y1),
        };
        other.top > low && other.bottom < high && overlap(&around.grown(PLAYER), &other.area)
            && lines(&from.area, &to.area).into_iter().any(|line| line_hits(line, &other.area))
    }

    #[test]
    fn rooms_have_every_kind_of_jump() {
        check_rooms(|room| {
            let hard = |low: f64| room.legs(Jump::Long).filter(|leg| room.skills(leg).1 >= low).count();
            assert!(hard(225.0) >= 1 && hard(235.001) <= 1, "{}", room.name);
            let (jumps, longs, ducks, strafes, ladders) = match room.length {
                Length::Min => (10..=14, 2, 1, 1, 1),
                Length::Medium => (30..=36, 5, 3, 3, 2),
                Length::Long => (46..=54, 8, 5, 5, 3),
            };
            assert!(jumps.contains(&room.route.len()), "{} has {} jumps", room.name, room.route.len());
            let half = room.route.len() / 2;
            let halves = [&room.route[..=half], &room.route[half..]];
            for (jump, wanted) in [(Jump::Long, longs), (Jump::Duck, ducks), (Jump::Strafe, strafes), (Jump::FromLadder, ladders)] {
                assert!(room.legs(jump).count() >= wanted, "{} has only {} of {jump:?}", room.name, room.legs(jump).count());
                assert!(room.length == Length::Min || halves.iter().all(|half| half.iter().any(|leg| leg.jump == jump)), "{}: {jump:?} is only in one half", room.name);
            }
            assert!(!room.route.windows(4).any(|legs| legs.iter().all(|leg| leg.jump == legs[0].jump)), "{}: four of the same kind in a row", room.name);
        });
    }

    #[test]
    fn every_jump_is_as_hard_as_it_should_be() {
        check_rooms(|room| {
            for leg in &room.route {
                let (difficulty, rise) = (leg.difficulty(), leg.rise());
                let (easiest, hardest) = room.skills(leg);
                let is_within = |low: f64, high: f64| easiest >= low && hardest <= high;
                let allowed = match leg.jump {
                    Jump::First => rise < 63,
                    Jump::Plain => is_within(160.0, 215.0) && rise < 48,
                    Jump::Long => is_within(215.0, 240.0) && rise < 48,
                    Jump::Duck => is_within(170.0, 215.0) && (48..=60).contains(&rise),
                    Jump::Strafe => {
                        let to_gap = leg.from.area.gap(&leg.to.area) - difficulty;
                        is_within(144.0 - to_gap, 176.0 - to_gap) && rise == 0
                    }
                    Jump::ToLadder => (60.0..=215.0).contains(&difficulty_of(&leg.from.area, &leg.to.area, (leg.to.bottom - leg.from.top).max(0))),
                    // From the ladder itself, and from the wall behind it
                    Jump::FromLadder => (64..=128).contains(&-rise)
                        && [0.0, 4.0].iter().all(|behind| (0.78..=0.88).contains(&((leg.from.area.gap(&leg.to.area) + behind) / reach_from_ladder(-rise)))),
                };
                assert!(allowed, "{}: difficulty {difficulty} and rise {rise} for {leg:?}", room.name);
                assert!(leg.jump == Jump::FromLadder || rise >= -96, "{}: a drop of {rise} hurts", room.name);
                assert!(leg.to.top <= room.floor + if room.is_ladder(&leg.to) { 620 } else { 550 }, "{}: {:?} is too high", room.name, leg.to);
            }
        });
    }

    #[test]
    fn there_is_space_to_run_and_to_land() {
        check_rooms(|room| {
            assert!(room.platforms.iter().all(|platform| platform.area.w() >= 32 && platform.area.h() >= 32), "{}", room.name);
            for Leg { from, to, .. } in room.legs(Jump::Long) {
                let along_x = to.area.x0 >= from.area.x1 || to.area.x1 <= from.area.x0;
                let along_y = to.area.y0 >= from.area.y1 || to.area.y1 <= from.area.y0;
                assert!(along_x != along_y, "{} has a diagonal long jump", room.name);
                let sideways = if along_x { from.area.y1.min(to.area.y1) - from.area.y0.max(to.area.y0) } else { from.area.x1.min(to.area.x1) - from.area.x0.max(to.area.x0) };
                assert!(sideways >= 32, "{}: a long jump isn't straight, {from:?} to {to:?}", room.name);
                let (runway, landing) = if along_x { (from.area.w(), to.area.w()) } else { (from.area.h(), to.area.h()) };
                assert!(runway >= 96 && landing >= 48, "{}: {runway} to run and {landing} to land", room.name);
            }
            // Smaller platforms don't give enough speed for the hardest plain jumps
            for leg in room.legs(Jump::Plain).chain(room.legs(Jump::Duck)) {
                let (runway, time) = (leg.from.area.w().min(leg.from.area.h()) + PLAYER, (room.skills(leg).1 - 32.0) / 0.7323);
                assert!(time <= super::super::jump_physics::run_up_speed(&JumpRules::cs16(), runway as f64 - 4.0), "{}: {leg:?}", room.name);
            }
        });
    }

    #[test]
    fn strafe_walls_block_every_straight_line() {
        check_rooms(|room| {
            for leg in room.legs(Jump::Strafe) {
                let (from, to, wall) = (leg.from, leg.to, leg.wall.unwrap());
                // The walls of the room are in the way of the player too
                let [start, end] = [from, to].map(|body| cut_off(&body.area.grown(PLAYER / 2), &room.inner.grown(-PLAYER / 2)));
                assert!(lines_between(&start, &end).into_iter().all(|line| line_hits(line, &wall.area)), "{}: {leg:?}", room.name);
                assert!(wall.top >= from.top.max(to.top) + 112 && wall.bottom <= from.top.min(to.top) - WALL_THICKNESS, "{}", room.name);

                // Turned so that the jump is along y, and the open side is where x is higher
                let along_x = to.area.y0 < from.area.y1 && from.area.y0 < to.area.y1;
                let turned = |area: Rect| if along_x { Rect { x0: area.y0, y0: area.x0, x1: area.y1, y1: area.x1 } } else { area };
                let (a, b, w) = (turned(from.area), turned(to.area), turned(wall.area));
                let is_open = |sticks_out: [i32; 2], to_the_wall: i32| to_the_wall >= PLAYER && sticks_out.iter().all(|out| (8..=24).contains(out));
                let (right, left) = ([a, b].map(|area| w.x1 - area.x1), [a, b].map(|area| area.x0 - w.x0));
                let is_right = is_open(right, turned(room.inner).x1 - w.x1);
                assert!(is_right != is_open(left, w.x0 - turned(room.inner).x0), "{}: {right:?} {left:?}", room.name);

                // The other way around it is too far, or too narrow
                let (closed, to_the_wall) = if is_right { (left, w.x0 - turned(room.inner).x0) } else { (right, turned(room.inner).x1 - w.x1) };
                assert!(closed.iter().all(|&out| out >= 112) || to_the_wall < PLAYER, "{}: {closed:?}, {to_the_wall}", room.name);

                let (y0, y1) = (a.y0.min(b.y0), a.y1.max(b.y1));
                let beside = if is_right { Rect { x0: w.x1, y0, x1: w.x1 + 64, y1 } } else { Rect { x0: w.x0 - 64, y0, x1: w.x0, y1 } };
                assert!(turned(room.inner).contains(&beside), "{}", room.name);
                let is_free = |body: &Body| !overlap(&turned(body.area), &beside) || body.top <= from.top || body.bottom >= from.top + HEADROOM;
                assert!(room.solids().iter().all(is_free), "{}: something is beside the wall of {leg:?}", room.name);

                let sticks_out = if is_right { right[0] } else { left[0] };
                let is_slowed = room.skills(leg).1 > leg.difficulty();
                assert!(turning_jump_lands(a.w(), a.h(), a.gap(&b) as i32, sticks_out, is_slowed), "{}: a turn doesn't get around {leg:?}", room.name);
            }
        });
    }

    // Jumps off a corner of the platform, and turns back while strafing. Tries a few angles and turning speeds.
    fn turning_jump_lands(width: i32, length: i32, gap: i32, sticks_out: i32, is_slowed: bool) -> bool {
        let rules = JumpRules::cs16();
        let tick = 1.0 / rules.tick_rate;
        let [width, length, gap, sticks_out] = [width, length, gap, sticks_out].map(|v| v as f64);
        // About ten units of distance in the time that a jump takes
        let lost = if is_slowed { 14.0 } else { 0.0 };
        let half = rules.player_width as f64 / 2.0;
        let (near, far) = ((gap - WALL_THICKNESS as f64) / 2.0 - half, (gap + WALL_THICKNESS as f64) / 2.0 + half);
        // `out` is how far the middle of the player is past the side of the platforms, `along` how far past the edge
        [90.0_f64, 120.0, 150.0].iter().any(|turn| (0..90).step_by(3).any(|degrees| {
            let mut direction = (degrees as f64).to_radians();
            let speed = super::super::jump_physics::run_up_speed(&rules, (length / direction.cos()).min(width / direction.sin())) - lost;
            let (mut out, mut along) = (half - 1.0, half - 1.0);
            let mut velocity = (speed * direction.sin(), speed * direction.cos());
            let (mut height, mut climb) = (0.0, rules.jump_speed - rules.gravity * tick / 2.0);
            loop {
                direction -= turn.to_radians() * tick;
                let sideways = (-direction.cos(), direction.sin());
                let missing = rules.air_max_wish_speed - (velocity.0 * sideways.0 + velocity.1 * sideways.1);
                let push = (rules.air_accelerate * rules.max_speed * tick).min(missing).max(0.0);
                velocity = (velocity.0 + push * sideways.0, velocity.1 + push * sideways.1);
                out += velocity.0 * tick;
                along += velocity.1 * tick;
                height += climb * tick;
                climb -= rules.gravity * tick;
                if (along > near && along < far && out < sticks_out + half) || out + half > sticks_out + 64.0 {
                    return false;
                }
                if climb < 0.0 && height <= 0.0 {
                    return along >= gap - half && out <= half;
                }
            }
        }))
    }

    #[test]
    fn ladders_can_only_be_used_as_ladders() {
        check_rooms(|room| {
            assert_eq!(room.legs(Jump::ToLadder).count(), room.ladders.len(), "{}", room.name);
            for (block, climbable, direction) in &room.ladders {
                let Rect { x0, y0, x1, y1 } = climbable.area;
                assert!(climbable.bottom >= room.floor + 128, "{}", room.name);
                assert!(climbable.top + STANDING <= room.sky, "{}: no space to climb to the top", room.name);
                let goes_on = |body: &Body| body.area == block.area && body.bottom == block.top && body.top == room.sky;
                assert!(room.structures.iter().any(goes_on), "{}: you can stand on a ladder", room.name);

                // You're pushed straight away from it, so the platform is in front of it
                let to = room.route.iter().find(|leg| leg.from == *climbable).unwrap().to.area;
                let (in_front, width) = match direction {
                    Direction::North => (to.y0 > y1 && to.x0 < x1 && x0 < to.x1, x1 - x0),
                    Direction::South => (to.y1 < y0 && to.x0 < x1 && x0 < to.x1, x1 - x0),
                    Direction::East => (to.x0 > x1 && to.y0 < y1 && y0 < to.y1, y1 - y0),
                    _ => (to.x1 < x0 && to.y0 < y1 && y0 < to.y1, y1 - y0),
                };
                assert!(in_front && width >= 64, "{}: {climbable:?} {to:?}", room.name);
            }
        });
    }

    #[test]
    fn no_jump_can_be_skipped() {
        check_rooms(|room| {
            // Jumping up from a ladder isn't possible, but a good strafe gets you further
            let reaches = |from: &Body, area: &Rect, top: i32| {
                if room.is_ladder(from) {
                    let feet = [(area.x0 - from.area.x1).max(from.area.x0 - area.x1), (area.y0 - from.area.y1).max(from.area.y0 - area.y1)];
                    let [dx, dy] = feet.map(|gap| (gap - PLAYER).max(0) as f64);
                    return dx.hypot(dy) <= 1.15 * (reach_from_ladder(from.top - top) - 32.0);
                }
                difficulty_of(&from.area, area, top - from.top) <= 250.0
            };
            // A head is enough to grab a ladder
            let height = |to: &Body| if room.is_ladder(to) { to.bottom - STANDING } else { to.top };

            for (i, leg) in room.route.iter().enumerate().skip(1) {
                for later in &room.route[i + 1..] {
                    assert!(!reaches(&leg.from, &later.to.area, height(&later.to)), "{}: from {:?} to {:?}", room.name, leg.from, later.to);
                }
                assert!(room.is_ladder(&leg.to) || leg.to.top > room.floor + 64, "{}: {:?} can be reached from the floor", room.name, leg.to);
            }

            // Someone can get onto a deck below a jump, but not any further than from where they jumped
            let mut stops = vec![room.route[0].from];
            stops.extend(room.route.iter().map(|leg| leg.to));
            let ledges: Vec<&Body> = room.structures.iter().filter(|structure| structure.top < room.sky && !is_covered(room, structure)).collect();
            let gets_onto = |stop: usize, ledge: &Body| if stop == 0 { ledge.top <= room.floor + 64 } else { reaches(&stops[stop], &ledge.area, ledge.top) };
            let mut first: Vec<usize> = ledges.iter().map(|ledge| (0..stops.len()).find(|&stop| gets_onto(stop, ledge)).unwrap_or(stops.len())).collect();
            for _ in &ledges {
                for (from, other) in (0..ledges.len()).flat_map(|from| (0..ledges.len()).map(move |other| (from, other))) {
                    if first[from] < first[other] && reaches(ledges[from], &ledges[other].area, ledges[other].top) {
                        first[other] = first[from];
                    }
                }
            }
            for (ledge, first) in ledges.iter().zip(first) {
                for later in stops.iter().skip(first + 1) {
                    assert!(!reaches(ledge, &later.area, height(later)), "{}: from {ledge:?} to {later:?}", room.name);
                }
            }
        });
    }

    // Whether something is right on top of all of it
    fn is_covered(room: &Room, structure: &Body) -> bool {
        room.solids().iter().any(|body| body.bottom == structure.top && body.area.contains(&structure.area))
    }

    #[test]
    fn nothing_is_in_the_way() {
        check_rooms(|room| {
            let solids = room.solids();
            for (i, body) in solids.iter().enumerate() {
                assert!(room.inner.grown(-WALL_CLEARANCE).contains(&body.area) && body.bottom >= room.floor && body.top <= room.sky, "{}: {body:?}", room.name);
                assert!(body.bottom < body.top && body.area.w() > 0 && body.area.h() > 0);
                assert!(!solids[..i].iter().any(|other| other.overlaps(body)), "{}: {body:?} overlaps", room.name);
            }
            for platform in &room.platforms {
                let above = Body { bottom: platform.top, top: platform.top + HEADROOM, ..*platform };
                assert!(above.top <= room.sky && !solids.iter().any(|other| other.overlaps(&above)), "{}: no space above {platform:?}", room.name);
            }

            for leg in &room.route {
                // On the floor, only the way from the start has to be free
                let start = Rect::point(room.start.x, room.start.y).grown(START_SIDE / 2);
                let from = if leg.jump == Jump::First { Body { area: start, ..leg.from } } else { leg.from };
                let mut own = vec![from, leg.to];
                own.extend(leg.wall);
                for climbable in [leg.from, leg.to].iter().filter(|body| room.is_ladder(body)) {
                    own.extend(room.pillar(climbable));
                }
                let others = || solids.iter().filter(|body| !own.contains(body));
                assert!(leg.wall.is_none() || leg.jump == Jump::Strafe);
                if let Some(other) = others().find(|other| in_the_way_of(&Leg { from, ..*leg }, other)) {
                    panic!("{}: {other:?} is in the way of {leg:?}", room.name);
                }
                if leg.jump == Jump::ToLadder {
                    let climb = Body { area: leg.to.area.grown(PLAYER), bottom: leg.to.bottom, top: leg.to.top + STANDING };
                    assert!(!others().any(|other| other.overlaps(&climb)), "{}: something is in front of a ladder", room.name);
                }
            }
        });
    }

    #[test]
    fn the_course_goes_from_the_start_to_the_teleporter() {
        check_rooms(|room| {
            let start = Body { area: Rect::point(room.start.x, room.start.y).grown(START_SIDE / 2), bottom: room.floor, top: room.sky };
            assert!(!room.solids().iter().any(|body| body.overlaps(&start)), "{}: the start isn't free", room.name);

            let last = room.platforms[room.platforms.len() - 1];
            let Rect { x0, y0, x1, y1 } = last.area;
            assert_eq!(room.exit, Point { x: (x0 + x1) / 2, y: (y0 + y1) / 2, z: last.top }, "{}", room.name);
            assert!(x1 - x0 >= 64 && y1 - y0 >= 64, "{}: the end is too small", room.name);

            // Nobody touches the teleporter on the way
            let trigger = Body { area: Rect::point(room.exit.x, room.exit.y).grown(24), bottom: last.top, top: last.top + STANDING };
            for leg in &room.route[1..room.route.len() - 1] {
                assert!(!in_the_way_of(leg, &trigger), "{}: {leg:?} goes through the teleporter", room.name);
            }
        });
    }

    #[test]
    fn a_seed_always_gives_the_same_room() {
        for length in Length::ALL {
            let size = ChunksGenerator.room(GameType::CS16, length);
            let make = |seed| try_room(length, seed, size).map(|(_, map_il, _)| map_il).unwrap();
            assert_eq!(make(7), make(7));
            assert_ne!(make(7), make(8));
        }
    }

    #[test]
    fn a_room_that_is_too_small_is_an_error() {
        let error = try_room(Length::Medium, 1, SegmentDimension { w: 1, h: 1, d: 1 }).err();
        assert_eq!(error, Some("ChunksGenerator found no way to join its pieces in room 1".to_string()));
    }

    #[test]
    fn every_piece_is_used_but_not_too_often() {
        let pieces_in = |length: Length| {
            let settings = InputSettings::new(GameType::CS16, MapType::Simple, 0, 1, 1 << InputFlags::EmbedTextures as u32).unwrap();
            let size = ChunksGenerator.room(GameType::CS16, length);
            let segment = MapGenerator::new(settings, 0, String::new()).generate_segment(&mut MapIL::default(), SegmentPoint { x: 0, y: 0, z: 0 }, size, 0);
            let rules = JumpRules::cs16();
            let course = Course::new(&segment, &rules);
            (0..25).map(|seed| {
                let mut rng = SplitMix64::new(seed);
                (0..ATTEMPTS).find_map(|_| course.build(&mut rng)).unwrap().pieces
            }).collect::<Vec<Vec<usize>>>()
        };
        let rooms: Vec<Vec<usize>> = std::thread::scope(|scope| {
            let makers = Length::ALL.map(|length| scope.spawn(move || pieces_in(length)));
            makers.into_iter().flat_map(|maker| maker.join().unwrap()).collect()
        });
        for pieces in &rooms {
            assert!(pieces.windows(2).all(|pair| pair[0] != pair[1]), "the same piece twice in a row: {pieces:?}");
            assert!(pieces.iter().all(|piece| pieces.iter().filter(|other| *other == piece).count() <= 2), "the same piece three times: {pieces:?}");
        }
        let uses: Vec<usize> = (0..PIECES.len()).map(|piece| rooms.iter().flatten().filter(|&&used| used == piece).count()).collect();
        assert!(uses.iter().all(|&uses| uses >= 4), "{uses:?}");
    }

    #[test]
    fn full_maps_fit_the_world() {
        let flags = InputFlags::ALL.iter().map(|flag| 1 << *flag as u32).sum();
        std::thread::scope(|scope| {
            for length in Length::ALL {
                scope.spawn(move || {
                    for seed in 100..105 {
                        let mut settings = InputSettings::new(GameType::CS16, MapType::Simple, 0, GameType::CS16.max_jump_segments(length), flags).unwrap();
                        settings.set_length(length);
                        if let Err(e) = MapGenerator::new(settings, seed, settings.to_base64()).generate_map() {
                            panic!("{length:?}, seed {seed}: {e}");
                        }
                    }
                });
            }
        });
    }
}
