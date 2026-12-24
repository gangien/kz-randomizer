use kz_map_il::geometry::{Dimension, Point};
use kz_map_il::map_il::{Block, BlockType, Direction, Ladder};
use crate::map_il_generator::{WALL_THICKNESS, ZONE_SIDE};
use crate::rng::Rng;
use crate::segment::{IntraSegmentPoint, Segment, SegmentDimension};
use crate::settings::{GameType, Length};
use super::jump_generator::{JumpContext, JumpGenerator, JumpRules};
use super::jump_physics::{air_time, direction_towards, sweep_hits, Rect, GRID};

const WALL_CLEARANCE: i32 = 16;
// Heights and the gaps of straight jumps
const STEP: i32 = 4;
const SIDES: [Direction; 4] = [Direction::North, Direction::East, Direction::South, Direction::West];

// A difficulty is the length of a flat gap that's just as hard. Skill also counts the edge friction: next to a drop
// like this the player slows down in the last steps of the run-up, which costs about this much.
const FRICTION_DROP: i32 = 70;
const FRICTION: f64 = 10.0;
// Less than this under a platform, and there could be less of a drop next to it
const SPACE_BELOW: i32 = FRICTION_DROP - WALL_THICKNESS;

const PLAIN: (f64, f64) = (164.0, 212.0);
const DUCK: (f64, f64) = (174.0, 212.0);
const LONG: (f64, f64) = (217.0, 234.0);
// Every room has a long jump that's at least this hard
const LONGER: f64 = 225.0;
// And sometimes one of these
const HARDEST: (f64, f64) = (236.0, 239.5);
const HARDEST_CHANCE: f64 = 0.15;
// Someone with perfect strafes might still make a jump like this, so it counts as a shortcut
const REACHABLE: f64 = 250.0;
const TO_LADDER: (f64, f64) = (130.0, 200.0);

const MAX_DROP: i32 = 96;
// A plain jump gets a bit higher than this, and a duck jump a bit higher than the highest duck rise
const MAX_PLAIN_RISE: i32 = 40;
const DUCK_RISE: (i32, i32) = (48, 60);
const LONG_RISE: (i32, i32) = (-64, 28);

const MIN_SIZE: i32 = 32;
const MAX_SIZE: i32 = 64;
// Long jumps need a run-up and some space to land
const MIN_RUN_UP: i32 = 96;
const MAX_RUN_UP: i32 = 128;
const MIN_LANDING: i32 = 48;
const EXIT_SIZE: i32 = 64;
const MAX_WIDE_SIZE: i32 = 96;

// The jumps with a wall in the way, which sticks out on both sides
const STRAFE_GAP: (f64, f64) = (144.0, 176.0);
const STICKS_OUT: (i32, i32) = (8, 24);
const STRAFE_SPACE: i32 = 64;
const STRAFE_WALL_HEIGHT: i32 = 112;
const MAX_WALLED_WIDTH: i32 = 96;

const LADDER_DEPTH: i32 = 32;
const LADDER_WIDTH: (i32, i32) = (64, 96);
const LADDER_THICKNESS: i32 = 4;
const LADDER_DROP: (i32, i32) = (64, 128);
// How much higher you are after a ladder. Lower than this, and you could skip the ladder.
const LADDER_CLIMB: (i32, i32) = (64, 144);
// The part of the way you could get from a ladder without strafing
const LADDER_REACH: (f64, f64) = (0.82, 0.866);
const LADDER_PUSH: f64 = 270.0;

// Lower blocks can be reached from the floor, and lower ladders can be grabbed from it. A block at exactly this height
// also has no edge friction.
const ABOVE_FLOOR: i32 = 68;
const STAY_LOW_CHANCE: f64 = 0.5;
const LADDER_ABOVE_FLOOR: i32 = 128;
const FIRST_RISE: (i32, i32) = (32, 44);
const FIRST_DISTANCE: (f64, f64) = (96.0, 320.0);
// Someone with full health survives a fall from here in CS 1.6, even with a jump on top
const MAX_FALL: i32 = 584;

// Nothing hangs lower than this over the place where the player arrives
const START_CLEARANCE: i32 = 128;

// A route grows in stages, each with a tree of its own that starts where the last one ended. These are the jumps in one.
const STAGE_JUMPS: (i32, i32) = (5, 6);
// Platforms are at most this much higher than their stage should be by then. A ladder always goes up a lot.
const MAX_AHEAD: i32 = 64;
const MAX_AHEAD_ON_LADDER: i32 = 128;
// The last stage should end this far under the highest platform there can be
const TOP_SPACE: i32 = 32;
const EARLY_LADDER_CHANCE: f64 = 0.7;
const MAX_IN_A_ROW: usize = 3;

// About how far one jump gets you, and how high
const STRIDE: f64 = 230.0;
const CLIMB: f64 = 48.0;
// Nodes that get this much less close to a point than the best one are just as good
const SLACK: f64 = 48.0;
// How often a node grows a kind of jump that its stage doesn't have yet, if it can
const MISSING_CHANCE: f64 = 0.7;
// How much jumps turn away from the point they go to: 0 is not at all, and 1 is up to a right angle
const SPREAD: f64 = 0.85;
const TRIES_PER_JUMP: usize = 6;
// A node that can't grow this many times is given up. Without the first one there's no tree, so that gets more.
const MAX_FAILURES: usize = 6;
const MAX_ROOT_FAILURES: usize = 60;
const NODES: usize = 80;
const POINTS_PER_NODE: usize = 3;
// How often another random point is tried, if the route so far is in the way there
const TRIES_PER_POINT: usize = 10;
const TREES: usize = 2000;
// How often a route that can't get any further loses its last stage, and then the one before it, and so on
const BACK_CHANCE: f64 = 0.5;
// How many random places are looked at to see how much space a route leaves for the next stages
const OPEN_SPOTS: usize = 60;
const OPEN_WEIGHT: f64 = 8.0;
const CLOSE: f64 = 600.0;

pub struct TreeGenerator;

impl JumpGenerator for TreeGenerator {
    fn name(&self) -> &'static str {
        "Tree"
    }

    fn game_types(&self) -> &'static [GameType] {
        &[GameType::CS16]
    }

    fn room(&self, _game_type: GameType, length: Length) -> SegmentDimension {
        let (w, h, d) = match length {
            Length::Min => (2, 2, 1),
            Length::Medium => (3, 3, 2),
            Length::Long => (4, 4, 2),
        };
        SegmentDimension { w, h, d }
    }

    fn generate_jumps(&self, ctx: &mut JumpContext, segment: Segment) -> Result<IntraSegmentPoint, String> {
        let space = Space::new(&segment, ctx.jump_rules);
        let stages = space.stages(&mut *ctx.rng);
        let route = space.route(&mut *ctx.rng, &stages)
            .ok_or_else(|| format!("TreeGenerator found no route for room {}", ctx.segment_index))?;

        let block = |block_type: BlockType, area: Rect, bottom: i32, top: i32| Block {
            block_type,
            origin: Point { x: area.x0, y: area.y0, z: bottom },
            size: Dimension { w: area.w(), h: area.h(), d: top - bottom },
            group_id: ctx.segment_index.to_string(),
        };
        for node in &route {
            if let Some(Solid { area, bottom, top }) = node.obstacle {
                let mut structure_bottom = bottom;
                if let Some(rungs) = node.rungs {
                    ctx.map_il.ladders.push(Ladder { block: block(BlockType::Structure, area, bottom, rungs.climbable.top), direction: rungs.direction });
                    // The whole ladder block can be climbed, so what keeps players off its top is another one
                    structure_bottom = rungs.climbable.top;
                }
                ctx.map_il.jump_blocks.push(block(BlockType::Structure, area, structure_bottom, top));
            }
            let Solid { area, bottom, top } = node.platform;
            ctx.map_il.jump_blocks.push(block(BlockType::Jump, area, bottom, top));
        }

        let Solid { area: Rect { x0, y0, x1, y1 }, top, .. } = route[route.len() - 1].platform;
        Ok(segment.point_inside(Point { x: (x0 + x1) / 2, y: (y0 + y1) / 2, z: top }))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Plain, Long, Duck, Strafe, Ladder
}

const KINDS: [Kind; 5] = [Kind::Plain, Kind::Long, Kind::Duck, Kind::Strafe, Kind::Ladder];

#[derive(Debug, Clone, Copy)]
struct Solid {
    area: Rect,
    bottom: i32,
    top: i32,
}

#[derive(Debug, Clone, Copy)]
struct Rungs {
    climbable: Solid,
    direction: Direction,
}

// The space that a player needs to get from one area to the other, without the half that can hang over the edges
#[derive(Debug, Clone, Copy)]
struct Flight {
    from: Rect,
    to: Rect,
    bottom: i32,
    top: i32,
}

// What the route to a node has
#[derive(Debug, Clone, Copy, Default)]
struct Tally {
    // In this stage
    jumps: usize,
    kinds: [usize; KINDS.len()],
    // In the whole route
    longer: usize,
    hardest: usize,
    in_a_row: usize,
}

// A platform, with the jump that leads to it. Together with its ancestors it's a playable course.
#[derive(Debug, Clone)]
struct Node {
    parent: usize,
    kind: Kind,
    skill: f64,
    platform: Solid,
    // The wall of a strafe jump, or the column with the ladder on it
    obstacle: Option<Solid>,
    rungs: Option<Rungs>,
    flights: Vec<Flight>,
    // The nodes whose wall has to go up to the ceiling, because someone could land on it from here
    raises: Vec<usize>,
    tally: Tally,
    failures: usize,
}

// A place where a player can start a jump: a platform, or the top of a ladder
#[derive(Debug, Clone, Copy)]
struct Foothold {
    area: Rect,
    top: i32,
    has_friction: bool,
}

// What's on a part of a route, from the highest down. New jumps are high up as well, so most of it is too low to matter.
#[derive(Default)]
struct Placed {
    footholds: Vec<Foothold>,
    solids: Vec<Solid>,
    flights: Vec<Flight>,
    // The ones that don't go up to the ceiling, and whose they are
    walls: Vec<(usize, Solid)>,
    raised: Vec<usize>,
}

// A new jump has to fit in with everything on the way to it: what was there before its tree, and what the tree added
struct Past<'t> {
    last: Solid,
    placed: [&'t Placed; 2],
}

struct Tree {
    // The route so far, and then everything that grew from its end
    nodes: Vec<Node>,
    root: usize,
    // The route so far, without its last platform, because that's where the first jumps start
    placed: Placed,
}

// A part of the route
struct Stage {
    // The jumps it has at least
    needs: [usize; KINDS.len()],
    low: i32,
    climb: i32,
    highest: i32,
    is_last: bool,
}

