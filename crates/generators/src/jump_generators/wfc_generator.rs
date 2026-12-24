use std::collections::VecDeque;
use std::sync::OnceLock;
use kz_map_il::geometry::{Dimension, Point};
use kz_map_il::map_il::{Block, BlockType, Direction, Ladder};
use crate::map_il_generator::{WALL_THICKNESS, ZONE_SIDE};
use crate::rng::Rng;
use crate::segment::{IntraSegmentPoint, Segment, SegmentDimension};
use crate::settings::{GameType, Length};
use super::jump_generator::{JumpContext, JumpGenerator, JumpRules};
use super::jump_physics::{air_time, sweep_hits, Rect};

// The room is a grid of cells, and most jumps go two cells far. This size puts such a jump right in the middle of the
// difficulties below, for blocks in the middle of their cells.
const CELL: i32 = 136;
// A jump up goes one layer up, and a duck jump two
const LAYER: i32 = 28;
// The highest block is about 550 above the floor, so a fall can be survived
const LAYERS: i32 = 19;
const FIRST_TOP: i32 = 44;
const HALF_BLOCK: i32 = 32;
const THICKNESS: i32 = 16;
const WALL_CLEARANCE: i32 = 16;
const STEP: i32 = 4;
const MAX_SIZE: i32 = 136;
const ACROSS: i32 = 8;

// How far the middle of a block can be from the middle of its cell, and its top from that of its layer
const DRIFT: i32 = 72;
// How much closer than their cells the blocks of a slanted jump are, across from it
const SLANT: i32 = 26;
const TOP_DRIFT: i32 = 4;

// The ground slows players down near an edge that's this far above whatever is below it, which costs them this much
// distance. The difficulties below include that.
const HIGH: i32 = 70;
const EDGE_FRICTION: f64 = 10.0;
// Blocks this much higher can't be jumped onto, so an edge that far above something is close to the ground but still safe
const TOO_HIGH: i32 = 64;

// Everything a player could make, also with a perfect long jump
const REACHABLE: f64 = 250.0;
const LADDER_REACHABLE: f64 = 1.1;
const LADDER_PUSH: f64 = 270.0;

const PLAIN: (f64, f64) = (162.0, 214.0);
const DUCK: (f64, f64) = (172.0, 214.0);
const DUCK_RISE: (i32, i32) = (48, 60);
const LONG: (f64, f64) = (216.0, 234.0);
// Every stretch has one of these, and some rooms have one of the last kind
const HARD_LONG: (f64, f64) = (226.0, 234.5);
const HARDEST_LONG: (f64, f64) = (235.5, 239.5);
const HARDEST_CHANCE: f64 = 0.5;
const TO_LADDER: (f64, f64) = (110.0, 205.0);

const STRAFE_GAP: (i32, i32) = (144, 176);
// With more than this, the shortest gaps would need a very sharp turn
const STICKS_OUT: (i32, i32) = (8, 16);
// Nobody turns fast enough to get around more than this if the gap is short
const STICKS_OUT_SHORT: i32 = 12;
const SHORT_STRAFE_GAP: i32 = 152;
// On its other side, a wall sticks out so far that nobody gets around it
const STICKS_OUT_BEHIND: i32 = 96;
const STRAFE_SPACE: i32 = 64;
const STRAFE_WALL_HEIGHT: i32 = 112;

// Some long jumps start above a ledge, so they don't have the friction
const LEDGE_CHANCE: f64 = 0.4;
const LEDGE: (i32, i32) = (-16, 40);

const LADDER_THICKNESS: i32 = 32;
const LADDER_FACE: i32 = 4;
// The space in front of it, for the player who climbs it
const LADDER_FRONT: i32 = 40;
// How far a ladder can start above the block in front of it
const LADDER_LIFT: i32 = 36;
// How far the ladder is from the middle of its cell, so it's close enough to the block it leads to
const LADDER_LEAN: i32 = 56;
const LADDER_DROP: (i32, i32) = (76, 120);
// The part of a player's reach that the gap from the ladder is, before it's rounded
const LADDER_GAP: (f64, f64) = (0.8, 0.865);
const LADDER_FLOOR: i32 = 128;

// The route is solved in stretches of this many jumps. Each of them has all of these jumps, and every other one a ladder.
const STRETCH: (u32, u32) = (10, 12);
const NEEDS: [(Kind, u32); 5] = [(Kind::Long, 2), (Kind::Duck, 1), (Kind::Strafe, 1), (Kind::ToLadder, 1), (Kind::FromLadder, 1)];
const MOST_IN_A_ROW: usize = 3;
// Every stretch but the last is solved this many jumps further, so there's a way on from where it ends
const LOOK_AHEAD: u32 = 2;

// The layer that the route ends at, or this many for each stretch if that's less, because short rooms are lower.
// And how much more a stretch with a ladder climbs than one without.
const CLIMB: i32 = 16;
const STRETCH_CLIMB: i32 = 8;
const LADDER_CLIMB: i32 = 4;
// How far each stretch can be above or below an even climb to where it ends
const PACE_SLACK: i32 = 3;
const END_SLACK: i32 = 2;

// How often each kind of jump is picked, for each way it can go. Most cells stay empty.
const EMPTY_WEIGHT: f64 = 400.0;
const EMPTY_SPREAD: f64 = 1.5;
const NEEDED_BONUS: i32 = 10;
const CELLS_LEFT_OUT: f64 = 0.5;
const GRIDS: usize = 3;

const SOLVES: usize = 2000;
const TRIES_PER_STRETCH: usize = 4;
const MAX_CONTRADICTIONS: usize = 40;
const TRIES_PER_CELL: usize = 2;
const DRAWS: usize = 50;
const LOOKS_PER_CLEANUP: usize = 32;
const PLACEMENTS: usize = 20;
const PLACES_PER_STOP: usize = 12;
const MAX_DEAD_ENDS: usize = 60;

// Wave function collapse: every cell of a grid can still be any module, until the choices for other cells leave only one.
// Modules are linked to each other instead of just being neighbours, because jumps go further than one cell. Every cell
// also keeps track of which steps of the route it can be, so there's always exactly one route, without any side ways.
pub struct WfcGenerator;

impl JumpGenerator for WfcGenerator {
    fn name(&self) -> &'static str {
        "WFC"
    }

    fn game_types(&self) -> &'static [GameType] {
        &[GameType::CS16]
    }

    fn room(&self, _game_type: GameType, length: Length) -> SegmentDimension {
        let (w, h, d) = match length {
            Length::Min => (2, 2, 1),
            Length::Medium => (3, 3, 2),
            Length::Long => (3, 4, 2),
        };
        SegmentDimension { w, h, d }
    }

    fn generate_jumps(&self, ctx: &mut JumpContext, segment: Segment) -> Result<IntraSegmentPoint, String> {
        let length = Length::ALL.into_iter().find(|length| self.room(GameType::CS16, *length) == segment.segment_dimension)
            .ok_or("WfcGenerator can't fill a room of this size")?;
        let site = Site::new(&segment, ctx.jump_rules);
        // This is the same for every room of a length
        let board = BOARDS[length as usize].get_or_init(|| Board::new(site.columns, &JumpRules::cs16()));
        let path = Course::new(&mut *ctx.rng, &site, board, stretches(length)).find_path(&mut *ctx.rng)
            .ok_or_else(|| format!("WfcGenerator found no makeable path for room {}", ctx.segment_index))?;

        site.build(ctx, &path);
        let (x, y) = path[path.len() - 1].area.centre();
        Ok(segment.point_inside(Point { x: x as i32, y: y as i32, z: path[path.len() - 1].top }))
    }
}

static BOARDS: [OnceLock<Board>; Length::ALL.len()] = [const { OnceLock::new() }; Length::ALL.len()];

fn stretches(length: Length) -> usize {
    match length {
        Length::Min => 1,
        Length::Medium => 3,
        Length::Long => 4,
    }
}

// The route is solved in connected stretches, because that's a lot quicker than all of it at once
struct Course<'a> {
    site: &'a Site<'a>,
    board: &'a Board,
    // The layer where each stretch should end
    heights: Vec<i32>,
    // The stretch with the hardest jump, if there is one
    hardest: Option<usize>,
}

// The route up to where a stretch starts, and everything that can come after it
struct Leg<'a> {
    index: usize,
    // The last block. It isn't in the path yet, because its exact place depends on the jump that leaves it.
    start: Option<Visit>,
    path: Vec<Stop>,
    taken: Taken,
    wave: Wave<'a>,
    tries: usize,
}

impl<'a> Course<'a> {
    fn new(rng: &mut dyn Rng, site: &'a Site<'a>, board: &'a Board, stretches: usize) -> Course<'a> {
        let ladders = |stretches: usize| stretches.div_ceil(2) as i32;
        let climb = CLIMB.min(STRETCH_CLIMB * stretches as i32) - LADDER_CLIMB * ladders(stretches);
        let heights = (1..=stretches).map(|i| climb * i as i32 / stretches as i32 + LADDER_CLIMB * ladders(i) + rng.range(-1, 1)).collect();
        let hardest = if rng.chance(HARDEST_CHANCE) { Some(rng.range(0, stretches as i32 - 1) as usize) } else { None };
        Course { site, board, heights, hardest }
    }

    // Solves one stretch after the other, and goes back when it can't go on from where it is
    fn find_path(&self, rng: &mut dyn Rng) -> Option<Vec<Stop>> {
        let mut legs: Vec<Leg> = vec![];
        for _ in 0..SOLVES {
            let Some(leg) = legs.last_mut() else {
                legs.extend(self.leg(rng, 0, None, vec![], Taken::new(self.board), vec![]));
                continue;
            };
            if leg.tries == TRIES_PER_STRETCH {
                legs.pop();
                continue;
            }
            leg.tries += 1;
            let Some((route, path)) = self.solve(rng, leg) else { continue };
            if self.is_last(leg.index) {
                return Some(path);
            }
            let next = self.next(rng, leg, &route, path);
            legs.extend(next);
        }
        None
    }

    fn is_last(&self, index: usize) -> bool {
        index == self.heights.len() - 1
    }

    // Decides everything about a stretch, and puts it at an exact place
    fn solve(&self, rng: &mut dyn Rng, leg: &Leg) -> Option<(Vec<Visit>, Vec<Stop>)> {
        let mut route = leg.wave.clone().collapse(rng)?;
        if let Some(start) = leg.start {
            route[0].comes = start.comes;
        }
        let is_last = self.is_last(leg.index);
        if !is_last {
            // It has to end on a block, because the next stretch starts there. If that would be a ladder, the block after it
            // or before it is the end.
            let mut len = route.len() - LOOK_AHEAD as usize;
            if route[len - 1].is_ladder() {
                let jumps = len - leg.start.is_some() as usize;
                len = if jumps < STRETCH.1 as usize { len + 1 } else { len - 1 };
            }
            route.truncate(len);
        }
        let path = (0..PLACEMENTS).find_map(|_| self.site.place(rng, &leg.path, &route, is_last, self.hardest == Some(leg.index)))?;
        Some((route, path))
    }

    fn next(&self, rng: &mut dyn Rng, leg: &Leg, route: &[Visit], path: Vec<Stop>) -> Option<Leg<'a>> {
        let mut taken = leg.taken.clone();
        route.iter().zip(&path[leg.path.len()..]).for_each(|(visit, stop)| taken.add(self.board, self.site, visit, stop));
        let kinds = route.iter().rev().skip(1).take(MOST_IN_A_ROW).filter_map(|visit| visit.goes).map(|link| link.kind).collect();
        self.leg(rng, leg.index + 1, route.last().copied(), path, taken, kinds)
    }

    fn leg(&self, rng: &mut dyn Rng, index: usize, start: Option<Visit>, path: Vec<Stop>, taken: Taken, kinds: Vec<Kind>) -> Option<Leg<'a>> {
        let stretch = Stretch { index, is_last: self.is_last(index), start, end_height: self.heights[index], kinds };
        let wave = (0..GRIDS).find_map(|_| Wave::new(rng, self.board, &taken, &stretch))?;
        Some(Leg { index, start, path, taken, wave, tries: 0 })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind { Plain, Duck, Long, Strafe, ToLadder, FromLadder }

const KINDS: [Kind; 6] = [Kind::Plain, Kind::Duck, Kind::Long, Kind::Strafe, Kind::ToLadder, Kind::FromLadder];

type Side = (i32, i32);
const SIDES: [Side; 4] = [(1, 0), (0, 1), (-1, 0), (0, -1)];

// What a cell can have in it: a block to stand on, or a ladder that faces one of the sides
const BLOCK: usize = 0;
const CONTENTS: usize = 1 + SIDES.len();

// A way to get from one cell to another. A module is a content with one of these that comes in, and one that goes out.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Link {
    index: usize,
    kind: Kind,
    side: Side,
    up: i32,
    from: usize,
    to: usize,
    // The side of a strafe jump where its wall goes on, too far to get around
    closed: Side,
    weight: i32,
}

// These take the place of a link for the first jump and the last block
const FLOOR: usize = 126;
const END: usize = 127;

fn links() -> Vec<Link> {
    let mut links = vec![];
    let mut add = |kind, side, up, from, to, closed, weight| links.push(Link { index: links.len(), kind, side, up, from, to, closed, weight });

    for (dx, dy) in SIDES {
        let far = (2 * dx, 2 * dy);
        let slanted = [(2 * dx - dy, 2 * dy + dx), (2 * dx + dy, 2 * dy - dx)];
        for side in [far, slanted[0], slanted[1]] {
            for (up, weight) in [(-2, 6), (-1, 10), (0, 12), (1, 20)] {
                add(Kind::Plain, side, up, BLOCK, BLOCK, (0, 0), weight);
            }
            add(Kind::Duck, side, 2, BLOCK, BLOCK, (0, 0), 30);
        }
        for (up, weight) in [(-1, 30), (0, 60), (1, 60)] {
            add(Kind::Long, far, up, BLOCK, BLOCK, (0, 0), weight);
        }
        for closed in [(dy, dx), (-dy, -dx)] {
            add(Kind::Strafe, far, 0, BLOCK, BLOCK, closed, 70);
        }
    }
    for (facing, (dx, dy)) in SIDES.into_iter().enumerate() {
        let ladder = 1 + facing;
        // Where the block in front of the ladder can be
        for (fx, fy) in [(2 * dx, 2 * dy), (2 * dx - dy, 2 * dy + dx), (2 * dx + dy, 2 * dy - dx), (dx - 2 * dy, dy + 2 * dx), (dx + 2 * dy, dy - 2 * dx)] {
            add(Kind::ToLadder, (-fx, -fy), 0, BLOCK, ladder, (0, 0), 25);
        }
        for up in 3..=6 {
            add(Kind::FromLadder, (2 * dx, 2 * dy), up, ladder, BLOCK, (0, 0), 10);
        }
    }
    links
}

#[derive(Clone)]
struct Bits(u128);

impl Iterator for Bits {
    type Item = usize;

    fn next(&mut self) -> Option<usize> {
        let bit = (self.0 != 0).then(|| self.0.trailing_zeros() as usize);
        self.0 &= self.0.wrapping_sub(1);
        bit
    }
}

fn bits(set: u128) -> Bits {
    Bits(set)
}

// A bit for every number up to this one
fn up_to(step: u32) -> u32 {
    u32::MAX >> (31 - step.min(31))
}

type Spot = [i32; 3];

// At least this many jumps are needed to get this far. A jump goes at most two cells far and one aside, and two jumps
// with a ladder go six layers up.
fn fewest_jumps([x, y, z]: Spot) -> u32 {
    let (x, y) = (x.abs(), y.abs());
    let climb = if z > 0 { (z - 1) / 3 } else { (1 - z) / 2 };
    ((x.max(y) + 1) / 2).max((x + y + 2) / 3).max(climb).max(1) as u32
}

// How far apart the two blocks of a jump usually are, from middle to middle
fn usual_way(rules: &JumpRules, link: &Link) -> (i32, i32) {
    let (axis, side) = main_side(link.side);
    let along = side * (usual_gap(rules, link, EDGE_FRICTION) + 2 * HALF_BLOCK);
    let across = if axis == 0 { link.side.1 } else { link.side.0 }.signum() * (CELL - SLANT);
    if axis == 0 { (along, across) } else { (across, along) }
}

// Whether a player could skip the block between these two jumps
fn skips_a_jump(rules: &JumpRules, first: &Link, second: &Link) -> bool {
    let (a, b) = (usual_way(rules, first), usual_way(rules, second));
    let start = Rect::point(0, 0).grown(HALF_BLOCK);
    let end = Rect::point(a.0 + b.0, a.1 + b.1).grown(HALF_BLOCK);
    difficulty(rules, &start, &end, (first.up + second.up) * LAYER).is_some_and(|difficulty| difficulty + EDGE_FRICTION <= REACHABLE)
}

// Everything about the grid that stays the same: which links there are, and what gets in the way of what
struct Board {
    size: Spot,
    spots: Vec<(usize, Spot)>,
    links: Vec<Link>,
    ends: Vec<Ends>,
    // The links that lead to and from each kind of content, and the links of each kind
    arrives: [u128; CONTENTS],
    leaves: [u128; CONTENTS],
    of_kind: [u128; KINDS.len()],
    ways: Vec<Way>,
    // How many layers above a block have to stay empty for the player
    headroom: i32,
    // The links that hit a wall in a cell next to them, for walls along x and along y
    walled: [Vec<(usize, Side)>; 2],
    // What a player can get to from a block or a ladder, and whether that's a block or a ladder
    reach: [[Vec<Spot>; 2]; 2],
    // The links that can go out for every link in, and the other way around. Any other two would make a shortcut.
    after: Vec<u128>,
    before: Vec<u128>,
}

