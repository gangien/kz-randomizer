use kz_map_il::geometry::{Dimension, Point, WALL_THICKNESS};
use kz_map_il::map_il::{Block, BlockType, Direction, Ladder};
use crate::map_il_generator::ZONE_SIDE;
use crate::rng::Rng;
use crate::segment::{IntraSegmentPoint, Segment, SegmentDimension};
use crate::settings::{GameType, Length};
use super::jump_generator::{JumpContext, JumpGenerator, JumpRules};
use super::jump_physics::{air_time, sweep_hits, Rect};

// First a graph grammar plans the mission: which jumps there are, and where the route splits and meets again. Then
// every platform of that plan gets a height, and after that a place in the room. After Dormans, "Adventures in Level
// Design" (2010).

// All sizes, gaps and heights are a multiple of this
const STEP: i32 = 4;
const BLOCK_HEIGHT: i32 = 16;
const WALL_CLEARANCE: i32 = 16;
// No platform or ladder is higher above the floor, so a fall takes less than 100 health
const HIGHEST: i32 = 512;
const HIGHEST_LADDER: i32 = 560;
// The first platform is a step up from the floor, and all others are too high to get on from there
const FIRST_LOW: i32 = 32;
const FIRST_HIGH: i32 = 40;
const OTHERS_LOW: i32 = 68;
const FIRST_DISTANCE: f64 = 640.0;

// Jumps up to this skill count as possible when looking for shortcuts
const REACHABLE: f64 = 250.0;
// There's twice as much friction next to a deep drop, so a jump from there gets this much less far
const DEEP_DROP: i32 = 70;
const EDGE_FRICTION: f64 = 10.0;
const LONG_RUN_UP: i32 = 96;
const LONG_OVERLAP: i32 = 48;
const OVERLAP: i32 = 24;

const STRAFE_WALL_HEIGHT: i32 = 112;
const STRAFE_SPACE: i32 = 80;
// How far the wall goes on at the other end. Around that is too far for any jump.
const STRAFE_FAR_END: i32 = 160;

const LADDER_DEPTH: i32 = 32;
const LADDER_THICKNESS: i32 = 4;
// Nobody should get anywhere else from a ladder, also not by strafing, so that has to be this much too far
const LADDER_MARGIN: f64 = 1.15;
// A player who climbs off the top goes a little higher first
const LADDER_HOP: i32 = 25;
const LADDER_SPEED: f64 = 270.0;
const LADDER_FROM_FLOOR: i32 = 128;
// How much lower than the top of the ladder the next platform is
const LADDER_LOW_DROP: i32 = 64;
const LADDER_HIGH_DROP: i32 = 128;
const LADDER_LOW_CLIMB: i32 = 152;
const LADDER_HIGH_CLIMB: i32 = 248;
// How much higher than the platform before the ladder that is
const LADDER_LOW_GAIN: i32 = 68;
// How far it can be to one side of the platform before it
const LADDER_LEAST_BESIDE: i32 = 56;
const LADDER_BESIDE: i32 = 176;
// Where the bottom of the ladder can be, compared to the platform before it
const LADDER_START: i32 = 24;

// About how far each jump of the easy way gets at most, with the platform it lands on
const EASY_STRIDE: f64 = 215.0;
const FARTHEST_EASY: i32 = 216;
const BETWEEN_GRID: i32 = 8;
// A prime, so this gets everywhere
const BETWEEN_STRIDE: i32 = 7919;
// How far the route goes up and down around a steady climb
const WANDER: i32 = 40;
const HEIGHT_ATTEMPTS: usize = 20;
// Nobody likes to do the same thing more often than this
const MOST_IN_A_ROW: usize = 3;

// Starting over early is quicker than trying everything. These are how often to try each piece, the same for the last
// platform of a second way, and how many dead ends there can be for every piece.
const ROOM_SEARCH: (usize, usize, usize) = (80, 0, 4);
const SHAPE_SEARCH: (usize, usize, usize) = (12, 4, 8);
// Every fork gets so many shapes, in a space where nothing is in the way
const SHAPES: usize = 3;
const SHAPE_ATTEMPTS: usize = 50;
const OUTSIDE: i32 = 1 << 14;
// How often the same plan is tried in the room
const ROOM_ATTEMPTS: usize = 6;
const FAILS_PER_STEP: i32 = 4;
const ATTEMPTS: usize = 1000;

const SIDES: [(i32, i32); 4] = [(1, 0), (-1, 0), (0, 1), (0, -1)];

pub struct MissionGenerator;

impl JumpGenerator for MissionGenerator {
    fn name(&self) -> &'static str {
        "Mission"
    }

    fn game_types(&self) -> &'static [GameType] {
        &[GameType::CS16]
    }

    fn room(&self, _game_type: GameType, length: Length) -> SegmentDimension {
        let (w, h) = match length {
            Length::Min => (3, 3),
            Length::Medium => (3, 4),
            Length::Long => (5, 5),
            Length::Max => (6, 6),
        };
        SegmentDimension { w, h, d: 2 }
    }

    fn generate_jumps(&self, ctx: &mut JumpContext, segment: Segment) -> Result<IntraSegmentPoint, String> {
        let layout = Layout::new(&segment, ctx.jump_rules);
        let recipe = Recipe::for_room(segment.segment_dimension);

        let spots = (0..ATTEMPTS)
            .find_map(|_| {
                let mission = Mission::plan(&mut *ctx.rng, &recipe)?;
                layout.lay_out(&mut *ctx.rng, &mission)
            })
            .ok_or_else(|| format!("MissionGenerator found no way to fit its plan in room {}", ctx.segment_index))?;

        let block = |block_type: BlockType, area: Rect, bottom: i32, top: i32| Block {
            block_type,
            origin: Point { x: area.x0, y: area.y0, z: bottom },
            size: Dimension { w: area.w(), h: area.h(), d: top - bottom },
            group_id: ctx.segment_index.to_string(),
        };
        for placed in &spots {
            let spot = placed.spot;
            match spot.ladder {
                None => ctx.map_il.jump_blocks.push(block(BlockType::Jump, spot.area, spot.bottom, spot.top)),
                Some(facing) => {
                    let behind = ladder_block(&spot.area, facing);
                    ctx.map_il.ladders.push(Ladder { block: block(BlockType::Structure, behind, spot.bottom, spot.top), direction: compass(facing) });
                    // So nobody can stand on top of the ladder
                    ctx.map_il.jump_blocks.push(block(BlockType::Structure, behind, spot.top, layout.sky_bottom));
                }
            }
            if let Some(wall) = placed.wall {
                ctx.map_il.jump_blocks.push(block(BlockType::Structure, wall.area, wall.bottom, wall.top));
            }
        }

        let last = spots.last().ok_or("MissionGenerator made an empty room")?.spot;
        Ok(segment.point_inside(Point { x: (last.area.x0 + last.area.x1) / 2, y: (last.area.y0 + last.area.y1) / 2, z: last.top }))
    }
}

// How much of everything a room gets. The kinds are on the part of the route that nobody can go around.
struct Recipe {
    // Along the shortest route
    jumps: (i32, i32),
    forks: (i32, i32),
    long: usize,
    duck: usize,
    strafe: usize,
    ladder: usize,
}