struct Space<'a> {
    rules: &'a JumpRules,
    room: Rect,
    floor_top: i32,
    sky_bottom: i32,
    max_top: i32,
    start: Rect,
    // Each pair of stages has a duck jump, and most have a ladder
    stage_pairs: usize,
    // How far someone can get, squared, for every rise from the highest one down. Without and with edge friction.
    reach: [Vec<f64>; 2],
}

impl Solid {
    fn platform(area: Rect, top: i32) -> Solid {
        Solid { area, bottom: top - WALL_THICKNESS, top }
    }

    // Also if it's a bit lower, because then it could take away the edge friction
    fn is_near(&self, other: &Solid) -> bool {
        self.bottom < other.top + SPACE_BELOW && other.bottom < self.top + SPACE_BELOW && self.area.gap(&other.area) < MIN_SIZE as f64
    }
}

impl Flight {
    fn hits(&self, solid: &Solid, player_width: i32) -> bool {
        self.bottom < solid.top && solid.bottom < self.top && sweep_hits(&self.from, &self.to, &solid.area.grown(player_width))
    }
}

impl Placed {
    fn solids_above(&self, height: i32) -> impl Iterator<Item = &Solid> {
        self.solids.iter().take_while(move |solid| solid.top > height)
    }

    fn flights_above(&self, height: i32) -> impl Iterator<Item = &Flight> {
        self.flights.iter().take_while(move |flight| flight.top > height)
    }
}

impl Tree {
    // The nodes of the route to this one, from the last to the first
    fn way_back(&self, from: usize) -> impl Iterator<Item = usize> {
        std::iter::successors(Some(from), |&at| Some(self.nodes[at].parent)).take_while(|&at| at != 0)
    }
}

impl Stage {
    // Someone can get back down after a ladder, but it always goes up a lot
    fn max_top(&self, jumps: usize, kind: Kind) -> i32 {
        let ahead = if kind == Kind::Ladder { MAX_AHEAD_ON_LADDER } else { MAX_AHEAD };
        (self.low + self.climb * jumps as i32 / STAGE_JUMPS.1 + ahead).min(self.highest)
    }

    fn max_climb(&self, from: &Node, kind: Kind) -> i32 {
        self.max_top(from.tally.jumps + kind.jumps(), kind) - from.platform.top
    }
}

impl Kind {
    // You jump onto a ladder and off it
    fn jumps(self) -> usize {
        if self == Kind::Ladder { 2 } else { 1 }
    }
}

impl Tally {
    fn of(&self, kind: Kind) -> usize {
        self.kinds[kind as usize]
    }

    fn with(mut self, last: Kind, kind: Kind, skill: f64) -> Tally {
        self.jumps += kind.jumps();
        self.kinds[kind as usize] += 1;
        self.longer += (kind == Kind::Long && skill >= LONGER) as usize;
        self.hardest += (kind == Kind::Long && skill >= HARDEST.0) as usize;
        self.in_a_row = if kind == last { self.in_a_row + 1 } else { 1 };
        self
    }

    fn missing(&self, stage: &Stage, kind: Kind) -> usize {
        let long = (kind == Kind::Long && stage.is_last && self.longer == 0) as usize;
        stage.needs[kind as usize].saturating_sub(self.of(kind)).max(long)
    }

    // The fewest jumps that can still give this stage everything
    fn jumps_missing(&self, stage: &Stage) -> usize {
        KINDS.iter().map(|&kind| self.missing(stage, kind) * kind.jumps()).sum()
    }
}

impl Node {
    fn solids(&self) -> impl Iterator<Item = &Solid> {
        [Some(&self.platform), self.obstacle.as_ref(), self.rungs.as_ref().map(|rungs| &rungs.climbable)].into_iter().flatten()
    }
}