// The part of a link that's needed all the time
#[derive(Clone, Copy)]
struct Ends {
    offset: i32,
    kind: u8,
    from: u8,
    to: u8,
    options: Options,
}

// The number of links in, the weights of those out, and the sum of those weights times their logarithm
#[derive(Debug, Clone, Copy, PartialEq, Default)]
struct Options {
    ways_in: i32,
    weight: i32,
    logs: i32,
}

impl Options {
    const LOG_SCALE: f64 = 256.0;

    // Rounded, so that taking away what was added always gives the same number again
    fn way_out(weight: i32) -> Options {
        Options { ways_in: 0, weight, logs: (weight as f64 * (weight as f64).ln() * Options::LOG_SCALE).round() as i32 }
    }

    fn change(&mut self, other: Options, there: bool) {
        let sign = if there { 1 } else { -1 };
        self.ways_in += sign * other.ways_in;
        self.weight += sign * other.weight;
        self.logs += sign * other.logs;
    }
}

const WAY_IN: Options = Options { ways_in: 1, weight: 0, logs: 0 };

// The space that a jump needs, as the cells beside where it starts, and the layers in which a block would be in its way
struct Way {
    columns: Vec<Side>,
    low: i32,
    high: i32,
}

// Links can't leave the grid, because there are empty cells around it that they end in
const EDGE: i32 = 2;
const EDGE_LAYERS: i32 = 6;

impl Board {
    fn new((w, h): (i32, i32), rules: &JumpRules) -> Board {
        let size = [w, h, LAYERS];
        let links = links();
        let with = |test: &dyn Fn(&Link) -> bool| (0..links.len()).filter(|&i| test(&links[i])).fold(0, |set, i| set | 1u128 << i);

        let block = |(x, y): Side| {
            let (x, y) = (x * CELL, y * CELL);
            Rect { x0: x - HALF_BLOCK, y0: y - HALF_BLOCK, x1: x + HALF_BLOCK, y1: y + HALF_BLOCK }
        };
        let nearby = || (-3..=3).flat_map(|x| (-3..=3).map(move |y| (x, y)));
        let ways = links.iter().map(|link| {
            let hit = |side: &Side| sweep_hits(&block((0, 0)), &block(link.side), &block(*side).grown(rules.player_width));
            let highest = match link.kind {
                Kind::FromLadder => link.up * LAYER + LADDER_DROP.1 + rules.player_height,
                _ => link.up.max(0) * LAYER + rules.jump_clearance(),
            };
            Way { columns: nearby().filter(hit).collect(), low: link.up.min(0) + 1, high: (highest + THICKNESS - 1) / LAYER }
        }).collect();
        let walled = [(CELL / 2, WALL_THICKNESS / 2), (WALL_THICKNESS / 2, CELL / 2)].map(|(w, h)| {
            let wall = |(x, y): Side| Rect { x0: x * CELL - w, y0: y * CELL - h, x1: x * CELL + w, y1: y * CELL + h };
            links.iter().enumerate().flat_map(|(i, link)| {
                let hit = move |side: &Side| sweep_hits(&block((0, 0)), &block(link.side), &wall(*side).grown(rules.player_width));
                nearby().filter(hit).map(move |side| (i, side))
            }).collect()
        });

        // Ladders start a bit above the block in front of them, and players can grab them with their head
        let grab = LAYER / 2 - rules.player_height;
        let ladder_top = 5 * LAYER + (LADDER_DROP.0 + LADDER_DROP.1) / 2;
        let reach = [false, true].map(|from_ladder| [0, grab].map(|lower| {
            let around = (-8..=8).flat_map(|x| (-8..=8).map(move |y| (x, y))).filter(|&side| side != (0, 0));
            around.flat_map(|(x, y)| (-LAYERS..=6).map(move |z| [x, y, z])).filter(|&[x, y, z]| {
                let (from, to) = (block((0, 0)), block((x, y)));
                if from_ladder {
                    ladder_reach(rules, ladder_top - z * LAYER - lower).is_some_and(|reach| from.gap(&to) <= reach * LADDER_REACHABLE)
                } else {
                    difficulty(rules, &from, &to, z * LAYER + lower).is_some_and(|difficulty| difficulty <= REACHABLE - EDGE_FRICTION)
                }
            }).collect()
        }));

        let mut board = Board {
            size,
            spots: vec![],
            ends: vec![],
            arrives: std::array::from_fn(|content| with(&|link| link.to == content) | ((content == BLOCK) as u128) << FLOOR),
            leaves: std::array::from_fn(|content| with(&|link| link.from == content) | ((content == BLOCK) as u128) << END),
            of_kind: KINDS.map(|kind| with(&|link| link.kind == kind)),
            links,
            ways,
            headroom: (rules.jump_clearance() + THICKNESS - 1) / LAYER,
            walled,
            reach,
            after: vec![u128::MAX; END + 1],
            before: vec![u128::MAX; END + 1],
        };
        for (comes, goes) in (0..board.links.len()).flat_map(|comes| (0..board.links.len()).map(move |goes| (comes, goes))) {
            let (first, second) = (&board.links[comes], &board.links[goes]);
            if first.from == BLOCK && second.to == BLOCK && first.to == BLOCK && skips_a_jump(rules, first, second) {
                board.after[comes] &= !(1 << goes);
                board.before[goes] &= !(1 << comes);
            }
        }
        board.ends = board.links.iter().map(|link| Ends {
            offset: board.at([link.side.0, link.side.1, link.up + EDGE_LAYERS]) as i32 - board.at([0, 0, EDGE_LAYERS]) as i32,
            kind: link.kind as u8,
            from: link.from as u8,
            to: link.to as u8,
            options: Options::way_out(link.weight),
        }).collect();
        board.spots = (0..size[2]).flat_map(|z| (0..h).flat_map(move |y| (0..w).map(move |x| [x, y, z]))).map(|spot| (board.at(spot), spot)).collect();
        board
    }

    fn at(&self, [x, y, z]: Spot) -> usize {
        let (row, layer) = (self.size[0] + 2 * EDGE, self.size[1] + 2 * EDGE);
        (((z + EDGE_LAYERS) * layer + y + EDGE) * row + x + EDGE) as usize
    }

    fn cells(&self) -> usize {
        ((self.size[0] + 2 * EDGE) * (self.size[1] + 2 * EDGE) * (self.size[2] + 2 * EDGE_LAYERS)) as usize
    }

    fn spot(&self, at: usize) -> Spot {
        let (at, row, layer) = (at as i32, self.size[0] + 2 * EDGE, self.size[1] + 2 * EDGE);
        [at % row - EDGE, at / row % layer - EDGE, at / row / layer - EDGE_LAYERS]
    }

    // All cells of a column, from the lowest to the highest
    fn column(&self, x: i32, y: i32, layers: std::ops::Range<i32>) -> impl Iterator<Item = usize> + use<> {
        let layers = if self.has([x, y, 0]) { layers.start.max(0)..layers.end.min(self.size[2]) } else { 0..0 };
        let (first, step) = (self.at([x, y, layers.start]), self.at([0, 0, 1]) - self.at([0; 3]));
        layers.enumerate().map(move |(i, _)| first + i * step)
    }

    fn has(&self, spot: Spot) -> bool {
        (0..3).all(|axis| (0..self.size[axis]).contains(&spot[axis]))
    }

    fn target(&self, at: usize, link: usize) -> usize {
        (at as isize + self.ends[link].offset as isize) as usize
    }

    fn source(&self, at: usize, link: usize) -> usize {
        (at as isize - self.ends[link].offset as isize) as usize
    }

    fn weight(&self, link: usize) -> i32 {
        self.links.get(link).map_or(10, |link| link.weight)
    }

    // The columns that the wall of this strafe jump goes through: the one between its blocks, and one on its closed side
    fn wall(&self, [x, y, _]: Spot, link: &Link) -> impl Iterator<Item = Side> {
        let (x, y) = (x + link.side.0 / 2, y + link.side.1 / 2);
        [(x, y), (x + link.closed.0, y + link.closed.1)].into_iter().filter(|(x, y)| self.has([*x, *y, 0]))
    }

    // Nothing else can be right above or below it, and no jump can
    // go through it. A ladder's block goes up to the ceiling.
    fn around(&self, at: usize, content: usize, ban: &mut impl FnMut(Ban)) {
        let [x, y, z] = self.spot(at);
        let top = self.size[2];
        for layer in (0..top).filter(|&layer| layer != z) {
            let other = self.at([x, y, layer]);
            if layer >= z - self.headroom && (content != BLOCK || layer <= z + self.headroom) {
                ban(Ban::Contents(other, BLOCK..1));
            }
            if content != BLOCK || layer <= z + self.headroom {
                ban(Ban::Contents(other, 1..CONTENTS));
            }
        }
        self.walls((x, y), if content == BLOCK { z + self.headroom } else { top - 1 }, None, ban);

        for (link, way) in self.ways.iter().enumerate() {
            let highest = if content == BLOCK { z - way.low } else { top - 1 };
            for &(dx, dy) in &way.columns {
                for from in self.column(x - dx, y - dy, z - way.high..highest + 1) {
                    if from != at && self.target(from, link) != at {
                        ban(Ban::Link(from, link));
                    }
                }
            }
        }
    }

    // Everything that would be in the way of this jump
    fn way(&self, at: usize, link: usize, ban: &mut impl FnMut(Ban)) {
        let spot @ [x, y, z] = self.spot(at);
        let (way, Link { kind, side, closed, .. }) = (&self.ways[link], self.links[link]);
        for &(dx, dy) in &way.columns {
            for layer in (0..self.size[2]).take_while(|layer| layer - z <= way.high) {
                let other = [x + dx, y + dy, layer];
                if self.has(other) && self.at(other) != at && self.at(other) != self.target(at, link) {
                    ban(Ban::Contents(self.at(other), if layer - z >= way.low { 0..CONTENTS } else { 1..CONTENTS }));
                }
            }
        }
        if kind != Kind::Strafe {
            return;
        }

        let walled = &self.walled[(side.0 != 0) as usize];
        for (x, y) in self.wall(spot, &self.links[link]) {
            for layer in 0..self.size[2] {
                ban(Ban::Contents(self.at([x, y, layer]), if layer >= z - self.headroom { 0..CONTENTS } else { 1..CONTENTS }));
            }
            for &(other, (dx, dy)) in walled {
                for from in self.column(x - dx, y - dy, z - self.ways[other].high..self.size[2]) {
                    if (from, other) != (at, link) {
                        ban(Ban::Link(from, other));
                    }
                }
            }
            self.walls((x, y), self.size[2] - 1, Some((at, link)), ban);
        }
        // The player goes around the wall here
        let beside = (x + side.0 / 2 - closed.0, y + side.1 / 2 - closed.1);
        for layer in 0..=(z + self.headroom).min(self.size[2] - 1) {
            ban(Ban::Contents(self.at([beside.0, beside.1, layer]), if layer >= z { 0..CONTENTS } else { 1..CONTENTS }));
        }
    }

    // All the strafe jumps up to this layer that have their wall in this column
    fn walls(&self, (x, y): Side, highest: i32, except: Option<(usize, usize)>, ban: &mut impl FnMut(Ban)) {
        for link in bits(self.of_kind[Kind::Strafe as usize]) {
            let Link { side, closed, .. } = self.links[link];
            for (x, y) in [(x, y), (x - closed.0, y - closed.1)] {
                for from in self.column(x - side.0 / 2, y - side.1 / 2, 0..highest + 1) {
                    if except != Some((from, link)) {
                        ban(Ban::Link(from, link));
                    }
                }
            }
        }
    }
}

// Something that can't be in the grid: contents of a cell, or a link that leaves it
enum Ban {
    Contents(usize, std::ops::Range<usize>),
    Link(usize, usize),
}

// Everything that can't be in the grid any more because of the stretches that are done
#[derive(Clone)]
struct Taken {
    contents: Vec<u8>,
    links: Vec<u128>,
}

impl Taken {
    fn new(board: &Board) -> Taken {
        Taken { contents: vec![0; board.cells()], links: vec![0; board.cells()] }
    }

    fn add(&mut self, board: &Board, site: &Site, visit: &Visit, stop: &Stop) {
        let Some(goes) = visit.goes else { return };
        let (at, content) = (board.at(visit.spot), goes.from);
        let mut ban = |ban: Ban| match ban {
            Ban::Contents(at, contents) => contents.for_each(|content| self.contents[at] |= 1 << content),
            Ban::Link(at, link) => self.links[at] |= 1 << link,
        };
        ban(Ban::Contents(at, 0..CONTENTS));
        board.around(at, content, &mut ban);
        board.way(at, goes.index, &mut ban);
        // Nothing that comes later can be close enough to skip a jump
        for &(to, [x, y, z]) in &board.spots {
            let area = Rect::point(site.middle(0, x), site.middle(1, y)).grown(HALF_BLOCK);
            let top = site.floor_top + FIRST_TOP + z * LAYER;
            if site.can_get_to(stop, &area, top) {
                ban(Ban::Contents(to, BLOCK..1));
            }
            if site.can_get_to(stop, &area, top + LADDER_LIFT / 2 - site.rules.player_height) {
                ban(Ban::Contents(to, 1..CONTENTS));
            }
        }
    }
}

// A part of the route, which starts at the last block of the one before it
struct Stretch {
    index: usize,
    is_last: bool,
    start: Option<Visit>,
    end_height: i32,
    // The jumps just before it, the last one first
    kinds: Vec<Kind>,
}

impl Stretch {
    // The steps that it can have. The block it starts with is its first step.
    fn steps(&self) -> (u32, u32) {
        let more = self.start.is_some() as u32 + self.look_ahead();
        (STRETCH.0 + more, STRETCH.1 + more)
    }

    fn look_ahead(&self) -> u32 {
        if self.is_last { 0 } else { LOOK_AHEAD }
    }

    fn needs(&self) -> [(Kind, u32); 5] {
        let has_ladder = self.index.is_multiple_of(2);
        NEEDS.map(|(kind, count)| (kind, if !has_ladder && [Kind::ToLadder, Kind::FromLadder].contains(&kind) { 0 } else { count }))
    }

    // Everything a cell could be before anything else is known
    fn unknown(&self, board: &Board, taken: &Taken, spot: Spot) -> Cell {
        let ([x, y, z], at) = (spot, board.at(spot));
        let all = (1u128 << board.links.len()) - 1;
        let mut cell = Cell { steps: [0; CONTENTS], comes: all, goes: all & !taken.links[at], used: false };

        let is_start = self.start.is_some_and(|start| start.spot == spot);
        if is_start {
            cell.steps[BLOCK] = 2;
            cell.comes = 1 << FLOOR;
            cell.goes &= self.start.and_then(|start| start.comes).map_or(all, |link| board.after[link.index]);
        } else {
            let last = self.steps().1;
            // The player arrives in this corner
            let at_start = (x, y) == (0, 0) && z <= board.headroom;
            if !at_start {
                cell.steps[BLOCK] = match (self.start, z) {
                    (None, 0) => up_to(2) & !1,
                    // Only the first two blocks can be low enough to jump onto from the floor
                    (None, _) => up_to(last) & !3,
                    (Some(_), 0) => 0,
                    (Some(_), _) => up_to(last) & !3,
                };
            }
            if z * LAYER + FIRST_TOP + LAYER >= LADDER_FLOOR {
                cell.steps[1..].fill(up_to(last - 1) & if self.start.is_some() { !3 } else { !7 });
            }
            if self.start.is_none() && z == 0 && x + y <= 5 {
                cell.comes |= 1 << FLOOR;
            } else {
                cell.steps[BLOCK] &= !2;
            }
            for content in 0..CONTENTS {
                if taken.contents[at] >> content & 1 == 1 {
                    cell.steps[content] = 0;
                }
            }

            // It climbs evenly, more or less
            let from = self.start.map_or(0, |start| start.spot[2]);
            let pace = |step: i32| from + (step - 1) * (self.end_height - from) / (last as i32 - 1);
            let in_pace = (1..=last).filter(|&step| (pace(step as i32) - z).abs() <= PACE_SLACK).fold(0, |steps, step| steps | 1 << step);
            cell.steps.iter_mut().for_each(|steps| *steps &= in_pace);
        }

        for i in bits(board.of_kind[Kind::Strafe as usize]) {
            let Link { side, closed, .. } = board.links[i];
            if !board.has([x + side.0 / 2 - closed.0, y + side.1 / 2 - closed.1, z]) {
                cell.goes &= !(1 << i);
            }
        }
        if (z - self.end_height).abs() <= END_SLACK && !is_start {
            cell.goes |= 1 << END;
        }
        cell
    }
}

// What a cell can still be: every step of the route it can be, for each content, and every link in and out.
// It can also stay empty, unless it's used.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Cell {
    steps: [u32; CONTENTS],
    comes: u128,
    goes: u128,
    used: bool,
}

const EMPTY: Cell = Cell { steps: [0; CONTENTS], comes: 0, goes: 0, used: false };

impl Cell {
    fn all_steps(&self) -> u32 {
        self.steps.iter().fold(0, |all, steps| all | steps)
    }

    fn content(&self) -> Option<usize> {
        let mut possible = (0..CONTENTS).filter(|&content| self.steps[content] != 0);
        possible.next().filter(|_| possible.next().is_none())
    }