impl Recipe {
    fn for_room(room: SegmentDimension) -> Recipe {
        match room.w * room.h {
            ..=9 => Recipe { jumps: (24, 28), forks: (2, 3), long: 4, duck: 2, strafe: 2, ladder: 1 },
            10..=12 => Recipe { jumps: (30, 36), forks: (3, 5), long: 5, duck: 3, strafe: 3, ladder: 2 },
            13..=25 => Recipe { jumps: (48, 54), forks: (5, 7), long: 8, duck: 5, strafe: 5, ladder: 3 },
            _ => Recipe { jumps: (69, 78), forks: (7, 9), long: 12, duck: 7, strafe: 7, ladder: 4 },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    // The grammar replaces these two, so they're never in a finished plan
    Stretch,
    Fork,

    First,
    Plain,
    Long,
    Duck,
    Strafe,
    ToLadder,
    FromLadder,
}

impl Kind {
    // How much higher the next platform can be. For a ladder that's its top.
    fn rises(self) -> (i32, i32) {
        match self {
            Kind::First => (FIRST_LOW, FIRST_HIGH),
            Kind::Long => (-48, 32),
            Kind::Duck => (48, 60),
            Kind::Strafe => (0, 0),
            Kind::ToLadder => (LADDER_LOW_CLIMB, LADDER_HIGH_CLIMB),
            Kind::FromLadder => (-LADDER_HIGH_DROP, -LADDER_LOW_DROP),
            _ => (-64, 44),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Route {
    Main,
    // The two ways of a fork. The first one is never longer.
    First,
    Second,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Jump {
    from: usize,
    to: usize,
    kind: Kind,
    route: Route,
    // For a jump off a ladder, this is which part of the way that a player can get
    skill: (f64, f64),
}

// One jump on the right side of a rule
type NewJump = (Kind, (f64, f64));

const STRETCH: NewJump = (Kind::Stretch, (0.0, 0.0));
const FORK: NewJump = (Kind::Fork, (0.0, 0.0));
const FIRST: NewJump = (Kind::First, (0.0, 0.0));
const TO_LADDER: NewJump = (Kind::ToLadder, (80.0, 200.0));
const FROM_LADDER: NewJump = (Kind::FromLadder, (0.78, 0.88));
const STRAFE: NewJump = (Kind::Strafe, (144.0, 176.0));
const PLAIN: NewJump = (Kind::Plain, (180.0, 214.0));
const DUCK: NewJump = (Kind::Duck, (175.0, 214.0));
const LONG: NewJump = (Kind::Long, (215.5, 234.5));
const LONGER: NewJump = (Kind::Long, (225.5, 234.5));
const EASY_PLAIN: NewJump = (Kind::Plain, (162.0, 205.0));
const EASY_DUCK: NewJump = (Kind::Duck, (172.0, 205.0));

// The nodes are the floor, the platforms and the ladders. They're numbered in the order they're reached, with the first
// way of a fork before the second one.
#[derive(Debug)]
struct Mission {
    nodes: usize,
    jumps: Vec<Jump>,
    // Whether it's fine that a player gets from the first node to the second
    allowed: Vec<Vec<bool>>,
    // How high every node is above the floor
    tops: Vec<i32>,
}

const FLOOR: usize = 0;
// Until they're numbered
const GOAL: usize = 1;

impl Mission {
    fn plan(rng: &mut dyn Rng, recipe: &Recipe) -> Option<Mission> {
        // start -> goal
        let mut mission = Mission { nodes: 2, jumps: vec![], allowed: vec![], tops: vec![] };
        mission.jumps.push(Jump { from: FLOOR, to: GOAL, kind: Kind::Stretch, route: Route::Main, skill: (0.0, 0.0) });

        let forks = rng_range(rng, recipe.forks);
        let forks = Self::forks(rng, forks);
        let kinds = recipe.long + recipe.duck + recipe.strafe + recipe.ladder;
        let jumps = rng_range(rng, recipe.jumps);
        let stretches = jumps.saturating_sub(1 + recipe.ladder + forks.iter().map(|ways| ways[0].len()).sum::<usize>());
        if stretches < kinds {
            return None;
        }

        // The first jump is off the floor
        mission.rewrite(0, &[vec![FIRST, STRETCH]]);

        // Insert jumps
        while mission.jumps.len() <= stretches {
            let any = rng.range(0, mission.jumps.len() as i32 - 1) as usize;
            if mission.jumps[any].kind == Kind::Stretch {
                mission.rewrite(any, &[vec![STRETCH, STRETCH]]);
            }
        }

        // Add a hub, and turn what comes after it into a fork
        for (i, ways) in forks.iter().enumerate() {
            // Not right before or after another one
            let is_apart = |m: &Mission, jump: &Jump| {
                !m.is_end_of_fork(jump.from) && !m.is_fork(jump.to) && !m.jumps.iter().any(|next| next.from == jump.to && m.is_fork(next.to))
            };
            mission.rewrite_part(rng, (i, forks.len()), 2, is_apart, &[vec![STRETCH, FORK]])?;
            let fork = mission.jumps.iter().position(|jump| jump.kind == Kind::Fork)?;
            mission.rewrite(fork, ways);
        }

        // Turn jumps into a specific kind, starting with the ones that don't fit everywhere. Every kind is spread over
        // the whole route.
        for i in 0..recipe.ladder {
            let fits = |m: &Mission, jump: &Jump| {
                m.is_away_from(jump, &[Kind::ToLadder, Kind::FromLadder]) && !m.is_fork(jump.to) && !m.is_end_of_fork(jump.from)
                    && !m.jumps.iter().any(|before| before.to == jump.from && m.is_end_of_fork(before.from))
            };
            // It has to be too high to grab from the floor
            mission.rewrite_part(rng, (i, recipe.ladder), 3, fits, &[vec![TO_LADDER, FROM_LADDER]])?;
        }
        // Both platforms beside a wall are just as high, and the first one is only a step up from the floor
        for (count, jump, earliest) in [(recipe.strafe, STRAFE, 2), (recipe.long, LONG, 1), (recipe.duck, DUCK, 1)] {
            let hardest = rng.range(0, count as i32 - 1) as usize;
            for i in 0..count {
                mission.rewrite_part(rng, (i, count), earliest, |m, old| m.can_be(old, jump.0), &[vec![if jump == LONG && i == hardest { LONGER } else { jump }]])?;
            }
        }
        while let Some(at) = mission.jumps.iter().position(|jump| jump.kind == Kind::Stretch) {
            let mut others = [PLAIN, PLAIN, PLAIN, DUCK, LONG];
            shuffle(rng, &mut others);
            let kind = others.into_iter().find(|&(kind, _)| mission.can_be(&mission.jumps[at], kind))?;
            mission.rewrite(at, &[vec![kind]]);
        }

        mission.number_nodes();
        if !mission.is_spread() {
            return None;
        }
        mission.tops = (0..HEIGHT_ATTEMPTS).find_map(|_| mission.choose_heights(rng))?;
        Some(mission)
    }

    // The two ways of every fork. No two forks after each other are of the same sort.
    fn forks(rng: &mut dyn Rng, count: usize) -> Vec<[Vec<NewJump>; 2]> {
        let mut sorts = [0, 1, 2];
        shuffle(rng, &mut sorts);
        let mut forks = vec![];
        for i in 0..count {
            let first_of_sort = i < sorts.len();
            forks.push(match sorts[i % sorts.len()] {
                // Short and hard, or long and easy
                0 => {
                    // Only one jump of the whole room can be this hard
                    let mut hard = vec![(Kind::Long, if first_of_sort { (230.0, 240.0) } else { (230.0, 235.0) })];
                    if rng.chance(0.6) {
                        let other = [(Kind::Plain, (195.0, 214.0)), (Kind::Duck, (190.0, 214.0)), (Kind::Long, (215.5, 228.0))][rng.range(0, 2) as usize];
                        hard.insert(rng.range(0, 1) as usize, other);
                    }
                    // Less wouldn't fit around the hard way, or a player could cross over
                    let mut easy = vec![EASY_PLAIN; if hard.len() > 1 { 4 } else { rng.range(3, 4) as usize }];
                    // Not all of them are the same
                    let duck = rng.range(0, easy.len() as i32 - 1) as usize;
                    easy[duck] = EASY_DUCK;
                    [hard, easy]
                }
                // Up a ladder, or with duck jumps
                1 => {
                    let mut ladder = vec![TO_LADDER, FROM_LADDER];
                    if rng.chance(0.3) {
                        ladder.push(PLAIN);
                    }
                    let mut ducks = vec![DUCK, DUCK, EASY_PLAIN, if rng.chance(0.5) { DUCK } else { EASY_PLAIN }];
                    shuffle(rng, &mut ducks);
                    [ladder, ducks]
                }
                // Two long jumps, or around a wall. That can't come first, or it would hide the way.
                _ => {
                    let mut walls = vec![EASY_PLAIN, STRAFE, EASY_PLAIN, EASY_PLAIN];
                    walls[[0, 2, 3][rng.range(0, 2) as usize]] = if rng.chance(0.5) { EASY_PLAIN } else { EASY_DUCK };
                    [vec![LONG, LONG], walls]
                }
            });
        }
        forks
    }

    // Replaces a stretch that the rule matches, in or else near one of so many equal parts of the shortest route, and
    // never before this many jumps
    fn rewrite_part(&mut self, rng: &mut dyn Rng, (part, parts): (usize, usize), earliest: usize, matches: impl Fn(&Mission, &Jump) -> bool, ways: &[Vec<NewJump>]) -> Option<()> {
        let depths = self.depths();
        let wanted = (part as f64 + rng.next_f64()) / parts as f64 * depths[GOAL] as f64 - 0.5;
        let distance = |at: &usize| (depths[self.jumps[*at].from] as f64 - wanted).abs();
        let found = (0..self.jumps.len())
            .filter(|&at| self.jumps[at].kind == Kind::Stretch && depths[self.jumps[at].from] >= earliest && matches(self, &self.jumps[at]))
            .min_by(|a, b| distance(a).total_cmp(&distance(b)))?;
        self.rewrite(found, ways);
        Some(())
    }

    // Every rule replaces one jump by one or two ways between the same two nodes, with new nodes along them
    fn rewrite(&mut self, at: usize, ways: &[Vec<NewJump>]) {
        let replaced = self.jumps.remove(at);
        for (i, way) in ways.iter().enumerate() {
            let route = if ways.len() == 1 { replaced.route } else if i == 0 { Route::First } else { Route::Second };
            let mut from = replaced.from;
            for (i, &(kind, skill)) in way.iter().enumerate() {
                let to = if i == way.len() - 1 {
                    replaced.to
                } else {
                    self.nodes += 1;
                    self.nodes - 1
                };
                self.jumps.push(Jump { from, to, kind, route, skill });
                from = to;
            }
        }
    }

    // The fewest jumps it takes to get to every node
    fn depths(&self) -> Vec<usize> {
        let mut next = vec![vec![]; self.nodes];
        for jump in &self.jumps {
            next[jump.from].push(jump.to);
        }
        let mut depths = vec![usize::MAX; self.nodes];
        depths[FLOOR] = 0;
        let mut order = vec![FLOOR];
        let mut done = 0;
        while done < order.len() {
            let node = order[done];
            for &to in &next[node] {
                if depths[to] == usize::MAX {
                    depths[to] = depths[node] + 1;
                    order.push(to);
                }
            }
            done += 1;
        }
        depths
    }

    fn is_away_from(&self, jump: &Jump, kinds: &[Kind]) -> bool {
        !self.jumps.iter().any(|other| kinds.contains(&other.kind) && (other.to == jump.from || other.from == jump.to))
    }

    fn can_be(&self, jump: &Jump, kind: Kind) -> bool {
        if kind == Kind::Strafe {
            // The next platform has to be just as wide, and that of a fork or before a ladder already has its shape. Right
            // after a fork there's no space for a wall.
            return self.is_away_from(jump, &[Kind::Strafe]) && !self.is_end_of_fork(jump.from) && !self.is_fork(jump.to) && !self.is_next(jump.to, Kind::ToLadder);
        }
        self.in_a_row(jump.from, kind, false) + 1 + self.in_a_row(jump.to, kind, true) <= MOST_IN_A_ROW
    }

    // The most jumps of one kind that come right before or after a node
    fn in_a_row(&self, node: usize, kind: Kind, after: bool) -> usize {
        let next = self.jumps.iter().filter(|jump| jump.kind == kind && (if after { jump.from } else { jump.to }) == node);
        next.map(|jump| 1 + self.in_a_row(if after { jump.to } else { jump.from }, kind, after)).max().unwrap_or(0)
    }

    fn number_nodes(&mut self) {
        let mut last_first = vec![];
        self.visit(FLOOR, &mut last_first);
        let mut numbers = vec![0; self.nodes];
        for (number, &node) in last_first.iter().rev().enumerate() {
            numbers[node] = number;
        }
        for jump in &mut self.jumps {
            (jump.from, jump.to) = (numbers[jump.from], numbers[jump.to]);
        }
        self.jumps.sort_by_key(|jump| (jump.from, jump.to));

        let mut allowed = vec![vec![false; self.nodes]; self.nodes];
        for jump in &self.jumps {
            // Back to every earlier node of this route
            for earlier in 0..self.nodes {
                if earlier == jump.from || allowed[jump.from][earlier] {
                    allowed[jump.to][earlier] = true;
                }
            }
        }
        for jump in &self.jumps {
            allowed[jump.from][jump.to] = true;
        }
        self.allowed = allowed;
    }

    fn visit(&self, node: usize, last_first: &mut Vec<usize>) {
        if last_first.contains(&node) {
            return;
        }
        // The second way first, because this is the reverse of the order
        for jump in self.jumps.iter().filter(|jump| jump.from == node).rev() {
            self.visit(jump.to, last_first);
        }
        last_first.push(node);
    }

    // The nodes that get their place together: a single one, a ladder with the platforms before and after it, or a whole
    // fork and the way out of it. The node where two ways meet comes right after the first way, and the second way is
    // fitted in between.
    fn pieces(&self) -> Vec<Vec<usize>> {
        let mut pieces: Vec<Vec<usize>> = vec![];
        let mut second_way = vec![];
        for node in 1..self.nodes {
            let to: Vec<&Jump> = self.jumps.iter().filter(|jump| jump.to == node).collect();
            let belongs_to_last = to.len() > 1 || to[0].route == Route::First || self.is_end_of_fork(to[0].from) || matches!(to[0].kind, Kind::ToLadder | Kind::FromLadder);
            if to.len() == 1 && to[0].route == Route::Second {
                second_way.push(node);
            } else if let Some(piece) = pieces.last_mut().filter(|_| belongs_to_last) {
                piece.push(node);
                if to.len() > 1 {
                    piece.append(&mut second_way);
                }
            } else {
                pieces.push(vec![node]);
            }
        }
        pieces
    }

    // Whether every kind that all routes have more than once is in both halves of the room
    fn is_spread(&self) -> bool {
        let shared: Vec<Kind> = self.jumps.iter().filter(|jump| jump.route == Route::Main).map(|jump| jump.kind).collect();
        let (first, second) = shared.split_at(shared.len() / 2);
        [Kind::Long, Kind::Duck, Kind::Strafe, Kind::FromLadder].iter().all(|kind| {
            shared.iter().filter(|other| *other == kind).count() == 1 || first.contains(kind) && second.contains(kind)
        })
    }

    // The jump that a node is placed with
    fn jump_to(&self, node: usize) -> Option<Jump> {
        self.jumps.iter().copied().filter(|jump| jump.to == node).min_by_key(|jump| jump.route == Route::Second)
    }

    // The rest of the second way of a fork, from one of its nodes to where the ways meet
    fn rest_of_way(&self, node: usize) -> Vec<Jump> {
        let mut way: Vec<Jump> = vec![];
        while let Some(next) = self.jumps.iter().find(|next| next.from == way.last().map_or(node, |jump| jump.to) && next.route == Route::Second) {
            way.push(*next);
        }
        way
    }

    // The route starts low, and goes up and down on its way to the top, so later parts can be above earlier ones
    fn choose_heights(&self, rng: &mut dyn Rng) -> Option<Vec<i32>> {
        let limits = self.height_limits();
        let (low_nodes, top) = (rng.range(1, 5) as f64, rng.range(HIGHEST - 44, HIGHEST) as f64);
        let mut tops = vec![0; self.nodes];
        for node in self.pieces().concat() {
            let jump = self.jump_to(node)?;
            let (mut low, mut high) = limits[node];
            let mut between = |least: i32, most: i32| (low, high) = (low.max(least), high.min(most));
            let (least, most) = jump.kind.rises();
            between(tops[jump.from] + least, tops[jump.from] + most);
            if jump.kind == Kind::FromLadder {
                // Too high to get there without the ladder
                between(tops[self.jump_to(jump.from)?.from] + LADDER_LOW_GAIN, HIGHEST);
            }
            let total = |way: &[Jump]| way.iter().fold((0, 0), |(least, most), jump| (least + jump.kind.rises().0, most + jump.kind.rises().1));
            if jump.route == Route::Second {
                let rest = self.rest_of_way(node);
                let end = tops[rest.last()?.to];
                between(end - total(&rest).1, end - total(&rest).0);
            }
            // The other way has to get to where they meet as well
            if let Some(fork) = (1..node).rev().find(|&fork| self.is_fork(fork)).filter(|_| self.is_end_of_fork(node)) {
                let (least, most) = total(&self.rest_of_way(fork));
                between(tops[fork] + least, tops[fork] + most);
            }
            if low > high {
                return None;
            }
            let climb = (node as f64 - low_nodes) / ((self.nodes - 1) as f64 - low_nodes);
            let line = OTHERS_LOW as f64 + (top - OTHERS_LOW as f64) * climb.max(0.0);
            let height = if jump.kind == Kind::ToLadder { rng.range(low, high) } else { (line as i32 + rng.range(-WANDER, WANDER)).clamp(low, high) };
            tops[node] = height / STEP * STEP;
        }
        Some(tops)
    }

    // The lowest and highest every node can be, so all jumps after it are still possible
    fn height_limits(&self) -> Vec<(i32, i32)> {
        let mut limits = vec![(OTHERS_LOW, HIGHEST); self.nodes];
        limits[FLOOR] = (0, 0);
        for node in (1..self.nodes).rev() {
            let (mut low, mut high) = limits[node];
            match self.jump_to(node).map(|jump| jump.kind) {
                Some(Kind::First) => (low, high) = Kind::First.rises(),
                Some(Kind::ToLadder) => high = HIGHEST_LADDER,
                _ => {}
            }
            for next in self.jumps.iter().filter(|next| next.from == node) {
                let (least, most) = next.kind.rises();
                (low, high) = (low.max(limits[next.to].0 - most), high.min(limits[next.to].1 - least));
                if next.kind == Kind::ToLadder {
                    // From any lower, the ladder would be too high to grab
                    low = low.max(LADDER_FROM_FLOOR - LADDER_START);
                    let landing = self.jumps.iter().find(|landing| landing.from == next.to).map_or(HIGHEST, |landing| limits[landing.to].1);
                    high = high.min(landing - LADDER_LOW_GAIN);
                }
            }
            limits[node] = (low, high);
        }
        limits
    }

    fn is_next(&self, node: usize, kind: Kind) -> bool {
        self.jumps.iter().any(|jump| jump.from == node && jump.kind == kind)
    }

    fn is_fork(&self, node: usize) -> bool {
        self.jumps.iter().filter(|jump| jump.from == node).count() > 1
    }

    fn is_end_of_fork(&self, node: usize) -> bool {
        self.jumps.iter().filter(|jump| jump.to == node).count() > 1
    }
}

// Where a platform or the climbable part of a ladder is
#[derive(Debug, Clone, Copy, PartialEq)]
struct Spot {
    area: Rect,
    bottom: i32,
    top: i32,
    // The side a ladder faces
    ladder: Option<(i32, i32)>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Solid {
    area: Rect,
    bottom: i32,
    top: i32,
    part: Part,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Part {
    Node(usize),
    // The wall before this node
    Wall(usize),
}

// What has to stay empty for a player who moves from one area to the other
#[derive(Debug, Clone, Copy)]
struct Space {
    from: Rect,
    to: Rect,
    // Around both of them
    around: Rect,
    margin: i32,
    bottom: i32,
    top: i32,
    ignored: [Option<Part>; 3],
}

impl Space {
    fn new((from, to): (Rect, Rect), margin: i32, (bottom, top): (i32, i32), ignored: [Option<Part>; 3]) -> Space {
        Space { from, to, around: around(&from, &to).grown(margin), margin, bottom, top, ignored }
    }

    fn is_blocked_by(&self, solid: &Solid) -> bool {
        solid.top > self.bottom && solid.bottom < self.top && overlap(&self.around, &solid.area) && !self.ignored.contains(&Some(solid.part))
            && sweep_hits(&self.from, &self.to, &solid.area.grown(self.margin))
    }
}

#[derive(Debug, Clone)]
struct Placed {
    node: usize,
    spot: Spot,
    wall: Option<Solid>,
    solids: Vec<Solid>,
    spaces: Vec<Space>,
    // Walls that go on to the ceiling because of this node
    raised: Vec<usize>,
}

// How far apart two areas have to be, so nobody can get from one to the other
#[derive(Debug, Clone, Copy)]
struct Reach {
    // How much of the gap on each axis the player's own width takes care of
    hang_over: i32,
    distance: f64,
}

impl Reach {
    fn covers(&self, from: &Rect, to: &Rect) -> bool {
        let (dx, dy) = beyond(from, to, self.hang_over);
        (dx * dx + dy * dy) as f64 <= self.distance * self.distance
    }
}

// Everything about a plan that doesn't depend on where its nodes are
struct Limits {
    // From the first node to the second, if that's a shortcut
    shortcuts: Vec<Vec<Option<Reach>>>,
    // From the first node onto the wall before the second
    onto_walls: Vec<Vec<Option<Reach>>>,
}

// Nodes that get their place together. If that's more than one, there are a few shapes to choose from.
struct Piece {
    nodes: Vec<usize>,
    shapes: Vec<Shape>,
}

// Where the nodes of a piece are, compared to a corner of the first one
struct Shape {
    spots: Vec<(Spot, Option<Solid>)>,
    bounds: Rect,
}

impl Shape {
    // As it is or as a mirror image, and with or without a quarter turn
    fn turned(placed: &[Placed], (swap, x_side, y_side): (bool, i32, i32)) -> Shape {
        let point = |x: i32, y: i32| if swap { (y * x_side, x * y_side) } else { (x * x_side, y * y_side) };
        let area = |area: &Rect| {
            let ((ax, ay), (bx, by)) = (point(area.x0, area.y0), point(area.x1, area.y1));
            Rect { x0: ax.min(bx), y0: ay.min(by), x1: ax.max(bx), y1: ay.max(by) }
        };
        let first = area(&placed[0].spot.area);
        let area = |old: &Rect| moved(&area(old), (-first.x0, -first.y0));
        let spots: Vec<(Spot, Option<Solid>)> = placed.iter().map(|placed| {
            let spot = Spot { area: area(&placed.spot.area), ladder: placed.spot.ladder.map(|(x, y)| point(x, y)), ..placed.spot };
            (spot, placed.wall.map(|wall| Solid { area: area(&wall.area), top: spot.top + STRAFE_WALL_HEIGHT, ..wall }))
        }).collect();
        let bounds = spots.iter().fold(spots[0].0.area, |bounds, (spot, _)| {
            let block = spot.ladder.map_or(spot.area, |facing| ladder_block(&spot.area, facing));
            around(&around(&bounds, &spot.area), &block)
        });
        Shape { spots, bounds }
    }
}

// What is known about a node before it gets its place
struct Task {
    node: usize,
    // The jump that leads to it, and from where. There's no spot for the floor.
    jump: Jump,
    from: Option<Spot>,
    sides: (i32, i32),
    needs_run_up: bool,
    // Whether this is a ladder, and the platform after it has enough space below it for the one before it
    leads_above: bool,
    // The fork it comes after, and the first platform of the other way
    fork: Option<(Rect, Rect)>,
    // The platform that the second way ends on, the last jump to it, and how many there are
    end: Option<(Spot, Jump, usize)>,
}

struct Layout<'a> {
    rules: &'a JumpRules,
    room: Rect,
    floor_top: i32,
    sky_bottom: i32,
    start: Rect,
    flat_time: f64,
}

impl<'a> Layout<'a> {
    fn new(segment: &Segment, rules: &'a JumpRules) -> Layout<'a> {
        let inset = WALL_THICKNESS + WALL_CLEARANCE;
        let start = segment.player_start;
        Layout {
            rules,
            room: Rect {
                x0: segment.origin.x + inset,
                y0: segment.origin.y + inset,
                x1: segment.origin.x + segment.size.w - inset,
                y1: segment.origin.y + segment.size.h - inset,
            },
            floor_top: segment.origin.z + WALL_THICKNESS,
            sky_bottom: segment.origin.z + segment.size.d - WALL_THICKNESS,
            start: Rect::point(start.x, start.y).grown(ZONE_SIDE / 2),
            flat_time: landing_time(rules, 0).unwrap_or(f64::INFINITY),
        }
    }

    // Finds a place for everything. The result is in the order of the nodes.
    fn lay_out(&self, rng: &mut dyn Rng, mission: &Mission) -> Option<Vec<Placed>> {
        let limits = self.limits(mission);
        let pieces = mission.pieces().into_iter().map(|nodes| Some(Piece { shapes: self.shapes(rng, mission, &limits, &nodes)?, nodes })).collect::<Option<Vec<Piece>>>()?;
        let mut placed = (0..ROOM_ATTEMPTS).find_map(|_| self.place_all(rng, mission, &limits, &pieces))?;
        placed.sort_by_key(|placed| placed.node);
        Some(placed)
    }

    // The two ways of a fork hardly ever meet by accident, so that's worked out before it goes into the room, in a space
    // where nothing is in the way
    fn shapes(&self, rng: &mut dyn Rng, mission: &Mission, limits: &Limits, nodes: &[usize]) -> Option<Vec<Shape>> {
        let mut shapes = vec![];
        if nodes.len() > 1 {
            let outside = Layout { room: Rect::point(0, 0).grown(OUTSIDE), start: Rect::point(OUTSIDE, OUTSIDE), ..*self };
            let single: Vec<Piece> = nodes.iter().map(|&node| Piece { nodes: vec![node], shapes: vec![] }).collect();
            for _ in 0..SHAPES {
                let placed = (0..SHAPE_ATTEMPTS).find_map(|_| outside.place_all(rng, mission, limits, &single))?;
                let turns = [false, true].into_iter().flat_map(|swap| [(swap, 1, 1), (swap, 1, -1), (swap, -1, 1), (swap, -1, -1)]);
                shapes.extend(turns.map(|turn| Shape::turned(&placed, turn)));
            }
        }
        Some(shapes)
    }

    // Goes back a few pieces whenever the next one doesn't fit
    fn place_all(&self, rng: &mut dyn Rng, mission: &Mission, limits: &Limits, pieces: &[Piece]) -> Option<Vec<Placed>> {
        let mut placed: Vec<Placed> = vec![];
        let mut fails = vec![0; pieces.len()];
        let mut dead_ends = 0;
        let mut at = 0;
        let (tries, closing_tries, most_dead_ends) = if pieces.iter().all(|piece| piece.shapes.is_empty()) { SHAPE_SEARCH } else { ROOM_SEARCH };
        while at < pieces.len() {
            let piece = &pieces[at];
            let task = self.task(mission, &placed, piece.nodes[0])?;
            let samples = if matches!(task.end, Some((_, _, 1))) { closing_tries } else { tries };
            if (0..samples).any(|_| self.propose(rng, mission, limits, &mut placed, &task, piece)) {
                at += 1;
                continue;
            }
            dead_ends += 1;
            if dead_ends > most_dead_ends * pieces.len() {
                return None;
            }
            // Further back every time that this piece doesn't fit
            fails[at] += 1;
            for _ in 0..rng.range(1, 1 + fails[at] / FAILS_PER_STEP).min(at as i32) {
                at -= 1;
                for _ in &pieces[at].nodes {
                    self.take_back(mission, &mut placed);
                }
            }
        }
        Some(placed)
    }

    fn add(&self, placed: &mut Vec<Placed>, new: Placed) {
        for &wall in &new.raised {
            self.set_wall_top(placed, wall, self.sky_bottom);
        }
        placed.push(new);
    }

    fn take_back(&self, mission: &Mission, placed: &mut Vec<Placed>) {
        for wall in placed.pop().map_or(vec![], |last| last.raised) {
            self.set_wall_top(placed, wall, self.floor_top + mission.tops[wall] + STRAFE_WALL_HEIGHT);
        }
    }

    fn set_wall_top(&self, placed: &mut [Placed], node: usize, top: i32) {
        let before = placed.iter_mut().filter(|placed| placed.node == node);
        for wall in before.flat_map(|placed| placed.wall.iter_mut().chain(&mut placed.solids)).filter(|solid| solid.part == Part::Wall(node)) {
            wall.top = top;
        }
    }

    fn limits(&self, mission: &Mission) -> Limits {
        let is_ladder = |node: usize| mission.jumps.iter().any(|jump| jump.to == node && jump.kind == Kind::ToLadder);
        let ladders: Vec<bool> = (0..mission.nodes).map(is_ladder).collect();
        // The lowest place a player can jump to that gets them here. A ladder can be grabbed with the head, but then
        // ducking doesn't help.
        let arrivals: Vec<i32> = (0..mission.nodes)
            .map(|node| if ladders[node] { self.ladder_bottom(mission, node) - self.rules.player_height + self.rules.duck_jump_bonus() } else { mission.tops[node] })
            .collect();
        let from_to = |from: usize, height: i32| if ladders[from] { self.reach_from_ladder(mission.tops[from] - height) } else { self.reach(mission.tops[from], height) };
        let table = |reach: &dyn Fn(usize, usize) -> Option<Reach>| (0..mission.nodes).map(|from| (0..mission.nodes).map(|to| reach(from, to)).collect()).collect();
        Limits {
            shortcuts: table(&|from, to| if mission.allowed[from][to] || from == to { None } else { from_to(from, arrivals[to]) }),
            onto_walls: table(&|from, to| from_to(from, mission.tops[to] + STRAFE_WALL_HEIGHT)),
        }
    }

    // How far a very good player gets from a platform to something that's this high above the floor
    fn reach(&self, from: i32, to: i32) -> Option<Reach> {
        let time = landing_time(self.rules, to - from)?;
        let hang_over = self.rules.player_width;
        Some(Reach { hang_over, distance: (REACHABLE - self.edge_friction(from) - hang_over as f64) * time / self.flat_time })
    }

    fn reach_from_ladder(&self, drop: i32) -> Option<Reach> {
        let reach = ladder_reach(self.rules, drop + LADDER_HOP);
        (reach > 0.0).then_some(Reach { hang_over: 0, distance: reach * LADDER_MARGIN })
    }

    // Nothing else is this close below a platform, so only the floor can make a drop less deep
    fn edge_friction(&self, height: i32) -> f64 {
        if height >= DEEP_DROP { EDGE_FRICTION } else { 0.0 }
    }

    fn ladder_bottom(&self, mission: &Mission, node: usize) -> i32 {
        mission.jump_to(node).map_or(0, |jump| mission.tops[jump.from]).max(LADDER_FROM_FLOOR)
    }

    fn task(&self, mission: &Mission, placed: &[Placed], node: usize) -> Option<Task> {
        let jump = mission.jump_to(node)?;
        let has = |kinds: &[Kind]| mission.jumps.iter().any(|jump| (jump.from == node || jump.to == node) && kinds.contains(&jump.kind));
        let sides = if mission.is_fork(node) {
            (104, 136)
        } else if node == mission.nodes - 1 {
            (80, 112)
        } else if has(&[Kind::Strafe, Kind::ToLadder, Kind::FromLadder]) {
            (64, 88)
        } else if has(&[Kind::Long]) {
            (56, 88)
        } else {
            (40, 80)
        };

        let fork = mission.jumps.iter().filter(|other| other.from == jump.from && other.to != node)
            .find_map(|other| Some((spot_of(placed, jump.from)?.area, spot_of(placed, other.to)?.area)));
        let rest = if jump.route == Route::Second { mission.rest_of_way(node) } else { vec![] };
        let end = rest.last().and_then(|last| Some((spot_of(placed, last.to)?, *last, rest.len())));
        let leads_above = mission.jumps.iter().any(|next| {
            next.from == node && next.kind == Kind::FromLadder && mission.tops[next.to] - BLOCK_HEIGHT - mission.tops[jump.from] >= self.rules.jump_clearance()
        });
        Some(Task { node, jump, from: spot_of(placed, jump.from), sides, needs_run_up: mission.is_next(node, Kind::Long), leads_above, fork, end })
    }

    // Tries a random place that makes the right jump, and keeps it if everything else allows that
    fn propose(&self, rng: &mut dyn Rng, mission: &Mission, limits: &Limits, placed: &mut Vec<Placed>, task: &Task, piece: &Piece) -> bool {
        let shape = if piece.shapes.is_empty() { None } else { Some(&piece.shapes[rng.range(0, piece.shapes.len() as i32 - 1) as usize]) };
        let Some((spot, wall)) = self.random_spot(rng, mission, task, shape.map(|shape| shape.spots[0].0.area)) else { return false };
        let by = (spot.area.x0, spot.area.y0);
        if shape.is_some_and(|shape| !self.room.contains(&moved(&shape.bounds, by))) {
            return false;
        }
        let Some(new) = self.place(mission, limits, placed, task.node, spot, wall) else { return false };
        self.add(placed, new);

        for (i, (next, wall)) in shape.iter().flat_map(|shape| &shape.spots).enumerate().skip(1) {
            let spot = Spot { area: moved(&next.area, by), ..*next };
            // Nobody gets around the end of a wall that's at the side of the room
            let wall = wall.map(|wall| Solid { area: common(&moved(&wall.area, by), &self.room), ..wall });
            match self.place(mission, limits, placed, piece.nodes[i], spot, wall) {
                Some(new) => self.add(placed, new),
                None => {
                    for _ in 0..i {
                        self.take_back(mission, placed);
                    }
                    return false;
                }
            }
        }
        true
    }

    fn random_spot(&self, rng: &mut dyn Rng, mission: &Mission, task: &Task, shape: Option<Rect>) -> Option<(Spot, Option<Solid>)> {
        let (low, high) = task.sides;
        let size = shape.map(|first| (first.w(), first.h())).unwrap_or_else(|| {
            let mut size = (steps(rng, low, high), steps(rng, low, high));
            if task.needs_run_up && size.0.max(size.1) < LONG_RUN_UP {
                let run_up = steps(rng, LONG_RUN_UP, LONG_RUN_UP + 32);
                // Long enough both ways is easier to go on from
                let way = rng.range(0, 3);
                if way != 0 { size.0 = run_up }
                if way != 1 { size.1 = run_up.min(size.1.max(LONG_RUN_UP)) }
            }
            size
        });

        let jump = &task.jump;
        let top = self.floor_top + mission.tops[task.node];
        let mut spot = Spot { area: Rect { x0: 0, y0: 0, x1: size.0, y1: size.1 }, bottom: top - BLOCK_HEIGHT, top, ladder: None };
        let mut wall = None;
        let Some(from) = task.from else {
            // Without anything before it, a fork can be anywhere
            if jump.kind == Kind::First {
                spot.area = self.first_platform(rng, size)?;
            }
            return Some((spot, None));
        };
        match jump.kind {
            Kind::Strafe => {
                let (area, before) = self.platform_behind_wall(rng, &from, size, task);
                (spot.area, wall) = (area, Some(before));
            }
            Kind::ToLadder => {
                let facing = SIDES[rng.range(0, 3) as usize];
                spot = Spot { area: self.ladder(rng, &from, facing, task.leads_above), bottom: self.floor_top + self.ladder_bottom(mission, task.node), top, ladder: Some(facing) };
            }
            Kind::FromLadder => spot.area = self.platform_from_ladder(rng, &from, top, size),
            _ if matches!(task.end, Some((_, _, 1))) => spot.area = self.platform_between(rng, &from, task, &spot)?,
            _ => spot.area = self.next_platform(rng, &from, jump, top, size)?,
        }
        (self.is_in_room(&spot) && self.is_right_jump(jump, &from, &spot) && self.leads_on(&spot, task)).then_some((spot, wall))
    }

    fn first_platform(&self, rng: &mut dyn Rng, (w, h): (i32, i32)) -> Option<Rect> {
        let x0 = self.room.x0 + steps(rng, 0, self.room.w() - w);
        let y0 = self.room.y0 + steps(rng, 0, self.room.h() - h);
        let area = Rect { x0, y0, x1: x0 + w, y1: y0 + h };
        (area.gap(&self.start) <= FIRST_DISTANCE).then_some(area)
    }

    fn next_platform(&self, rng: &mut dyn Rng, from: &Spot, jump: &Jump, top: i32, size: (i32, i32)) -> Option<Rect> {
        let skill = jump.skill.0 + rng.next_f64() * (jump.skill.1 - jump.skill.0);
        let hang_over = self.rules.player_width as f64;
        let difficulty = skill - self.edge_friction(from.top - self.floor_top);
        let distance = (difficulty - hang_over) * landing_time(self.rules, top - from.top)? / self.flat_time;

        let (side, gaps, overlap) = if jump.kind == Kind::Long {
            let run_up = |side: &(i32, i32)| if side.0 != 0 { from.area.w() } else { from.area.h() };
            let mut sides = SIDES;
            shuffle(rng, &mut sides);
            (sides.into_iter().find(|side| run_up(side) >= LONG_RUN_UP)?, (distance, distance), LONG_OVERLAP)
        } else if rng.chance(0.5) {
            (SIDES[rng.range(0, 3) as usize], (distance, distance), OVERLAP)
        } else {
            // Over a corner, between 15 and 75 degrees
            let angle = (15.0 + 60.0 * rng.next_f64()).to_radians();
            let mut either = || rng.range(0, 1) * 2 - 1;
            ((either(), either()), (distance * angle.cos(), distance * angle.sin()), 0)
        };
        let whole_steps = |gap: f64| (gap + hang_over) as i32 / STEP * STEP;
        Some(next_to(rng, &from.area, size, side, (whole_steps(gaps.0), whole_steps(gaps.1)), overlap))
    }

    // The last platform of a second way has to be right for two jumps
    fn platform_between(&self, rng: &mut dyn Rng, from: &Spot, task: &Task, spot: &Spot) -> Option<Rect> {
        let (end, last_jump, _) = task.end?;
        let (w, h) = (spot.area.w(), spot.area.h());
        let is_right = |x0: i32, y0: i32| {
            let new = Spot { area: Rect { x0, y0, x1: x0 + w, y1: y0 + h }, ..*spot };
            self.is_right_jump(&task.jump, from, &new) && self.is_right_jump(&last_jump, &new, &end)
        };
        // Looks at all places near both of them, and starts at a random one
        let near = |a0: i32, a1: i32, b0: i32, b1: i32, size: i32| (a0.max(b0) - size - FARTHEST_EASY, a1.min(b1) + FARTHEST_EASY);
        let (x_low, x_high) = near(from.area.x0, from.area.x1, end.area.x0, end.area.x1, w);
        let (y_low, y_high) = near(from.area.y0, from.area.y1, end.area.y0, end.area.y1, h);
        let (columns, rows) = ((x_high - x_low) / BETWEEN_GRID + 1, (y_high - y_low) / BETWEEN_GRID + 1);
        if columns <= 0 || rows <= 0 {
            return None;
        }
        let first = rng.range(0, columns * rows - 1);
        let place = |i: i32| (x_low + i % columns * BETWEEN_GRID, y_low + i / columns * BETWEEN_GRID);
        let (x0, y0) = (0..columns * rows).map(|i| place((first + i * BETWEEN_STRIDE) % (columns * rows))).find(|&(x, y)| is_right(x, y))?;
        Some(Rect { x0, y0, x1: x0 + w, y1: y0 + h })
    }

    // Straight ahead and just as wide, so every straight line there hits the wall
    fn platform_behind_wall(&self, rng: &mut dyn Rng, from: &Spot, size: (i32, i32), task: &Task) -> (Rect, Solid) {
        let side = SIDES[rng.range(0, 3) as usize];
        let friction = self.edge_friction(from.top - self.floor_top);
        let (low, high) = (((task.jump.skill.0 - friction) / 8.0).ceil() as i32, ((task.jump.skill.1 - friction) / 8.0) as i32);
        let gap = rng.range(low, high) * 8;
        let (mut length, width) = if side.0 != 0 { (size.0, from.area.h()) } else { (size.1, from.area.w()) };
        if task.needs_run_up && width < LONG_RUN_UP {
            length = length.max(LONG_RUN_UP);
        }
        let area = next_to(rng, &from.area, if side.0 != 0 { (length, width) } else { (width, length) }, side, (gap, gap), width);

        // Any more over a short gap, and a player couldn't turn fast enough to get back behind the wall
        let sticks_out = steps(rng, 8, if gap < 152 { 12 } else { 16 });
        let high_side_is_free = rng.chance(0.5);
        let ends = |low: i32, high: i32, room_low: i32, room_high: i32| {
            if high_side_is_free { ((low - STRAFE_FAR_END).max(room_low), high + sticks_out) } else { (low - sticks_out, (high + STRAFE_FAR_END).min(room_high)) }
        };
        let halfway = |a0: i32, a1: i32, b0: i32, b1: i32| {
            let middle = (a1.min(b1) + a0.max(b0)) / 2;
            (middle - WALL_THICKNESS / 2, middle + WALL_THICKNESS / 2)
        };
        let ((x0, x1), (y0, y1)) = if side.0 != 0 {
            (halfway(from.area.x0, from.area.x1, area.x0, area.x1), ends(area.y0, area.y1, self.room.y0, self.room.y1))
        } else {
            (ends(area.x0, area.x1, self.room.x0, self.room.x1), halfway(from.area.y0, from.area.y1, area.y0, area.y1))
        };
        (area, Solid { area: Rect { x0, y0, x1, y1 }, bottom: from.top - WALL_THICKNESS, top: from.top + STRAFE_WALL_HEIGHT, part: Part::Wall(task.node) })
    }

    // The next platform is in front of it too, so that has to be above the one before it, or beside it
    fn ladder(&self, rng: &mut dyn Rng, from: &Spot, facing: (i32, i32), leads_above: bool) -> Rect {
        let width = steps(rng, 72, 96);
        let size = if facing.0 != 0 { (LADDER_THICKNESS, width) } else { (width, LADDER_THICKNESS) };
        let gap = steps(rng, 64, if leads_above { 160 } else { 112 });
        if leads_above && rng.chance(0.5) {
            return next_to(rng, &from.area, size, (-facing.0, -facing.1), (gap, gap), OVERLAP);
        }
        let mut beside = || (rng.range(0, 1) * 2 - 1, steps(rng, LADDER_LEAST_BESIDE, LADDER_BESIDE));
        let ((side, away), x, y) = (beside(), -facing.0, -facing.1);
        if facing.0 != 0 { next_to(rng, &from.area, size, (x, side), (gap, away), 0) } else { next_to(rng, &from.area, size, (side, y), (away, gap), 0) }
    }

    fn platform_from_ladder(&self, rng: &mut dyn Rng, ladder: &Spot, top: i32, size: (i32, i32)) -> Rect {
        let reach = ladder_reach(self.rules, ladder.top - top);
        let (low, high) = FROM_LADDER.1;
        let gap = steps(rng, (low * reach) as i32 + STEP, (high * reach) as i32 - LADDER_THICKNESS);
        next_to(rng, &ladder.area, size, ladder.ladder.unwrap_or_default(), (gap, gap), LONG_OVERLAP)
    }

    // Whether going from one place to the other is what the plan asks for
    fn is_right_jump(&self, jump: &Jump, from: &Spot, to: &Spot) -> bool {
        let (low, high) = jump.skill;
        match jump.kind {
            Kind::ToLadder => to.bottom <= from.top + LADDER_START && (low..=high).contains(&self.difficulty(&from.area, &to.area, 0)),
            Kind::FromLadder => {
                // Measured from both sides of the climbable part
                let gap = from.area.gap(&to.area);
                let reach = ladder_reach(self.rules, from.top - to.top);
                gap >= low * reach && gap + LADDER_THICKNESS as f64 <= high * reach
            }
            _ => (low..=high).contains(&self.skill(from, to)),
        }
    }

    // How long the gap of a flat jump that's just as hard would be. The player can hang over both edges.
    fn difficulty(&self, from: &Rect, to: &Rect, rise: i32) -> f64 {
        let Some(time) = landing_time(self.rules, rise) else { return f64::INFINITY };
        let hang_over = self.rules.player_width;
        hang_over as f64 + travel(from, to, hang_over) * self.flat_time / time
    }

    fn skill(&self, from: &Spot, to: &Spot) -> f64 {
        self.difficulty(&from.area, &to.area, to.top - from.top) + self.edge_friction(from.top - self.floor_top)
    }

    // Checks a new node against everything that's already there
    fn place(&self, mission: &Mission, limits: &Limits, placed: &[Placed], node: usize, spot: Spot, wall: Option<Solid>) -> Option<Placed> {
        let covers = |reach: &Option<Reach>, from: &Rect, to: &Rect| reach.is_some_and(|reach| reach.covers(from, to));
        if placed.iter().any(|other| {
            covers(&limits.shortcuts[other.node][node], &other.spot.area, &spot.area) || covers(&limits.shortcuts[node][other.node], &spot.area, &other.spot.area)
        }) {
            return None;
        }

        let mut new = Placed { node, spot, wall, solids: self.solids(node, &spot, wall), spaces: vec![], raised: vec![] };
        let start = Space::new((self.start, self.start), WALL_CLEARANCE, (self.floor_top, self.floor_top + self.rules.jump_clearance()), [None; 3]);
        if new.solids.iter().any(|solid| start.is_blocked_by(solid)) || placed.iter().any(|other| Self::is_in_the_way(new.solids.as_slice(), other)) {
            return None;
        }
        self.spaces(mission, placed, &mut new)?;
        let is_free = |space: &Space, solids: &[Solid]| !solids.iter().any(|solid| space.is_blocked_by(solid));
        if !new.spaces.iter().all(|space| is_free(space, &new.solids) && placed.iter().all(|other| is_free(space, &other.solids))) {
            return None;
        }

        // Nobody can stand on a wall that goes on to the ceiling
        if let Some(wall) = &mut new.wall {
            if placed.iter().any(|other| covers(&limits.onto_walls[other.node][node], &other.spot.area, &wall.area)) {
                let above = Solid { bottom: wall.top - WALL_CLEARANCE, top: self.sky_bottom, ..*wall };
                if placed.iter().any(|other| Self::is_in_the_way(&[above], other)) || !is_free(&new.spaces[0], &[above]) {
                    return None;
                }
                wall.top = self.sky_bottom;
                new.solids[1].top = self.sky_bottom;
            }
        }
        for before in placed {
            let Some(wall) = before.wall.filter(|wall| wall.top < self.sky_bottom && covers(&limits.onto_walls[node][before.node], &spot.area, &wall.area)) else { continue };
            let above = Solid { bottom: wall.top - WALL_CLEARANCE, top: self.sky_bottom, ..wall };
            let others = placed.iter().filter(|other| other.node != before.node);
            if others.chain([&new]).any(|other| Self::is_in_the_way(&[above], other)) || !is_free(&before.spaces[0], &[above]) {
                return None;
            }
            new.raised.push(before.node);
        }
        Some(new)
    }

    // Whether these solids are too close to others, or where a player has to be
    fn is_in_the_way(solids: &[Solid], other: &Placed) -> bool {
        let is_apart = |a: &Solid, b: &Solid| a.bottom >= b.top + WALL_CLEARANCE || b.bottom >= a.top + WALL_CLEARANCE || !overlap(&a.area.grown(WALL_CLEARANCE), &b.area);
        solids.iter().any(|solid| other.spaces.iter().any(|space| space.is_blocked_by(solid)) || !other.solids.iter().all(|b| is_apart(solid, b)))
    }

    fn is_in_room(&self, spot: &Spot) -> bool {
        self.room.contains(&spot.area) && spot.ladder.is_none_or(|facing| self.room.contains(&ladder_block(&spot.area, facing)))
    }

    // The second way has to end where the first one did, and both have to be in sight from the fork
    fn leads_on(&self, spot: &Spot, task: &Task) -> bool {
        let is_in_sight = task.fork.is_none_or(|(fork, other)| {
            // From somewhere on the fork, they're at most 90 degrees apart
            let (a, b) = (spot.area.centre(), other.centre());
            fork.edge().into_iter().any(|(x, y)| (a.0 - x as f64) * (b.0 - x as f64) + (a.1 - y as f64) * (b.1 - y as f64) >= 0.0)
        });
        is_in_sight && match &task.end {
            Some((end, last_jump, 1)) => self.is_right_jump(last_jump, spot, end),
            Some((end, _, jumps_left)) => spot.area.gap(&end.area) <= *jumps_left as f64 * EASY_STRIDE,
            None => true,
        }
    }

    fn solids(&self, node: usize, spot: &Spot, wall: Option<Solid>) -> Vec<Solid> {
        let Spot { area, bottom, top, ladder } = *spot;
        let part = Part::Node(node);
        let block = match ladder {
            Some(facing) => Solid { area: ladder_block(&area, facing), bottom, top: self.sky_bottom, part },
            None => Solid { area, bottom, top, part },
        };
        [Some(block), wall].into_iter().flatten().collect()
    }

    // Everything that has to be free to stand on this node, to get to it, and to go on to nodes that are already there
    fn spaces(&self, mission: &Mission, placed: &[Placed], new: &mut Placed) -> Option<()> {
        let (width, clearance) = (self.rules.player_width, self.rules.jump_clearance());
        let spot = new.spot;
        let ladder_top = |ladder: &Spot| ladder.top + LADDER_HOP + self.rules.player_height;
        new.spaces.push(match spot.ladder {
            Some((x, y)) => {
                let front = Rect { x0: spot.area.x0 + x.min(0) * width, y0: spot.area.y0 + y.min(0) * width, x1: spot.area.x1 + x.max(0) * width, y1: spot.area.y1 + y.max(0) * width };
                Space::new((front, front), 0, (spot.bottom - self.rules.player_height, ladder_top(&spot)), [Some(Part::Node(new.node)), None, None])
            }
            None => Space::new((spot.area, spot.area), width, (spot.top, spot.top + clearance), [None; 3]),
        });

        for jump in mission.jumps.iter().filter(|jump| jump.from == new.node || jump.to == new.node) {
            let find = |node: usize| if node == new.node { Some(spot) } else { spot_of(placed, node) };
            let (Some(from), Some(to)) = (find(jump.from), find(jump.to)) else { continue };
            let heights = match jump.kind {
                Kind::ToLadder => (from.top, from.top + clearance),
                Kind::FromLadder => (to.top, ladder_top(&from)),
                _ => (from.top.min(to.top), from.top.max(to.top) + clearance),
            };
            let ignored = [Some(Part::Node(jump.from)), Some(Part::Node(jump.to)), Some(Part::Wall(jump.to))];
            new.spaces.push(Space::new((from.area, to.area), width, heights, ignored));

            if let Some(wall) = new.wall.filter(|_| jump.to == new.node) {
                let beside = self.way_round(&from.area, &to.area, &wall.area)?;
                new.spaces.push(Space::new((beside, beside), 0, heights, [None; 3]));
            }
        }
        Some(())
    }

    // The space at the end of a wall that sticks out the least, if all of it is in the room
    fn way_round(&self, from: &Rect, to: &Rect, wall: &Rect) -> Option<Rect> {
        let both = around(from, to);
        let beside = if wall.w() > wall.h() {
            if wall.x1 - both.x1 < both.x0 - wall.x0 { Rect { x0: wall.x1, x1: wall.x1 + STRAFE_SPACE, ..both } } else { Rect { x0: wall.x0 - STRAFE_SPACE, x1: wall.x0, ..both } }
        } else if wall.y1 - both.y1 < both.y0 - wall.y0 {
            Rect { y0: wall.y1, y1: wall.y1 + STRAFE_SPACE, ..both }
        } else {
            Rect { y0: wall.y0 - STRAFE_SPACE, y1: wall.y0, ..both }
        };
        self.room.contains(&beside).then_some(beside)
    }
}

fn spot_of(placed: &[Placed], node: usize) -> Option<Spot> {
    placed.iter().find(|placed| placed.node == node).map(|placed| placed.spot)
}

fn rng_range(rng: &mut dyn Rng, (low, high): (i32, i32)) -> usize {
    rng.range(low, high) as usize
}

fn steps(rng: &mut dyn Rng, low: i32, high: i32) -> i32 {
    rng.range(low / STEP, high / STEP) * STEP
}

fn shuffle<T>(rng: &mut dyn Rng, list: &mut [T]) {
    for i in (1..list.len()).rev() {
        list.swap(i, rng.range(0, i as i32) as usize);
    }
}

// The time in the air of a player who ducks when they land
fn landing_time(rules: &JumpRules, rise: i32) -> Option<f64> {
    air_time(rules, rise - rules.duck_jump_bonus())
}

// Jumping off a ladder pushes a player straight away from it, and gives no lift
fn ladder_reach(rules: &JumpRules, drop: i32) -> f64 {
    let fall = (drop + rules.duck_jump_bonus()) as f64;
    if fall <= 0.0 { 0.0 } else { LADDER_SPEED * (2.0 * fall / rules.gravity).sqrt() + rules.player_width as f64 }
}

// How far the middle of a player who hangs over both edges has to move
fn travel(from: &Rect, to: &Rect, hang_over: i32) -> f64 {
    let (dx, dy) = beyond(from, to, hang_over);
    ((dx * dx + dy * dy) as f64).sqrt()
}

// The gap on each axis, as far as it's more than this
fn beyond(from: &Rect, to: &Rect, by: i32) -> (i32, i32) {
    (((to.x0 - from.x1).max(from.x0 - to.x1) - by).max(0), ((to.y0 - from.y1).max(from.y0 - to.y1) - by).max(0))
}

fn moved(area: &Rect, (x, y): (i32, i32)) -> Rect {
    Rect { x0: area.x0 + x, y0: area.y0 + y, x1: area.x1 + x, y1: area.y1 + y }
}

fn overlap(a: &Rect, b: &Rect) -> bool {
    a.x0 < b.x1 && b.x0 < a.x1 && a.y0 < b.y1 && b.y0 < a.y1
}

fn common(a: &Rect, b: &Rect) -> Rect {
    Rect { x0: a.x0.max(b.x0), y0: a.y0.max(b.y0), x1: a.x1.min(b.x1), y1: a.y1.min(b.y1) }
}

fn around(a: &Rect, b: &Rect) -> Rect {
    Rect { x0: a.x0.min(b.x0), y0: a.y0.min(b.y0), x1: a.x1.max(b.x1), y1: a.y1.max(b.y1) }
}

// An area of this size on one side of another, or over its corner. On a side it's at a random place along it, where
// they overlap by at least this much.
fn next_to(rng: &mut dyn Rng, from: &Rect, (w, h): (i32, i32), side: (i32, i32), gaps: (i32, i32), overlap: i32) -> Rect {
    let mut along = |side: i32, low: i32, high: i32, size: i32, gap: i32| match side {
        1 => high + gap,
        -1 => low - gap - size,
        _ => low + steps(rng, overlap - size, high - low - overlap),
    };
    let x0 = along(side.0, from.x0, from.x1, w, gaps.0);
    let y0 = along(side.1, from.y0, from.y1, h, gaps.1);
    Rect { x0, y0, x1: x0 + w, y1: y0 + h }
}

// The solid block behind the climbable part of a ladder
fn ladder_block(climbable: &Rect, facing: (i32, i32)) -> Rect {
    let Rect { x0, y0, x1, y1 } = *climbable;
    match facing {
        (1, _) => Rect { x0: x0 - LADDER_DEPTH, x1: x0, y0, y1 },
        (-1, _) => Rect { x0: x1, x1: x1 + LADDER_DEPTH, y0, y1 },
        (_, 1) => Rect { x0, x1, y0: y0 - LADDER_DEPTH, y1: y0 },
        _ => Rect { x0, x1, y0: y1, y1: y1 + LADDER_DEPTH },
    }
}

fn compass(side: (i32, i32)) -> Direction {
    match side {
        (1, _) => Direction::East,
        (-1, _) => Direction::West,
        (_, 1) => Direction::North,
        _ => Direction::South,
    }
}

#[cfg(test)]
mod tests {
    use std::sync::LazyLock;
    use super::*;
    use kz_map_il::map_il::MapIL;
    use crate::map_il_generator::MapGenerator;
    use crate::jump_generators::jump_generator::MapRules;
    use crate::jump_generators::jump_physics::run_up_speed;
    use crate::rng::SplitMix64;
    use crate::segment::SegmentPoint;
    use crate::settings::{InputFlags, InputSettings, MapType};

    const SEEDS: u64 = 24;
    const PLAYER: i32 = 32;
    const PLAYER_HEIGHT: i32 = 72;
    // The height of a jump, and what ducking in the air adds
    const JUMP: i32 = 45;
    const DUCK: i32 = 18;

    #[derive(Debug, Clone, Copy, PartialEq)]
    struct Cuboid {
        area: Rect,
        bottom: i32,
        top: i32,
    }

    impl From<&Block> for Cuboid {
        fn from(block: &Block) -> Cuboid {
            let end = block.origin + block.size;
            Cuboid { area: Rect { x0: block.origin.x, y0: block.origin.y, x1: end.x, y1: end.y }, bottom: block.origin.z, top: end.z }
        }
    }

    impl Cuboid {
        fn overlaps(&self, other: &Cuboid) -> bool {
            self.area.x0 < other.area.x1 && other.area.x0 < self.area.x1 && self.area.y0 < other.area.y1 && other.area.y0 < self.area.y1
                && self.bottom < other.top && other.bottom < self.top
        }
    }

    // A room as it is in the map. These tests only look at its blocks, and know nothing of the plan they came from.
    struct Room {
        name: String,
        // Between the walls, the floor and the sky
        inside: Cuboid,
        // The floor, and then every platform and climbable part of a ladder, in the order of the map
        places: Vec<Cuboid>,
        // The side each ladder faces
        facing: Vec<Option<Direction>>,
        // How deep the drop is on every side of each platform: to the east, the west, the north and the south
        drops: Vec<[i32; 4]>,
        // The walls between platforms
        walls: Vec<Cuboid>,
        // Everything that is solid, except the room itself
        solids: Vec<Cuboid>,
        ladder_blocks: Vec<Cuboid>,
        start: Point,
        exit: Point,
    }

    impl Room {
        fn read(name: String, map_il: &MapIL, group_id: &str, start: Point, exit: Point) -> Room {
            let blocks = |list: &[Block], wanted: BlockType| -> Vec<Cuboid> {
                list.iter().filter(|block| block.group_id == group_id && block.block_type == wanted).map(Cuboid::from).collect()
            };
            let (floor, sky) = (blocks(&map_il.blocks, BlockType::Floor)[0], blocks(&map_il.blocks, BlockType::Sky)[0]);
            let platforms = blocks(&map_il.jump_blocks, BlockType::Jump);
            let structures = blocks(&map_il.jump_blocks, BlockType::Structure);
            assert_eq!(map_il.jump_blocks.iter().filter(|block| block.group_id == group_id).count(), platforms.len() + structures.len(), "{name}: there are other blocks");

            let ladders: Vec<&Ladder> = map_il.ladders.iter().filter(|ladder| ladder.block.group_id == group_id).collect();
            let ladder_blocks: Vec<Cuboid> = ladders.iter().map(|ladder| Cuboid::from(&ladder.block)).collect();
            let (mut places, mut facing, mut walls) = (vec![floor], vec![None], vec![]);
            for block in map_il.jump_blocks.iter().filter(|block| block.group_id == group_id) {
                let cuboid = Cuboid::from(block);
                // Every ladder has a block on top of it
                let ladder = ladders.iter().find(|ladder| Cuboid::from(&ladder.block).area == cuboid.area);
                if let Some(ladder) = ladder {
                    places.push(Cuboid::from(&ladder.climbable()));
                    facing.push(Some(ladder.direction));
                } else if block.block_type == BlockType::Jump {
                    places.push(cuboid);
                    facing.push(None);
                } else {
                    walls.push(cuboid);
                }
            }
            assert_eq!(places.len(), 1 + platforms.len() + ladders.len(), "{name}");
            let solids: Vec<Cuboid> = platforms.into_iter().chain(structures).chain(ladder_blocks.clone()).collect();
            let drops = places.iter().map(|place| drops(place, floor.top, &solids)).collect();
            Room { name, inside: Cuboid { bottom: floor.top, top: sky.bottom, ..floor }, places, facing, drops, walls, solids, ladder_blocks, start, exit }
        }

        // Whether a very good player could get from one place to another, no matter what's in between
        fn is_reachable(&self, from: usize, to: usize) -> bool {
            let (a, b) = (&self.places[from], &self.places[to]);
            // A ladder can also be grabbed with the head, but then ducking doesn't help
            let height = if self.facing[to].is_some() { b.bottom - PLAYER_HEIGHT + DUCK } else { b.top };
            if self.facing[from].is_some() {
                let push = ladder_push(a.top - height);
                return push > 0.0 && a.area.gap(&b.area) <= 1.1 * push;
            }
            difficulty(&a.area, &b.area, height - a.top) + self.friction(from, &b.area) <= 250.0
        }

        // How far down it is right past the edge, on the side of the jump. Over a corner that's the deepest one.
        fn drop(&self, from: usize, b: &Rect) -> i32 {
            let a = &self.places[from].area;
            let is_on_side = [b.x0 > a.x1, b.x1 < a.x0, b.y0 > a.y1, b.y1 < a.y0];
            (0..4).filter(|&side| is_on_side[side]).map(|side| self.drops[from][side]).max().unwrap_or(0)
        }

        fn friction(&self, from: usize, to: &Rect) -> f64 {
            if from > 0 && self.facing[from].is_none() && self.drop(from, to) >= 70 { 10.0 } else { 0.0 }
        }

        // Every way on to a place that comes later
        fn jumps(&self) -> Vec<Found> {
            let pairs = (0..self.places.len()).flat_map(|from| (from + 1..self.places.len()).map(move |to| (from, to)));
            pairs.filter(|&(from, to)| self.is_reachable(from, to)).map(|(from, to)| self.jump(from, to)).collect()
        }

        fn jump(&self, from: usize, to: usize) -> Found {
            let (a, b) = (&self.places[from], &self.places[to]);
            let rise = b.top - a.top;
            let wall = self.walls.iter().copied().find(|wall| {
                wall.top > a.top && wall.bottom < a.top + PLAYER_HEIGHT && crosses((a.area.centre(), b.area.centre()), &wall.area)
            });
            let difficulty = match (self.facing[from], self.facing[to]) {
                (Some(_), _) => a.area.gap(&b.area) / ladder_push(-rise),
                (_, Some(_)) => difficulty(&a.area, &b.area, 0),
                _ => difficulty(&a.area, &b.area, rise),
            };
            let has_run_up = self.facing[from].is_none() && self.facing[to].is_none();
            let skill = difficulty + if has_run_up { self.friction(from, &b.area) } else { 0.0 };
            let kind = match (self.facing[from], self.facing[to]) {
                _ if from == 0 => "first",
                (Some(_), _) => "from_ladder",
                (_, Some(_)) => "to_ladder",
                _ if wall.is_some() => "strafe",
                _ if rise > JUMP => "duck",
                _ if skill >= 215.0 => "long",
                _ => "plain",
            };
            Found { from, to, kind, difficulty, drop: self.drop(from, &b.area), skill, wall }
        }

        // The fewest of these jumps that someone can get to the end with. Going back over other platforms is free.
        fn fewest(&self, counts: impl Fn(&Found) -> bool) -> usize {
            let count = self.places.len();
            let mut ways: Vec<(usize, usize, usize)> = self.jumps().iter().map(|jump| (jump.from, jump.to, counts(jump) as usize)).collect();
            ways.extend((0..count).flat_map(|from| (0..from).map(move |to| (from, to, 0))).filter(|&(from, to, _)| self.is_reachable(from, to)));

            let mut fewest = vec![usize::MAX; count];
            fewest[0] = 0;
            loop {
                let before = fewest.clone();
                for &(from, to, step) in &ways {
                    fewest[to] = fewest[to].min(fewest[from].saturating_add(step));
                }
                if fewest == before {
                    return fewest[count - 1];
                }
            }
        }

        // The jumps that are on every route, in order
        fn shared(&self) -> Vec<Found> {
            let forks = self.forks();
            self.jumps().into_iter().filter(|jump| !forks.iter().flatten().flatten().any(|other| other == jump)).collect()
        }

        // The two ways on from every fork, up to where they meet, and the shortest one first
        fn forks(&self) -> Vec<[Vec<Found>; 2]> {
            let jumps = self.jumps();
            let way = |first: &Found| {
                let mut way = vec![first.clone()];
                // It's over at the first place that someone can also get to in another way
                while jumps.iter().filter(|jump| jump.to == way[way.len() - 1].to).count() == 1 {
                    let next: Vec<&Found> = jumps.iter().filter(|jump| jump.from == way[way.len() - 1].to).collect();
                    assert_eq!(next.len(), 1, "{}: {} ways on from place {}", self.name, next.len(), way[way.len() - 1].to);
                    way.push(next[0].clone());
                }
                way
            };
            (0..self.places.len()).filter_map(|place| {
                let on: Vec<&Found> = jumps.iter().filter(|jump| jump.from == place).collect();
                assert!(on.len() <= 2 && (place == self.places.len() - 1) == on.is_empty(), "{}: {} ways on from place {place}", self.name, on.len());
                (on.len() == 2).then(|| {
                    let mut ways = [way(on[0]), way(on[1])];
                    ways.sort_by_key(|way| way.len());
                    ways
                })
            }).collect()
        }
    }

    #[derive(Debug, Clone, PartialEq)]
    struct Found {
        from: usize,
        to: usize,
        kind: &'static str,
        difficulty: f64,
        drop: i32,
        // The difficulty with the edge friction, except for ladders and the first jump
        skill: f64,
        wall: Option<Cuboid>,
    }

    // How far below the top the highest thing is in the 32 units past each side. Where that only covers a part of the
    // side, it's about the rest.
    fn drops(place: &Cuboid, floor: i32, solids: &[Cuboid]) -> [i32; 4] {
        let Rect { x0, y0, x1, y1 } = place.area;
        let strips = [Rect { x0: x1, x1: x1 + 32, y0, y1 }, Rect { x0: x0 - 32, x1: x0, y0, y1 }, Rect { x0, x1, y0: y1, y1: y1 + 32 }, Rect { x0, x1, y0: y0 - 32, y1: y0 }];
        [0, 1, 2, 3].map(|side| {
            let strip = strips[side];
            let below: Vec<&Cuboid> = solids.iter()
                .filter(|solid| solid.top <= place.top && overlap(&solid.area, &strip))
                .collect();
            let is_beside = |solid: &Cuboid, at: i32| if side < 2 { solid.area.y0 <= at && solid.area.y1 > at } else { solid.area.x0 <= at && solid.area.x1 > at };
            let along = if side < 2 { y0..y1 } else { x0..x1 };
            along.step_by(4).map(|at| place.top - below.iter().filter(|solid| is_beside(solid, at)).map(|solid| solid.top).max().unwrap_or(floor)).max().unwrap()
        })
    }

    // How hard a jump is, as the gap of a flat one. This is on purpose not the code that the generator uses.
    fn difficulty(a: &Rect, b: &Rect, rise: i32) -> f64 {
        let under_root = 72000.0 - 1600.0 * (rise - DUCK) as f64;
        if under_root < 0.0 {
            return f64::INFINITY;
        }
        let time = (268.328 + under_root.sqrt()) / 800.0;
        let dx = ((b.x0 - a.x1).max(a.x0 - b.x1).max(0) - PLAYER).max(0) as f64;
        let dy = ((b.y0 - a.y1).max(a.y0 - b.y1).max(0) - PLAYER).max(0) as f64;
        32.0 + (dx * dx + dy * dy).sqrt() * 0.7323 / time
    }

    // How far a push off a ladder gets a player who lands this much lower
    fn ladder_push(drop: i32) -> f64 {
        let fall = (drop + DUCK) as f64;
        if fall > 0.0 { 270.0 * (2.0 * fall / 800.0).sqrt() + PLAYER as f64 } else { 0.0 }
    }

    fn is_in_front(ladder: &Cuboid, facing: Direction, platform: &Cuboid) -> bool {
        let (l, p) = (&ladder.area, &platform.area);
        let ahead = match facing {
            Direction::East => p.x0 >= l.x1,
            Direction::West => p.x1 <= l.x0,
            Direction::North => p.y0 >= l.y1,
            _ => p.y1 <= l.y0,
        };
        // Someone who is pushed off the middle of it lands on this
        let (x, y) = l.centre();
        ahead && if matches!(facing, Direction::East | Direction::West) { (p.y0 as f64..=p.y1 as f64).contains(&y) } else { (p.x0 as f64..=p.x1 as f64).contains(&x) }
    }

    type Line = ((f64, f64), (f64, f64));

    // Whether a straight line goes through an area
    fn crosses((a, b): Line, area: &Rect) -> bool {
        let (mut enter, mut leave) = (0.0_f64, 1.0_f64);
        for (from, to, low, high) in [(a.0, b.0, area.x0, area.x1), (a.1, b.1, area.y0, area.y1)] {
            let (low, high) = (low as f64, high as f64);
            if from == to {
                if from <= low || from >= high {
                    return false;
                }
            } else {
                let (first, last) = ((low - from) / (to - from), (high - from) / (to - from));
                enter = enter.max(first.min(last));
                leave = leave.min(first.max(last));
            }
        }
        enter < leave
    }

    // From many places on one area to many places on the other
    fn lines(a: Rect, b: Rect) -> impl Iterator<Item = Line> {
        let spots = |area: Rect| (0..25).map(move |i| (area.x0 as f64 + area.w() as f64 * (i % 5) as f64 / 4.0, area.y0 as f64 + area.h() as f64 * (i / 5) as f64 / 4.0));
        spots(a).flat_map(move |from| spots(b).map(move |to| (from, to)))
    }

    // Checks many rooms of every length
    fn check_rooms(check: impl Fn(&Room) + Sync) {
        std::thread::scope(|scope| {
            for rooms in ROOMS.chunks(ROOMS.len().div_ceil(4)) {
                scope.spawn(|| rooms.iter().for_each(&check));
            }
        });
    }

    // Made once for all the tests
    static ROOMS: LazyLock<Vec<Room>> = LazyLock::new(|| {
        std::thread::scope(|scope| {
            let makers: Vec<_> = (0..4).map(|part| scope.spawn(move || {
                Length::ALL.into_iter().flat_map(|length| (part..SEEDS).step_by(4).map(move |seed| make_room(length, seed).1)).collect::<Vec<Room>>()
            })).collect();
            makers.into_iter().flat_map(|maker| maker.join().unwrap()).collect()
        })
    });

    fn make_room(length: Length, seed: u64) -> (MapIL, Room) {
        let settings = InputSettings::new(GameType::CS16, MapType::Simple, 0, 1, 1 << InputFlags::EmbedTextures as u32).unwrap();
        let mut map_il = MapIL::default();
        let at = SegmentPoint { x: -1, y: -1, z: -1 };
        let segment = MapGenerator::new(settings, seed, String::new()).generate_segment(&mut map_il, at, MissionGenerator.room(GameType::CS16, length), 0);
        let mut ctx = JumpContext {
            rng: &mut SplitMix64::new(seed),
            map_il: &mut map_il,
            jump_rules: &JumpRules::cs16(),
            map_rules: &MapRules::cs16(),
            segments: &mut vec![],
            segment_index: 0,
        };
        let name = format!("{length:?}, seed {seed}");
        let exit = MissionGenerator.generate_jumps(&mut ctx, segment).unwrap_or_else(|e| panic!("{name}: {e}")).convert(segment);
        let start = MissionGenerator.start(segment).0;
        let room = Room::read(name, &map_il, "0", start, exit);
        (map_il, room)
    }

    #[test]
    fn every_route_has_every_kind_of_jump() {
        check_rooms(|room| {
            let (fewest, most, kinds) = match room.name.split(',').next().unwrap() {
                "Min" => (24, 28, [4, 2, 2, 1]),
                "Medium" => (30, 36, [5, 3, 3, 2]),
                "Long" => (48, 54, [8, 5, 5, 3]),
                _ => (69, 78, [12, 7, 7, 4]),
            };
            let jumps = room.fewest(|_| true);
            assert!((fewest..=most).contains(&jumps), "{}: the shortest route is {jumps} jumps", room.name);

            let shared = room.shared();
            for (kind, least) in ["long", "duck", "strafe", "from_ladder"].into_iter().zip(kinds) {
                assert!(room.fewest(|jump| jump.kind == kind) >= least, "{}: there's a route with less {kind} jumps", room.name);
                // They're in both halves of the room
                let halves = shared.split_at(shared.len() / 2);
                let is_in = |half: &[Found]| half.iter().any(|jump| jump.kind == kind);
                assert!(least == 1 || is_in(halves.0) && is_in(halves.1), "{}: all {kind} jumps are at one end", room.name);
            }
            assert!(room.fewest(|jump| jump.kind == "long" && jump.skill >= 225.0) >= 1, "{}: there's a route without a jump of 225", room.name);
        });
    }

    #[test]
    fn no_kind_comes_four_times_in_a_row() {
        check_rooms(|room| {
            let jumps = room.jumps();
            // How many of the same kind there are up to and including this jump
            let mut in_a_row: Vec<usize> = vec![];
            for jump in &jumps {
                let before = jumps.iter().zip(&in_a_row).filter(|(other, _)| other.to == jump.from && other.kind == jump.kind);
                in_a_row.push(1 + before.map(|(_, &count)| count).max().unwrap_or(0));
            }
            assert!(in_a_row.iter().all(|&count| count <= 3), "{}: {in_a_row:?}", room.name);
        });
    }

    #[test]
    fn every_jump_is_as_hard_as_its_kind() {
        check_rooms(|room| {
            let jumps = room.jumps();
            for jump in &jumps {
                let what = format!("{}: {jump:?}", room.name);
                let (from, to) = (&room.places[jump.from], &room.places[jump.to]);
                let rise = to.top - from.top;
                let level = |low: f64, high: f64| assert!((low..=high + 0.01).contains(&jump.skill), "{what}");
                match jump.kind {
                    "first" => assert!((1..=JUMP).contains(&rise), "{what}"),
                    "to_ladder" => {
                        level(80.0, 200.0);
                        // It's in reach of someone who jumps, and goes on until higher than the next platform
                        assert!(to.bottom < from.top + JUMP && to.top > from.top + PLAYER_HEIGHT, "{what}");
                    }
                    "from_ladder" => {
                        level(0.78, 0.88);
                        assert!((64..=128).contains(&-rise), "{what}");
                        assert!(is_in_front(from, room.facing[jump.from].unwrap(), to), "{what}");
                    }
                    "long" => {
                        level(215.0, 240.0);
                        assert!((-96..=JUMP).contains(&rise), "{what}");
                        // Straight ahead, with a run-up
                        let across = |a0: i32, a1: i32, b0: i32, b1: i32| a1.min(b1) - a0.max(b0);
                        let (x, y) = (across(from.area.x0, from.area.x1, to.area.x0, to.area.x1), across(from.area.y0, from.area.y1, to.area.y0, to.area.y1));
                        let (overlap, run_up, landing) = if x < 0 { (y, from.area.w(), to.area.w()) } else { (x, from.area.h(), to.area.h()) };
                        assert!(x.min(y) < 0 && overlap >= PLAYER && run_up >= 96 && landing >= 48, "{what}");
                    }
                    "duck" => {
                        level(170.0, 215.0);
                        assert!((48..=60).contains(&rise), "{what}");
                    }
                    "strafe" => {
                        level(144.0, 176.0);
                        assert_eq!(rise, 0, "{what}");
                    }
                    _ => {
                        level(160.0, 215.0);
                        assert!((-96..=JUMP).contains(&rise), "{what}");
                    }
                }
            }
            assert!(jumps.iter().filter(|jump| jump.kind == "long" && jump.skill > 235.0).count() <= 1, "{}", room.name);
        });
    }

    #[test]
    fn the_route_splits_into_ways_that_differ() {
        check_rooms(|room| {
            let forks = room.forks();
            let (fewest, most) = match room.name.split(',').next().unwrap() {
                "Min" => (2, 3),
                "Medium" => (3, 5),
                "Long" => (5, 7),
                _ => (7, 9),
            };
            assert!((fewest..=most).contains(&forks.len()), "{}: {} forks", room.name, forks.len());
            let mut sorts = std::collections::BTreeSet::new();
            for [first, second] in &forks {
                let what = format!("{}: {first:?} or {second:?}", room.name);
                assert_eq!(first.last().unwrap().to, second.last().unwrap().to, "{what}");
                assert!(first.len() <= second.len() && (3..=4).contains(&second.len()), "{what}");
                assert!(second.iter().all(|jump| ["plain", "duck", "strafe"].contains(&jump.kind)), "{what}");
                let count = |way: &[Found], kind: &str| way.iter().filter(|jump| jump.kind == kind).count();
                let is_easy = second.iter().all(|jump| jump.skill <= 205.01);
                sorts.insert(if count(first, "to_ladder") == 1 {
                    assert!(count(second, "duck") >= 2 && count(second, "strafe") == 0, "{what}");
                    "up a ladder or with duck jumps"
                } else if count(second, "strafe") > 0 {
                    assert!(is_easy && first.len() == 2 && count(first, "long") == 2, "{what}");
                    "long jumps or around a wall"
                } else {
                    assert!(is_easy && first.len() <= 2 && first.iter().any(|jump| jump.kind == "long" && jump.skill >= 230.0), "{what}");
                    "hard or easy"
                });

                // Nobody can cross from one way to the other
                for a in &first[..first.len() - 1] {
                    for b in &second[..second.len() - 1] {
                        assert!(!room.is_reachable(a.to, b.to) && !room.is_reachable(b.to, a.to), "{what}");
                    }
                }
            }
            assert_eq!(sorts.len(), forks.len().min(3), "{}: {sorts:?}", room.name);
            // Everything else is a single route
            assert_eq!(room.jumps().len(), room.places.len() - 1 + forks.len(), "{}", room.name);
        });
    }

    #[test]
    fn both_ways_are_in_sight_from_a_fork() {
        check_rooms(|room| {
            for ways in room.forks() {
                let from = room.places[ways[0][0].from];
                let eyes = from.top + 53;
                // Only the lowest part of a ladder counts
                let to = [&ways[0][0], &ways[1][0]].map(|jump| {
                    let to = room.places[jump.to];
                    Cuboid { top: if jump.kind == "to_ladder" { from.top + PLAYER_HEIGHT } else { to.top }, ..to }
                });
                // From somewhere on the platform they're at most 90 degrees apart, with nothing in front of them
                let is_seen = from.area.edge().into_iter().any(|(x, y)| {
                    let eye = (x as f64, y as f64);
                    let [(ax, ay), (bx, by)] = to.map(|to| (to.area.centre().0 - eye.0, to.area.centre().1 - eye.1));
                    let is_hidden = |to: &Cuboid| room.solids.iter().any(|solid| {
                        let is_own = *solid == from || *solid == *to || solid.area.gap(&to.area) == 0.0 && solid.bottom < to.top;
                        !is_own && solid.top > eyes.min(to.top) && solid.bottom < eyes.max(to.top) && crosses((eye, to.area.centre()), &solid.area)
                    });
                    ax * bx + ay * by >= 0.0 && !to.iter().any(is_hidden)
                });
                assert!(is_seen, "{}: {ways:?} aren't in sight together", room.name);
            }
        });
    }

    #[test]
    fn blocks_are_in_the_room_and_apart() {
        check_rooms(|room| {
            let inside = room.inside.area.grown(-WALL_CLEARANCE);
            for (i, solid) in room.solids.iter().enumerate() {
                assert!(inside.contains(&solid.area) && solid.bottom > room.inside.bottom && solid.top <= room.inside.top, "{}: {solid:?}", room.name);
                assert!(room.solids[..i].iter().all(|other| !solid.overlaps(other)), "{}: {solid:?} overlaps another block", room.name);
            }
            for (place, facing) in room.places.iter().zip(&room.facing).skip(1) {
                assert!(facing.is_some() || place.area.w() >= 32 && place.area.h() >= 32, "{}: {place:?}", room.name);
            }

            // The spot where the player arrives is clear, up to where a jump there takes their head
            let start = Cuboid { area: Rect::point(room.start.x, room.start.y).grown(ZONE_SIDE / 2), bottom: room.inside.bottom, top: room.inside.bottom + PLAYER_HEIGHT + JUMP };
            assert!(room.inside.area.contains(&start.area) && room.solids.iter().all(|solid| !solid.overlaps(&start)), "{}", room.name);

            // The teleporter fits on the last platform
            let last = room.places.last().unwrap();
            assert_eq!(room.exit.z, last.top);
            assert!(last.area.w() >= 64 && last.area.h() >= 64 && last.area.contains(&Rect::point(room.exit.x, room.exit.y).grown(24)), "{}", room.name);
        });
    }

    #[test]
    fn nothing_is_in_the_way() {
        check_rooms(|room| {
            let half = PLAYER / 2;
            let blocks = |solid: &Cuboid, bottom: i32, top: i32| solid.top > bottom && solid.bottom < top;
            for place in room.places.iter().zip(&room.facing).skip(1).filter(|(_, facing)| facing.is_none()).map(|(place, _)| place) {
                let above = Cuboid { area: place.area.grown(PLAYER), bottom: place.top, top: place.top + PLAYER_HEIGHT + JUMP };
                assert!(room.solids.iter().all(|solid| !solid.overlaps(&above)), "{}: something is above {place:?}", room.name);
                assert!(above.top <= room.inside.top, "{}", room.name);
            }

            for jump in room.jumps().iter().filter(|jump| jump.from > 0) {
                let (from, to) = (room.places[jump.from], room.places[jump.to]);
                let (bottom, top) = match jump.kind {
                    "to_ladder" => (from.top, from.top + PLAYER_HEIGHT + JUMP),
                    "from_ladder" => (to.top, from.top + PLAYER_HEIGHT),
                    _ => (from.top.min(to.top), from.top.max(to.top) + PLAYER_HEIGHT + JUMP),
                };
                assert!(top <= room.inside.top, "{}: {jump:?}", room.name);
                // A ladder is right in front of its own block
                let own = |solid: &Cuboid| *solid == from || *solid == to || Some(*solid) == jump.wall
                    || room.ladder_blocks.iter().any(|block| block.area == solid.area && [from, to].iter().any(|place| place.area.gap(&block.area) == 0.0));
                for solid in room.solids.iter().filter(|solid| blocks(solid, bottom, top) && !own(solid)) {
                    let area = solid.area.grown(half);
                    let (a, b) = (from.area.grown(half), to.area.grown(half));
                    // Most blocks aren't even near it
                    let around = Rect { x0: a.x0.min(b.x0), y0: a.y0.min(b.y0), x1: a.x1.max(b.x1), y1: a.y1.max(b.y1) };
                    if area.x0 >= around.x1 || area.x1 <= around.x0 || area.y0 >= around.y1 || area.y1 <= around.y0 {
                        continue;
                    }
                    assert!(!lines(a, b).any(|line| crosses(line, &area)), "{}: {solid:?} is in the way of {jump:?}", room.name);
                }
            }

            // Climbing a ladder
            for (place, facing) in room.places.iter().zip(&room.facing) {
                let Some(facing) = facing else { continue };
                let mut front = Cuboid { bottom: place.bottom - PLAYER_HEIGHT, top: place.top + PLAYER_HEIGHT, ..*place };
                match facing {
                    Direction::East => front.area.x1 += PLAYER,
                    Direction::West => front.area.x0 -= PLAYER,
                    Direction::North => front.area.y1 += PLAYER,
                    _ => front.area.y0 -= PLAYER,
                }
                assert!(room.solids.iter().all(|solid| !solid.overlaps(&front)) && front.top <= room.inside.top, "{}: something is in front of a ladder", room.name);
            }
        });
    }

    #[test]
    fn only_the_first_platform_can_be_reached_from_the_floor() {
        check_rooms(|room| {
            let floor = room.inside.bottom;
            for (i, place) in room.places.iter().enumerate().skip(1) {
                let is_ladder = room.facing[i].is_some();
                let is_too_high = if is_ladder { place.bottom - floor >= 128 } else { place.top - floor > 64 };
                assert_eq!(is_too_high, i > 1, "{}: place {i}", room.name);
                // A fall from there takes less than 100 health
                let highest = place.top + if is_ladder { LADDER_HOP } else { JUMP };
                assert!(highest - floor < 590, "{}: place {i} is too high", room.name);
            }
        });
    }

    #[test]
    fn walls_have_to_be_strafed_around() {
        check_rooms(|room| {
            let jumps = room.jumps();
            let strafes: Vec<&Found> = jumps.iter().filter(|jump| jump.kind == "strafe").collect();
            assert_eq!(strafes.len(), room.walls.len(), "{}", room.name);
            for jump in strafes {
                let (from, to, wall) = (room.places[jump.from], room.places[jump.to], jump.wall.unwrap());
                let what = format!("{}: {jump:?}", room.name);

                // The player can stand with half their width over the edge
                let half = PLAYER / 2;
                assert!(lines(from.area.grown(half), to.area.grown(half)).all(|line| crosses(line, &wall.area.grown(half))), "{what}: a straight line misses the wall");

                let along_x = (from.area.x1.min(to.area.x1) - from.area.x0.max(to.area.x0)) < 0;
                // Along the jump, and across it
                let split = |area: &Rect| if along_x { ((area.x0, area.x1), (area.y0, area.y1)) } else { ((area.y0, area.y1), (area.x0, area.x1)) };
                let (((a0, a1), across), ((b0, b1), across_to), ((w0, w1), (end0, end1))) = (split(&from.area), split(&to.area), split(&wall.area));
                assert_eq!(across, across_to, "{what}");
                let gap = a0.max(b0) - a1.min(b1);
                let friction = jump.skill - jump.difficulty;
                assert!((144.0..=176.0).contains(&(gap as f64 + friction)), "{what}: the gap is {gap}");
                assert!(wall.top - from.top >= 112 && wall.bottom <= from.top, "{what}");

                // One end is easy to get around, and the other is too far away or against the side of the room
                let (short, long) = if across.0 - end0 < end1 - across.1 { (across.0 - end0, end1 - across.1) } else { (end1 - across.1, across.0 - end0) };
                assert!((8..=24).contains(&short), "{what}: the wall sticks out {short}");
                // From the edge of one platform past both corners of that end to the edge of the other
                let (before, beside) = (((gap - (w1 - w0)) / 2 - PLAYER) as f64, (w1 - w0 + PLAYER) as f64);
                let around = 2.0 * (long as f64).hypot(before) + beside;
                let ((_, _), (room0, room1)) = split(&room.inside.area);
                let free = if short == across.0 - end0 { room1 - end1 } else { end0 - room0 };
                assert!(around > 250.0 || free < PLAYER, "{what}: the other end is only {long} away");

                // Beside the short end is enough space
                let (from_along, to_along) = (a0.min(b0), a1.max(b1));
                let (s0, s1) = if short == across.0 - end0 { (end0 - 64, end0) } else { (end1, end1 + 64) };
                let area = if along_x { Rect { x0: from_along, x1: to_along, y0: s0, y1: s1 } } else { Rect { x0: s0, x1: s1, y0: from_along, y1: to_along } };
                let beside = Cuboid { area, bottom: from.top, top: from.top + PLAYER_HEIGHT + JUMP };
                assert!(room.inside.area.contains(&area) && room.solids.iter().all(|solid| !solid.overlaps(&beside)), "{what}: there's no space beside the wall");

                assert!(turning_jump_lands((across.1 - across.0) as f64, (a1 - a0) as f64, gap as f64, (b1 - b0) as f64, short as f64, (w1 - w0) as f64, friction), "{what}: a turn doesn't get around the wall");
            }
        });
    }

    #[test]
    fn nobody_can_stand_on_a_wall_or_a_ladder() {
        check_rooms(|room| {
            // Some go on to the ceiling
            for wall in room.walls.iter().filter(|wall| wall.top < room.inside.top) {
                for (i, place) in room.places.iter().enumerate() {
                    let is_reachable = if room.facing[i].is_some() {
                        let push = ladder_push(place.top - wall.top);
                        push > 0.0 && place.area.gap(&wall.area) <= 1.1 * push
                    } else {
                        difficulty(&place.area, &wall.area, wall.top - place.top) + room.friction(i, &wall.area) <= 250.0
                    };
                    assert!(!is_reachable, "{}: someone can get from {place:?} onto {wall:?}", room.name);
                }
            }
            for ladder in &room.ladder_blocks {
                let above = room.solids.iter().find(|solid| solid.area == ladder.area && solid.bottom == ladder.top);
                assert_eq!(above.map(|above| above.top), Some(room.inside.top), "{}: a ladder ends in the air", room.name);
                assert!(ladder.area.w().max(ladder.area.h()) >= 64, "{}: a narrow ladder", room.name);
            }
        });
    }

    // Jumps off the corner next to the end of the wall, and turns back 120 degrees a second while strafing
    fn turning_jump_lands(width: f64, length: f64, gap: f64, landing: f64, sticks_out: f64, thickness: f64, friction: f64) -> bool {
        let (half, tick) = (PLAYER as f64 / 2.0, 0.01);
        let (near, far) = ((gap - thickness) / 2.0 - half, (gap + thickness) / 2.0 + half);
        // `out` is how far the middle of the player is past the side of the platforms, `along` how far past the edge
        (0..90).step_by(2).any(|degrees| {
            let mut direction = (degrees as f64).to_radians();
            let speed = run_up_speed(&JumpRules::cs16(), (length / direction.cos()).min(width / direction.sin()) - 2.5);
            // That much slower gets them that much less far
            let speed = speed - friction / 0.7323;
            let (mut out, mut along) = (half - 0.01, half - 0.01);
            let mut velocity = (speed * direction.sin(), speed * direction.cos());
            let (mut height, mut climb) = (0.0, 268.328 - 4.0);
            loop {
                direction -= 120.0_f64.to_radians() * tick;
                let sideways = (-direction.cos(), direction.sin());
                let push = (30.0 - (velocity.0 * sideways.0 + velocity.1 * sideways.1)).clamp(0.0, 25.0);
                velocity = (velocity.0 + push * sideways.0, velocity.1 + push * sideways.1);
                out += velocity.0 * tick;
                along += velocity.1 * tick;
                height += climb * tick;
                climb -= 8.0;
                let touches_wall = along > near && along < far && out < sticks_out + half;
                if touches_wall || out + half > sticks_out + 64.0 {
                    return false;
                }
                if climb < 0.0 && height <= 0.0 {
                    return (gap - half..=gap + landing + half).contains(&along) && (-width - half..=half).contains(&out);
                }
            }
        })
    }

    #[test]
    fn a_seed_always_makes_the_same_room_and_rooms_are_different() {
        let mut orders = std::collections::BTreeSet::new();
        for (length, seed) in Length::ALL.into_iter().flat_map(|length| (0..10).map(move |seed| (length, seed))) {
            let (map_il, room) = make_room(length, seed);
            assert_eq!(map_il, make_room(length, seed).0, "{}", room.name);
            orders.insert(room.jumps().iter().map(|jump| jump.kind).collect::<Vec<_>>());
        }
        assert!(orders.len() >= 35, "only {} different orders of jumps", orders.len());
    }

    #[test]
    fn an_impossible_room_is_an_error() {
        let rules = JumpRules { jump_speed: 100.0, ..JumpRules::cs16() };
        let settings = InputSettings::new(GameType::CS16, MapType::Simple, 0, 1, 1 << InputFlags::EmbedTextures as u32).unwrap();
        let mut map_il = MapIL::default();
        let segment = MapGenerator::new(settings, 0, String::new()).generate_segment(&mut map_il, SegmentPoint { x: -2, y: -2, z: 0 }, MissionGenerator.room(GameType::CS16, Length::Medium), 3);
        let mut ctx = JumpContext { rng: &mut SplitMix64::new(0), map_il: &mut map_il, jump_rules: &rules, map_rules: &MapRules::cs16(), segments: &mut vec![], segment_index: 3 };
        assert_eq!(MissionGenerator.generate_jumps(&mut ctx, segment).err(), Some("MissionGenerator found no way to fit its plan in room 3".to_string()));
    }
}