impl<'a> Space<'a> {
    fn new(seg: &Segment, rules: &'a JumpRules) -> Space<'a> {
        let inset = WALL_THICKNESS + WALL_CLEARANCE;
        let floor_top = seg.origin.z + WALL_THICKNESS;
        let sky_bottom = seg.origin.z + seg.size.d - WALL_THICKNESS;
        let mut space = Space {
            rules,
            room: Rect {
                x0: seg.origin.x + inset,
                y0: seg.origin.y + inset,
                x1: seg.origin.x + seg.size.w - inset,
                y1: seg.origin.y + seg.size.h - inset,
            },
            floor_top,
            sky_bottom,
            max_top: (floor_top + MAX_FALL).min(sky_bottom - rules.jump_clearance()),
            start: Rect::centred(seg.player_start.x as f64, seg.player_start.y as f64, ZONE_SIDE, ZONE_SIDE),
            stage_pairs: match seg.segment_dimension.w * seg.segment_dimension.h {
                ..=4 => 1,
                5..=9 => 3,
                _ => 4,
            },
            reach: [vec![], vec![]],
        };
        let lowest = -seg.size.d - rules.player_height;
        space.reach = [REACHABLE, REACHABLE - FRICTION].map(|difficulty| {
            (lowest..=space.highest_rise()).rev().map(|rise| {
                let travel = space.gap(difficulty, rise) - rules.player_width as f64;
                travel * travel
            }).collect()
        });
        space
    }

    fn highest_rise(&self) -> i32 {
        self.rules.jump_height() as i32 + self.rules.duck_jump_bonus()
    }

    // The first stage stays low, where nothing is in its way yet. The others climb, because it's hard to stay out of reach
    // of what's above you, and each climbs more than the last one, because there's more and more in the way.
    fn stages(&self, rng: &mut dyn Rng) -> Vec<Stage> {
        let (pairs, count) = (self.stage_pairs, 2 * self.stage_pairs);
        let lowest = self.floor_top + ABOVE_FLOOR;
        let highest = self.max_top - self.rules.jump_height() as i32;
        let level = |i: usize| lowest + (highest - TOP_SPACE - lowest) * (i * i.saturating_sub(1)) as i32 / (count * (count - 1)) as i32;
        // The first stage is too low for a ladder, and the last one is too high, unless there's no other
        let ladders: Vec<usize> = if pairs == 1 { vec![1] } else { (1..pairs).map(|pair| 2 * pair - rng.chance(EARLY_LADDER_CHANCE) as usize).collect() };
        let ducks: Vec<usize> = (0..pairs).map(|pair| 2 * pair + rng.chance(0.5) as usize).collect();
        (0..count).map(|i| {
            let mut needs = [0; KINDS.len()];
            needs[Kind::Long as usize] = 1;
            needs[Kind::Duck as usize] = ducks.contains(&i) as usize;
            needs[if ladders.contains(&i) { Kind::Ladder } else { Kind::Strafe } as usize] = 1;
            Stage { needs, low: level(i), climb: level(i + 1) - level(i), highest, is_last: i + 1 == count }
        }).collect()
    }

    fn route(&self, rng: &mut dyn Rng, stages: &[Stage]) -> Option<Vec<Node>> {
        let start = Node {
            parent: 0,
            kind: Kind::Plain,
            skill: 0.0,
            platform: Solid { area: self.start, bottom: self.floor_top, top: self.floor_top },
            obstacle: None,
            rungs: None,
            flights: vec![],
            raises: vec![],
            tally: Tally::default(),
            failures: 0,
        };
        let mut routes = vec![vec![start]];
        for _ in 0..TREES {
            let done = routes.len() - 1;
            let Some(stage) = stages.get(done) else { return Some(routes.pop()?.split_off(1)) };
            let tree = self.grow(rng, &routes[done], stage);
            match self.best_route(rng, &tree, stage, stages.get(done + 1)) {
                Some(longer) => routes.push(longer),
                // Sometimes there's no space left where the route is now, so it has to go back
                None => while routes.len() > 1 && rng.chance(BACK_CHANCE) {
                    routes.pop();
                },
            }
        }
        None
    }

    // Every random point pulls the node that can get closest to it one jump towards it. Most of those points are in
    // parts of the room that the tree hasn't reached yet, so that's where it goes.
    fn grow(&self, rng: &mut dyn Rng, route: &[Node], stage: &Stage) -> Tree {
        let root = route.len() - 1;
        let mut tree = Tree { nodes: route.to_vec(), root, placed: Placed::default() };
        tree.nodes[root].tally = Tally { jumps: 0, kinds: [0; KINDS.len()], ..tree.nodes[root].tally };
        let nodes = route.iter().enumerate().skip(1);
        nodes.for_each(|(at, node)| self.place(&mut tree.placed, at, node, at != root));
        Space::sort(&mut tree.placed);

        for _ in 0..NODES * POINTS_PER_NODE {
            let point = self.random_point(rng, &tree.placed, stage);
            let Some(from) = self.closest(rng, &tree, point) else { break };
            match self.extend(rng, &tree, from, point, stage) {
                Some(node) => tree.nodes.push(node),
                None => tree.nodes[from].failures += 1,
            }
            if tree.nodes.len() == root + NODES {
                break;
            }
        }
        tree
    }

    // Mostly where a platform would still fit in with the route so far
    fn random_point(&self, rng: &mut dyn Rng, placed: &Placed, stage: &Stage) -> Point {
        let heights = (stage.low, stage.max_top(STAGE_JUMPS.1 as usize, Kind::Plain));
        let mut random = || Point { z: rng.range(heights.0, heights.1), ..self.random_spot(rng) };
        let mut point = random();
        for _ in 1..TRIES_PER_POINT {
            if self.is_open(placed, &Space::small_platform(point)) {
                break;
            }
            point = random();
        }
        point
    }

    fn small_platform(Point { x, y, z }: Point) -> Solid {
        Solid::platform(Rect::point(x, y).grown(MIN_LANDING / 2), z)
    }

    fn random_spot(&self, rng: &mut dyn Rng) -> Point {
        Point { x: rng.range(self.room.x0, self.room.x1), y: rng.range(self.room.y0, self.room.y1), z: self.floor_top }
    }

    // Many nodes can get about equally close, and then any of them will do
    fn closest(&self, rng: &mut dyn Rng, tree: &Tree, point: Point) -> Option<usize> {
        // How far away the best jump from this node still ends, squared
        let left = |(i, node): (usize, &Node)| {
            if node.failures >= if i == 0 { MAX_ROOT_FAILURES } else { MAX_FAILURES } || node.tally.jumps >= STAGE_JUMPS.1 as usize {
                return f64::INFINITY;
            }
            let (x, y) = node.platform.area.centre();
            let up = (point.z - node.platform.top) as f64;
            let flat = (distance((point.x as f64 - x, point.y as f64 - y)) - STRIDE).max(0.0);
            let high = (up - CLIMB).max(-up - MAX_DROP as f64).max(0.0);
            flat * flat + high * high
        };
        let left: Vec<f64> = tree.nodes[tree.root..].iter().enumerate().map(left).collect();
        let closest = left.iter().copied().fold(f64::INFINITY, f64::min);
        if closest == f64::INFINITY {
            return None;
        }
        let enough = closest.sqrt() + SLACK;
        let good = || (0..left.len()).filter(|&node| left[node] <= enough * enough);
        let chosen = rng.range(0, good().count() as i32 - 1) as usize;
        good().nth(chosen).map(|node| tree.root + node)
    }

    fn extend(&self, rng: &mut dyn Rng, tree: &Tree, from: usize, point: Point, stage: &Stage) -> Option<Node> {
        let node = &tree.nodes[from];
        let kind = if from == 0 { Kind::Plain } else { self.pick_kind(rng, node, stage)? };
        let climb = stage.max_climb(node, kind);
        let recent = self.recent(tree, from);
        let past = Past { last: node.platform, placed: [&recent, &tree.placed] };

        let mut best: Option<(f64, Node)> = None;
        for _ in 0..TRIES_PER_JUMP {
            let new = match kind {
                _ if from == 0 => self.first_jump(rng),
                Kind::Plain | Kind::Duck => self.free_jump(rng, node, kind, point, climb),
                Kind::Long => self.long_jump(rng, node, point, climb),
                Kind::Strafe => self.strafe_jump(rng, node, &past),
                Kind::Ladder => self.ladder_jump(rng, node, climb),
            };
            let Some(mut new) = new else { continue };
            new.parent = from;
            if !self.fits(&past, &mut new, stage) {
                continue;
            }
            let (x, y) = new.platform.area.centre();
            let flat = distance((point.x as f64 - x, point.y as f64 - y));
            let left = distance((flat, (point.z - new.platform.top) as f64));
            if best.as_ref().is_none_or(|(closest, _)| left < *closest) {
                best = Some((left, new));
            }
        }
        best.map(|(_, new)| new)
    }

    fn place(&self, placed: &mut Placed, at: usize, node: &Node, with_platform: bool) {
        if with_platform {
            placed.footholds.push(self.foothold(&node.platform));
            placed.solids.push(node.platform);
        }
        placed.footholds.extend(node.rungs.as_ref().map(Space::ladder_top));
        placed.solids.extend(node.solids().skip(1));
        placed.walls.extend(node.obstacle.filter(|wall| wall.top < self.sky_bottom).map(|wall| (at, wall)));
        placed.flights.extend(&node.flights);
    }

    fn sort(placed: &mut Placed) {
        placed.footholds.sort_by_key(|foothold| -foothold.top);
        placed.solids.sort_by_key(|solid| -solid.top);
        placed.flights.sort_by_key(|flight| -flight.top);
    }

    // What this tree added on the way to a node, without the platform of the node itself
    fn recent(&self, tree: &Tree, from: usize) -> Placed {
        let mut recent = Placed::default();
        for at in tree.way_back(from).take_while(|&at| at > tree.root) {
            let node = &tree.nodes[at];
            self.place(&mut recent, at, node, at != from);
            for &whose in &node.raises {
                recent.raised.push(whose);
                recent.solids.extend(tree.nodes[whose].obstacle.map(|wall| self.above(&wall)));
            }
        }
        if from != tree.root && tree.root != 0 {
            let platform = tree.nodes[tree.root].platform;
            recent.footholds.push(self.foothold(&platform));
            recent.solids.push(platform);
        }
        Space::sort(&mut recent);
        recent
    }

    // What a wall still needs to go up to the ceiling
    fn above(&self, wall: &Solid) -> Solid {
        Solid { bottom: wall.top, top: self.sky_bottom, ..*wall }
    }

    // The floor is the only thing that can be close enough under an edge. Other blocks this close would be in the way.
    fn foothold(&self, platform: &Solid) -> Foothold {
        Foothold { area: platform.area, top: platform.top, has_friction: platform.top - self.floor_top >= FRICTION_DROP }
    }

    fn ladder_top(rungs: &Rungs) -> Foothold {
        Foothold { area: rungs.climbable.area, top: rungs.climbable.top, has_friction: false }
    }

    fn friction(&self, from: &Solid) -> f64 {
        if self.foothold(from).has_friction { FRICTION } else { 0.0 }
    }

    // Mostly one that this stage doesn't have yet on the way to this node, or good routes would be rare
    fn pick_kind(&self, rng: &mut dyn Rng, from: &Node, stage: &Stage) -> Option<Kind> {
        let area = from.platform.area;
        let possible = |&kind: &Kind| {
            let climb = stage.max_climb(from, kind);
            let (most, has_space) = match kind {
                Kind::Plain => (2, climb >= -MAX_DROP),
                Kind::Long => (2, climb >= LONG_RISE.0 && area.w().max(area.h()) >= MIN_RUN_UP),
                Kind::Duck => (2, climb >= DUCK_RISE.0),
                Kind::Strafe => (1, climb >= 0 && area.w().min(area.h()) >= MIN_LANDING),
                Kind::Ladder => (stage.needs[kind as usize], climb >= LADDER_CLIMB.0 && from.platform.top >= self.floor_top + LADDER_ABOVE_FLOOR),
            };
            has_space && from.tally.of(kind) < most && !(from.kind == kind && from.tally.in_a_row >= MAX_IN_A_ROW)
        };
        let any: Vec<Kind> = KINDS.into_iter().filter(possible).collect();
        let missing: Vec<Kind> = any.iter().copied().filter(|&kind| from.tally.missing(stage, kind) > 0).collect();
        let kinds = if !missing.is_empty() && rng.chance(MISSING_CHANCE) { missing } else { any };
        (!kinds.is_empty()).then(|| kinds[rng.range(0, kinds.len() as i32 - 1) as usize])
    }

    fn node(&self, from: &Node, kind: Kind, skill: f64, platform: Solid) -> Node {
        let flight = Flight {
            from: from.platform.area,
            to: platform.area,
            bottom: from.platform.top.min(platform.top),
            top: from.platform.top.max(platform.top) + self.rules.jump_clearance(),
        };
        let tally = from.tally.with(from.kind, kind, skill);
        Node { parent: 0, kind, skill, platform, obstacle: None, rungs: None, flights: vec![flight], raises: vec![], tally, failures: 0 }
    }

    // Off the floor, not too far from where the player arrives
    fn first_jump(&self, rng: &mut dyn Rng) -> Option<Node> {
        let (w, h) = self.size(rng, &Tally::default());
        let (x, y) = self.start.centre();
        let (dx, dy) = direction_towards(rng, (0.0, 0.0));
        let away = between(rng, FIRST_DISTANCE);
        let platform = Solid::platform(Rect::centred(x + away * dx, y + away * dy, w, h), self.floor_top + steps(rng, FIRST_RISE, STEP));
        // The player can come from any side
        let around = platform.area.grown(self.rules.player_width);
        let flight = Flight { from: around, to: around, bottom: self.floor_top, top: platform.top + self.rules.jump_clearance() };
        let tally = Tally { jumps: 1, ..Tally::default() };
        Some(Node { parent: 0, kind: Kind::Plain, skill: 0.0, platform, obstacle: None, rungs: None, flights: vec![flight], raises: vec![], tally, failures: 0 })
    }

    // In any direction, but more or less towards the point
    fn free_jump(&self, rng: &mut dyn Rng, node: &Node, kind: Kind, point: Point, climb: i32) -> Option<Node> {
        let from = &node.platform;
        let (rise, range) = match kind {
            Kind::Duck => (steps(rng, (DUCK_RISE.0, DUCK_RISE.1.min(climb)), STEP), DUCK),
            _ => (self.rise(rng, from, point, (-MAX_DROP, MAX_PLAIN_RISE.min(climb))), PLAIN),
        };
        let friction = self.friction(from);
        let difficulty = between(rng, range) - friction;
        let (w, h) = self.size(rng, &node.tally);
        let (x, y) = from.area.centre();
        let towards = direction((point.x as f64 - x, point.y as f64 - y));
        let aside = direction_towards(rng, (0.0, 0.0));
        let (dx, dy) = direction((towards.0 + SPREAD * aside.0, towards.1 + SPREAD * aside.1));

        let mut away = self.gap(difficulty, rise);
        loop {
            let area = Rect::centred(x + away * dx, y + away * dy, w, h);
            let real = self.difficulty(&from.area, &area, rise)?;
            if real >= difficulty {
                return (real + friction <= range.1).then(|| self.node(node, kind, real + friction, Solid::platform(area, from.top + rise)));
            }
            away += GRID as f64;
        }
    }

    // Straight along the run-up
    fn long_jump(&self, rng: &mut dyn Rng, node: &Node, point: Point, climb: i32) -> Option<Node> {
        let (from, tally) = (&node.platform, &node.tally);
        let side = SIDES[rng.range(0, 3) as usize];
        let (along, across) = along_and_across(&from.area, side);
        if along < MIN_RUN_UP {
            return None;
        }
        let range = if tally.hardest == 0 && rng.chance(HARDEST_CHANCE) {
            HARDEST
        } else if tally.longer == 0 && rng.chance(0.5) {
            (LONGER + 1.0, LONG.1)
        } else {
            LONG
        };
        let rise = self.rise(rng, from, point, (LONG_RISE.0, LONG_RISE.1.min(climb)));
        let friction = self.friction(from);
        let gap = snap_to_step(self.gap(between(rng, range) - friction, rise));

        let size = self.size(rng, tally);
        let (length, width) = if is_along_x(side) { size } else { (size.1, size.0) };
        let length = length.max(MIN_LANDING);
        // Far enough in front of each other to jump straight
        let aside = (across + width) / 2 - MIN_SIZE;
        let shift = steps(rng, (-aside, aside), STEP);
        let area = ahead(side, edge_middle(&from.area, side), (gap, gap + length), (shift - width / 2, shift + width / 2));

        let skill = self.difficulty(&from.area, &area, rise)? + friction;
        let good = if range == HARDEST { range } else { (range.0 - 1.0, range.1 + 1.0) };
        (skill >= good.0 && skill <= good.1).then(|| self.node(node, Kind::Long, skill, Solid::platform(area, from.top + rise)))
    }

    // Both platforms are equally wide and the wall sticks out on both sides, so every straight line hits it
    fn strafe_jump(&self, rng: &mut dyn Rng, node: &Node, past: &Past) -> Option<Node> {
        let from = &node.platform;
        let side = SIDES[rng.range(0, 3) as usize];
        let (along, across) = along_and_across(&from.area, side);
        if along < MIN_LANDING || !(MIN_LANDING..=MAX_WALLED_WIDTH).contains(&across) {
            return None;
        }
        let friction = self.friction(from);
        let gap = snap_to_step(between(rng, STRAFE_GAP) - friction);
        let size = self.size(rng, &node.tally);
        let length = (if is_along_x(side) { size.0 } else { size.1 }).max(MIN_LANDING);
        let (left, right) = (-across / 2 - steps(rng, STICKS_OUT, STEP), across / 2 + steps(rng, STICKS_OUT, STEP));

        let edge = edge_middle(&from.area, side);
        let platform = Solid::platform(ahead(side, edge, (gap, gap + length), (-across / 2, across / 2)), from.top);
        let wall_starts = (gap - WALL_THICKNESS) / 2;
        let mut wall = Solid {
            area: ahead(side, edge, (wall_starts, wall_starts + WALL_THICKNESS), (left, right)),
            bottom: from.top - WALL_THICKNESS,
            top: from.top + STRAFE_WALL_HEIGHT,
        };
        // If someone can land on top of it, it goes up to the ceiling
        if past.placed.iter().any(|placed| self.is_reached(placed, &wall)) {
            wall.top = self.sky_bottom;
        }

        let mut new = self.node(node, Kind::Strafe, gap as f64 + friction, platform);
        // A flight already keeps things a player's width away
        let beside = STRAFE_SPACE - self.rules.player_width;
        let space = (left - beside, right + beside);
        new.flights[0].from = ahead(side, edge, (-along, 0), space);
        new.flights[0].to = ahead(side, edge, (gap, gap + length), space);
        new.obstacle = Some(wall);
        Some(new)
    }

    // Onto a ladder that faces `side`, up to its top, and off it to a platform straight in front of it
    fn ladder_jump(&self, rng: &mut dyn Rng, node: &Node, climb: i32) -> Option<Node> {
        let from = &node.platform;
        let side = SIDES[rng.range(0, 3) as usize];
        let (_, across) = along_and_across(&from.area, side);
        let width = steps(rng, LADDER_WIDTH, 2 * GRID);
        let gap = self.gap(between(rng, TO_LADDER), 0) - self.rules.player_width as f64;

        // The platform before it is always in front of the ladder, but mostly not straight in front
        let (front, middle) = if rng.chance(0.25) {
            let aside = (across + width) / 2 - MIN_SIZE;
            (gap, steps(rng, (-aside, aside), STEP))
        } else {
            let (forward, sideways) = direction_towards(rng, (1.0, 0.0));
            let aside = snap_to_step(gap * sideways.abs()) + self.rules.player_width + (across + width) / 2;
            (gap * forward, if sideways > 0.0 { aside } else { -aside })
        };
        let front = snap_to_step(front) + self.rules.player_width + LADDER_THICKNESS;

        let drop = steps(rng, LADDER_DROP, STEP);
        let top = from.top + steps(rng, (LADDER_CLIMB.0, LADDER_CLIMB.1.min(climb)), STEP);
        let reach = LADDER_PUSH * (2.0 * (drop + self.rules.duck_jump_bonus()) as f64 / self.rules.gravity).sqrt() + self.rules.player_width as f64;
        let landing = snap_to_step(reach * between(rng, LADDER_REACH)) - front;
        let size = self.size(rng, &node.tally);
        let (length, landing_width) = if is_along_x(side) { size } else { (size.1, size.0) };
        let (length, landing_width) = (length.max(MIN_LANDING), landing_width.max(MIN_LANDING));

        let edge = edge_middle(&from.area, opposite(side));
        let sides = (middle - width / 2, middle + width / 2);
        let climbable = Solid { area: ahead(side, edge, (-front, LADDER_THICKNESS - front), sides), bottom: from.top, top: top + drop };
        let column = Solid { area: ahead(side, edge, (-front - LADDER_DEPTH, -front), sides), bottom: from.top, top: self.sky_bottom };
        let platform = Solid::platform(ahead(side, edge, (landing, landing + length), (middle - landing_width / 2, middle + landing_width / 2)), top);

        let difficulty = self.difficulty(&from.area, &climbable.area, 0)?;
        let mut new = self.node(node, Kind::Ladder, difficulty, platform);
        let clearance = self.rules.jump_clearance();
        new.flights = vec![
            Flight { from: from.area, to: climbable.area, bottom: from.top, top: from.top + clearance },
            Flight { from: climbable.area, to: climbable.area, bottom: from.top, top: climbable.top + clearance },
            Flight { from: climbable.area, to: platform.area, bottom: top, top: climbable.top + clearance },
        ];
        new.obstacle = Some(column);
        new.rungs = Some(Rungs { climbable, direction: side });
        Some(new)
    }

    fn size(&self, rng: &mut dyn Rng, tally: &Tally) -> (i32, i32) {
        let run_up = if tally.of(Kind::Long) == 0 { 0.55 } else { 0.25 };
        if rng.chance(run_up) {
            let (long, short) = (steps(rng, (MIN_RUN_UP, MAX_RUN_UP), GRID), steps(rng, (MIN_LANDING, MAX_SIZE), GRID));
            if rng.chance(0.5) { (long, short) } else { (short, long) }
        } else if rng.chance(0.3) {
            (EXIT_SIZE, EXIT_SIZE)
        } else if rng.chance(0.15) {
            (steps(rng, (MAX_SIZE, MAX_WIDE_SIZE), GRID), steps(rng, (MAX_SIZE, MAX_WIDE_SIZE), GRID))
        } else {
            (steps(rng, (MIN_SIZE, MAX_SIZE), GRID), steps(rng, (MIN_SIZE, MAX_SIZE), GRID))
        }
    }

    // Mostly towards the height of the point
    fn rise(&self, rng: &mut dyn Rng, from: &Solid, point: Point, (lowest, highest): (i32, i32)) -> i32 {
        let to_low = self.floor_top + ABOVE_FLOOR - from.top;
        if (lowest..=highest).contains(&to_low) && rng.chance(STAY_LOW_CHANCE) {
            return to_low;
        }
        let up = (point.z > from.top) != rng.chance(0.2);
        steps(rng, if up && highest > 0 { (0, highest) } else { (lowest, highest.min(0)) }, STEP)
    }

    // Also raises the walls that someone could land on from the new node
    fn fits(&self, past: &Past, new: &mut Node, stage: &Stage) -> bool {
        new.tally.jumps + new.tally.jumps_missing(stage) <= STAGE_JUMPS.1 as usize
            && new.platform.top <= stage.max_top(new.tally.jumps, new.kind)
            && self.fits_the_room(new)
            && !self.gives_shortcut(past, new)
            && !self.gets_in_the_way(past, new)
            && self.raise_walls(past, new)
    }

    fn fits_the_room(&self, node: &Node) -> bool {
        let (platform, width) = (&node.platform, self.rules.player_width);
        let on_the_route = node.parent == 0 || platform.top >= self.floor_top + ABOVE_FLOOR;
        let ladder_fits = node.rungs.is_none_or(|Rungs { climbable, .. }| {
            climbable.bottom >= self.floor_top + LADDER_ABOVE_FLOOR && climbable.top <= self.max_top && !node.flights[..2].iter().any(|flight| flight.hits(platform, width))
        });
        // There's always a way around the wall that isn't through the side of the room
        let strafe_fits = node.kind != Kind::Strafe || node.flights.iter().all(|flight| {
            let inside = self.room.grown(WALL_CLEARANCE - width);
            inside.contains(&flight.from) && inside.contains(&flight.to)
        });
        on_the_route && ladder_fits && strafe_fits
            && node.solids().all(|solid| self.room.contains(&solid.area) && (solid.bottom >= self.floor_top + START_CLEARANCE || solid.area.gap(&self.start) > 0.0))
    }

    // Whether the new node can be reached from an earlier part of its route, other than by its own jump
    fn gives_shortcut(&self, past: &Past, new: &Node) -> bool {
        // The last platform can only reach the ladder
        new.rungs.is_some() && self.reaches(&self.foothold(&past.last), &new.platform)
            || past.placed.iter().any(|placed| {
                self.is_reached(placed, &new.platform) || new.rungs.as_ref().is_some_and(|rungs| self.is_grabbed(placed, rungs))
            })
    }

    fn gets_in_the_way(&self, past: &Past, new: &Node) -> bool {
        let width = self.rules.player_width;
        let flights_bottom = new.flights.iter().map(|flight| flight.bottom).min().unwrap_or(0);
        let solids_bottom = new.solids().map(|solid| solid.bottom).min().unwrap_or(0);
        // The jump starts on the last platform, but the way off a ladder can come back to it
        new.flights.iter().skip(1).any(|flight| flight.hits(&past.last, width))
            || new.solids().any(|solid| past.last.is_near(solid))
            || past.placed.iter().any(|placed| {
                placed.solids_above(flights_bottom).any(|solid| new.flights.iter().any(|flight| flight.hits(solid, width)))
                    || placed.flights_above(solids_bottom).any(|flight| new.solids().any(|solid| flight.hits(solid, width)))
                    || placed.solids_above(solids_bottom - SPACE_BELOW).any(|other| new.solids().any(|solid| other.is_near(solid)))
            })
    }

    // Nobody can stand on a wall. One that's too low now goes up to the ceiling, if it fits there.
    fn raise_walls(&self, past: &Past, new: &mut Node) -> bool {
        let width = self.rules.player_width;
        let new_places = [Some(self.foothold(&new.platform)), new.rungs.as_ref().map(Space::ladder_top)];
        for &(whose, wall) in past.placed.iter().flat_map(|placed| &placed.walls) {
            if past.placed[0].raised.contains(&whose) || !new_places.iter().flatten().any(|foothold| self.reaches(foothold, &wall)) {
                continue;
            }
            let above = self.above(&wall);
            let is_in_the_way = |solid: &Solid| solid.area != wall.area && solid.is_near(&above);
            let is_free = !new.flights.iter().any(|flight| flight.hits(&above, width))
                && !new.solids().any(is_in_the_way)
                && !is_in_the_way(&past.last)
                && !past.placed.iter().any(|placed| {
                    placed.flights_above(above.bottom).any(|flight| flight.hits(&above, width))
                        || placed.solids_above(above.bottom - SPACE_BELOW).any(is_in_the_way)
                });
            if !is_free {
                return false;
            }
            new.raises.push(whose);
        }
        true
    }

    // Whether anyone can land on it. What goes up to the ceiling has no space on top.
    fn reaches(&self, from: &Foothold, to: &Solid) -> bool {
        to.top < self.sky_bottom && self.is_in_reach(from, &to.area, to.top - from.top)
    }

    fn is_reached(&self, placed: &Placed, to: &Solid) -> bool {
        self.high_enough(placed, to.top).any(|foothold| self.reaches(foothold, to))
    }

    // A ladder can be grabbed as soon as the player's head is next to it
    fn is_grabbed(&self, placed: &Placed, Rungs { climbable, .. }: &Rungs) -> bool {
        let height = climbable.bottom - self.rules.player_height;
        self.high_enough(placed, height).any(|foothold| self.is_in_reach(foothold, &climbable.area, height - foothold.top))
    }

    fn high_enough<'t>(&self, placed: &'t Placed, height: i32) -> impl Iterator<Item = &'t Foothold> {
        let lowest = height - self.highest_rise();
        placed.footholds.iter().take_while(move |foothold| foothold.top >= lowest)
    }

    fn is_in_reach(&self, from: &Foothold, to: &Rect, rise: i32) -> bool {
        let lower = self.highest_rise() - rise;
        if lower < 0 {
            return false;
        }
        let (dx, dy) = self.travel(&from.area, to);
        ((dx * dx + dy * dy) as f64) <= self.reach[from.has_friction as usize][lower as usize]
    }

    fn air_time(&self, rise: i32) -> Option<f64> {
        air_time(self.rules, rise - self.rules.duck_jump_bonus())
    }

    // The length of a flat gap that's just as hard, or nothing if it's too high
    fn difficulty(&self, from: &Rect, to: &Rect, rise: i32) -> Option<f64> {
        let (dx, dy) = self.travel(from, to);
        Some(self.rules.player_width as f64 + distance((dx as f64, dy as f64)) * self.air_time(0)? / self.air_time(rise)?)
    }

    // How far the player has to get in both directions, who can hang over the edges
    fn travel(&self, from: &Rect, to: &Rect) -> (i32, i32) {
        let width = self.rules.player_width;
        let dx = (to.x0 - from.x1).max(from.x0 - to.x1).max(width) - width;
        let dy = (to.y0 - from.y1).max(from.y0 - to.y1).max(width) - width;
        (dx, dy)
    }

    // The opposite: the straight gap that's this hard
    fn gap(&self, difficulty: f64, rise: i32) -> f64 {
        let width = self.rules.player_width as f64;
        width + (difficulty - width) * self.air_time(rise).unwrap_or(0.0) / self.air_time(0).unwrap()
    }

    // The best way to make the route one stage longer
    fn best_route(&self, rng: &mut dyn Rng, tree: &Tree, stage: &Stage, next: Option<&Stage>) -> Option<Vec<Node>> {
        let wanted = rng.range(STAGE_JUMPS.0, STAGE_JUMPS.1);
        // Places where a later platform would still fit in with the route so far
        let spots: Vec<(Solid, bool)> = next.map_or(vec![], |next| (0..OPEN_SPOTS).map(|i| {
            let z = next.low + (next.climb + MAX_AHEAD) * i as i32 / OPEN_SPOTS as i32;
            let spot = Space::small_platform(Point { z, ..self.random_spot(rng) });
            (spot, self.is_open(&tree.placed, &spot))
        }).collect());
        let can_end = |&at: &usize| {
            let tally = &tree.nodes[at].tally;
            tally.jumps_missing(stage) == 0 && tally.jumps >= STAGE_JUMPS.0 as usize && (!stage.is_last || self.can_be_the_exit(tree, at))
        };
        let scores = (tree.root + 1..tree.nodes.len()).filter(can_end).map(|end| {
            let mut route: Vec<&Node> = tree.way_back(end).map(|at| &tree.nodes[at]).collect();
            route.reverse();
            (self.score(&route, tree.root, wanted) + OPEN_WEIGHT * self.open_part(tree, end, &spots), end)
        });
        let (_, end) = scores.max_by(|(a, _), (b, _)| a.total_cmp(b))?;

        let mut way: Vec<usize> = tree.way_back(end).chain([0]).collect();
        way.reverse();
        let raised: Vec<usize> = way.iter().flat_map(|&at| &tree.nodes[at].raises).copied().collect();
        Some(way.iter().enumerate().map(|(i, &at)| {
            let mut node = Node { parent: i.saturating_sub(1), raises: vec![], ..tree.nodes[at].clone() };
            if let Some(wall) = node.obstacle.as_mut().filter(|_| raised.contains(&at)) {
                wall.top = self.sky_bottom;
            }
            node
        }).collect())
    }

    // Whether the teleporter fits on it, and nobody touches that during an earlier jump
    fn can_be_the_exit(&self, tree: &Tree, at: usize) -> bool {
        let Node { parent, platform: Solid { area, top, .. }, .. } = tree.nodes[at];
        let teleporter = Solid { area, bottom: top, top: top + self.rules.jump_clearance() };
        let earlier = [&self.recent(tree, parent), &tree.placed];
        area.w().min(area.h()) >= EXIT_SIZE
            && !earlier.iter().any(|placed| placed.flights_above(top).any(|flight| flight.hits(&teleporter, self.rules.player_width)))
    }

    // The parts of these places that this route leaves open: everywhere, and close to its end
    fn open_part(&self, tree: &Tree, end: usize, spots: &[(Solid, bool)]) -> f64 {
        let recent = self.recent(tree, end);
        let end = &tree.nodes[end].platform.area;
        let mut parts = [(0, 0); 2];
        for (spot, was_open) in spots {
            let is_open = *was_open && self.is_open(&recent, spot);
            let is_close = distance(end.offset_to(&spot.area)) < CLOSE;
            for (open, count) in &mut parts[..1 + is_close as usize] {
                *open += is_open as usize;
                *count += 1;
            }
        }
        parts.iter().map(|&(open, count)| open as f64 / count.max(1) as f64).sum()
    }

    fn is_open(&self, placed: &Placed, platform: &Solid) -> bool {
        let width = self.rules.player_width;
        let above = Flight { from: platform.area, to: platform.area, bottom: platform.top, top: platform.top + self.rules.jump_clearance() };
        !self.is_reached(placed, platform)
            && !placed.flights_above(platform.bottom).any(|flight| flight.hits(platform, width))
            && !placed.solids_above(platform.bottom).any(|solid| above.hits(solid, width))
    }

    // Hard and varied stages that turn a lot and get to new parts of the room are the best
    fn score(&self, route: &[&Node], old: usize, wanted: i32) -> f64 {
        let stage = &route[old.max(1) - 1..];
        let jumps = || stage.windows(2);

        let height = self.max_top - self.floor_top;
        let mut parts: Vec<(i32, i32, i32)> = route.iter().map(|node| {
            let (x, y) = node.platform.area.centre();
            let part = |at: i32, size: i32| (at * 4 / size).min(3);
            (part(x as i32 - self.room.x0, self.room.w()), part(y as i32 - self.room.y0, self.room.h()), part(node.platform.top - self.floor_top, height))
        }).collect();
        parts.sort();
        parts.dedup();

        // Each is an eighth of all directions
        let mut headings: Vec<(bool, bool, bool)> = jumps().map(|pair| {
            let (x, y) = pair[0].platform.area.offset_to(&pair[1].platform.area);
            (x > 0.0, y > 0.0, x.abs() > y.abs())
        }).collect();
        headings.sort();
        headings.dedup();

        let changes = jumps().filter(|pair| pair[0].kind != pair[1].kind).count() as f64 / stage.len() as f64;
        let skill = stage[1..].iter().map(|node| node.skill).sum::<f64>() / (stage.len() - 1) as f64;

        let (first, last) = (&stage[0].platform.area, &stage[stage.len() - 1].platform.area);
        let walked: f64 = jumps().map(|pair| distance(pair[0].platform.area.offset_to(&pair[1].platform.area))).sum();
        let straight = distance(first.offset_to(last)) / walked;

        4.0 * parts.len() as f64 / route.len() as f64 + headings.len() as f64 / 4.0 - 2.0 * straight + changes + skill / 20.0
            - (stage[stage.len() - 1].tally.jumps as i32 - wanted).abs() as f64
    }
}