    fn is_decided(&self) -> bool {
        let steps = self.all_steps();
        steps == 0 || self.used && steps.count_ones() == 1 && self.comes.count_ones() == 1 && self.goes.count_ones() == 1
    }
}

// One thing that a cell can turn out to be, and which step of the route it is then
#[derive(Debug, Clone, Copy, PartialEq)]
struct Module {
    content: usize,
    comes: usize,
    goes: usize,
    step: u32,
}

#[derive(Debug, PartialEq)]
struct Contradiction;

// What is known about the route as a whole
#[derive(Debug, Clone, PartialEq)]
struct Route {
    // How many cells can be each step
    count: [u32; 32],
    owner: [Option<usize>; 32],
    // The steps that can leave with each kind of jump, and those for which there's still a jump of that kind
    allowed: [u32; KINDS.len()],
    possible: [u32; KINDS.len()],
    // The steps that are known to leave with each kind of jump. The bit of a step is two higher than its number, so there's
    // space for the jumps before this stretch.
    known: [u64; KINDS.len()],
    ends: u32,
    fewest: u32,
}

// The changes that can be undone
#[derive(Debug, Clone, Copy)]
enum Change {
    Steps(usize, [u32; CONTENTS]),
    Used(usize),
    Cut(usize, usize),
    Told(usize, Told),
}

// What the rest of the grid already knows about a cell
#[derive(Debug, Clone, Copy, PartialEq, Default)]
struct Told {
    steps: u32,
    content: bool,
    jump: bool,
}

// What still has to be looked at for a cell: the steps it lost, and those that lost their link in or out
#[derive(Debug, Clone, Copy, PartialEq, Default)]
struct Pending {
    lost: [u32; CONTENTS],
    weak: [[u32; CONTENTS]; 2],
}

const IN: usize = 0;
const OUT: usize = 1;

#[derive(Clone)]
struct Wave<'a> {
    board: &'a Board,
    most: u32,
    needs: [(Kind, u32); 5],
    // The steps that count for those
    needed_steps: u32,
    // The cells that could be part of this stretch
    spots: Vec<(usize, Spot)>,
    cells: Vec<Cell>,
    told: Vec<Told>,
    route: Route,
    trail: Vec<Change>,
    queue: VecDeque<usize>,
    queued: Vec<bool>,
    pending: Vec<Pending>,
    // A link in and a link out for every step a cell can be, plus one so that 0 is none. Only if that one goes away it has to
    // find another.
    support: Vec<[[[u8; 32]; 2]; CONTENTS]>,
    // The links in and out that the cells on the other side have used as a support
    leaned_on: Vec<[u128; 2]>,
    // How likely it is that a cell stays empty
    emptiness: Vec<f64>,
    options: Vec<[Options; CONTENTS]>,
    entropy: Vec<f64>,
    // The cells that weren't decided at the last cleanup
    open: Vec<(usize, f64)>,
    looks: usize,
    // The last jump found for each kind and step. It's only a place to look first.
    witness: Vec<(usize, usize)>,
}

const STALE: f64 = -1.0;

struct Choice {
    mark: usize,
    route: Route,
    tried: Vec<Option<Module>>,
}

impl<'a> Wave<'a> {
    // Nothing is left to do for this one, except for making choices
    fn new(rng: &mut dyn Rng, board: &'a Board, taken: &Taken, stretch: &Stretch) -> Option<Wave<'a>> {
        let mut cells = vec![EMPTY; board.cells()];
        for &(at, spot) in &board.spots {
            cells[at] = stretch.unknown(board, taken, spot);
            // The other cells are more than enough to choose from, and it makes rooms different
            if stretch.start.is_none_or(|start| start.spot != spot) && rng.chance(CELLS_LEFT_OUT) {
                cells[at].steps = [0; CONTENTS];
            }
        }
        let (fewest, most) = stretch.steps();
        let mut known = [0; KINDS.len()];
        for (i, kind) in stretch.kinds.iter().enumerate() {
            known[*kind as usize] |= 1 << (2 - i);
        }
        let mut wave = Wave {
            board,
            most,
            needs: stretch.needs(),
            needed_steps: up_to(fewest - stretch.look_ahead() - 1),
            spots: vec![],
            told: vec![Told::default(); cells.len()],
            route: Route {
                count: [0; 32],
                owner: [None; 32],
                allowed: [u32::MAX; KINDS.len()],
                possible: [u32::MAX; KINDS.len()],
                known,
                ends: up_to(most) & !up_to(fewest - 1),
                fewest,
            },
            trail: vec![],
            queue: VecDeque::new(),
            queued: vec![false; cells.len()],
            pending: vec![Pending::default(); cells.len()],
            support: vec![[[[0; 32]; 2]; CONTENTS]; cells.len()],
            leaned_on: vec![[0; 2]; cells.len()],
            emptiness: vec![EMPTY_WEIGHT; cells.len()],
            options: vec![Default::default(); cells.len()],
            entropy: vec![STALE; cells.len()],
            open: vec![],
            looks: 0,
            witness: vec![(0, 0); KINDS.len() * 32],
            cells,
        };
        wave.limit_steps();
        for &(at, spot) in &board.spots {
            if wave.cells[at].all_steps() == 0 {
                wave.cells[at] = EMPTY;
            } else {
                wave.spots.push((at, spot));
            }
        }
        for i in 0..wave.spots.len() {
            let (at, _) = wave.spots[i];
            for step in bits(wave.cells[at].all_steps() as u128) {
                wave.route.count[step] += 1;
            }
            // Both sides of a link have to know about it
            let cell = wave.cells[at];
            for link in bits(cell.goes) {
                if wave.steps_out(at, link) == 0 {
                    wave.cells[at].goes &= !(1 << link);
                }
            }
            for link in bits(cell.comes) {
                if wave.steps_in(at, link) == 0 {
                    wave.cells[at].comes &= !(1 << link);
                }
            }
        }
        for i in 0..wave.spots.len() {
            let (at, _) = wave.spots[i];
            for link in bits(wave.cells[at].goes & !(1 << END)) {
                if wave.cells[board.target(at, link)].comes >> link & 1 == 0 {
                    wave.cells[at].goes &= !(1 << link);
                }
            }
            for link in bits(wave.cells[at].comes & !(1 << FLOOR)) {
                if wave.cells[board.source(at, link)].goes >> link & 1 == 0 {
                    wave.cells[at].comes &= !(1 << link);
                }
            }
            wave.pending[at].weak = [wave.cells[at].steps; 2];
            for link in bits(wave.cells[at].goes) {
                let content = if link == END { BLOCK } else { board.links[link].from };
                wave.options[at][content].change(Options::way_out(board.weight(link)), true);
            }
            for link in bits(wave.cells[at].comes) {
                wave.options[at][if link == FLOOR { BLOCK } else { board.links[link].to }].change(WAY_IN, true);
            }
            wave.ask(at);
        }
        wave.propagate().ok()?;
        wave.trail.clear();
        Some(wave)
    }

    // No cell can be a step that's too early to get there, or too late to get to the end. The rules would find that out
    // too, but only one step at a time.
    fn limit_steps(&mut self) {
        let board = self.board;
        for from_floor in [true, false] {
            let mut jumps = vec![u32::MAX; self.cells.len()];
            let door = if from_floor { FLOOR } else { END };
            let mut reached: VecDeque<usize> = board.spots.iter().map(|(at, _)| *at)
                .filter(|&at| (if from_floor { self.cells[at].comes } else { self.cells[at].goes }) >> door & 1 == 1).collect();
            reached.iter().for_each(|&at| jumps[at] = from_floor as u32);
            while let Some(at) = reached.pop_front() {
                let links = if from_floor { self.cells[at].goes & !(1 << END) } else { self.cells[at].comes & !(1 << FLOOR) };
                for link in bits(links) {
                    let next = if from_floor { board.target(at, link) } else { board.source(at, link) };
                    if jumps[next] == u32::MAX && self.cells[next].all_steps() != 0 {
                        jumps[next] = jumps[at] + 1;
                        reached.push_back(next);
                    }
                }
            }
            let last = self.most;
            for &(at, _) in &board.spots {
                let steps = match jumps[at] {
                    jumps if jumps > last => 0,
                    jumps if from_floor => !up_to(jumps) | 1 << jumps,
                    jumps => up_to(last - jumps),
                };
                self.cells[at].steps.iter_mut().for_each(|possible| *possible &= steps);
            }
        }
    }

    // Decides one cell at a time, always the one with the lowest entropy, until every cell is decided
    fn collapse(&mut self, rng: &mut dyn Rng) -> Option<Vec<Visit>> {
        // Some columns are likelier to stay empty than others, which makes every room different
        let columns: Vec<f64> = (0..self.board.size[0] * self.board.size[1]).map(|_| EMPTY_WEIGHT * (EMPTY_SPREAD * (rng.next_f64() * 2.0 - 1.0)).exp()).collect();
        for &(at, [x, y, _]) in &self.spots {
            self.emptiness[at] = columns[(y * self.board.size[0] + x) as usize];
        }
        self.entropy.fill(STALE);
        let noise: Vec<f64> = self.spots.iter().map(|_| rng.next_f64() * 0.001).collect();

        let mut choices: Vec<Choice> = vec![];
        let (mut contradictions, mut deepest, mut jump) = (0, 0, 1);
        while let Some(at) = self.lowest_entropy(&noise) {
            let mut choice = Choice { mark: self.trail.len(), route: self.route.clone(), tried: vec![] };
            let mut fits = false;
            while !fits && choice.tried.len() < TRIES_PER_CELL {
                let Some(module) = self.draw(rng, at, &choice.tried) else { break };
                choice.tried.push(module);
                fits = self.decide(at, module).is_ok();
                if !fits {
                    self.undo(&choice);
                }
            }
            if fits {
                choices.push(choice);
                if choices.len() > deepest {
                    (deepest, jump) = (choices.len(), 1);
                }
                continue;
            }
            contradictions += 1;
            if contradictions > MAX_CONTRADICTIONS {
                return None;
            }
            // Nothing works here, so an earlier choice was wrong. It goes back further every time that doesn't help.
            choices.truncate(choices.len().saturating_sub(jump - 1));
            if let Some(choice) = choices.pop() {
                self.undo(&choice);
            }
            jump = (jump * 2).min(choices.len() + 1);
        }
        Some(self.visits())
    }

    fn undo(&mut self, choice: &Choice) {
        while self.trail.len() > choice.mark {
            let at = match self.trail.pop().unwrap() {
                Change::Steps(at, steps) => {
                    self.cells[at].steps = steps;
                    at
                }
                Change::Used(at) => {
                    self.cells[at].used = false;
                    at
                }
                Change::Cut(at, link) => {
                    self.set_link(at, link, true);
                    at
                }
                Change::Told(at, told) => {
                    self.told[at] = told;
                    at
                }
            };
            self.entropy[at] = STALE;
        }
        self.route = choice.route.clone();
        self.open.clear();
        for at in self.queue.drain(..) {
            self.queued[at] = false;
            self.pending[at] = Pending::default();
        }
    }

    fn visits(&self) -> Vec<Visit> {
        (1..=self.route.fewest as usize).map(|step| {
            let at = self.route.owner[step].unwrap();
            let cell = &self.cells[at];
            let link = |set: u128| self.board.links.get(set.trailing_zeros() as usize).copied();
            Visit { spot: self.board.spot(at), comes: link(cell.comes), goes: link(cell.goes) }
        }).collect()
    }

    fn lowest_entropy(&mut self, noise: &[f64]) -> Option<usize> {
        let mut lowest = None;
        // Most cells are decided early on, so it doesn't have to look at those every time
        if self.open.is_empty() || self.looks.is_multiple_of(LOOKS_PER_CLEANUP) {
            self.open = self.spots.iter().zip(noise).filter(|((at, _), _)| !self.cells[*at].is_decided()).map(|((at, _), noise)| (*at, *noise)).collect();
        }
        self.looks += 1;
        for &(at, noise) in &self.open {
            if self.entropy[at] == STALE {
                self.entropy[at] = if self.cells[at].is_decided() { f64::INFINITY } else { self.entropy_of(at) };
            }
            let entropy = self.entropy[at] + noise;
            if entropy < lowest.map_or(f64::INFINITY, |(_, least)| least) {
                lowest = Some((at, entropy));
            }
        }
        lowest.map(|(at, _)| at)
    }

    // The Shannon entropy of all the modules that this cell can still be: every link in, with every link out
    fn entropy_of(&self, at: usize) -> f64 {
        let cell = &self.cells[at];
        let empty = if cell.used { 0.0 } else { self.emptiness[at] };
        let (mut total, mut logs) = (empty, if empty > 0.0 { empty * empty.ln() } else { 0.0 });
        for (_, options) in cell.steps.iter().zip(&self.options[at]).filter(|(steps, _)| **steps != 0) {
            total += options.ways_in as f64 * options.weight as f64;
            logs += options.ways_in as f64 * options.logs as f64 / Options::LOG_SCALE;
        }
        if total > 0.0 { total.ln() - logs / total } else { 0.0 }
    }

    // Picks a module that this cell can still be, or to leave it empty, and never one that was tried before
    fn draw(&self, rng: &mut dyn Rng, at: usize, tried: &[Option<Module>]) -> Option<Option<Module>> {
        let cell = &self.cells[at];
        let empty = if cell.used || tried.contains(&None) { 0.0 } else { self.emptiness[at] };
        // Without this, the route would often be full before it has every kind of jump
        let needed = self.needed_kinds();
        let weight = |link: usize| (self.board.weight(link) * if needed >> link & 1 == 1 { NEEDED_BONUS } else { 1 }) as f64;
        let contents = (0..CONTENTS).map(|content| {
            let ways_in = (cell.comes & self.board.arrives[content]).count_ones() as f64;
            let ways_out: f64 = bits(cell.goes & self.board.leaves[content]).map(weight).sum();
            ways_in * ways_out
        }).collect::<Vec<f64>>();
        let total = empty + contents.iter().sum::<f64>();

        for _ in 0..DRAWS {
            let mut pick = rng.next_f64() * total - empty;
            if pick < 0.0 {
                return Some(None);
            }
            let mut below = |weight: f64| {
                pick -= weight;
                pick < 0.0
            };
            let Some(content) = (0..CONTENTS).find(|&content| below(contents[content])) else { continue };
            let comes = bits(cell.comes & self.board.arrives[content]);
            let comes = comes.clone().nth(rng.range(0, comes.count() as i32 - 1) as usize).unwrap();
            let goes = bits(cell.goes & self.board.leaves[content] & self.board.after[comes]);
            let mut pick = rng.next_f64() * goes.clone().map(weight).sum::<f64>();
            let goes = goes.clone().find(|&link| {
                pick -= weight(link);
                pick < 0.0
            });
            let Some(goes) = goes else { continue };
            // The way in and the way out can be for different steps
            let steps = bits((self.steps_in(at, comes) & self.steps_out(at, goes)) as u128);
            let count = steps.clone().count() as i32;
            if count > 0 {
                let step = steps.clone().nth(rng.range(0, count - 1) as usize).unwrap() as u32;
                let module = Some(Module { content, comes, goes, step });
                if !tried.contains(&module) {
                    return Some(module);
                }
            }
        }
        None
    }

    // The links of every kind that the route doesn't have enough of yet
    fn needed_kinds(&self) -> u128 {
        let mut missing = self.needs;
        for goes in self.route.owner.iter().take(self.needed_steps.count_ones() as usize).flatten().map(|&at| self.cells[at].goes).filter(|goes| goes.count_ones() == 1) {
            for (kind, needed) in &mut missing {
                *needed = needed.saturating_sub((goes & self.board.of_kind[*kind as usize] != 0) as u32);
            }
        }
        missing.iter().filter(|(_, needed)| *needed > 0).fold(0, |links, (kind, _)| links | self.board.of_kind[*kind as usize])
    }

    fn decide(&mut self, at: usize, module: Option<Module>) -> Result<(), Contradiction> {
        match module {
            None => self.forbid(at, 0..CONTENTS, u32::MAX),
            Some(Module { content, comes, goes, step }) => {
                self.set_used(at);
                self.forbid(at, 0..content, u32::MAX);
                self.forbid(at, content + 1..CONTENTS, u32::MAX);
                self.forbid(at, content..content + 1, !(1 << step));
                self.keep_only(at, Some(comes), Some(goes));
            }
        }
        self.propagate()
    }

    fn ask(&mut self, at: usize) {
        if !self.queued[at] {
            self.queued[at] = true;
            self.queue.push_back(at);
        }
    }

    fn set_used(&mut self, at: usize) {
        if !self.cells[at].used {
            self.trail.push(Change::Used(at));
            self.cells[at].used = true;
            self.entropy[at] = STALE;
            self.ask(at);
        }
    }

    fn set_told(&mut self, at: usize, told: Told) {
        self.trail.push(Change::Told(at, self.told[at]));
        self.told[at] = told;
    }

    // A link is always there for the cells on both sides, or for neither
    fn set_link(&mut self, at: usize, link: usize, there: bool) {
        let bit = 1 << link;
        self.entropy[at] = STALE;
        let set = |links: &mut u128| if there { *links |= bit } else { *links &= !bit };
        if link == FLOOR {
            set(&mut self.cells[at].comes);
            self.options[at][BLOCK].change(WAY_IN, there);
            return;
        }
        set(&mut self.cells[at].goes);
        if link == END {
            self.options[at][BLOCK].change(Options::way_out(self.board.weight(END)), there);
            return;
        }
        let Ends { from, to, options, .. } = self.board.ends[link];
        let target = self.board.target(at, link);
        set(&mut self.cells[target].comes);
        self.entropy[target] = STALE;
        self.options[at][from as usize].change(options, there);
        self.options[target][to as usize].change(WAY_IN, there);
    }

    // Takes away a link, seen from the cell it leaves. The link from the floor has only the cell it leads to.
    fn cut(&mut self, at: usize, link: usize) {
        self.trail.push(Change::Cut(at, link));
        self.set_link(at, link, false);
        if link == FLOOR {
            self.weaken(at, IN, BLOCK, u32::MAX, link);
        } else if link == END {
            self.weaken(at, OUT, BLOCK, u32::MAX, link);
        } else {
            let Ends { from, to, .. } = self.board.ends[link];
            let target = self.board.target(at, link);
            self.weaken(at, OUT, from as usize, u32::MAX, link);
            self.weaken(target, IN, to as usize, u32::MAX, link);
            // It could be down to its last link
            if self.cells[target].used {
                self.ask(target);
            }
        }
        if self.cells[at].used {
            self.ask(at);
        }
    }

    // These steps can't use this link any more
    fn weaken(&mut self, at: usize, side: usize, content: usize, steps: u32, link: usize) {
        let support = &self.support[at][content][side];
        let weak = bits((steps & self.cells[at].steps[content]) as u128).filter(|&step| support[step] == link as u8 + 1).fold(0, |weak, step| weak | 1 << step);
        if weak != 0 {
            self.pending[at].weak[side][content] |= weak;
            self.ask(at);
        }
    }

    fn keep_only(&mut self, at: usize, comes: Option<usize>, goes: Option<usize>) {
        if let Some(comes) = comes {
            for link in bits(self.cells[at].comes & !(1 << comes)) {
                self.cut(if link == FLOOR { at } else { self.board.source(at, link) }, link);
            }
        }
        if let Some(goes) = goes {
            for link in bits(self.cells[at].goes & !(1 << goes)) {
                self.cut(at, link);
            }
        }
    }

    fn forbid(&mut self, at: usize, contents: std::ops::Range<usize>, steps: u32) {
        let old = self.cells[at];
        if old.steps[contents.clone()].iter().all(|possible| possible & steps == 0) {
            return;
        }
        self.trail.push(Change::Steps(at, old.steps));
        for content in contents {
            self.pending[at].lost[content] |= old.steps[content] & steps;
            self.cells[at].steps[content] &= !steps;
        }
        for step in bits((old.all_steps() & !self.cells[at].all_steps()) as u128) {
            self.route.count[step] -= 1;
        }
        self.entropy[at] = STALE;
        self.ask(at);
    }

    // Takes away the links that needed the steps this cell lost. The cells on the other side may need them too.
    fn spread(&mut self, at: usize, lost: &[u32; CONTENTS]) {
        let leaned_on = self.leaned_on[at];
        let is_empty = self.cells[at].all_steps() == 0;
        for content in (0..CONTENTS).filter(|&content| lost[content] != 0) {
            for link in bits(self.cells[at].goes & self.board.leaves[content]) {
                if self.steps_out(at, link) == 0 {
                    // Links between two empty cells don't matter any more
                    if link == END || !is_empty || self.cells[self.board.target(at, link)].all_steps() != 0 {
                        self.cut(at, link);
                    }
                } else if leaned_on[OUT] >> link & 1 == 1 {
                    self.weaken(self.board.target(at, link), IN, self.board.ends[link].to as usize, lost[content] << 1, link);
                }
            }
            for link in bits(self.cells[at].comes & self.board.arrives[content]) {
                let source = if link == FLOOR { at } else { self.board.source(at, link) };
                if self.steps_in(at, link) == 0 {
                    if !is_empty || self.cells[source].all_steps() != 0 {
                        self.cut(source, link);
                    }
                } else if leaned_on[IN] >> link & 1 == 1 {
                    self.weaken(source, OUT, self.board.ends[link].from as usize, lost[content] >> 1, link);
                }
            }
        }
    }

    fn has_support(&mut self, at: usize, side: usize, content: usize, step: usize) -> bool {
        let cell = &self.cells[at];
        let links = if side == IN { cell.comes & self.board.arrives[content] } else { cell.goes & self.board.leaves[content] };
        let supports = |link: usize| (if side == IN { self.steps_in(at, link) } else { self.steps_out(at, link) }) >> step & 1 == 1;
        if let Some(last) = self.support[at][content][side][step].checked_sub(1) {
            if links >> last & 1 == 1 && supports(last as usize) {
                return true;
            }
        }
        let found = bits(links).find(|&link| supports(link));
        if let Some(link) = found {
            self.support[at][content][side][step] = link as u8 + 1;
            if link != FLOOR && link != END {
                let other = if side == IN { self.board.source(at, link) } else { self.board.target(at, link) };
                self.leaned_on[other][1 - side] |= 1 << link;
            }
        }
        found.is_some()
    }

    // The steps for which the player can come in through this link. The cell on the other side has to be one step earlier.
    fn steps_in(&self, at: usize, link: usize) -> u32 {
        if link == FLOOR {
            return self.cells[at].steps[BLOCK] & 2;
        }
        let Ends { offset, kind, from, to, .. } = self.board.ends[link];
        let source = &self.cells[(at as isize - offset as isize) as usize];
        (source.steps[from as usize] & self.route.allowed[kind as usize]) << 1 & self.cells[at].steps[to as usize]
    }

    fn steps_out(&self, at: usize, link: usize) -> u32 {
        if link == END {
            return self.cells[at].steps[BLOCK] & self.route.ends;
        }
        let Ends { offset, kind, from, to, .. } = self.board.ends[link];
        let target = &self.cells[(at as isize + offset as isize) as usize];
        self.cells[at].steps[from as usize] & self.route.allowed[kind as usize] & target.steps[to as usize] >> 1
    }

    // Takes away everything that no longer fits, until nothing changes
    fn propagate(&mut self) -> Result<(), Contradiction> {
        loop {
            while let Some(at) = self.queue.pop_front() {
                self.queued[at] = false;
                self.revise(at)?;
            }
            self.check_steps()?;
            self.check_kinds()?;
            if self.queue.is_empty() {
                return Ok(());
            }
        }
    }

    // Keeps only the steps that still have a link in and a link out
    fn revise(&mut self, at: usize) -> Result<(), Contradiction> {
        let Pending { lost, weak } = std::mem::take(&mut self.pending[at]);
        self.spread(at, &lost);
        for content in 0..CONTENTS {
            let mut stuck = 0;
            for (side, weak) in weak.iter().enumerate() {
                for step in bits((weak[content] & self.cells[at].steps[content] & !stuck) as u128) {
                    if !self.has_support(at, side, content, step) {
                        stuck |= 1 << step;
                    }
                }
            }
            self.forbid(at, content..content + 1, stuck);
        }
        let cell = &self.cells[at];
        match (cell.used, cell.all_steps()) {
            (false, _) => Ok(()),
            (true, 0) => Err(Contradiction),
            (true, _) => self.tell(at),
        }
    }

    // What it means for the rest of the grid that this cell can't be empty
    fn tell(&mut self, at: usize) -> Result<(), Contradiction> {
        let board = self.board;
        let Cell { comes, goes, .. } = self.cells[at];
        let the_only = |links: u128| (links.count_ones() == 1).then_some(links.trailing_zeros() as usize);
        if let Some(link) = the_only(goes).filter(|&link| link != END) {
            self.set_used(board.target(at, link));
            self.keep_only(board.target(at, link), Some(link), None);
        }
        if let Some(link) = the_only(comes).filter(|&link| link != FLOOR) {
            self.set_used(board.source(at, link));
            self.keep_only(board.source(at, link), None, Some(link));
        }
        if let Some(link) = the_only(comes) {
            bits(goes & !board.after[link]).for_each(|link| self.cut(at, link));
        }
        if let Some(link) = the_only(goes) {
            bits(comes & !board.before[link]).filter(|&link| link != FLOOR).for_each(|link| self.cut(board.source(at, link), link));
        }

        let steps = self.cells[at].all_steps();
        // The route is at least this long
        let earliest = steps.trailing_zeros();
        if earliest > self.route.fewest {
            self.route.fewest = earliest;
            self.limit_ends(!up_to(earliest - 1));
        }
        if steps.count_ones() == 1 {
            match self.route.owner[earliest as usize] {
                None => {
                    self.route.owner[earliest as usize] = Some(at);
                    self.limit_steps_around(at, earliest);
                }
                Some(owner) if owner != at => return Err(Contradiction),
                Some(_) => {}
            }
            if let Some(link) = the_only(goes).filter(|&link| link != END) {
                self.route.known[board.links[link].kind as usize] |= 4 << earliest;
            }
            if goes == 1 << END && self.route.ends != steps {
                self.limit_ends(steps);
                self.forbid_steps(!up_to(earliest), at);
            }
        }

        let Some(content) = self.cells[at].content() else { return Ok(()) };
        if self.told[at].steps != steps {
            self.set_told(at, Told { steps, ..self.told[at] });
            self.forbid_shortcuts(at, content, steps);
        }
        if !self.told[at].content {
            self.set_told(at, Told { content: true, ..self.told[at] });
            board.around(at, content, &mut |ban| self.ban(ban));
        }
        if let (false, Some(link)) = (self.told[at].jump, the_only(goes).filter(|&link| link != END)) {
            self.set_told(at, Told { jump: true, ..self.told[at] });
            board.way(at, link, &mut |ban| self.ban(ban));
        }
        Ok(())
    }

    fn limit_ends(&mut self, steps: u32) {
        self.route.ends &= steps;
        for i in 0..self.spots.len() {
            let (at, _) = self.spots[i];
            if self.cells[at].goes >> END & 1 == 1 {
                if self.steps_out(at, END) == 0 {
                    self.cut(at, END);
                } else {
                    self.weaken(at, OUT, BLOCK, !steps, END);
                }
            }
        }
    }

    // Every step is one cell. If only one cell is left for it, that's the one.
    fn check_steps(&mut self) -> Result<(), Contradiction> {
        for step in 1..=self.route.fewest as usize {
            if self.route.count[step] == 0 {
                return Err(Contradiction);
            }
            if self.route.count[step] == 1 && self.route.owner[step].is_none() {
                let (at, _) = *self.spots.iter().find(|(at, _)| self.cells[*at].all_steps() >> step & 1 == 1).unwrap();
                self.set_used(at);
                self.forbid(at, 0..CONTENTS, !(1 << step));
            }
        }
        Ok(())
    }

    // Every kind of jump needs its own steps. If a few kinds need all the steps they can get, no other kind can have those.
    fn check_kinds(&mut self) -> Result<(), Contradiction> {
        let needs = self.needs;
        let route = up_to(self.most);
        let mut taken = 0;
        for (allowed, known) in self.route.allowed.iter_mut().zip(self.route.known) {
            // Four in a row of the same kind are too many
            let steps = (known << 1 & known << 2 & known << 3 | known >> 1 & known << 1 & known << 2
                | known >> 1 & known >> 2 & known << 1 | known >> 1 & known >> 2 & known >> 3) >> 2;
            taken |= *allowed & steps as u32 & route;
            *allowed &= !(steps as u32);
        }
        for (kind, _) in needs {
            let kind = kind as usize;
            for step in bits((self.route.possible[kind] & self.needed_steps) as u128) {
                if !self.has_jump(kind, step) {
                    self.route.possible[kind] &= !(1 << step);
                }
            }
        }

        for group in 1u32..1 << needs.len() {
            let members = || bits(group as u128).map(|i| needs[i]);
            let steps = members().fold(0, |steps, (kind, _)| steps | self.route.possible[kind as usize] & self.needed_steps);
            let needed = members().map(|(_, needed)| needed).sum();
            if steps.count_ones() < needed {
                return Err(Contradiction);
            }
            if steps.count_ones() == needed {
                for kind in KINDS.into_iter().filter(|&kind| members().all(|(member, _)| member != kind)) {
                    if self.route.allowed[kind as usize] & steps != 0 {
                        self.route.allowed[kind as usize] &= !steps;
                        taken |= steps;
                    }
                }
            }
        }
        if taken != 0 {
            for i in 0..self.spots.len() {
                let (at, _) = self.spots[i];
                let Cell { goes, .. } = self.cells[at];
                for link in bits(goes & !(1 << END)) {
                    let Ends { from, to, .. } = self.board.ends[link];
                    if self.cells[at].steps[from as usize] & taken == 0 {
                        continue;
                    }
                    if self.steps_out(at, link) == 0 {
                        self.cut(at, link);
                    } else {
                        self.weaken(at, OUT, from as usize, taken, link);
                        self.weaken(self.board.target(at, link), IN, to as usize, taken << 1, link);
                    }
                }
            }
        }
        Ok(())
    }

    fn has_jump(&mut self, kind: usize, step: usize) -> bool {
        let jumps = |at: usize, link: usize| self.cells[at].goes >> link & 1 == 1 && self.steps_out(at, link) >> step & 1 == 1;
        let (at, link) = self.witness[kind * 32 + step];
        if at != 0 && jumps(at, link) {
            return true;
        }
        let found = self.spots.iter().filter(|(at, _)| self.cells[*at].all_steps() >> step & 1 == 1)
            .find_map(|&(at, _)| bits(self.cells[at].goes & self.board.of_kind[kind]).find(|&link| jumps(at, link)).map(|link| (at, link)));
        if let Some(found) = found {
            self.witness[kind * 32 + step] = found;
        }
        found.is_some()
    }

    // No other cell can be this step, or a step that's too close to it to get from one to the other
    fn limit_steps_around(&mut self, at: usize, step: u32) {
        let board = self.board;
        let [x, y, z] = board.spot(at);
        for i in 0..self.spots.len() {
            let (other, [ox, oy, oz]) = self.spots[i];
            if other != at && self.cells[other].all_steps() != 0 {
                let after = step + fewest_jumps([ox - x, oy - y, oz - z]);
                let before = step.checked_sub(fewest_jumps([x - ox, y - oy, z - oz]));
                self.forbid(other, 0..CONTENTS, up_to(after - 1) & !before.map_or(0, up_to));
            }
        }
    }

    fn forbid_steps(&mut self, steps: u32, except: usize) {
        for i in 0..self.spots.len() {
            let (at, _) = self.spots[i];
            if at != except {
                self.forbid(at, 0..CONTENTS, steps);
            }
        }
    }

    fn ban(&mut self, ban: Ban) {
        match ban {
            Ban::Contents(at, contents) => self.forbid(at, contents, u32::MAX),
            Ban::Link(at, link) if self.cells[at].goes >> link & 1 == 1 => self.cut(at, link),
            Ban::Link(..) => {}
        }
    }

    // A player can only get to the next step from here, and only the step before this one can lead here
    fn forbid_shortcuts(&mut self, at: usize, content: usize, steps: u32) {
        let board = self.board;
        let [x, y, z] = board.spot(at);
        let (first, last) = (steps.trailing_zeros(), 31 - steps.leading_zeros());
        let too_late = !up_to(last + 1);
        let too_early = if first >= 2 { up_to(first - 2) } else { 0 };
        let ladder = (content != BLOCK) as usize;
        for (other, contents) in [BLOCK..1, 1..CONTENTS].into_iter().enumerate() {
            for &[dx, dy, dz] in &board.reach[ladder][other] {
                let to = [x + dx, y + dy, z + dz];
                if board.has(to) {
                    self.forbid(board.at(to), contents.clone(), too_late);
                }
            }
            for &[dx, dy, dz] in &board.reach[other][ladder] {
                let from = [x - dx, y - dy, z - dz];
                if board.has(from) {
                    self.forbid(board.at(from), contents.clone(), too_early);
                }
            }
        }
    }

}

// One step of the solved route, with the jumps to it and from it
#[derive(Debug, Clone, Copy, PartialEq)]
struct Visit {
    spot: Spot,
    comes: Option<Link>,
    goes: Option<Link>,
}

impl Visit {
    fn is_ladder(&self) -> bool {
        self.comes.is_some_and(|link| link.kind == Kind::ToLadder)
    }
}

fn landing_time(rules: &JumpRules, rise: i32) -> Option<f64> {
    air_time(rules, rise - rules.duck_jump_bonus())
}

// The gap that would be just as hard if both blocks were equally high and right across from each other
fn difficulty(rules: &JumpRules, from: &Rect, to: &Rect, rise: i32) -> Option<f64> {
    let width = rules.player_width as f64;
    let beside = |axis: usize| (gap_along(from, to, axis) as f64 - width).max(0.0);
    let flat = landing_time(rules, 0)?;
    landing_time(rules, rise).map(|time| width + beside(0).hypot(beside(1)) * flat / time)
}

// The gap for a jump that's as hard as it usually is
fn usual_gap(rules: &JumpRules, link: &Link, friction: f64) -> i32 {
    let hard = match link.kind {
        Kind::Plain => PLAIN,
        Kind::Duck => DUCK,
        Kind::Long => LONG,
        Kind::Strafe => return (STRAFE_GAP.0 + STRAFE_GAP.1) / 2 - friction as i32,
        Kind::ToLadder | Kind::FromLadder => return 2 * (CELL - LADDER_LEAN),
    };
    let width = rules.player_width as f64;
    let time = |rise: i32| landing_time(rules, rise).unwrap_or(0.0);
    let travel = ((hard.0 + hard.1) / 2.0 - friction - width) * time(link.up * LAYER) / time(0);
    let slanted = link.side.0 != 0 && link.side.1 != 0;
    let beside = if slanted { (CELL - SLANT - 2 * HALF_BLOCK) as f64 - width } else { 0.0 };
    (width + (travel * travel - beside * beside).max(0.0).sqrt()) as i32
}

// How far a player gets by jumping off a ladder this far above where they land
fn ladder_reach(rules: &JumpRules, drop: i32) -> Option<f64> {
    let drop = (drop + rules.duck_jump_bonus()) as f64;
    (drop >= 0.0).then(|| LADDER_PUSH * (2.0 * drop / rules.gravity).sqrt() + rules.player_width as f64)
}

fn along(rect: &Rect, axis: usize) -> (i32, i32) {
    if axis == 0 { (rect.x0, rect.x1) } else { (rect.y0, rect.y1) }
}

fn rect(axis: usize, along: (i32, i32), across: (i32, i32)) -> Rect {
    let (x, y) = if axis == 0 { (along, across) } else { (across, along) };
    Rect { x0: x.0, y0: y.0, x1: x.1, y1: y.1 }
}

// The axis that this goes along most, and in which direction
fn main_side((x, y): Side) -> (usize, i32) {
    if x.abs() > y.abs() { (0, x.signum()) } else { (1, y.signum()) }
}

fn gap_along(from: &Rect, to: &Rect, axis: usize) -> i32 {
    let (from, to) = (along(from, axis), along(to, axis));
    (to.0 - from.1).max(from.0 - to.1).max(0)
}

fn round(v: f64) -> i32 {
    (v / STEP as f64).round() as i32 * STEP
}

// A block or a ladder at its exact place
#[derive(Debug, Clone, Copy, PartialEq)]
struct Stop {
    // The top of the block, or the climbable side of the ladder
    area: Rect,
    bottom: i32,
    top: i32,
    // The side that the ladder faces
    facing: Option<Side>,
    // The wall in the way of the jump to this block
    wall: Option<Solid>,
    // Something close below the edge that the next jump starts from
    ledge: Option<Solid>,
    // What has to stay free for the player to get here
    spaces: [Option<Space>; 2],
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Solid {
    area: Rect,
    bottom: i32,
    top: i32,
}

// Everything between two places that a player goes through, with this much space around them
#[derive(Debug, Clone, Copy, PartialEq)]
struct Space {
    from: Rect,
    to: Rect,
    around: i32,
    bottom: i32,
    top: i32,
}

impl Space {
    fn hits(&self, solid: &Solid) -> bool {
        solid.top > self.bottom && solid.bottom < self.top && sweep_hits(&self.from, &self.to, &solid.area.grown(self.around))
    }
}

struct Site<'a> {
    rules: &'a JumpRules,
    room: Rect,
    floor_top: i32,
    sky: i32,
    start: Rect,
    columns: (i32, i32),
    // The corner of the first cell
    corner: [i32; 2],
}

impl<'a> Site<'a> {
    fn new(segment: &Segment, rules: &'a JumpRules) -> Site<'a> {
        let inset = WALL_THICKNESS + WALL_CLEARANCE;
        let (origin, size) = (segment.origin, segment.size);
        let room = Rect { x0: origin.x + inset, y0: origin.y + inset, x1: origin.x + size.w - inset, y1: origin.y + size.h - inset };
        let columns = (room.w() / CELL, room.h() / CELL);
        let start = Rect::point(segment.player_start.x, segment.player_start.y).grown(ZONE_SIDE / 2);
        Site {
            rules,
            room,
            floor_top: origin.z + WALL_THICKNESS,
            sky: origin.z + size.d - WALL_THICKNESS,
            start,
            columns,
            corner: [room.x0 + round((room.w() - columns.0 * CELL) as f64 / 2.0), room.y0 + round((room.h() - columns.1 * CELL) as f64 / 2.0)],
        }
    }

    // Puts a stretch at an exact place in its cells, one step after the other. The last block of a stretch comes with the
    // next one, unless there is none.
    fn place(&self, rng: &mut dyn Rng, before: &[Stop], route: &[Visit], is_last: bool, has_hardest: bool) -> Option<Vec<Stop>> {
        let targets = self.targets(rng, route, has_hardest);
        let count = before.len() + route.len() - !is_last as usize;
        let mut path = before.to_vec();
        let mut dead_ends = 0;
        while path.len() < count {
            let step = path.len() - before.len();
            let next = (0..PLACES_PER_STOP).find_map(|_| self.stop(rng, route, step, path.last(), targets[step]).filter(|stop| self.fits(&path, stop)));
            match next {
                Some(stop) => path.push(stop),
                None if step > 0 && dead_ends < MAX_DEAD_ENDS => {
                    path.pop();
                    dead_ends += 1;
                }
                None => return None,
            }
        }
        if is_last {
            self.lower_walls(rng, &mut path);
        }
        Some(path)
    }

    // How hard each jump should be
    fn targets(&self, rng: &mut dyn Rng, route: &[Visit], has_hardest: bool) -> Vec<(f64, f64)> {
        let mut targets: Vec<(f64, f64)> = route.iter().map(|visit| match visit.comes.map(|link| link.kind) {
            Some(Kind::Long) => LONG,
            Some(Kind::Duck) => DUCK,
            Some(Kind::ToLadder) => TO_LADDER,
            Some(Kind::Strafe) => (STRAFE_GAP.0 as f64, STRAFE_GAP.1 as f64),
            _ => PLAIN,
        }).collect();
        let mut long: Vec<usize> = (0..route.len()).filter(|&i| targets[i] == LONG).collect();
        for special in [Some(HARD_LONG), has_hardest.then_some(HARDEST_LONG)].into_iter().flatten() {
            if !long.is_empty() {
                targets[long.swap_remove(rng.range(0, long.len() as i32 - 1) as usize)] = special;
            }
        }
        targets
    }

    // The size of a block along x and y
    fn size(&self, rng: &mut dyn Rng, route: &[Visit], step: usize) -> [i32; 2] {
        let mut size = [0, 1].map(|_| rng.range(4, 10) * 8);
        let mut at_least = |axis: Option<usize>, least: i32, rng: &mut dyn Rng| {
            for axis in axis.map_or(0..2, |axis| axis..axis + 1) {
                if size[axis] < least {
                    size[axis] = least + rng.range(0, 2) * 8;
                }
            }
        };
        let Visit { comes, goes, .. } = &route[step];
        for link in [comes, goes].into_iter().flatten() {
            match link.kind {
                Kind::Plain | Kind::ToLadder => {}
                Kind::Duck | Kind::Strafe | Kind::FromLadder => at_least(None, 56, rng),
                Kind::Long => at_least(None, 48, rng),
            }
        }
        // The run-up is only in one direction
        if let Some(Link { kind: Kind::Long, side, .. }) = goes {
            at_least(Some((side.0 == 0) as usize), 96, rng);
        }
        if goes.is_none() {
            at_least(None, 64, rng);
        }
        size
    }

    fn middle(&self, axis: usize, column: i32) -> i32 {
        self.corner[axis] + column * CELL + CELL / 2
    }

    // Where the middle of a block should be, across from the jump that leaves it, compared to the middle of its cell. The
    // next block has to be in the right place for the jump after that one.
    fn usual_drift(&self, route: &[Visit], step: usize, axis: usize) -> i32 {
        let Some(Visit { comes: Some(comes), goes: Some(goes), spot }) = route.get(step + 1) else { return 0 };
        let across = if axis == 0 { comes.side.0 } else { comes.side.1 };
        let (next_axis, side) = main_side(goes.side);
        let friction = self.friction(self.floor_top + FIRST_TOP + spot[2] * LAYER);
        let next = if next_axis == axis { side * (CELL - usual_gap(self.rules, goes, friction) / 2 - HALF_BLOCK) } else { 0 };
        (next + across.signum() * SLANT).clamp(-DRIFT, DRIFT)
    }

    fn stop(&self, rng: &mut dyn Rng, route: &[Visit], step: usize, from: Option<&Stop>, target: (f64, f64)) -> Option<Stop> {
        let Visit { spot, comes, goes } = route[step];
        let middle = [0, 1].map(|axis| self.middle(axis, spot[axis]));
        let size = self.size(rng, route, step);
        let layer_top = |layer: i32| self.floor_top + FIRST_TOP + layer * LAYER;
        let drift = rng.range(-1, 1) * TOP_DRIFT;
        let top = match (comes.map(|link| link.kind), from) {
            (Some(Kind::Strafe), Some(from)) => from.top,
            (Some(_), Some(_)) => layer_top(spot[2]) + drift,
            // The first one has to be easy to get on
            _ => layer_top(spot[2]).min(layer_top(0)) + drift.min(0),
        };
        let has_ledge = goes.is_some_and(|link| link.kind == Kind::Long) && top - 2 * TOO_HIGH > self.floor_top && rng.chance(LEDGE_CHANCE);
        // Where the edge should be for the next jump. Without that, short and long jumps would hardly ever fit.
        let next = goes.map(|link| {
            let (axis, side) = main_side(link.side);
            let friction = if has_ledge { 0.0 } else { self.friction(top) };
            (axis, side, middle[axis] + side * (CELL - usual_gap(self.rules, &link, friction) / 2) + rng.range(-3, 3) * STEP)
        });
        let across = |rng: &mut dyn Rng, axis: usize, size: i32| match next {
            Some((next_axis, side, edge)) if next_axis == axis => if side > 0 { (edge - size, edge) } else { (edge, edge + size) },
            _ => {
                let low = middle[axis] + self.usual_drift(route, step, axis) + rng.range(-ACROSS, ACROSS) * STEP - size / 2;
                (low, low + size)
            }
        };

        let with_ledge = |stop: Stop| {
            let ledge = next.filter(|_| has_ledge).map(|(axis, side, _)| {
                let edge = if side > 0 { along(&stop.area, axis).1 } else { along(&stop.area, axis).0 };
                let area = rect(axis, edges_of((edge + side * LEDGE.0, edge), (edge + side * LEDGE.1, edge)), along(&stop.area, 1 - axis));
                Solid { area, bottom: stop.top - TOO_HIGH - THICKNESS, top: stop.top - TOO_HIGH }
            });
            Stop { ledge, ..stop }
        };

        let (Some(link), Some(from)) = (comes, from) else {
            let sides = [0, 1].map(|axis| across(rng, axis, size[axis]));
            return Some(with_ledge(self.block(rect(0, sides[0], sides[1]), top, None)));
        };

        let (axis, side) = main_side(link.side);
        let friction = if from.ledge.is_some() { 0.0 } else { self.friction(from.top) };
        let near = |rect: &Rect| if side > 0 { along(rect, axis).1 } else { along(rect, axis).0 };
        // A block at this distance from the one before it, that ends where the next jump needs it to if that goes straight on
        let at = |gap: i32| {
            let edge = near(&from.area) + side * gap;
            let length = match next {
                Some((next_axis, next_side, end)) if (next_axis, next_side) == (axis, side) => (side * (end - edge) / 8 * 8).min(MAX_SIZE).max(size[axis]),
                _ => size[axis],
            };
            let ends = if side > 0 { (edge, edge + length) } else { (edge - length, edge) };
            ((ends.0 + ends.1) / 2 - middle[axis]).abs().le(&DRIFT).then_some(ends)
        };

        match link.kind {
            Kind::Plain | Kind::Duck | Kind::Long => {
                let rise = top - from.top;
                if link.kind == Kind::Duck && !(DUCK_RISE.0..=DUCK_RISE.1).contains(&rise) {
                    return None;
                }
                let want = target.0 + rng.next_f64() * (target.1 - target.0) - friction;
                let width = self.rules.player_width as f64;
                let travel = (want - width) * landing_time(self.rules, rise)? / landing_time(self.rules, 0)?;
                let mut across = across(rng, 1 - axis, size[1 - axis]);
                if link.kind == Kind::Long {
                    across = facing(across, along(&from.area, 1 - axis), next.is_some_and(|(next_axis, _, _)| next_axis != axis), self.rules.player_width)?;
                }
                let beside = gap_along(&from.area, &rect(axis, (0, 0), across), 1 - axis);
                let beside = (beside as f64 - width).max(0.0);
                if beside >= travel {
                    return None;
                }
                let area = rect(axis, at(round(width + (travel * travel - beside * beside).sqrt()))?, across);
                let hard = difficulty(self.rules, &from.area, &area, rise)? + friction;
                (target.0..=target.1).contains(&hard).then(|| with_ledge(self.jump(from, self.block(area, top, None))))
            }
            Kind::Strafe => {
                // Both blocks end at the same line on the open side, so every straight line between them hits the wall
                let open = -(link.closed.0 + link.closed.1);
                let edges = along(&from.area, 1 - axis);
                let across = if open > 0 { (edges.1 - size[1 - axis], edges.1) } else { (edges.0, edges.0 + size[1 - axis]) };
                let gap = rng.range((target.0 - friction) as i32 / STEP + 1, (target.1 - friction) as i32 / STEP) * STEP;
                let ends = at(gap)?;
                let area = rect(axis, ends, across);

                let most = if gap < SHORT_STRAFE_GAP { STICKS_OUT_SHORT } else { STICKS_OUT.1 };
                let sticks_out = rng.range(STICKS_OUT.0 / STEP, most / STEP) * STEP;
                let half = side * (gap - WALL_THICKNESS) / 2;
                let depth = (near(&from.area) + half, near(&from.area) + half + side * WALL_THICKNESS);
                let depth = (depth.0.min(depth.1), depth.0.max(depth.1));
                let (room, sides) = (along(&self.room, 1 - axis), edges_of(edges, across));
                let (width, beside) = if open > 0 {
                    let end = edges.1 + sticks_out;
                    (((sides.0 - STICKS_OUT_BEHIND).max(room.0), end), (end, end + STRAFE_SPACE))
                } else {
                    let end = edges.0 - sticks_out;
                    ((end, (sides.1 + STICKS_OUT_BEHIND).min(room.1)), (end - STRAFE_SPACE, end))
                };
                let wall = Solid { area: rect(axis, depth, width), bottom: from.top - THICKNESS, top: self.sky };
                let mut stop = with_ledge(self.jump(from, self.block(area, top, Some(wall))));
                let beside = rect(axis, edges_of(along(&from.area, axis), ends), beside);
                stop.spaces[1] = Some(Space { from: beside, to: beside, around: 0, bottom: from.top, top: from.top + self.rules.jump_clearance() });
                self.room.grown(WALL_CLEARANCE).contains(&beside).then_some(stop)
            }
            Kind::ToLadder => {
                let facing = SIDES[link.to - 1];
                let axis = (facing.0 == 0) as usize;
                let side = facing.0 + facing.1;
                let face = middle[axis] + side * (LADDER_LEAN + rng.range(-4, 4) * STEP);
                let width = rng.range(4, 6) * 16;
                let low = middle[1 - axis] + rng.range(-8, 8) * STEP - width / 2;
                let climbable = rect(axis, edges_of((face, face), (face + side * LADDER_FACE, face)), (low, low + width));

                let bottom = (from.top + rng.range(0, 8) * STEP).max(self.floor_top + LADDER_FLOOR);
                let landing = layer_top(route[step + 1].spot[2]);
                let top = landing + rng.range(LADDER_DROP.0 / STEP, LADDER_DROP.1 / STEP) * STEP;
                let front = if side > 0 { along(&from.area, axis).0 - face } else { face - along(&from.area, axis).1 };
                let hard = difficulty(self.rules, &from.area, &climbable, 0)?;
                if front < LADDER_FRONT || bottom > from.top + LADDER_LIFT || !(target.0..=target.1).contains(&hard) || top + self.rules.player_height > self.sky {
                    return None;
                }
                let climb = rect(axis, edges_of((face, face), (face + side * LADDER_FRONT, face)), (low, low + width));
                let mut stop = self.jump(from, Stop { area: climbable, bottom, top, facing: Some(facing), wall: None, ledge: None, spaces: [None; 2] });
                stop.spaces[1] = Some(Space { from: climb, to: climb, around: 0, bottom: from.top, top: top + self.rules.player_height });
                Some(stop)
            }
            Kind::FromLadder => {
                let reach = ladder_reach(self.rules, from.top - top)?;
                let gap = round(reach * (LADDER_GAP.0 + rng.next_f64() * (LADDER_GAP.1 - LADDER_GAP.0)));
                let across = across(rng, 1 - axis, size[1 - axis]);
                let across = facing(across, along(&from.area, 1 - axis), next.is_some_and(|(next_axis, _, _)| next_axis != axis), 48)?;
                let area = rect(axis, at(gap)?, across);
                let drop_fits = (64..=128).contains(&(from.top - top));
                drop_fits.then(|| with_ledge(self.jump(from, self.block(area, top, None))))
            }
        }
    }

    fn block(&self, area: Rect, top: i32, wall: Option<Solid>) -> Stop {
        Stop { area, bottom: top - THICKNESS, top, facing: None, wall, ledge: None, spaces: [None; 2] }
    }

    fn jump(&self, from: &Stop, to: Stop) -> Stop {
        let (bottom, top) = match (from.facing, to.facing) {
            (Some(_), _) => (to.top, from.top + self.rules.player_height),
            (_, Some(_)) => (from.top, from.top + self.rules.jump_clearance()),
            _ => (from.top.min(to.top), from.top.max(to.top) + self.rules.jump_clearance()),
        };
        Stop { spaces: [Some(Space { from: from.area, to: to.area, around: self.rules.player_width, bottom, top }), None], ..to }
    }

    // The block itself, or the ladder with everything above it
    fn body(&self, stop: &Stop) -> Solid {
        match stop.facing {
            None => Solid { area: stop.area, bottom: stop.bottom, top: stop.top },
            Some(facing) => Solid { area: behind(&stop.area, facing), bottom: stop.bottom, top: self.sky },
        }
    }

    fn solids(&self, stop: &Stop) -> impl Iterator<Item = Solid> + Clone {
        [Some(self.body(stop)), stop.wall, stop.ledge].into_iter().flatten()
    }

    // How much distance a jump loses because it starts this high
    fn friction(&self, top: i32) -> f64 {
        if top - self.floor_top >= HIGH { EDGE_FRICTION } else { 0.0 }
    }

    // Whether this can come next without getting in the way of anything, or making a shortcut
    fn fits(&self, path: &[Stop], stop: &Stop) -> bool {
        let step = path.len();
        let news = self.solids(stop);
        if news.clone().any(|solid| !self.room.contains(&solid.area) || solid.bottom < self.floor_top + LADDER_FLOOR && solid.area.gap(&self.start) <= 0.0) {
            return false;
        }
        if stop.facing.is_none() && stop.top + self.rules.jump_clearance() > self.sky {
            return false;
        }
        let too_close = |a: &Solid, b: &Solid| a.top > b.bottom && b.top > a.bottom && a.area.gap(&b.area) < WALL_CLEARANCE as f64;
        // Something else just below an edge would make it unclear if a jump from there has the friction
        let is_below = |a: &Solid, b: &Solid| (a.top - b.top).abs() < HIGH + TOP_DRIFT && a.area.gap(&b.area) < LEDGE.1 as f64;
        // The last blocks are the likeliest to be too close
        path.iter().enumerate().rev().all(|(i, other)| {
            let (other_body, is_before) = (self.body(other), i + 1 == step);
            (is_before || !self.reachable(other, stop))
                && news.clone().all(|new| self.solids(other).all(|old| !too_close(&new, &old) && !is_below(&new, &old)))
                && stop.spaces.iter().flatten().all(|space| (is_before || !space.hits(&other_body)) && [other.wall, other.ledge].iter().flatten().all(|solid| !space.hits(solid)))
                && other.spaces.iter().flatten().all(|space| news.clone().all(|new| !space.hits(&new)))
        }) && self.ledges_fit(path, stop)
    }

    // Nobody can get to a later block from a ledge, or skip a block by way of one
    fn ledges_fit(&self, path: &[Stop], stop: &Stop) -> bool {
        let on_ledge = |stop: &Stop| stop.ledge.map(|ledge| Stop { ledge: stop.ledge, ..self.block(ledge.area, ledge.top, None) });
        let new = on_ledge(stop);
        if path.iter().filter_map(on_ledge).any(|old| self.reachable(&old, stop) || new.is_some_and(|new| self.reachable(&old, &new) || self.reachable(&new, &old))) {
            return false;
        }
        let Some(new) = new else { return true };
        let first = path.iter().position(|other| self.reachable(other, &new));
        let last = path.iter().rposition(|other| self.reachable(&new, other));
        first.zip(last).is_none_or(|(first, last)| last <= first + 1)
    }

    fn reachable(&self, from: &Stop, to: &Stop) -> bool {
        // Players can grab a ladder with their head
        let top = if to.facing.is_some() { to.bottom - self.rules.player_height } else { to.top };
        self.can_get_to(from, &to.area, top)
    }

    fn can_get_to(&self, from: &Stop, area: &Rect, top: i32) -> bool {
        if from.facing.is_some() {
            return ladder_reach(self.rules, from.top - top).is_some_and(|reach| from.area.gap(area) <= reach * LADDER_REACHABLE);
        }
        let friction = if from.ledge.is_some() { 0.0 } else { self.friction(from.top) };
        difficulty(self.rules, &from.area, area, top - from.top).is_some_and(|difficulty| difficulty + friction <= REACHABLE)
    }

    // Walls only have to go up to the ceiling if someone could get on top of them otherwise
    fn lower_walls(&self, rng: &mut dyn Rng, path: &mut [Stop]) {
        let highest = path.iter().filter(|stop| stop.facing.is_none()).map(|stop| stop.top).max().unwrap_or(0);
        for i in 0..path.len() {
            let Some(mut wall) = path[i].wall else { continue };
            let tops = [path[i].top + STRAFE_WALL_HEIGHT + rng.range(0, 4) * 8, highest + self.rules.jump_clearance()];
            if let Some(top) = tops.into_iter().find(|&top| top < self.sky && !path.iter().any(|stop| self.can_get_to(stop, &wall.area, top))) {
                wall.top = top;
                path[i].wall = Some(wall);
            }
        }
    }

    fn build(&self, ctx: &mut JumpContext, path: &[Stop]) {
        let group_id = ctx.segment_index.to_string();
        let block = |block_type, Solid { area, bottom, top }: Solid| Block {
            block_type,
            origin: Point { x: area.x0, y: area.y0, z: bottom },
            size: Dimension { w: area.w(), h: area.h(), d: top - bottom },
            group_id: group_id.clone(),
        };
        for stop in path {
            let body = self.body(stop);
            if let Some(facing) = stop.facing {
                let direction = match facing {
                    (1, 0) => Direction::East,
                    (0, 1) => Direction::North,
                    (-1, 0) => Direction::West,
                    _ => Direction::South,
                };
                ctx.map_il.ladders.push(Ladder { block: block(BlockType::Structure, Solid { top: stop.top, ..body }), direction });
                // Nobody can stand on the ladder with this on top of it
                ctx.map_il.jump_blocks.push(block(BlockType::Structure, Solid { bottom: stop.top, ..body }));
            } else {
                ctx.map_il.jump_blocks.push(block(BlockType::Jump, body));
            }
            for solid in [stop.wall, stop.ledge].into_iter().flatten() {
                ctx.map_il.jump_blocks.push(block(BlockType::Structure, solid));
            }
        }
    }
}

// Makes sure that a block is right across from the one before it. If one of its edges is where the next jump needs it, it
// grows on the other side, and otherwise it moves.
fn facing(block: (i32, i32), from: (i32, i32), keeps_edge: bool, at_least: i32) -> Option<(i32, i32)> {
    let (missing_low, missing_high) = ((from.0 + at_least - block.1).max(0), (block.0 - from.1 + at_least).max(0));
    let moved = match (missing_low, missing_high) {
        (0, 0) => block,
        // It only has to be bigger, which works as long as the edge isn't the one that has to move
        (0, by) if keeps_edge => (block.0 - by, block.1),
        (by, 0) if keeps_edge => (block.0, block.1 + by),
        (low, high) => (block.0 + low - high, block.1 + low - high),
    };
    (overlaps(moved, from, at_least) && moved.1 - moved.0 <= MAX_SIZE).then_some(moved)
}

fn overlaps(a: (i32, i32), b: (i32, i32), at_least: i32) -> bool {
    a.1.min(b.1) - a.0.max(b.0) >= at_least
}

fn edges_of(a: (i32, i32), b: (i32, i32)) -> (i32, i32) {
    (a.0.min(a.1).min(b.0).min(b.1), a.0.max(a.1).max(b.0).max(b.1))
}

// The block that a ladder is on
fn behind(climbable: &Rect, facing: Side) -> Rect {
    match facing {
        (1, 0) => Rect { x0: climbable.x0 - LADDER_THICKNESS, x1: climbable.x0, ..*climbable },
        (0, 1) => Rect { y0: climbable.y0 - LADDER_THICKNESS, y1: climbable.y0, ..*climbable },
        (-1, 0) => Rect { x0: climbable.x1, x1: climbable.x1 + LADDER_THICKNESS, ..*climbable },
        _ => Rect { y0: climbable.y1, y1: climbable.y1 + LADDER_THICKNESS, ..*climbable },
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::LazyLock;
    use super::*;
    use kz_map_il::map_il::MapIL;
    use crate::jump_generators::jump_generator::MapRules;
    use crate::map_il_generator::MapGenerator;
    use crate::rng::SplitMix64;
    use crate::segment::SegmentPoint;
    use crate::settings::{InputFlags, InputSettings, MapType};

    const SEEDS: u64 = 30;

    // Something solid or climbable, as it is in the finished map
    #[derive(Debug, Clone, Copy, PartialEq)]
    struct Body {
        area: Rect,
        bottom: i32,
        top: i32,
    }

    impl Body {
        fn of(block: &Block) -> Body {
            let end = block.origin + block.size;
            Body { area: Rect { x0: block.origin.x, y0: block.origin.y, x1: end.x, y1: end.y }, bottom: block.origin.z, top: end.z }
        }

        fn overlaps(&self, other: &Body) -> bool {
            overlap(&self.area, &other.area) && self.bottom < other.top && other.bottom < self.top
        }
    }

    // A block on the route, or the climbable part of a ladder. The first place is the floor.
    #[derive(Debug, Clone, Copy, PartialEq)]
    struct Place {
        body: Body,
        facing: Option<Direction>,
        // The wall in the way of the jump to it
        wall: Option<Body>,
        // Something close below the edge that the next jump starts from
        ledge: Option<Body>,
    }

    struct Room {
        name: String,
        length: Length,
        segment: Segment,
        exit: Point,
        map_il: MapIL,
        route: Vec<Place>,
        solids: Vec<Body>,
    }

    impl Room {
        fn new(length: Length, seed: u64) -> Room {
            let name = format!("{length:?}, seed {seed}");
            let segment = segment(length);
            let mut map_il = MapIL::default();
            let mut ctx = JumpContext {
                rng: &mut SplitMix64::new(seed),
                map_il: &mut map_il,
                jump_rules: &JumpRules::cs16(),
                map_rules: &MapRules::cs16(),
                segments: &mut vec![],
                segment_index: 7,
            };
            let exit = WfcGenerator.generate_jumps(&mut ctx, segment).unwrap_or_else(|error| panic!("{name}: {error}")).convert(segment);
            let route = route(&map_il, &segment);
            let solids = solids(&map_il);
            Room { name, length, segment, exit, map_il, route, solids }
        }

        fn floor(&self) -> i32 {
            self.route[0].body.top
        }

        fn sky(&self) -> i32 {
            self.segment.origin.z + self.segment.size.d - WALL_THICKNESS
        }

        // Every jump after the one from the floor
        fn jumps(&self) -> impl Iterator<Item = (Kind, &Place, &Place)> {
            self.route.windows(2).skip(1).map(|pair| (self.kind(&pair[0], &pair[1]), &pair[0], &pair[1]))
        }

        fn jumps_of(&self, wanted: Kind) -> Vec<(&Place, &Place)> {
            self.jumps().filter(|(kind, _, _)| *kind == wanted).map(|(_, from, to)| (from, to)).collect()
        }

        // What the player has to do, going by nothing but the blocks
        fn kind(&self, from: &Place, to: &Place) -> Kind {
            match (from.facing, to.facing) {
                (_, Some(_)) => Kind::ToLadder,
                (Some(_), _) => Kind::FromLadder,
                _ if to.wall.is_some() => Kind::Strafe,
                _ if to.body.top - from.body.top > 45 => Kind::Duck,
                _ if self.skill(from, to) >= 215.0 => Kind::Long,
                _ => Kind::Plain,
            }
        }

        fn skill(&self, from: &Place, to: &Place) -> f64 {
            how_hard(from, to) + if self.drop(from, &to.body.area) >= 70 { 10.0 } else { 0.0 }
        }

        // How far it is down from the edge of a block to whatever is in the 32 units past it, on the side of a jump. That
        // has to be on the same side of 70 everywhere along the edge.
        fn drop(&self, from: &Place, to: &Rect) -> i32 {
            let drops = self.drops(from, to);
            assert!(drops.iter().all(|drop| (*drop >= 70) == (drops[0] >= 70)), "{}: part of the edge of {from:?} has something close below it", self.name);
            drops.into_iter().max().unwrap()
        }

        fn drops(&self, from: &Place, to: &Rect) -> Vec<i32> {
            let area = from.body.area;
            let mut drops = vec![];
            for axis in 0..2 {
                let (edges, others) = (side(&area, axis), side(to, axis));
                let past = if others.0 > edges.1 { (edges.1, edges.1 + 32) } else if others.1 < edges.0 { (edges.0 - 32, edges.0) } else { continue };
                let along = side(&area, 1 - axis);
                drops.extend((along.0..along.1).step_by(4).map(|at| {
                    let strip = rect(axis, past, (at, at + 4));
                    let below = self.solids.iter().filter(|solid| solid.top < from.body.top && overlap(&solid.area, &strip)).map(|solid| solid.top).max();
                    from.body.top - below.unwrap_or(self.floor())
                }));
            }
            drops
        }

        // Whether anyone could get to something this high, also when jumping better than they should have to
        fn can_reach(&self, from: &Place, area: &Rect, top: i32) -> bool {
            let (dx, dy) = gaps(&from.body.area, area);
            if from.facing.is_some() {
                return from.body.top - top >= -18 && (dx as f64).hypot(dy as f64) <= push_reach(from.body.top - top);
            }
            let hard = hardness((dx, dy), top - from.body.top);
            // There can be a ledge on one of two sides
            hard <= 240.0 || hard <= 250.0 && self.drops(from, area).iter().any(|drop| *drop < 70)
        }

    }

    fn solids(map_il: &MapIL) -> Vec<Body> {
        map_il.jump_blocks.iter().chain(map_il.ladders.iter().map(|ladder| &ladder.block)).map(Body::of).collect()
    }

    fn overlap(a: &Rect, b: &Rect) -> bool {
        a.x0 < b.x1 && b.x0 < a.x1 && a.y0 < b.y1 && b.y0 < a.y1
    }

    fn segment(length: Length) -> Segment {
        let settings = InputSettings::new(GameType::CS16, MapType::Simple, 0, 1, 1 << InputFlags::EmbedTextures as u32).unwrap();
        let start = SegmentPoint { x: -1, y: -1, z: -1 };
        MapGenerator::new(settings, 0, String::new()).generate_segment(&mut MapIL::default(), start, WfcGenerator.room(GameType::CS16, length), 0)
    }

    // Finds the route in the finished blocks. They're in the order they're played. The wall in
    // front of a block and the ledge below it come right after it.
    fn route(map_il: &MapIL, segment: &Segment) -> Vec<Place> {
        let (low, size) = (segment.origin, segment.size);
        let floor = Rect { x0: low.x + WALL_THICKNESS, y0: low.y + WALL_THICKNESS, x1: low.x + size.w - WALL_THICKNESS, y1: low.y + size.h - WALL_THICKNESS };
        let mut route = vec![Place { body: Body { area: floor, bottom: low.z, top: low.z + WALL_THICKNESS }, facing: None, wall: None, ledge: None }];
        for block in &map_il.jump_blocks {
            let body = Body::of(block);
            let ladder = map_il.ladders.iter().find(|ladder| Body::of(&ladder.block).area == body.area && Body::of(&ladder.block).top == body.bottom);
            match (block.block_type, ladder) {
                (BlockType::Jump, None) => route.push(Place { body, facing: None, wall: None, ledge: None }),
                (BlockType::Structure, Some(ladder)) => route.push(Place { body: Body::of(&ladder.climbable()), facing: Some(ladder.direction), wall: None, ledge: None }),
                (BlockType::Structure, None) => {
                    let place = route.last_mut().unwrap();
                    let part = if body.top < place.body.top { &mut place.ledge } else { &mut place.wall };
                    assert!(part.is_none() && place.facing.is_none(), "too many walls or ledges for one block");
                    *part = Some(body);
                }
                other => panic!("{other:?} isn't part of a route"),
            }
        }
        assert_eq!(route.iter().filter(|place| place.facing.is_some()).count(), map_il.ladders.len());
        route
    }

    fn gaps(a: &Rect, b: &Rect) -> (i32, i32) {
        ((b.x0 - a.x1).max(a.x0 - b.x1).max(0), (b.y0 - a.y1).max(a.y0 - b.y1).max(0))
    }

    fn hardness((dx, dy): (i32, i32), rise: i32) -> f64 {
        let time = |rise: f64| (268.328 + (72000.0 - 1600.0 * (rise - 18.0)).sqrt()) / 800.0;
        let travel = ((dx - 32).max(0) as f64).hypot((dy - 32).max(0) as f64);
        if rise > 63 { f64::INFINITY } else { 32.0 + travel * time(0.0) / time(rise as f64) }
    }

    fn how_hard(from: &Place, to: &Place) -> f64 {
        hardness(gaps(&from.body.area, &to.body.area), to.body.top - from.body.top)
    }

    fn push_reach(drop: i32) -> f64 {
        270.0 * (2.0 * (drop + 18).max(0) as f64 / 800.0).sqrt() + 32.0
    }

    // The axis of a straight jump, the direction along it, and the gap
    fn straight(from: &Rect, to: &Rect) -> Option<(usize, i32, i32)> {
        match gaps(from, to) {
            (gap, 0) if gap > 0 => Some((0, if to.x0 > from.x0 { 1 } else { -1 }, gap)),
            (0, gap) if gap > 0 => Some((1, if to.y0 > from.y0 { 1 } else { -1 }, gap)),
            _ => None,
        }
    }

    fn side(area: &Rect, axis: usize) -> (i32, i32) {
        if axis == 0 { (area.x0, area.x1) } else { (area.y0, area.y1) }
    }

    static ROOMS: LazyLock<Vec<Room>> = LazyLock::new(|| {
        std::thread::scope(|scope| {
            let parts: Vec<_> = Length::ALL.into_iter().flat_map(|length| (0..SEEDS).step_by(5).map(move |first| (length, first)))
                .map(|(length, first)| scope.spawn(move || (first..first + 5).map(|seed| Room::new(length, seed)).collect::<Vec<Room>>())).collect();
            parts.into_iter().flat_map(|part| part.join().unwrap()).collect()
        })
    });

    #[test]
    fn hardness_is_the_flat_gap_that_would_be_just_as_hard() {
        for (gap, rise) in [(230, 0), (254, -32), (215, 16), (198, 32), (158, 56)] {
            assert!((hardness((gap, 0), rise) - 230.0).abs() < 1.0, "a gap of {gap} at {rise}");
            let (from, to) = (Rect { x0: -64, y0: 0, x1: 0, y1: 64 }, Rect { x0: gap, y0: 0, x1: gap + 64, y1: 64 });
            assert!((difficulty(&JumpRules::cs16(), &from, &to, rise).unwrap() - hardness((gap, 0), rise)).abs() < 0.01);
        }
        assert!((ladder_reach(&JumpRules::cs16(), 125).unwrap() - push_reach(125)).abs() < 0.01);
    }

    #[test]
    fn every_room_has_every_kind_of_jump() {
        for room in ROOMS.iter() {
            let jumps = room.route.len() - 1;
            let (expected, [long, duck, strafe, ladder]) = match room.length {
                Length::Min => (10..=12, [2, 1, 1, 1]),
                Length::Medium => (30..=36, [5, 3, 3, 2]),
                Length::Long => (40..=48, [7, 4, 4, 2]),
            };
            assert!(expected.contains(&jumps), "{}: {jumps} jumps", room.name);
            for (kind, at_least) in [(Kind::Long, long), (Kind::Duck, duck), (Kind::Strafe, strafe), (Kind::ToLadder, ladder), (Kind::FromLadder, ladder)] {
                let count = room.jumps_of(kind).len();
                assert!(count >= at_least, "{}: {count} jumps are {kind:?}", room.name);
            }

            let long: Vec<f64> = room.jumps_of(Kind::Long).iter().map(|(from, to)| room.skill(from, to)).collect();
            assert!(long.iter().any(|skill| *skill >= 225.0), "{}: {long:?}", room.name);
            assert!(long.iter().filter(|skill| **skill > 235.0).count() <= 1 && long.iter().all(|skill| *skill <= 240.0), "{}: {long:?}", room.name);
        }
    }

    // This many jumps in a row always have a whole stretch in them
    #[test]
    fn no_kind_of_jump_is_only_in_one_part_of_a_room() {
        for room in ROOMS.iter() {
            let kinds: Vec<Kind> = room.jumps().map(|(kind, _, _)| kind).collect();
            assert!(kinds.windows(4).all(|kinds| kinds.iter().any(|kind| *kind != kinds[0])), "{}: {kinds:?}", room.name);
            for part in kinds.windows(2 * STRETCH.1 as usize - 1) {
                let count = |wanted: Kind| part.iter().filter(|kind| **kind == wanted).count();
                assert!(count(Kind::Long) >= 2 && count(Kind::Duck) >= 1 && count(Kind::Strafe) >= 1, "{}: {part:?}", room.name);
            }
            let ladders: Vec<usize> = (0..kinds.len()).filter(|&i| kinds[i] == Kind::ToLadder).collect();
            assert!(ladders[0] < 12 && (room.length == Length::Min || kinds.len() - ladders[ladders.len() - 1] <= 26), "{}: {kinds:?}", room.name);
        }
    }

    #[test]
    fn no_jump_is_too_easy_or_too_hard() {
        for room in ROOMS.iter() {
            let first = &room.route[1];
            assert!(first.facing.is_none() && (18..=45).contains(&(first.body.top - room.floor())), "{}", room.name);
            for (kind, from, to) in room.jumps() {
                let (skill, rise) = (if from.facing.is_none() && to.facing.is_none() { room.skill(from, to) } else { 0.0 }, to.body.top - from.body.top);
                let name = format!("{}, {kind:?}: {skill:.1}, rise {rise}, {from:?} to {to:?}", room.name);
                assert!(kind == Kind::ToLadder || rise >= if kind == Kind::FromLadder { -128 } else { -96 }, "{name}");
                match kind {
                    Kind::Plain => assert!((160.0..=215.0).contains(&skill), "{name}"),
                    Kind::Duck => assert!((170.0..=215.0).contains(&skill) && (48..=60).contains(&rise), "{name}"),
                    Kind::Strafe => assert!((144.0..=176.0).contains(&skill) && rise == 0, "{name}"),
                    Kind::Long => {
                        let (axis, _, _) = straight(&from.body.area, &to.body.area).unwrap_or_else(|| panic!("{name}: not straight"));
                        let size = |place: &Place| side(&place.body.area, axis).1 - side(&place.body.area, axis).0;
                        assert!(size(from) >= 96 && size(to) >= 48, "{name}: from {} to {}", size(from), size(to));
                        let (a, b) = (side(&from.body.area, 1 - axis), side(&to.body.area, 1 - axis));
                        assert!(a.1.min(b.1) - a.0.max(b.0) >= 32, "{name}: from corner to corner");
                    }
                    _ => {}
                }
            }
            for place in room.route.iter().skip(1).filter(|place| place.facing.is_none()) {
                assert!(place.body.area.w() >= 32 && place.body.area.h() >= 32, "{}: {place:?}", room.name);
                assert!(place.body.top - room.floor() <= 560, "{}: a fall from {} can't be survived", room.name, place.body.top - room.floor());
            }
        }
    }

    // A ledge takes away the friction at an edge. Nobody can use it for anything else.
    #[test]
    fn ledges_only_help_with_their_own_jump() {
        let mut ledges = 0;
        for room in ROOMS.iter() {
            let top = |place: &Place| if place.facing.is_some() { place.body.bottom - 72 } else { place.body.top };
            for (i, place) in room.route.iter().enumerate() {
                let Some(ledge) = place.ledge else { continue };
                ledges += 1;
                let name = format!("{}: {ledge:?} below {i}", room.name);
                assert_eq!(room.kind(place, &room.route[i + 1]), Kind::Long, "{name}");
                assert!(room.drop(place, &room.route[i + 1].body.area) < 70 && place.body.top - ledge.top >= 64, "{name}");
                assert!(ledge.top - room.floor() > 64, "{name} can be reached from the floor");

                let on_ledge = Place { body: ledge, facing: None, wall: None, ledge: None };
                let reaches = |a: &Place, b: &Place| hardness(gaps(&a.body.area, &b.body.area), top(b) - a.body.top) <= 250.0;
                let (mut first, mut last) = (None, 0);
                for (k, other) in room.route.iter().enumerate().skip(1) {
                    if reaches(&on_ledge, other) {
                        assert!(k < i, "{name}: {k} can be reached");
                        last = k;
                    }
                    if room.can_reach(other, &ledge.area, ledge.top) {
                        first = first.or(Some(k));
                    }
                }
                assert!(first.is_none_or(|first| last <= first + 1), "{name}: it leads from {first:?} to {last}");
                for (k, other) in room.route.iter().enumerate().filter(|(k, _)| *k > i) {
                    let Some(other) = other.ledge else { continue };
                    let other = Place { body: other, ..on_ledge };
                    assert!(!reaches(&on_ledge, &other), "{name}: the ledge of {k} can be reached");
                }
            }
        }
        assert!(ledges > ROOMS.len() / 2, "only {ledges} ledges");
    }

    #[test]
    fn ladders_are_climbed_and_pushed_off_from() {
        for room in ROOMS.iter() {
            for places in room.route.windows(3).filter(|places| places[1].facing.is_some()) {
                let [before, ladder, after] = places else { unreachable!() };
                let name = format!("{}, {places:?}", room.name);
                let face = &ladder.body.area;
                let (axis, forward) = match ladder.facing.unwrap() {
                    Direction::East => (0, 1),
                    Direction::West => (0, -1),
                    Direction::North => (1, 1),
                    Direction::South => (1, -1),
                    _ => panic!("{name}"),
                };
                assert_eq!(side(face, axis).1 - side(face, axis).0, 4);
                assert!(side(face, 1 - axis).1 - side(face, 1 - axis).0 >= 64, "{name}");

                // The player gets to its front, high enough to grab it
                let front = |area: &Rect| if forward > 0 { side(area, axis).0 - side(face, axis).1 } else { side(face, axis).0 - side(area, axis).1 };
                assert!(before.facing.is_none() && front(&before.body.area) >= 32, "{name}");
                assert!(hardness(gaps(&before.body.area, face), 0) <= 215.0 && ladder.body.bottom - before.body.top <= 45, "{name}");

                // The push goes straight away from it, onto the next block
                let drop = ladder.body.top - after.body.top;
                let (_, _, gap) = straight(face, &after.body.area).unwrap_or_else(|| panic!("{name}: not straight"));
                assert!(after.facing.is_none() && front(&after.body.area) == gap && (64..=128).contains(&drop), "{name}");
                assert!((0.78..=0.88).contains(&(gap as f64 / push_reach(drop))), "{name}: gap {gap}, drop {drop}");

                // There's a block all the way up from its top
                let ladder_block = room.map_il.ladders.iter().find(|other| Body::of(&other.climbable()) == ladder.body).unwrap();
                let block = Body::of(&ladder_block.block);
                let above = Body { bottom: block.top, top: room.sky(), ..block };
                assert!(room.map_il.jump_blocks.iter().any(|other| other.block_type == BlockType::Structure && Body::of(other) == above), "{name}");

                // Nothing is in the way of the climb
                let climb = rect(axis, edges_of(side(face, axis), (side(face, axis).0 + forward * 32, side(face, axis).1 + forward * 32)), side(face, 1 - axis));
                let climb = Body { area: climb, bottom: before.body.top, top: ladder.body.top + 72 };
                assert!(climb.top <= room.sky() && room.solids.iter().all(|solid| *solid == block || !solid.overlaps(&climb)), "{name}");
            }
        }
    }

    #[test]
    fn strafe_jumps_only_go_around_the_end_of_their_wall() {
        for room in ROOMS.iter() {
            for (from, to) in room.jumps_of(Kind::Strafe) {
                let (a, b, wall) = (&from.body, &to.body, to.wall.unwrap());
                let name = format!("{}, {a:?} to {b:?}, {wall:?}", room.name);
                let (axis, forward, gap) = straight(&a.area, &b.area).unwrap_or_else(|| panic!("{name}: not straight"));
                assert!(a.top == b.top && (134..=176).contains(&gap), "{name}");
                assert!(wall.top - a.top >= 112 && wall.bottom < a.top && wall.top <= room.sky(), "{name}");

                // The wall is between them
                let (depth, width) = (side(&wall.area, axis), side(&wall.area, 1 - axis));
                let between = if forward > 0 { (side(&a.area, axis).1, side(&b.area, axis).0) } else { (side(&b.area, axis).1, side(&a.area, axis).0) };
                assert!(between.0 < depth.0 && depth.1 < between.1, "{name}");

                // One end is so far away that a jump around it would be much too long, or so close to the side of the room
                // that a player doesn't fit between them. The way around the other end is the only one.
                let floor = side(&room.route[0].body.area, 1 - axis);
                let (before, after) = ((depth.0 - between.0 - 32) as f64, (between.1 - depth.1 - 32) as f64);
                let is_closed = |open: i32| {
                    let past = |area: &Rect| if open > 0 { width.1 - side(area, 1 - axis).1 } else { side(area, 1 - axis).0 - width.0 };
                    let past = past(&a.area).min(past(&b.area));
                    let way_round = before.hypot(past as f64) + (depth.1 - depth.0 + 32) as f64 + after.hypot(past as f64);
                    let left_free = if open > 0 { floor.1 - width.1 } else { width.0 - floor.0 };
                    past >= 0 && (left_free < 32 || way_round >= 250.0 - 32.0 + 30.0)
                };
                assert!(is_closed(1) != is_closed(-1), "{name}: closed at {:?}", [is_closed(-1), is_closed(1)]);
                let open = if is_closed(1) { -1 } else { 1 };

                // Players can stand half over the edge of both blocks, and it's still in the way of every straight line
                let end = if open > 0 { width.1 } else { width.0 };
                let edge = |area: &Rect| if open > 0 { side(area, 1 - axis).1 } else { side(area, 1 - axis).0 };
                for block in [a, b] {
                    assert!((8..=24).contains(&(open * (end - edge(&block.area)))), "{name}");
                }

                // There's space to go around it
                let along = edges_of(side(&a.area, axis), side(&b.area, axis));
                let beside = Body { area: rect(axis, along, edges_of((end, end), (end + open * 64, end))), bottom: a.top, top: a.top + 117 };
                assert!(room.route[0].body.area.contains(&beside.area) && room.solids.iter().all(|solid| !solid.overlaps(&beside)), "{name}");

                let slowed = if room.drop(from, &b.area) >= 70 { 10.0 } else { 0.0 };
                assert!(turning_jump_lands(&a.area, &b.area, &wall.area, axis, open, slowed), "{name}: a turn doesn't get around the wall");
            }
        }
    }

    // Jumps off the corner next to the way around the wall, and turns back 120 degrees a second while strafing
    fn turning_jump_lands(a: &Rect, b: &Rect, wall: &Rect, axis: usize, open: i32, friction: f64) -> bool {
        let rules = JumpRules::cs16();
        let tick = 1.0 / rules.tick_rate;
        let half = rules.player_width as f64 / 2.0;
        let size = |area: &Rect, axis: usize| (side(area, axis).1 - side(area, axis).0) as f64;
        let (width, length) = (size(a, 1 - axis), size(a, axis));
        let sticks_out = if open > 0 { side(wall, 1 - axis).1 - side(a, 1 - axis).1 } else { side(a, 1 - axis).0 - side(wall, 1 - axis).0 } as f64;
        let (gap, near) = (a.gap(b), a.gap(wall) - half);
        let far = near + size(wall, axis) + 2.0 * half;

        let run_up = |runway: f64| {
            let (mut at, mut speed) = (0.0, 0.0_f64);
            while at < runway {
                let slowed = (speed - speed.max(rules.stop_speed) * rules.friction * tick).max(0.0);
                speed = (slowed + rules.accelerate * rules.max_speed * tick).min(rules.max_speed);
                at += speed * tick;
            }
            speed
        };

        // `out` is how far the middle of the player is past the side of the blocks, `along` how far past the edge
        (0..90).step_by(2).any(|degrees| {
            let mut direction = (degrees as f64).to_radians();
            let speed = run_up((length / direction.cos()).min(width / direction.sin()) - 4.0) - friction / 0.7323;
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
                if along > near && along < far && out < sticks_out + half || out + half > sticks_out + 64.0 {
                    return false;
                }
                if climb < 0.0 && height <= 0.0 {
                    return (gap - half..=gap + size(b, axis) + half).contains(&along) && (-size(b, 1 - axis) - half..=half).contains(&out);
                }
            }
        })
    }

    #[test]
    fn nothing_is_in_the_way_of_a_jump() {
        for room in ROOMS.iter() {
            for (kind, from, to) in room.jumps() {
                let (bottom, top) = match kind {
                    Kind::ToLadder => (from.body.top, from.body.top + 117),
                    Kind::FromLadder => (to.body.top, from.body.top + 72),
                    _ => (from.body.top.min(to.body.top), from.body.top.max(to.body.top) + 117),
                };
                assert!(top <= room.sky(), "{}", room.name);
                // The player can hang half over an edge, so 32 beside the blocks has to be free too. A ladder is on its own block.
                let ladder_blocks: Vec<Body> = room.map_il.ladders.iter().filter(|ladder| [from.body, to.body].contains(&Body::of(&ladder.climbable()))).map(|ladder| Body::of(&ladder.block)).collect();
                for solid in room.solids.iter().copied() {
                    let is_part = [from.body, to.body].contains(&solid) || Some(solid) == to.wall || ladder_blocks.iter().any(|ladder| ladder.area == solid.area);
                    let hits = solid.bottom < top && solid.top > bottom && sweep_hits(&from.body.area, &to.body.area, &solid.area.grown(32));
                    assert!(is_part || !hits, "{}: {solid:?} is in the way from {from:?} to {to:?}", room.name);
                }
            }
        }
    }

    #[test]
    fn no_jump_can_be_skipped() {
        for room in ROOMS.iter() {
            // A player can grab a ladder with their head
            let top = |place: &Place| if place.facing.is_some() { place.body.bottom - 72 } else { place.body.top };
            for (i, from) in room.route.iter().enumerate().skip(1) {
                for (j, to) in room.route.iter().enumerate().skip(i + 2) {
                    assert!(!room.can_reach(from, &to.body.area, top(to)), "{}: {j} can be reached from {i}", room.name);
                }
                for wall in room.route.iter().filter_map(|place| place.wall).filter(|wall| wall.top < room.sky()) {
                    assert!(!room.can_reach(from, &wall.area, wall.top), "{}: the wall {wall:?} can be reached from {i}", room.name);
                }
            }
            for (i, place) in room.route.iter().enumerate().skip(1) {
                let height = if place.facing.is_some() { place.body.bottom } else { place.body.top } - room.floor();
                let at_least = if place.facing.is_some() { 128 } else if i > 2 { 65 } else { 0 };
                assert!(height >= at_least, "{}: {i} can be reached from the floor", room.name);
            }
        }
    }

    #[test]
    fn everything_is_inside_the_room_and_apart() {
        for room in ROOMS.iter() {
            let floor = room.route[0].body.area;
            let solids = &room.solids;
            for (i, solid) in solids.iter().enumerate() {
                assert!(floor.grown(-16).contains(&solid.area) && solid.bottom > room.floor() && solid.top <= room.sky(), "{}: {solid:?}", room.name);
                assert!(solids[..i].iter().all(|other| !other.overlaps(solid)), "{}: {solid:?} is inside something else", room.name);
            }
            for ladder in &room.map_il.ladders {
                let climbable = Body::of(&ladder.climbable());
                assert!(solids.iter().all(|solid| !solid.overlaps(&climbable)), "{}: {climbable:?} is inside something else", room.name);
            }
            let blocks = room.map_il.jump_blocks.iter().chain(room.map_il.ladders.iter().map(|ladder| &ladder.block));
            assert!(blocks.into_iter().all(|block| block.group_id == "7"));
        }
    }

    #[test]
    fn the_start_is_free_and_the_exit_is_on_the_last_block() {
        for room in ROOMS.iter() {
            let (start, width) = WfcGenerator.start(room.segment);
            let start = Body { area: Rect::point(start.x, start.y).grown(width / 2), bottom: room.floor(), top: room.floor() + 117 };
            assert!(room.solids.iter().all(|solid| !solid.overlaps(&start)), "{}", room.name);

            let last = room.route.last().unwrap();
            assert!(last.facing.is_none() && last.body.area.w() >= 64 && last.body.area.h() >= 64, "{}", room.name);
            assert!(last.body.area.contains(&Rect::point(room.exit.x, room.exit.y).grown(24)) && room.exit.z == last.body.top, "{}", room.name);
        }
    }

    // Someone who falls can land anywhere on the floor
    #[test]
    fn the_start_and_the_first_block_can_be_walked_to_from_everywhere() {
        const STEP: i32 = 8;
        for room in ROOMS.iter() {
            let floor = room.route[0].body.area.grown(-16);
            let in_the_way: Vec<Rect> = room.solids.iter().filter(|solid| solid.bottom < room.floor() + 72).map(|solid| solid.area).collect();
            let (columns, rows) = (floor.w() / STEP + 1, floor.h() / STEP + 1);
            let at = |i: i32| Rect::point(floor.x0 + i % columns * STEP, floor.y0 + i / columns * STEP);
            let is_free: Vec<bool> = (0..columns * rows).map(|i| in_the_way.iter().all(|solid| !solid.grown(16).grown(-1).contains(&at(i)))).collect();

            let start = Rect::point(room.segment.player_start.x, room.segment.player_start.y);
            let first = (0..columns * rows).find(|&i| is_free[i as usize] && at(i).gap(&start) < STEP as f64).unwrap();
            let mut walked = vec![false; is_free.len()];
            walked[first as usize] = true;
            let mut queue = vec![first];
            while let Some(i) = queue.pop() {
                let (x, y) = (i % columns, i / columns);
                for (x, y) in SIDES.map(|(dx, dy)| (x + dx, y + dy)) {
                    if (0..columns).contains(&x) && (0..rows).contains(&y) && is_free[(y * columns + x) as usize] && !walked[(y * columns + x) as usize] {
                        walked[(y * columns + x) as usize] = true;
                        queue.push(y * columns + x);
                    }
                }
            }
            assert_eq!(walked, is_free, "{}: part of the floor is closed off", room.name);
            assert!((0..columns * rows).any(|i| walked[i as usize] && at(i).gap(&room.route[1].body.area) <= 32.0), "{}", room.name);
        }
    }

    #[test]
    fn a_seed_always_gives_the_same_room() {
        for (length, seed) in [(Length::Min, 3), (Length::Medium, 4), (Length::Long, 5)] {
            let (first, second) = (Room::new(length, seed), Room::new(length, seed));
            assert_eq!(first.map_il, second.map_il);
            assert_eq!(first.exit, second.exit);
        }
    }

    #[test]
    fn rooms_are_different() {
        for length in Length::ALL {
            let rooms: Vec<&Room> = ROOMS.iter().filter(|room| room.length == length).collect();
            let way = |from: &Place, to: &Place| {
                let (dx, dy) = from.body.area.offset_to(&to.body.area);
                (dx as i32, dy as i32, to.body.top - from.body.top)
            };
            // The kinds of jumps, and the compass direction of each
            let mut routes: Vec<Vec<(usize, i32, i32)>> = rooms.iter().map(|room| room.jumps().map(|(kind, from, to)| {
                let (dx, dy, _) = way(from, to);
                (kind as usize, dx / 100, dy / 100)
            }).collect()).collect();
            routes.sort();
            routes.dedup();
            assert!(routes.len() == rooms.len(), "{length:?} rooms have {} routes", routes.len());

            // Along both axes, up and down, and not in line with a grid
            let jumps: Vec<(i32, i32, i32)> = rooms.iter().flat_map(|room| room.jumps()).map(|(_, from, to)| way(from, to)).collect();
            let share = |test: &dyn Fn(&(i32, i32, i32)) -> bool| jumps.iter().filter(|jump| test(jump)).count() * 100 / jumps.len();
            for part in [share(&|jump| jump.0 > 100), share(&|jump| jump.0 < -100), share(&|jump| jump.1 > 100), share(&|jump| jump.1 < -100)] {
                assert!(part >= 15, "only {part}% of the jumps in {length:?} rooms go this way");
            }
            assert!(share(&|jump| jump.2 < 0) >= 10 && share(&|jump| jump.2 > 0) >= 25);
            let sizes: std::collections::BTreeSet<(i32, i32)> = rooms.iter().flat_map(|room| &room.route[1..]).map(|place| (place.body.area.w(), place.body.area.h())).collect();
            assert!(sizes.len() > 40, "only {} sizes", sizes.len());
            let corners: std::collections::BTreeSet<i32> = rooms.iter().flat_map(|room| &room.route[1..]).map(|place| place.body.area.x0.rem_euclid(CELL)).collect();
            assert!(corners.len() > 20, "blocks start at {} places in a cell", corners.len());
        }
    }

    #[test]
    fn a_room_of_another_size_is_an_error() {
        let segment = Segment { segment_dimension: SegmentDimension { w: 9, h: 9, d: 9 }, ..segment(Length::Min) };
        let mut ctx = JumpContext {
            rng: &mut SplitMix64::new(1),
            map_il: &mut MapIL::default(),
            jump_rules: &JumpRules::cs16(),
            map_rules: &MapRules::cs16(),
            segments: &mut vec![],
            segment_index: 0,
        };
        assert!(WfcGenerator.generate_jumps(&mut ctx, segment).is_err());
    }

    fn site(length: Length) -> Site<'static> {
        static RULES: LazyLock<JumpRules> = LazyLock::new(JumpRules::cs16);
        Site::new(&segment(length), &RULES)
    }