// Not hypot, sin and cos, because those can be slightly different on another computer
fn distance((x, y): (f64, f64)) -> f64 {
    (x * x + y * y).sqrt()
}

fn direction((x, y): (f64, f64)) -> (f64, f64) {
    let length = distance((x, y)).max(1.0 / GRID as f64);
    (x / length, y / length)
}

fn between(rng: &mut dyn Rng, (low, high): (f64, f64)) -> f64 {
    low + rng.next_f64() * (high - low)
}

fn steps(rng: &mut dyn Rng, (low, high): (i32, i32), step: i32) -> i32 {
    low + rng.range(0, (high - low) / step) * step
}

fn snap_to_step(v: f64) -> i32 {
    (v / STEP as f64).round() as i32 * STEP
}

fn is_along_x(side: Direction) -> bool {
    matches!(side, Direction::East | Direction::West)
}

fn opposite(side: Direction) -> Direction {
    match side {
        Direction::North => Direction::South,
        Direction::East => Direction::West,
        Direction::South => Direction::North,
        Direction::West => Direction::East,
        Direction::Up => Direction::Down,
        Direction::Down => Direction::Up,
    }
}

fn along_and_across(area: &Rect, side: Direction) -> (i32, i32) {
    if is_along_x(side) { (area.w(), area.h()) } else { (area.h(), area.w()) }
}

fn edge_middle(area: &Rect, side: Direction) -> (i32, i32) {
    let (x, y) = ((area.x0 + area.x1) / 2, (area.y0 + area.y1) / 2);
    match side {
        Direction::North => (x, area.y1),
        Direction::East => (area.x1, y),
        Direction::South => (x, area.y0),
        Direction::West => (area.x0, y),
        Direction::Up | Direction::Down => unreachable!("a platform's edges are on its sides"),
    }
}

// The area that's between two distances away from a point in this direction, and this wide
fn ahead(side: Direction, (x, y): (i32, i32), (near, far): (i32, i32), (left, right): (i32, i32)) -> Rect {
    match side {
        Direction::North => Rect { x0: x + left, y0: y + near, x1: x + right, y1: y + far },
        Direction::East => Rect { x0: x + near, y0: y + left, x1: x + far, y1: y + right },
        Direction::South => Rect { x0: x + left, y0: y - far, x1: x + right, y1: y - near },
        Direction::West => Rect { x0: x - far, y0: y + left, x1: x - near, y1: y + right },
        Direction::Up | Direction::Down => unreachable!("everything is placed sideways"),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::sync::LazyLock;
    use kz_map_il::map_il::MapIL;
    use crate::jump_generators::jump_generator::MapRules;
    use crate::jump_generators::jump_physics::run_up_speed;
    use crate::map_check::check_map;
    use crate::map_il_generator::MapGenerator;
    use crate::rng::SplitMix64;
    use crate::segment::SegmentPoint;
    use crate::settings::{InputFlags, InputSettings, MapType};
    use super::*;

    const SEEDS: u64 = 40;

    // One jump of a finished room. The first one starts on the floor.
    #[derive(Debug, Clone, Copy)]
    struct Jump {
        kind: &'static str,
        from: Solid,
        to: Solid,
        difficulty: f64,
        // How far it goes down just past the edge
        drop: i32,
        skill: f64,
        wall: Option<Solid>,
    }

    struct Room {
        length: Length,
        seed: u64,
        map_il: MapIL,
        segment: Segment,
        exit: Point,
        jumps: Vec<Jump>,
    }

    fn make_room(length: Length, seed: u64) -> Room {
        let settings = InputSettings::new(GameType::CS16, MapType::Simple, 0, 1, 1 << InputFlags::EmbedTextures as u32).unwrap();
        let mut map_il = MapIL::default();
        let segment = MapGenerator::new(settings, seed, String::new())
            .generate_segment(&mut map_il, SegmentPoint { x: -1, y: -1, z: -1 }, TreeGenerator.room(GameType::CS16, length), 7);
        let mut ctx = JumpContext {
            rng: &mut SplitMix64::new(seed),
            map_il: &mut map_il,
            jump_rules: &JumpRules::cs16(),
            map_rules: &MapRules::cs16(),
            segments: &mut vec![],
            segment_index: 7,
        };
        let exit = TreeGenerator.generate_jumps(&mut ctx, segment).unwrap_or_else(|e| panic!("{length:?}, seed {seed}: {e}")).convert(segment);
        let jumps = jumps_of(&map_il, 7);
        Room { length, seed, map_il, segment, exit, jumps }
    }

    // Made once for all the tests, because it's the slow part
    static ROOMS: LazyLock<Vec<Room>> = LazyLock::new(|| {
        std::thread::scope(|scope| {
            let makers: Vec<_> = (0..4).map(|part| {
                scope.spawn(move || (part..SEEDS).step_by(4).flat_map(|seed| Length::ALL.map(|length| make_room(length, seed))).collect::<Vec<Room>>())
            }).collect();
            makers.into_iter().flat_map(|maker| maker.join().unwrap()).collect()
        })
    });

    fn check_rooms(check: impl Fn(&Room) + Sync) {
        std::thread::scope(|scope| {
            for rooms in ROOMS.chunks(ROOMS.len().div_ceil(4)) {
                let check = &check;
                scope.spawn(move || for room in rooms {
                    if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| check(room))).is_err() {
                        panic!("{:?}, seed {}", room.length, room.seed);
                    }
                });
            }
        });
    }

    fn solid(block: &Block) -> Solid {
        let (low, high) = (block.origin, block.origin + block.size);
        Solid { area: Rect { x0: low.x, y0: low.y, x1: high.x, y1: high.y }, bottom: low.z, top: high.z }
    }

    // Works out the course from nothing but the blocks. They're in the order they're played in, and a wall or
    // ladder comes before the platform it leads to.
    fn jumps_of(map_il: &MapIL, segment_index: usize) -> Vec<Jump> {
        let ours = |block: &&Block| block.group_id == segment_index.to_string();
        let floor = map_il.blocks.iter().filter(ours).find(|block| block.block_type == BlockType::Floor).map(solid).unwrap();
        let blocks: Vec<Solid> = map_il.jump_blocks.iter().chain(map_il.ladders.iter().map(|ladder| &ladder.block)).filter(ours).map(solid).collect();
        let (mut last, mut wall, mut jumps): (Solid, Option<Solid>, Vec<Jump>) = (floor, None, vec![]);
        for block in map_il.jump_blocks.iter().filter(ours) {
            let to = solid(block);
            let ladder = map_il.ladders.iter().find(|ladder| solid(&ladder.block).area == to.area && solid(&ladder.block).top == to.bottom);
            match (block.block_type, ladder) {
                (BlockType::Structure, Some(ladder)) => {
                    let climbable = solid(&ladder.climbable());
                    let hard = difficulty(&last.area, &climbable.area, climbable.bottom - last.top);
                    jumps.push(Jump { kind: "to_ladder", from: last, to: climbable, difficulty: hard, drop: drop(&last, &climbable, &blocks, floor.top), skill: hard, wall: None });
                    last = climbable;
                }
                (BlockType::Structure, None) => wall = Some(to),
                (BlockType::Jump, _) => {
                    let rise = to.top - last.top;
                    let hard = difficulty(&last.area, &to.area, rise);
                    let drop = if jumps.is_empty() { 0 } else { drop(&last, &to, &blocks, floor.top) };
                    let skill = hard + friction(drop);
                    let kind = if jumps.is_empty() {
                        "first"
                    } else if jumps[jumps.len() - 1].kind == "to_ladder" {
                        "from_ladder"
                    } else if wall.is_some() {
                        "strafe"
                    } else if skill >= 215.0 {
                        "long"
                    } else if rise > 45 {
                        "duck"
                    } else {
                        "plain"
                    };
                    let (difficulty, skill) = if kind == "from_ladder" { [last.area.gap(&to.area) / ladder_reach(-rise); 2].into() } else { (hard, skill) };
                    jumps.push(Jump { kind, from: last, to, difficulty, drop, skill, wall: wall.take() });
                    last = to;
                }
                other => panic!("there's a {other:?}"),
            }
        }
        jumps
    }

    // From the top of the takeoff to the highest thing just past its edges on the side of the jump. What's there only
    // counts if a player can't run past it.
    fn drop(from: &Solid, to: &Solid, blocks: &[Solid], floor: i32) -> i32 {
        let Rect { x0, y0, x1, y1 } = from.area;
        // Next to each edge, a strip for every 4 units of its width
        let beside = |xs: (i32, i32)| (y0..y1).step_by(4).map(|y| Rect { x0: xs.0, y0: y, x1: xs.1, y1: y + 4 }).collect::<Vec<Rect>>();
        let past = |ys: (i32, i32)| (x0..x1).step_by(4).map(|x| Rect { x0: x, y0: ys.0, x1: x + 4, y1: ys.1 }).collect::<Vec<Rect>>();
        let edges = [
            (to.area.x0 >= x1, beside((x1, x1 + 32))),
            (to.area.x1 <= x0, beside((x0 - 32, x0))),
            (to.area.y0 >= y1, past((y1, y1 + 32))),
            (to.area.y1 <= y0, past((y0 - 32, y0))),
        ];
        let height = |strip: &Rect| blocks.iter().filter(|block| block.top <= from.top && overlap_flat(&block.area, strip)).map(|block| block.top).max().unwrap_or(floor);
        let lowest = edges.iter().filter(|(is_used, _)| *is_used).flat_map(|(_, strips)| strips).map(height).min();
        lowest.map_or(0, |lowest| from.top - lowest)
    }

    // What the edge of a high block costs
    fn friction(drop: i32) -> f64 {
        if drop >= 70 { 10.0 } else { 0.0 }
    }

    fn overlap_flat(a: &Rect, b: &Rect) -> bool {
        a.x0 < b.x1 && b.x0 < a.x1 && a.y0 < b.y1 && b.y0 < a.y1
    }

    // The length of a flat gap that's just as hard, or infinite if it's too high. The player is 32 wide, and ducks 18
    // higher when landing.
    fn difficulty(from: &Rect, to: &Rect, rise: i32) -> f64 {
        let apart = |a0: i32, a1: i32, b0: i32, b1: i32| ((b0 - a1).max(a0 - b1) - 32).max(0) as f64;
        let travel = apart(from.x0, from.x1, to.x0, to.x1).hypot(apart(from.y0, from.y1, to.y0, to.y1));
        let air_time = |rise: i32| (268.328 + (72000.0 - 1600.0 * (rise as f64 - 18.0)).sqrt()) / 800.0;
        if rise > 63 { f64::INFINITY } else { 32.0 + travel * air_time(0) / air_time(rise) }
    }

    fn ladder_reach(drop: i32) -> f64 {
        270.0 * (2.0 * (drop + 18) as f64 / 800.0).sqrt() + 32.0
    }

    fn along(jump: &Jump) -> bool {
        let (a, b) = (jump.from.area, jump.to.area);
        (b.x0 - a.x1).max(a.x0 - b.x1) > (b.y0 - a.y1).max(a.y0 - b.y1)
    }

    // The edges of an area along the jump and across it
    fn edges(area: &Rect, along_x: bool) -> [(i32, i32); 2] {
        let (x, y) = ((area.x0, area.x1), (area.y0, area.y1));
        if along_x { [x, y] } else { [y, x] }
    }

    fn everything(room: &Room) -> Vec<Solid> {
        let ladders = room.map_il.ladders.iter().flat_map(|ladder| [solid(&ladder.block), solid(&ladder.climbable())]);
        room.map_il.jump_blocks.iter().map(solid).chain(ladders).collect()
    }

    // Everything a player can jump from, in order. On a ladder, that's as far up as its top.
    fn footholds(room: &Room) -> Vec<(Solid, bool)> {
        room.jumps.iter().map(|jump| (jump.to, jump.kind == "to_ladder")).collect()
    }

    fn overlap(a: &Solid, b: &Solid) -> bool {
        a.bottom < b.top && b.bottom < a.top && overlap_flat(&a.area, &b.area)
    }

    // Where the middle of a player who stands on it can be, up to the edges and half a player further
    fn spots(area: &Rect) -> Vec<(f64, f64)> {
        let side = |low: i32, high: i32| [low as f64 - 15.9, low as f64, (low + high) as f64 / 2.0, high as f64, high as f64 + 15.9];
        side(area.x0, area.x1).into_iter().flat_map(|x| side(area.y0, area.y1).map(|y| (x, y))).collect()
    }

    // Whether a player who goes in a straight line touches this
    fn is_hit(start: (f64, f64), end: (f64, f64), (bottom, top): (i32, i32), other: &Solid) -> bool {
        let Rect { x0, y0, x1, y1 } = other.area;
        bottom < other.top && other.bottom < top && (0..=64).any(|step| {
            let t = step as f64 / 64.0;
            let (x, y) = (start.0 + (end.0 - start.0) * t, start.1 + (end.1 - start.1) * t);
            x + 16.0 > x0 as f64 && x - 16.0 < x1 as f64 && y + 16.0 > y0 as f64 && y - 16.0 < y1 as f64
        })
    }

    #[test]
    fn every_room_has_every_kind_of_jump() {
        check_rooms(|room| {
            let skills = |kind: &str| -> Vec<f64> { room.jumps.iter().filter(|jump| jump.kind == kind).map(|jump| jump.skill).collect() };
            let [long, duck, strafe, plain, ladder] = ["long", "duck", "strafe", "plain", "from_ladder"].map(skills);
            assert!(long.iter().any(|&skill| skill >= 225.0), "{long:?}");
            assert!(long.iter().filter(|&&skill| skill > 235.0).count() <= 1 && long.iter().all(|&skill| skill <= 240.0), "{long:?}");
            assert!(duck.iter().all(|skill| (170.0..=215.0).contains(skill)), "{duck:?}");
            assert!(strafe.iter().all(|skill| (144.0..=176.0).contains(skill)), "{strafe:?}");
            assert!(plain.iter().all(|skill| (160.0..=215.0).contains(skill)), "{plain:?}");

            let at_least = match room.length {
                Length::Min => [2, 1, 1, 1],
                Length::Medium => [6, 3, 4, 2],
                Length::Long => [8, 4, 5, 3],
            };
            let found = [long.len(), duck.len(), strafe.len(), ladder.len()];
            assert!(found.iter().zip(at_least).all(|(&found, least)| found >= least), "{found:?}");
            assert_eq!((skills("to_ladder").len(), room.map_il.ladders.len()), (ladder.len(), ladder.len()));

            assert_eq!((room.jumps[0].kind, skills("first").len()), ("first", 1));
            for jump in &room.jumps {
                let rise = jump.to.top - jump.from.top;
                match jump.kind {
                    "first" => assert!((18..=45).contains(&rise)),
                    "duck" => assert!((48..=60).contains(&rise)),
                    "to_ladder" => {}
                    "from_ladder" => assert!((-128..=-64).contains(&rise)),
                    _ => assert!((-96..=45).contains(&rise), "{jump:?}"),
                }
            }
        });
    }

    #[test]
    fn every_part_of_a_room_is_varied() {
        check_rooms(|room| {
            let kinds: Vec<&str> = room.jumps.iter().map(|jump| jump.kind).filter(|&kind| kind != "to_ladder").collect();
            assert!(kinds.windows(4).all(|four| four.iter().any(|&kind| kind != four[0])), "{kinds:?}");
            // The shortest rooms only have enough jumps for all of them once
            for half in kinds.chunks(kinds.len().div_ceil(2)).filter(|_| room.length != Length::Min) {
                assert!(["long", "duck", "strafe"].iter().all(|kind| half.contains(kind)), "{half:?}");
            }
            assert!(kinds.windows(12).all(|part| part.contains(&"long") && part.iter().collect::<BTreeSet<_>>().len() >= 3), "{kinds:?}");
        });
        // Close to the floor there's no edge friction
        let long = || ROOMS.iter().flat_map(|room| &room.jumps).filter(|jump| jump.kind == "long");
        let low = long().filter(|jump| jump.drop < 70 && jump.difficulty > 225.0).count();
        assert!(low * 20 > long().count(), "only {low} of {} long jumps are far and start low", long().count());
    }

    #[test]
    fn rooms_have_more_jumps_when_they_are_longer() {
        let counts = |length: Length| -> BTreeSet<usize> { ROOMS.iter().filter(|room| room.length == length).map(|room| room.jumps.len()).collect() };
        for (length, expected) in Length::ALL.into_iter().zip([10..=12, 30..=36, 40..=48]) {
            assert!(counts(length).len() > 1 && counts(length).is_subset(&expected.collect()), "{length:?}: {:?}", counts(length));
        }
        let averages = Length::ALL.map(|length| {
            let rooms: Vec<&Room> = ROOMS.iter().filter(|room| room.length == length).collect();
            rooms.iter().map(|room| room.jumps.len()).sum::<usize>() as f64 / rooms.len() as f64
        });
        assert!(averages.windows(2).all(|pair| pair[1] > pair[0] + 1.0), "{averages:?}");
        let sizes = Length::ALL.map(|length| Dimension::from(TreeGenerator.room(GameType::CS16, length)));
        assert!(sizes.windows(2).all(|pair| pair[1].w * pair[1].h > pair[0].w * pair[0].h));
    }

    #[test]
    fn long_jumps_have_a_run_up_and_space_to_land() {
        check_rooms(|room| {
            for jump in room.jumps.iter().filter(|jump| jump.kind == "long") {
                let ([from, from_side], [to, to_side]) = (edges(&jump.from.area, along(jump)), edges(&jump.to.area, along(jump)));
                assert!(from.1 - from.0 >= 96 && to.1 - to.0 >= 48, "{jump:?}");
                assert!(from_side.1.min(to_side.1) - from_side.0.max(to_side.0) >= 32, "it isn't straight: {jump:?}");
            }
        });
    }

    #[test]
    fn strafe_jumps_only_work_around_the_wall() {
        check_rooms(|room| {
            let blocks = everything(room);
            for jump in room.jumps.iter().filter(|jump| jump.kind == "strafe") {
                let wall = jump.wall.unwrap();
                let along_x = along(jump);
                let ([from, from_side], [to, to_side], [thick, wide]) = (edges(&jump.from.area, along_x), edges(&jump.to.area, along_x), edges(&wall.area, along_x));
                let gap = (to.0 - from.1).max(from.0 - to.1);
                assert!(jump.difficulty == gap as f64, "{jump:?}");
                assert!(from.1.min(to.1) < thick.0 && thick.1 < from.0.max(to.0), "the wall isn't in between: {jump:?}");
                assert!(from.1 - from.0 >= 48 && to.1 - to.0 >= 48);

                // Neither over it nor under it
                let (low, high) = (jump.from.top.min(jump.to.top), jump.from.top.max(jump.to.top));
                assert!(wall.top >= high + 112 && wall.bottom <= low - WALL_THICKNESS);
                for start in spots(&jump.from.area) {
                    assert!(spots(&jump.to.area).into_iter().all(|end| is_hit(start, end, (low, high + 117), &wall)), "there's a straight line past the wall of {jump:?}");
                }

                for (end, sticks_out) in [(wide.0, from_side.0.min(to_side.0) - wide.0), (wide.1, wide.1 - from_side.1.max(to_side.1))] {
                    assert!((8..=24).contains(&sticks_out), "{sticks_out}: {jump:?}");
                    let (across, lengthwise) = ((end.min(end + 64 * sign(end, wide)), end.max(end + 64 * sign(end, wide))), (from.0.min(to.0), from.1.max(to.1)));
                    let area = if along_x {
                        Rect { x0: lengthwise.0, y0: across.0, x1: lengthwise.1, y1: across.1 }
                    } else {
                        Rect { x0: across.0, y0: lengthwise.0, x1: across.1, y1: lengthwise.1 }
                    };
                    let inside = solid(room.map_il.blocks.iter().find(|block| block.block_type == BlockType::Floor).unwrap()).area;
                    assert!(inside.contains(&area), "the way around the wall is in the side of the room: {jump:?}");
                    let beside = Solid { area, bottom: low, top: high + 117 };
                    assert!(!blocks.iter().any(|block| overlap(block, &beside)), "something is beside the wall of {jump:?}");
                }

                let sticks_out = (from_side.0 - wide.0).min(wide.1 - from_side.1);
                let shape = StrafeJump { gap, width: from_side.1 - from_side.0, run_up: from.1 - from.0, landing: to.1 - to.0, sticks_out, friction: friction(jump.drop) };
                assert!(shape.lands_with_a_turn(), "a turn doesn't get around the wall: {jump:?}");
            }
        });
    }

    fn sign(end: i32, wide: (i32, i32)) -> i32 {
        if end == wide.0 { -1 } else { 1 }
    }

    struct StrafeJump {
        gap: i32,
        width: i32,
        run_up: i32,
        landing: i32,
        sticks_out: i32,
        friction: f64,
    }

    impl StrafeJump {
        // Jumps off a corner while running away from the wall, and turns back while strafing. That's played tick by
        // tick, for every angle of the run-up and some speeds of turning.
        fn lands_with_a_turn(&self) -> bool {
            let rules = JumpRules::cs16();
            let tick = 1.0 / rules.tick_rate;
            let [gap, width, run_up, landing, sticks_out] = [self.gap, self.width, self.run_up, self.landing, self.sticks_out].map(|v| v as f64);
            let wall = ((gap - 32.0) / 2.0 - 16.0, (gap + 32.0) / 2.0 + 16.0);
            (0..90).step_by(2).flat_map(|degrees| [120.0_f64, 180.0, 240.0].map(|turn| (degrees, turn))).any(|(degrees, turn)| {
                let mut direction = (degrees as f64).to_radians();
                let speed = run_up_speed(&rules, (run_up / direction.cos()).min(width / direction.sin()) - rules.max_speed * tick) - self.friction / air_time(&rules, -rules.duck_jump_bonus()).unwrap();
                // How far the middle of the player is past the side of the platforms, and past the edge
                let (mut out, mut past) = (15.9, 15.9 - rules.max_speed * tick);
                let mut velocity = (speed * direction.sin(), speed * direction.cos());
                let (mut height, mut climb) = (0.0, rules.jump_speed - rules.gravity * tick / 2.0);
                loop {
                    direction -= turn.to_radians() * tick;
                    let sideways = (-direction.cos(), direction.sin());
                    let missing = rules.air_max_wish_speed - (velocity.0 * sideways.0 + velocity.1 * sideways.1);
                    let push = (rules.air_accelerate * rules.max_speed * tick).min(missing).max(0.0);
                    velocity = (velocity.0 + push * sideways.0, velocity.1 + push * sideways.1);
                    out += velocity.0 * tick;
                    past += velocity.1 * tick;
                    height += climb * tick;
                    climb -= rules.gravity * tick;
                    let touches_wall = past > wall.0 && past < wall.1 && out < sticks_out + 16.0;
                    if touches_wall || out + 16.0 > sticks_out + 64.0 {
                        return false;
                    }
                    if climb < 0.0 && height <= 0.0 {
                        return (gap - 16.0..=gap + landing + 16.0).contains(&past) && (-width - 16.0..=16.0).contains(&out);
                    }
                }
            })
        }
    }

    #[test]
    fn ladders_have_to_be_climbed_and_jumped_off() {
        check_rooms(|room| {
            let ceiling = room.segment.origin.z + room.segment.size.d - WALL_THICKNESS;
            let mut ladders = room.map_il.ladders.iter();
            for pair in room.jumps.windows(2).filter(|pair| pair[0].kind == "to_ladder") {
                let (Jump { from: before, to: climbable, .. }, landing) = (&pair[0], &pair[1].to);
                let ladder = ladders.next().unwrap();
                let block = solid(&ladder.block);
                assert_eq!(ladder.block.block_type, BlockType::Structure);
                assert!(climbable.area.w().max(climbable.area.h()) >= 64);

                // Straight out of the wall, as far as the ladder is wide
                let along_x = matches!(ladder.direction, Direction::East | Direction::West);
                let ([_, side], [_, landing_side]) = (edges(&climbable.area, along_x), edges(&landing.area, along_x));
                assert_eq!(along(&pair[1]), along_x);
                let middle = (side.0 + side.1) / 2;
                assert!(landing_side.0 <= middle - 16 && landing_side.1 >= middle + 16);
                let is_in_front = |area: &Rect| match ladder.direction {
                    Direction::North => area.y0 >= climbable.area.y1,
                    Direction::East => area.x0 >= climbable.area.x1,
                    Direction::South => area.y1 <= climbable.area.y0,
                    _ => area.x1 <= climbable.area.x0,
                };
                assert!(is_in_front(&landing.area) && is_in_front(&before.area));

                // Both from what you climb and from the wall behind it
                let drop = climbable.top - landing.top;
                assert!((64..=128).contains(&drop));
                for gap in [climbable.area.gap(&landing.area), block.area.gap(&landing.area)] {
                    let part = gap / ladder_reach(drop);
                    assert!((0.78..=0.88).contains(&part), "{part}");
                }

                assert!(pair[0].difficulty <= 215.0 && climbable.bottom <= before.top + 45);
                assert!(climbable.bottom >= room.segment.origin.z + WALL_THICKNESS + 128);

                // Nobody can stand on top of it
                let above = room.map_il.jump_blocks.iter().find(|above| solid(above).area == block.area && solid(above).bottom == block.top).unwrap();
                assert_eq!((above.block_type, solid(above).top), (BlockType::Structure, ceiling));
            }
            assert!(ladders.next().is_none());
        });
    }

    #[test]
    fn no_jump_can_be_skipped() {
        check_rooms(|room| {
            let floor = room.segment.origin.z + WALL_THICKNESS;
            let ceiling = room.segment.origin.z + room.segment.size.d - WALL_THICKNESS;
            let places = footholds(room);
            for (i, (from, from_ladder)) in places.iter().enumerate() {
                let from_edge = if *from_ladder { 0.0 } else { friction(from.top - floor) };
                for (j, (to, is_ladder)) in places.iter().enumerate().skip(i + 2) {
                    // A ladder can be grabbed by a player whose head just reaches it
                    let rise = if *is_ladder { to.bottom - 72 - from.top } else { to.top - from.top };
                    let skill = difficulty(&from.area, &to.area, rise) + from_edge;
                    assert!(skill > 250.0, "{j} can be reached from {i}, with a jump of {skill}");
                }
                let walls = room.map_il.jump_blocks.iter().filter(|block| block.block_type == BlockType::Structure).map(solid);
                for wall in walls.filter(|wall| wall.top < ceiling) {
                    assert!(difficulty(&from.area, &wall.area, wall.top - from.top) + from_edge > 250.0, "someone can stand on a wall, from {i}");
                }
            }
            assert!(places[1..].iter().all(|(place, is_ladder)| if *is_ladder { place.bottom >= floor + 128 } else { place.top > floor + 64 }));
        });
    }

    #[test]
    fn nothing_is_in_the_way() {
        check_rooms(|room| {
            let blocks = everything(room);
            let columns: Vec<Rect> = room.map_il.ladders.iter().map(|ladder| solid(&ladder.block).area).collect();
            let exit = Solid { area: Rect { x0: room.exit.x - 24, y0: room.exit.y - 24, x1: room.exit.x + 24, y1: room.exit.y + 24 }, bottom: room.exit.z, top: room.exit.z + 72 };
            let mut ladder = 0;
            for (i, jump) in room.jumps.iter().enumerate().skip(1) {
                let (low, high) = (jump.from.top.min(jump.to.top), jump.from.top.max(jump.to.top) + 117);
                let heights = match jump.kind {
                    "to_ladder" => (jump.from.top, jump.from.top + 117),
                    "from_ladder" => (jump.to.top, jump.from.top + 72),
                    _ => (low, high),
                };
                // A strafe wall can be in the way of its own jump, and the wall behind a ladder is always next to it
                let is_own = |block: &Solid| {
                    let is_wall = jump.wall.is_some_and(|wall| wall.area == block.area);
                    let is_column = jump.kind.ends_with("ladder") && columns[ladder] == block.area;
                    is_wall || is_column || [jump.from, jump.to].iter().any(|end| end.area == block.area && end.top == block.top)
                };
                // The rest is too far away to check every line for
                let (a, b) = (jump.from.area.grown(32), jump.to.area.grown(32));
                let around = Solid { area: Rect { x0: a.x0.min(b.x0), y0: a.y0.min(b.y0), x1: a.x1.max(b.x1), y1: a.y1.max(b.y1) }, bottom: heights.0, top: heights.1 };
                let others: Vec<&Solid> = blocks.iter().chain((i < room.jumps.len() - 1).then_some(&exit)).filter(|block| !is_own(block)).collect();
                let near: Vec<&Solid> = others.iter().copied().filter(|block| overlap(block, &around)).collect();
                for start in spots(&jump.from.area) {
                    for end in spots(&jump.to.area) {
                        assert!(!near.iter().any(|block| is_hit(start, end, heights, block)), "something is in the way of {i}, {jump:?}");
                    }
                }
                if jump.kind == "to_ladder" {
                    let climbing = Solid { area: jump.to.area.grown(32), bottom: jump.to.bottom, top: jump.to.top + 72 };
                    assert!(!others.iter().any(|block| overlap(block, &climbing)), "something is in the way on the ladder of {i}");
                }
                ladder += (jump.kind == "from_ladder") as usize;
            }

            for (platform, is_ladder) in footholds(room) {
                let above = Solid { area: platform.area.grown(16), bottom: platform.top, top: platform.top + 117 };
                assert!(is_ladder || !blocks.iter().any(|block| overlap(block, &above)), "no space above {platform:?}");
                assert!(is_ladder || platform.area.w().min(platform.area.h()) >= 32);
            }
        });
    }

    #[test]
    fn every_block_is_inside_the_room_and_clear_of_the_others() {
        check_rooms(|room| {
            let floor = solid(room.map_il.blocks.iter().find(|block| block.block_type == BlockType::Floor).unwrap());
            let ceiling = room.segment.origin.z + room.segment.size.d - WALL_THICKNESS;
            let blocks = everything(room);
            for (i, block) in blocks.iter().enumerate() {
                assert!(floor.area.grown(-16).contains(&block.area) && block.bottom >= floor.top && block.top <= ceiling, "{block:?}");
                assert!(block.bottom < block.top && !blocks[..i].iter().any(|other| overlap(block, other)), "{block:?} overlaps something");
            }

            let start = Rect::point(room.segment.player_start.x, room.segment.player_start.y).grown(ZONE_SIDE / 2);
            let arrival = Solid { area: start, bottom: floor.top, top: floor.top + 117 };
            assert!(!blocks.iter().any(|block| overlap(block, &arrival)), "something is where the player arrives");

            let last = room.jumps[room.jumps.len() - 1].to;
            assert!(last.area.w() >= 64 && last.area.h() >= 64 && room.exit.z == last.top);
            assert!(last.area.contains(&Rect::point(room.exit.x, room.exit.y).grown(24)));
            assert_eq!(check_map(&room.map_il, &[room.segment], &MapRules::cs16()), Ok(()));
        });
    }

    #[test]
    fn a_fall_from_full_health_is_survivable() {
        check_rooms(|room| {
            let floor = room.segment.origin.z + WALL_THICKNESS;
            for (place, is_ladder) in footholds(room) {
                assert!(is_ladder || place.top - floor <= 550, "{place:?}");
                let height = place.top - floor + if is_ladder { 0 } else { 45 };
                // From 500 on it hurts, and at 980 it takes all your health
                assert!((2.0 * 800.0 * height as f64).sqrt() < 980.0, "a fall from {height}");
            }
        });
    }

    #[test]
    fn routes_wind_through_the_whole_room() {
        for length in Length::ALL {
            let rooms: Vec<&Room> = ROOMS.iter().filter(|room| room.length == length).collect();
            let mut averages = [0.0; 4];
            for room in &rooms {
                let middles: Vec<(f64, f64)> = room.jumps.iter().map(|jump| jump.to.area.centre()).collect();
                let steps: Vec<(f64, f64)> = middles.windows(2).map(|pair| (pair[1].0 - pair[0].0, pair[1].1 - pair[0].1)).collect();
                let span = |at: &dyn Fn(&Jump) -> i32, size: i32| {
                    let (low, high) = (room.jumps.iter().map(at).min().unwrap(), room.jumps.iter().map(at).max().unwrap());
                    (high - low) as f64 / size as f64
                };
                let whole = (middles[middles.len() - 1].0 - middles[0].0, middles[middles.len() - 1].1 - middles[0].1);
                let straight = length_of(whole) / steps.iter().copied().map(length_of).sum::<f64>();
                let found = [span(&|jump| jump.to.area.x0, room.segment.size.w), span(&|jump| jump.to.area.y0, room.segment.size.h), span(&|jump| jump.to.top, MAX_FALL.min(room.segment.size.d)), straight];
                for (average, found) in averages.iter_mut().zip(found) {
                    *average += found / rooms.len() as f64;
                }
                let both_ways = |at: &dyn Fn(&(f64, f64)) -> f64| steps.iter().any(|step| at(step) > 32.0) && steps.iter().any(|step| at(step) < -32.0);
                assert!(both_ways(&|step| step.0) || both_ways(&|step| step.1), "{length:?}, seed {}: it only goes one way", room.seed);
            }
            let [x, y, z, straight] = averages;
            assert!(x > 0.6 && y > 0.6 && z > 0.5 && straight < 0.45, "{length:?}: {averages:?}");
        }
    }

    fn length_of(step: (f64, f64)) -> f64 {
        step.0.hypot(step.1)
    }

    #[test]
    fn rooms_are_different_but_a_seed_keeps_giving_the_same_one() {
        for length in Length::ALL {
            let rooms: Vec<&Room> = ROOMS.iter().filter(|room| room.length == length).collect();
            let orders: BTreeSet<Vec<&str>> = rooms.iter().map(|room| room.jumps.iter().map(|jump| jump.kind).collect()).collect();
            assert!(orders.len() > rooms.len() / 2, "{length:?} has {} orders of jumps in {} rooms", orders.len(), rooms.len());
            for kind in ["long", "strafe", "from_ladder"] {
                let directions: BTreeSet<(bool, bool)> = rooms.iter().flat_map(|room| &room.jumps).filter(|jump| jump.kind == kind).map(|jump| {
                    let ((ax, ay), (bx, by)) = (jump.from.area.centre(), jump.to.area.centre());
                    (along(jump), if along(jump) { bx > ax } else { by > ay })
                }).collect();
                assert_eq!(directions.len(), 4, "{length:?} {kind}");
            }
            for room in rooms.iter().take(3) {
                assert_eq!(make_room(length, room.seed).map_il, room.map_il);
            }
        }
    }
}