    // The first two stretches of a few rooms. The second one has to work around the first. The shortest rooms only have one.
    fn with_legs(count: u64, check: impl Fn(&str, &Course, &Leg, &mut dyn Rng) + Sync) {
        std::thread::scope(|scope| {
            for (length, seed) in Length::ALL.into_iter().flat_map(|length| (0..count).map(move |seed| (length, seed))) {
                let check = &check;
                scope.spawn(move || {
                    let (site, mut rng) = (site(length), SplitMix64::new(seed));
                    let board = Board::new(site.columns, site.rules);
                    let course = Course::new(&mut rng, &site, &board, stretches(length));
                    let first = (0..50).find_map(|_| course.leg(&mut rng, 0, None, vec![], Taken::new(&board), vec![])).unwrap();
                    check(&format!("{length:?}, seed {seed}, first stretch"), &course, &first, &mut rng);
                    if stretches(length) == 1 {
                        return;
                    }
                    let second = (0..50).find_map(|_| {
                        let (route, path) = course.solve(&mut rng, &first)?;
                        course.next(&mut rng, &first, &route, path)
                    }).unwrap();
                    check(&format!("{length:?}, seed {seed}, second stretch"), &course, &second, &mut rng);
                });
            }
        });
    }

    // A solved grid, and the route through it
    fn solved(leg: &Leg<'_>, rng: &mut dyn Rng) -> (Vec<Cell>, Vec<Visit>) {
        (0..50).find_map(|_| {
            let mut wave = leg.wave.clone();
            let route = wave.collapse(rng)?;
            Some((wave.cells, route))
        }).unwrap()
    }

    #[test]
    fn a_solved_grid_follows_every_rule() {
        with_legs(3, |name, _, leg, rng| {
            let (cells, route) = solved(leg, rng);
            let (board, wave) = (leg.wave.board, &leg.wave);
            let mut used: Vec<(u32, usize, Spot, &Cell)> = board.spots.iter().map(|&(at, spot)| (cells[at].all_steps(), at, spot, &cells[at]))
                .filter(|(steps, _, _, _)| *steps != 0).map(|(steps, at, spot, cell)| (steps.trailing_zeros(), at, spot, cell)).collect();
            used.sort_by_key(|(step, _, _, _)| *step);

            // One cell for every step, and one way through all of them
            assert_eq!(used.iter().map(|(step, _, _, _)| *step).collect::<Vec<_>>(), (1..=route.len() as u32).collect::<Vec<_>>());
            assert_eq!(used.iter().map(|(_, _, spot, _)| *spot).collect::<Vec<_>>(), route.iter().map(|visit| visit.spot).collect::<Vec<_>>());
            assert!((wave.route.fewest..=wave.most).contains(&(route.len() as u32)));
            assert!(leg.start.is_none_or(|start| start.spot == route[0].spot && !start.is_ladder()), "{name}");
            for (i, (_, at, _, cell)) in used.iter().enumerate() {
                assert!(cell.is_decided() && cell.used);
                let (content, comes, goes) = (cell.content().unwrap(), cell.comes.trailing_zeros() as usize, cell.goes.trailing_zeros() as usize);
                assert_eq!(comes == FLOOR, i == 0);
                assert_eq!(goes == END, i == used.len() - 1);
                assert!(board.arrives[content] >> comes & 1 == 1 && board.leaves[content] >> goes & 1 == 1);
                if goes != END {
                    let (_, next, _, next_cell) = used[i + 1];
                    assert_eq!(board.target(*at, goes), next);
                    assert_eq!(next_cell.comes, 1 << goes);
                    assert!(board.after[comes] >> goes & 1 == 1, "{name}: {comes} and {goes} can't follow each other");
                    // None of the stretches before it is in the way
                    assert!(leg.taken.links[*at] >> goes & 1 == 0 && (i == 0 || leg.taken.contents[*at] >> content & 1 == 0));
                }
            }
            for (kind, needed) in wave.needs {
                let steps = wave.needed_steps.count_ones() as usize - 1;
                assert!(route[..steps].iter().filter(|visit| visit.goes.is_some_and(|link| link.kind == kind)).count() >= needed as usize, "{name}: {kind:?}");
            }
            let kinds: Vec<Kind> = route.iter().filter_map(|visit| visit.goes).map(|link| link.kind).collect();
            assert!(kinds.windows(4).all(|kinds| kinds.iter().any(|kind| *kind != kinds[0])), "{name}: {kinds:?}");

            let headroom = board.headroom;
            for (i, (_, at, [x, y, z], cell)) in used.iter().enumerate() {
                let is_ladder = cell.content() != Some(BLOCK);
                for (j, (_, other_at, [ox, oy, oz], other)) in used.iter().enumerate().filter(|(j, _)| *j != i) {
                    let other_is_ladder = other.content() != Some(BLOCK);
                    let away = [ox - x, oy - y, oz - z];
                    if j > i + 1 {
                        assert!(!board.reach[is_ladder as usize][other_is_ladder as usize].contains(&away), "{name}: {j} can be reached from {i}");
                    }
                    // Nothing above it, and nothing in the way of its jump
                    assert!((away[0], away[1]) != (0, 0) || !(0..=headroom).contains(&away[2]));
                    let goes = cell.goes.trailing_zeros() as usize;
                    if goes == END || board.target(*at, goes) == *other_at {
                        continue;
                    }
                    let (way, link) = (&board.ways[goes], &board.links[goes]);
                    let is_beside = way.columns.contains(&(away[0], away[1]));
                    assert!(!is_beside || away[2] > way.high || away[2] < way.low && !other_is_ladder, "{name}: {j} is in the way of the jump from {i}");
                    if link.kind == Kind::Strafe {
                        assert!(!board.wall([*x, *y, *z], link).any(|column| column == (*ox, *oy)) || away[2] < -headroom && !other_is_ladder);
                    }
                }
            }
        });
    }

    // Taking away only what can't be part of a solution means that a solved grid can be decided again, in any order
    #[test]
    fn propagation_never_takes_away_a_solution() {
        with_legs(3, |name, _, leg, rng| {
            let (cells, route) = solved(leg, rng);
            let mut wave = leg.wave.clone();
            let mut steps: Vec<usize> = (0..route.len()).collect();
            while !steps.is_empty() {
                let step = steps.swap_remove(rng.range(0, steps.len() as i32 - 1) as usize);
                let at = wave.board.at(route[step].spot);
                let cell = &cells[at];
                let module = Module {
                    content: cell.content().unwrap(),
                    comes: cell.comes.trailing_zeros() as usize,
                    goes: cell.goes.trailing_zeros() as usize,
                    step: step as u32 + 1,
                };
                assert_eq!(wave.decide(at, Some(module)), Ok(()), "{name}, step {step} at {:?}", route[step].spot);
            }
            // All the other cells are empty then
            assert!(wave.cells.iter().zip(&cells).all(|(cell, other)| cell.steps == other.steps));
        });
    }

    // Everything there is to know about a grid, except for the shortcuts it takes to find things faster
    fn known(wave: &Wave) -> (Vec<Cell>, Vec<Told>, Route, Vec<[Options; CONTENTS]>, usize) {
        assert!(wave.queue.is_empty() && !wave.queued.contains(&true) && wave.pending.iter().all(|pending| *pending == Pending::default()));
        (wave.cells.clone(), wave.told.clone(), wave.route.clone(), wave.options.clone(), wave.trail.len())
    }

    // Every step that's left has a way in and a way out, and the entropy is that of all the modules that are left
    fn check_grid(wave: &Wave) {
        let board = wave.board;
        for &(at, _) in &wave.spots {
            let cell = &wave.cells[at];
            let mut weights = vec![if cell.used { 0.0 } else { wave.emptiness[at] }];
            for content in (0..CONTENTS).filter(|&content| cell.steps[content] != 0) {
                let (comes, goes) = (cell.comes & board.arrives[content], cell.goes & board.leaves[content]);
                let ways_in = bits(comes).fold(0, |steps, link| steps | wave.steps_in(at, link));
                let ways_out = bits(goes).fold(0, |steps, link| steps | wave.steps_out(at, link));
                assert_eq!(cell.steps[content] & ways_in & ways_out, cell.steps[content]);
                weights.extend(bits(comes).flat_map(|_| bits(goes).map(|link| board.weight(link) as f64)));
            }
            let total: f64 = weights.iter().sum();
            let entropy: f64 = weights.iter().filter(|weight| **weight > 0.0).map(|weight| -weight / total * (weight / total).ln()).sum();
            assert!((wave.entropy_of(at) - entropy).abs() < 0.001, "{} isn't {entropy}", wave.entropy_of(at));
        }
    }

    #[test]
    fn contradictions_are_found_and_undone() {
        let contradictions = AtomicUsize::new(0);
        with_legs(2, |_, _, leg, rng| {
            let mut wave = leg.wave.clone();
            let noise = vec![0.0; wave.spots.len()];
            check_grid(&wave);
            for turn in 0..150 {
                let Some(at) = wave.lowest_entropy(&noise) else { break };
                let entropy = wave.entropy_of(at);
                assert!(wave.spots.iter().all(|&(other, _)| wave.cells[other].is_decided() || wave.entropy_of(other) >= entropy));

                // Any cell will do, because that gives more contradictions than the one with the lowest entropy
                let open: Vec<usize> = wave.spots.iter().map(|(at, _)| *at).filter(|&at| !wave.cells[at].is_decided()).collect();
                let at = if turn % 3 == 0 { at } else { open[rng.range(0, open.len() as i32 - 1) as usize] };
                let before = known(&wave);
                let choice = Choice { mark: wave.trail.len(), route: wave.route.clone(), tried: vec![] };
                let Some(module) = wave.draw(rng, at, &[]) else { continue };
                let result = wave.decide(at, module);
                let steps: Vec<[u32; CONTENTS]> = wave.cells.iter().map(|cell| cell.steps).collect();
                wave.undo(&choice);
                assert!(known(&wave) == before, "something is different after undoing {module:?}");
                assert_eq!(wave.decide(at, module), result);
                if result.is_ok() {
                    assert!(wave.cells.iter().zip(steps).all(|(cell, steps)| cell.steps == steps));
                    if turn % 10 == 0 {
                        check_grid(&wave);
                    }
                } else {
                    contradictions.fetch_add(1, Ordering::Relaxed);
                    wave.undo(&choice);
                }
            }
        });
        let contradictions = contradictions.into_inner();
        assert!(contradictions >= 10, "only {contradictions} contradictions");
    }

    #[test]
    fn two_cells_cant_be_the_same_step() {
        with_legs(1, |_, _, leg, _| {
            let mut wave = leg.wave.clone();
            let step = 5;
            let can_be: Vec<usize> = wave.spots.iter().map(|(at, _)| *at).filter(|&at| wave.cells[at].all_steps() >> step & 1 == 1).collect();
            for at in [can_be[0], can_be[can_be.len() - 1]] {
                wave.set_used(at);
                wave.forbid(at, 0..CONTENTS, !(1 << step));
            }
            assert_eq!(wave.propagate(), Err(Contradiction));
        });
    }
}
