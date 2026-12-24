use kz_map_il::geometry::{Dimension, Point};
use kz_map_il::map_il::{Block, BlockType, Direction, Ladder};
use crate::map_il_generator::{WALL_THICKNESS, ZONE_SIDE};
use crate::rng::Rng;
use crate::segment::{IntraSegmentPoint, Segment, SegmentDimension};
use crate::settings::{GameType, Length};
use super::jump_generator::{JumpContext, JumpGenerator, JumpRules};
use super::jump_physics::{air_time, snap, sweep_hits, Rect, GRID};

// Courses are bred: a genome is a list of jumps, and laying it out in the room gives the blocks. Courses that break a
// rule are in a population of their own, where breaking fewer rules is better. The others compete on quality.
// A whole course is too long to breed at once, because every change to a jump moves all the ones after it. So this goes
// in stages: courses of about ten jumps first, and then the best of those are the parents of ones that are ten longer.
const POPULATION: usize = 30;
const CHILDREN: usize = 60;
const TOURNAMENT: usize = 2;
const CROSSOVER: f64 = 0.3;
const EXTRA_MUTATION: f64 = 0.3;
// How many changes are to the newest part of the course. The parts before it were already bred.
const NEW_PART: f64 = 0.8;
const GENERATIONS: usize = 60;
// A stage is done once this many generations have made the best course less than this much better. The last stage gets
// more of them, because its courses are the ones that end up on the map.
const PATIENCE: usize = 6;
const LAST_PATIENCE: usize = 12;
const PROGRESS: f64 = 0.005;
// It's stuck if there's no valid course by then. An earlier stage has to do better.
const GIVE_UP: usize = 20;
// How many stages can be tried in all
const TRIES: usize = 300;
// This many of the children get a new random part, so a population can't get stuck on one idea
const NEWCOMERS: f64 = 0.1;

const WALL_CLEARANCE: i32 = 16;
const THICKNESS: i32 = 16;
// Blocks are on a finer grid than their heights, because 8 units are a lot for the difficulty of a jump
const FINE_GRID: i32 = 4;
// Even the smallest is long enough to get up to full speed
const SIZES: [i32; 4] = [48, 64, 80, 96];
const RUN_UP: i32 = 96;
const MIN_LAST_SIZE: i32 = 64;
const BLOCK_CLEARANCE: i32 = 16;
// Anything up to this difficulty counts as a jump that someone could make, also from blocks with edge friction
const REACHABLE: f64 = 252.0;
// Gaps are this much harder if there's a drop of at least this much past the edge of the block, because it slows the
// player down just before the jump
const EDGE_FRICTION: f64 = 10.0;
const EDGE_DROP: i32 = 70;
const EDGE_WIDTH: i32 = 32;
// The first platforms can't be higher than this above the floor. Later ones have to be out of reach of the earlier ones,
// so the course can't use up all the height too soon.
const HIGHEST_START: i32 = 160;

// How many random courses start with a long jump from a block that's too low for edge friction
const LOW_LONG: f64 = 0.5;

// How hard each kind can be, with edge friction
const PLAIN: (f64, f64) = (160.0, 214.0);
const DUCK: (f64, f64) = (170.0, 215.0);
const LONG: (f64, f64) = (215.0, 235.0);
// One long jump has to be at least the first of these, and one can be up to the second
const HARD_LONG: f64 = 225.0;
const HARDEST_LONG: f64 = 240.0;
// Lining blocks up with the grid makes a jump easier by up to this much
const GRID_LOSS: f64 = 6.0;
const DUCK_GRID_LOSS: f64 = 9.0;

const FIRST_GAP: (f64, f64) = (32.0, 300.0);
const FIRST_RISE: (i32, i32) = (24, 40);
const PLAIN_RISE: (i32, i32) = (-80, 40);
const LONG_RISE: (i32, i32) = (-32, 16);
const DUCK_RISE: (i32, i32) = (48, 56);

const STRAFE_GAP: (i32, i32) = (136, 160);
const STICKS_OUT: (i32, i32) = (8, 20);
// There's no time to get around more than the second of these if the gap is smaller than the first
const SHORT_STRAFE: (i32, i32) = (144, 16);
const STRAFE_SPACE: i32 = 64;
const STRAFE_SIZE: i32 = 64;
const STRAFE_WALL_HEIGHT: i32 = 112;
// How far the wall sticks out on the side where nobody should get around it
const STRAFE_WALL_FAR: i32 = 160;

const LADDER_GAP: (i32, i32) = (96, 136);
const LADDER_WIDTH: (i32, i32) = (64, 128);
const LADDER_CLIMB: (i32, i32) = (136, 192);
const LADDER_DROP: (i32, i32) = (64, 128);
// The part of the longest possible jump off a ladder
const LADDER_REACH: (f64, f64) = (0.78, 0.88);
const LADDER_PUSH: f64 = 270.0;
const LADDER_THICKNESS: i32 = 4;
const LADDER_OVERLAP: i32 = 48;
// Players can grab a ladder with their head, so it has to start this high to be out of reach of the floor
const LADDER_BOTTOM: i32 = 128;
// How far above the platform before it that can be
const LADDER_HANGS: i32 = 56;

const HEADINGS: [(i32, i32); 8] = [(1, 0), (1, 1), (0, 1), (-1, 1), (-1, 0), (-1, -1), (0, -1), (1, -1)];

pub struct EvolveGenerator;

impl JumpGenerator for EvolveGenerator {
    fn name(&self) -> &'static str {
        "Evolve"
    }

    fn game_types(&self) -> &'static [GameType] {
        &[GameType::CS16]
    }

    fn room(&self, _game_type: GameType, length: Length) -> SegmentDimension {
        match length {
            Length::Min => SegmentDimension { w: 2, h: 2, d: 1 },
            Length::Medium => SegmentDimension { w: 3, h: 3, d: 2 },
            Length::Long => SegmentDimension { w: 3, h: 4, d: 2 },
        }
    }

    fn generate_jumps(&self, ctx: &mut JumpContext, segment: Segment) -> Result<IntraSegmentPoint, String> {
        let space = Space::new(&segment, ctx.jump_rules, &mut *ctx.rng);
        let (course, _) = space.evolve(&mut *ctx.rng, NEWCOMERS)
            .ok_or_else(|| format!("EvolveGenerator found no valid course for room {}", ctx.segment_index))?;

        let group_id = ctx.segment_index.to_string();
        let block = |block_type: BlockType, area: Rect, bottom: i32, top: i32| Block {
            block_type,
            origin: Point { x: area.x0, y: area.y0, z: bottom },
            size: Dimension { w: area.w(), h: area.h(), d: top - bottom },
            group_id: group_id.clone(),
        };
        for solid in &course.solids {
            match solid.part {
                Part::Platform => ctx.map_il.jump_blocks.push(block(BlockType::Jump, solid.area, solid.bottom, solid.top)),
                Part::StrafeWall => ctx.map_il.jump_blocks.push(block(BlockType::Structure, solid.area, solid.bottom, space.wall_top(&course, solid))),
                Part::Ladder(direction) => {
                    let top = course.stops[solid.stop].top;
                    ctx.map_il.ladders.push(Ladder { block: block(BlockType::Structure, solid.area, solid.bottom, top), direction });
                    // Up to the ceiling, so nobody can stand on the ladder
                    ctx.map_il.jump_blocks.push(block(BlockType::Structure, solid.area, top, solid.top));
                }
            }
        }

        let last = &course.stops[course.stops.len() - 1];
        let Rect { x0, y0, x1, y1 } = last.area;
        Ok(segment.point_inside(Point { x: (x0 + x1) / 2, y: (y0 + y1) / 2, z: last.top }))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    // Off the floor
    First,
    Plain,
    Long,
    Duck,
    Strafe,
    // Onto a ladder, and off it again
    Ladder,
}

const RANDOM_KINDS: [Kind; 9] = [Kind::Plain, Kind::Plain, Kind::Plain, Kind::Long, Kind::Long, Kind::Duck, Kind::Duck, Kind::Strafe, Kind::Ladder];
// This many jumps in a row always have at least one of the kind, so there are enough of them, all over the course
const REQUIRED_KINDS: [(Kind, usize); 4] = [(Kind::Long, 6), (Kind::Duck, 10), (Kind::Strafe, 10), (Kind::Ladder, 14)];
// The shortest courses have ten jumps, so this gives them two long ones and one of each of the others
const REQUIRED_IN_SHORT: [(Kind, usize); 4] = [(Kind::Long, 5), (Kind::Duck, 10), (Kind::Strafe, 10), (Kind::Ladder, 10)];
const MOST_IN_A_ROW: usize = 3;

#[derive(Debug, Clone, Copy, PartialEq)]
struct Gene {
    kind: Kind,
    // In eighths of a circle, from the direction of the jump before it
    turn: i32,
    // From 0 to 1, because what they stand for depends on the kind of jump
    difficulty: f64,
    rise: f64,
    shift: f64,
    detail: f64,
    // The size of the block it lands on
    along: i32,
    across: i32,
    // The side of the wall that has the way around it
    left: bool,
}

type Genome = Vec<Gene>;

impl Kind {
    // How much higher the next platform can be
    fn rises(self) -> (i32, i32) {
        match self {
            Kind::First => FIRST_RISE,
            Kind::Plain => PLAIN_RISE,
            Kind::Long => LONG_RISE,
            Kind::Duck => DUCK_RISE,
            Kind::Strafe => (0, 0),
            Kind::Ladder => LADDER_CLIMB,
        }
    }
}

impl Gene {
    // The same jump in every direction, with its own first
    fn options(&self) -> Vec<Gene> {
        let turned = |by: i32| Gene { turn: self.turn + by, ..*self };
        match self.kind {
            Kind::First | Kind::Plain | Kind::Duck => [0, 1, -1, 2, -2, 3, -3, 4].map(turned).to_vec(),
            Kind::Long | Kind::Ladder => [0, 2, -2, 4].map(turned).to_vec(),
            Kind::Strafe => [0, 2, -2, 4].iter().flat_map(|&by| [turned(by), Gene { left: !self.left, ..turned(by) }]).collect(),
        }
    }
}

// Where the player can be: on the floor, on a platform or on a ladder
#[derive(Debug, Clone, Copy, PartialEq)]
struct Stop {
    kind: Kind,
    area: Rect,
    // The highest point to jump from
    top: i32,
    // It's as easy to get to as a platform of this height. A ladder can be grabbed with your head.
    reached_like: i32,
    skill: f64,
    // The same scale for all kinds, from 0 to 1
    hardness: f64,
}

impl Stop {
    fn is_ladder(&self) -> bool {
        self.reached_like != self.top
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Part {
    Platform,
    StrafeWall,
    Ladder(Direction),
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Solid {
    part: Part,
    area: Rect,
    bottom: i32,
    top: i32,
    stop: usize,
}

// The space a player needs on the way to a stop
#[derive(Debug, Clone, Copy, PartialEq)]
struct Path {
    from: Rect,
    to: Rect,
    margin: i32,
    // Around all of it, for a quick check
    bounds: Rect,
    low: i32,
    high: i32,
    stop: usize,
}

impl Path {
    fn new(from: Rect, to: Rect, margin: i32, (low, high): (i32, i32), stop: usize) -> Path {
        let both = Rect { x0: from.x0.min(to.x0), y0: from.y0.min(to.y0), x1: from.x1.max(to.x1), y1: from.y1.max(to.y1) };
        Path { from, to, margin, bounds: both.grown(margin), low, high, stop }
    }

    fn is_blocked_by(&self, solid: &Solid) -> bool {
        let is_part_of_it = match solid.part {
            Part::StrafeWall => solid.stop == self.stop,
            Part::Platform | Part::Ladder(_) => solid.stop == self.stop || solid.stop + 1 == self.stop,
        };
        solid.top > self.low && solid.bottom < self.high && overlaps(&self.bounds, &solid.area) && !is_part_of_it
            && sweep_hits(&self.from, &self.to, &solid.area.grown(self.margin))
    }
}

struct Course {
    stops: Vec<Stop>,
    solids: Vec<Solid>,
    paths: Vec<Path>,
    now: Progress,
    // How far it was before each gene, so a change to a gene doesn't need the ones before it to be laid out again
    before: Vec<Progress>,
    // How high the platform of each gene can be
    highest: Vec<i32>,
    // With this many broken rules there's a better option already, so there's no need to look for more of them
    enough: usize,
}

impl Course {
    fn go_back(&mut self, to: Progress) {
        self.stops.truncate(to.stops);
        self.solids.truncate(to.solids);
        self.paths.truncate(to.paths);
        self.now = to;
    }
}

#[derive(Clone, Copy)]
struct Progress {
    stops: usize,
    solids: usize,
    paths: usize,
    broken_rules: usize,
    heading: i32,
    hardest_is_left: bool,
    // The last jump of each required kind
    last: [usize; REQUIRED_KINDS.len()],
    in_a_row: usize,
}

struct Individual {
    genome: Genome,
    course: Course,
    broken_rules: usize,
    // Only valid courses have one
    quality: f64,
}

// A part of the evolution, with how long its courses are
struct Stage {
    fewest: usize,
    most: usize,
    is_last: bool,
}

struct Space<'a> {
    rules: &'a JumpRules,
    room: Rect,
    floor: i32,
    sky: i32,
    // For someone on a ladder, and for a platform
    highest: i32,
    highest_platform: i32,
    // The lowest platform that nobody can jump onto from the floor
    out_of_reach: i32,
    clearance: i32,
    arrival: Rect,
    // The square of the furthest that someone could jump, for every height from `out_of_reach` down. This is checked so
    // often that it has to be quick.
    furthest: Vec<i32>,
    required: [(Kind, usize); 4],
    stages: Vec<Stage>,
}

impl<'a> Space<'a> {
    fn new(segment: &Segment, rules: &'a JumpRules, rng: &mut dyn Rng) -> Space<'a> {
        let inset = WALL_THICKNESS + WALL_CLEARANCE;
        let Dimension { w, h, d } = segment.size;
        let (x, y) = (segment.origin.x, segment.origin.y);
        let sky = segment.origin.z + d - WALL_THICKNESS;
        let start = segment.player_start;
        let (fewest, most, stages, highest_platform) = match segment.segment_dimension.w * segment.segment_dimension.h {
            ..=4 => (10, 14, 2, 320),
            5..=9 => (30, 36, 4, 544),
            // Longer courses need more height to stay out of reach of their own start
            _ => (42, 48, 5, 640),
        };
        // Evolution prefers short courses, because they break fewer rules
        let fewest = rng.range(fewest, most - 2);
        let highest_jump = rules.jump_height() as i32 + rules.duck_jump_bonus();
        let floor = segment.origin.z + WALL_THICKNESS;
        let highest = snap(sky - rules.jump_clearance());
        let stage = |i: i32| Stage {
            fewest: (fewest * i / stages) as usize,
            most: (most * i / stages) as usize,
            is_last: i == stages,
        };
        let out_of_reach = floor + snap(highest_jump) + GRID * 2;
        let furthest = |down: i32| {
            let time = air_time(rules, out_of_reach - floor - down - rules.duck_jump_bonus())?;
            let furthest = (REACHABLE - rules.player_width as f64) * time / air_time(rules, -rules.duck_jump_bonus())?;
            Some((furthest * furthest) as i32)
        };
        Space {
            rules,
            out_of_reach,
            room: Rect { x0: x + inset, y0: y + inset, x1: x + w - inset, y1: y + h - inset },
            floor,
            sky,
            highest,
            highest_platform: floor + highest_platform,
            clearance: rules.jump_clearance(),
            arrival: Rect::point(start.x, start.y).grown(ZONE_SIDE / 2),
            furthest: (0..out_of_reach - floor + d).map(|down| furthest(down).unwrap_or(-1)).collect(),
            required: if most < 30 { REQUIRED_IN_SHORT } else { REQUIRED_KINDS },
            stages: (1..=stages).map(stage).collect(),
        }
    }

    // Returns the best course, and the best quality after each generation of each stage. That's 0 until there's a valid
    // course. `newcomers` is the part of the children with a new random part instead of what their parents had.
    fn evolve(&self, rng: &mut dyn Rng, newcomers: f64) -> Option<(Course, Vec<Vec<f64>>)> {
        let mut bred: Vec<Vec<Individual>> = vec![];
        let mut history = vec![];
        let mut stuck = vec![0; self.stages.len()];
        for _ in 0..TRIES {
            let now = bred.len();
            let earlier: &[Individual] = bred.last().map_or(&[], |earlier| earlier);
            if let Some((population, qualities)) = self.evolve_stage(rng, &self.stages[now], earlier, newcomers) {
                bred.push(population);
                history.push(qualities);
                if now + 1 == self.stages.len() {
                    return Some((bred.pop()?.swap_remove(0).course, history));
                }
            } else {
                self.back(&mut stuck, &mut bred);
                history.truncate(bred.len());
            }
        }
        None
    }

    // Goes back further every time the same stage gets stuck, until it has to start all over again
    fn back(&self, stuck: &mut [usize], bred: &mut Vec<Vec<Individual>>) {
        let now = bred.len();
        stuck[now] += 1;
        bred.truncate(now.saturating_sub(stuck[now]));
        if bred.is_empty() {
            stuck.fill(0);
        }
    }

    fn evolve_stage(&self, rng: &mut dyn Rng, stage: &Stage, earlier: &[Individual], newcomers: f64) -> Option<(Vec<Individual>, Vec<f64>)> {
        let mut valid: Vec<Individual> = vec![];
        let mut broken: Vec<Individual> = vec![];
        let mut history: Vec<f64> = vec![];

        for generation in 0..GENERATIONS {
            let mut children: Vec<Individual> = Vec::with_capacity(CHILDREN);
            // There's no need to finish one that is worse than all the others
            let limit = if broken.len() == POPULATION { broken[POPULATION - 1].broken_rules } else { usize::MAX };
            for i in 0..CHILDREN {
                let is_new = generation == 0 || rng.chance(newcomers);
                // Both populations get as many children, so good courses also come from the edge of what's allowed
                let parents = if valid.is_empty() || (i % 2 == 0 && !broken.is_empty()) { &broken } else { &valid };
                let parent = if !is_new { Some(tournament(rng, parents)) } else if earlier.is_empty() { None } else { Some(tournament(rng, earlier)) };
                let genome = match parent {
                    Some(parent) if !is_new => {
                        let father = tournament(rng, parents);
                        self.child(rng, stage, &parent.genome, &father.genome)
                    }
                    _ => self.random_genome(rng, stage, parent.map_or(&[], |parent| &parent.genome)),
                };
                let Some((course, broken_rules)) = self.lay_out(&genome, parent, limit) else { continue };
                let quality = if broken_rules == 0 { self.quality(&course) } else { 0.0 };
                children.push(Individual { genome, course, broken_rules, quality });
            }
            for child in children {
                if child.broken_rules == 0 {
                    insert(&mut valid, child, |a, b| a.quality > b.quality);
                } else {
                    insert(&mut broken, child, |a, b| a.broken_rules <= b.broken_rules);
                }
            }

            history.push(valid.first().map_or(0.0, |best| best.quality));
            let now = history[generation];
            let is_stuck = now == 0.0 && generation >= GIVE_UP;
            let patience = if stage.is_last { LAST_PATIENCE } else { PATIENCE };
            let is_done = now > 0.0 && generation >= patience && now - history[generation - patience] < PROGRESS;
            if is_stuck || is_done {
                break;
            }
        }
        (!valid.is_empty()).then_some((valid, history))
    }

    // Adds random jumps to a course until it's long enough for the stage
    fn random_genome(&self, rng: &mut dyn Rng, stage: &Stage, start: &[Gene]) -> Genome {
        let mut genome = start.to_vec();
        if genome.is_empty() {
            genome.push(random_gene(rng, Kind::First));
        }
        let wanted = rng.range(stage.fewest as i32, stage.most as i32) as usize;
        let mut jumps = count_jumps(&genome);
        while jumps < wanted {
            // The ones that have to come soon are first
            let since = |kind: Kind| genome.iter().rev().take_while(|gene| gene.kind != kind).map(jumps_of).sum::<usize>();
            let due = self.required.iter().find(|(kind, within)| since(*kind) + 2 >= *within).map(|(kind, _)| *kind);
            // Only the third jump can be a long one without edge friction, because later ones have to start higher
            let is_low = genome.len() == 2 && rng.chance(LOW_LONG);
            let kind = due.unwrap_or_else(|| if is_low { Kind::Long } else { random_kind(rng) });
            // A ladder is two jumps
            if kind != Kind::Ladder || jumps + 2 <= stage.most {
                genome.push(random_gene(rng, kind));
            } else {
                genome.push(random_gene(rng, Kind::Plain));
            }
            jumps = count_jumps(&genome);
        }
        genome
    }

    fn child(&self, rng: &mut dyn Rng, stage: &Stage, mother: &Genome, father: &Genome) -> Genome {
        let mut genome = mother.clone();
        // The part that's new in this stage
        let new_part = |genome: &Genome| genome.len() - genome.len() / self.stages.len().min(3);
        if rng.chance(CROSSOVER) {
            // What the mother has before this jump stays as it is, and so do the jumps of the father after his
            let head = rng.range(new_part(mother).min(mother.len() - 1) as i32, mother.len() as i32 - 1) as usize;
            let tail = rng.range(new_part(father).min(father.len() - 1) as i32, father.len() as i32 - 1) as usize;
            change(stage, &mut genome, mother[..head].iter().chain(&father[tail..]).copied().collect());
            if !rng.chance(EXTRA_MUTATION) {
                return genome;
            }
        }
        loop {
            let first = if rng.chance(NEW_PART) { new_part(&genome) } else { 1 };
            let changed = mutated(rng, &genome, first.min(genome.len() - 1));
            change(stage, &mut genome, changed);
            if !rng.chance(EXTRA_MUTATION) {
                return genome;
            }
        }
    }

    // Puts the blocks of a genome in the room, and counts the rules they break. Returns nothing if it's over the limit.
    // Everything before the first gene that's different from the parent's is copied from the parent.
    fn lay_out(&self, genome: &Genome, parent: Option<&Individual>, limit: usize) -> Option<(Course, usize)> {
        let mut course = Course {
            stops: Vec::with_capacity(genome.len() + 4),
            solids: Vec::with_capacity(genome.len() * 3 / 2),
            paths: Vec::with_capacity(genome.len() * 5 / 2),
            now: Progress { stops: 1, solids: 0, paths: 0, broken_rules: 0, heading: 0, hardest_is_left: true, last: [0; REQUIRED_KINDS.len()], in_a_row: 0 },
            before: Vec::with_capacity(genome.len()),
            highest: self.highest_platforms(genome),
            enough: usize::MAX,
        };
        // The size of a block also depends on the jump after it
        let same = parent.map_or(0, |parent| {
            let is_same = |i: &usize| genome[*i] == parent.genome[*i] && course.highest[*i] == parent.course.highest[*i];
            (0..genome.len().min(parent.genome.len())).take_while(is_same).count().saturating_sub(1)
        });
        if let Some(parent) = parent.filter(|_| same > 0) {
            course.now = parent.course.before[same];
            course.before.extend_from_slice(&parent.course.before[..same]);
            course.stops.extend_from_slice(&parent.course.stops[..course.now.stops]);
            course.solids.extend_from_slice(&parent.course.solids[..course.now.solids]);
            course.paths.extend_from_slice(&parent.course.paths[..course.now.paths]);
        } else {
            let feet = self.rules.player_width / 2;
            let (x, y) = self.arrival.centre();
            course.stops.push(Stop {
                kind: Kind::First,
                area: Rect::point(x as i32, y as i32).grown(feet),
                top: self.floor,
                reached_like: self.floor,
                skill: 0.0,
                hardness: 0.0,
            });
        }

        for (i, gene) in genome.iter().enumerate().skip(same) {
            course.now = Progress { stops: course.stops.len(), solids: course.solids.len(), paths: course.paths.len(), ..course.now };
            course.before.push(course.now);
            self.add_best_option(&mut course, gene, genome.get(i + 1));
            self.check_kinds(&mut course, gene.kind);
            if course.now.broken_rules > limit {
                return None;
            }
        }

        let has_hard_long_jump = course.stops[3..].iter().any(|stop| stop.kind == Kind::Long && stop.skill >= HARD_LONG);
        let broken_rules = course.now.broken_rules + !has_hard_long_jump as usize + self.badly_raised_walls(&course);
        (broken_rules <= limit).then_some((course, broken_rules))
    }

    // None of the required kinds can be missing for long, and the same kind can't come too many times in a row
    fn check_kinds(&self, course: &mut Course, kind: Kind) {
        let jump = course.stops.len() - 1;
        // The first jump between platforms doesn't count if someone could also go around it over the floor
        let counts = jump > 2 || course.stops[jump].top >= self.out_of_reach;
        for (i, (required, within)) in self.required.iter().enumerate() {
            if kind == *required && counts {
                course.now.last[i] = jump;
            } else if jump - course.now.last[i] >= *within {
                course.now.broken_rules += 1;
                course.now.last[i] = jump;
            }
        }
        let before = if kind == Kind::Ladder { jump - 2 } else { jump - 1 };
        course.now.in_a_row = if course.stops[before].kind == kind { course.now.in_a_row + 1 } else { 1 };
        course.now.broken_rules += (course.now.in_a_row > MOST_IN_A_ROW) as usize;
    }

    // How high every platform can be, so there's enough height left for the jumps after it that have to go up
    fn highest_platforms(&self, genome: &Genome) -> Vec<i32> {
        let most = self.stages[self.stages.len() - 1].most as i32;
        let mut jump = 0;
        let mut highest: Vec<i32> = genome.iter().map(|gene| {
            jump += jumps_of(gene) as i32;
            let start = self.floor + HIGHEST_START;
            // The last quarter can be anywhere
            (start + snap((self.highest_platform - start) * jump * 4 / (most * 3))).min(self.highest_platform)
        }).collect();
        for i in (1..genome.len()).rev() {
            highest[i - 1] = highest[i - 1].min(highest[i] - genome[i].kind.rises().0);
        }
        highest
    }

    // Takes the first direction that breaks no rules, or else the one that breaks the fewest
    fn add_best_option(&self, course: &mut Course, gene: &Gene, next: Option<&Gene>) {
        let before = course.now;
        let mut best = (usize::MAX, *gene);
        for option in gene.options() {
            self.add(course, &option, next);
            let broken_rules = course.now.broken_rules - before.broken_rules;
            if broken_rules == 0 {
                course.enough = usize::MAX;
                return;
            }
            if broken_rules < best.0 {
                best = (broken_rules, option);
                course.enough = before.broken_rules + broken_rules;
            }
            course.go_back(before);
        }
        course.enough = usize::MAX;
        self.add(course, &best.1, next);
    }

    fn add(&self, course: &mut Course, gene: &Gene, next: Option<&Gene>) {
        course.now.heading = match gene.kind {
            Kind::Strafe => self.add_strafe_jump(course, gene, next),
            Kind::Ladder => self.add_ladder(course, gene, next),
            _ => self.add_jump(course, gene, next),
        };
    }

    fn add_jump(&self, course: &mut Course, gene: &Gene, next: Option<&Gene>) -> i32 {
        let from = course.stops[course.stops.len() - 1];
        let (lowest, highest) = match gene.kind {
            Kind::First => FIRST_GAP,
            Kind::Duck => (DUCK.0 + DUCK_GRID_LOSS, DUCK.1),
            Kind::Long => (LONG.0 + GRID_LOSS, LONG.1),
            _ => (PLAIN.0 + GRID_LOSS, PLAIN.1),
        };
        let rises = gene.kind.rises();
        let top = (from.top + on_grid(rises, gene.rise, GRID)).min(self.highest(course)).max(self.lowest(course, next));
        let rise = (top - from.top).clamp(rises.0, rises.1);
        let top = from.top + rise;

        let mut wanted = lowest + gene.difficulty * (highest - lowest);
        if gene.kind == Kind::Long && gene.difficulty > 0.9 && course.now.hardest_is_left {
            wanted = HARDEST_LONG;
            course.now.hardest_is_left = false;
        }
        let friction = if gene.kind == Kind::First { 0.0 } else { self.edge_friction(&from) };
        let heading = if gene.kind == Kind::Long { straight(course.now.heading, gene) } else { course.now.heading + gene.turn };
        let (w, h) = self.landing_size(gene, next, heading);
        let area = self.landing(&from.area, heading, w, h, self.travel(wanted - friction, rise), gene);

        let skill = self.difficulty(&from.area, &area, rise) + friction;
        let (limits, extra) = match gene.kind {
            Kind::Plain => (PLAIN, 0.0),
            Kind::Duck => (DUCK, 0.1),
            Kind::Long => ((LONG.0, HARDEST_LONG), 0.0),
            _ => ((0.0, f64::INFINITY), 0.0),
        };
        course.now.broken_rules += !(limits.0..=limits.1).contains(&skill) as usize;
        course.now.broken_rules += self.outside(&area);
        let run_up = if heading.rem_euclid(4) == 0 { from.area.w() } else { from.area.h() };
        course.now.broken_rules += (gene.kind == Kind::Long && run_up < RUN_UP) as usize;
        let hardness = ((skill - PLAIN.0) / (LONG.1 - PLAIN.0) + extra).clamp(0.0, 1.0);
        self.add_platform(course, Stop { kind: gene.kind, area, top, reached_like: top, skill, hardness });
        heading
    }

    fn edge_friction(&self, from: &Stop) -> f64 {
        if from.top - self.floor >= EDGE_DROP { EDGE_FRICTION } else { 0.0 }
    }

    // Both blocks end at the same line on the side with the way around the wall, and the wall sticks out past it.
    // So every straight line from one to the other hits the wall.
    fn add_strafe_jump(&self, course: &mut Course, gene: &Gene, next: Option<&Gene>) -> i32 {
        let from = course.stops[course.stops.len() - 1];
        let gap = on_grid(STRAFE_GAP, gene.difficulty, GRID);
        let furthest_out = if gap < SHORT_STRAFE.0 { SHORT_STRAFE.1 } else { STICKS_OUT.1 };
        let sticks_out = on_grid((STICKS_OUT.0, furthest_out), gene.detail, FINE_GRID);

        let heading = straight(course.now.heading, gene);
        let (w, h) = self.landing_size(gene, next, heading);
        let (along, across) = if heading.rem_euclid(4) == 0 { (w, h) } else { (h, w) };
        let direction = HEADINGS[heading.rem_euclid(8) as usize];
        // Everything is placed as if the jump goes to the right and the way around the wall is above it
        let to_plan = |rect: &Rect| {
            let rect = turned(rect, direction);
            if gene.left { rect } else { mirrored(&rect) }
        };
        let to_room = |rect: Rect| turned(&if gene.left { rect } else { mirrored(&rect) }, (direction.0, -direction.1));

        let (a, room) = (to_plan(&from.area), to_plan(&self.room));
        let b = Rect { x0: a.x1 + gap, x1: a.x1 + gap + along, y0: a.y1 - across, y1: a.y1 };
        let wall_x0 = a.x1 + (gap - WALL_THICKNESS) / 2;
        let wall_y0 = (a.y0.min(b.y0) - STRAFE_WALL_FAR).max(room.y0);
        let wall = Rect { x0: wall_x0, x1: wall_x0 + WALL_THICKNESS, y0: wall_y0, y1: a.y1 + sticks_out };
        let way_round = Rect { x0: a.x0, x1: b.x1, y0: a.y1, y1: wall.y1 + STRAFE_SPACE };
        let (area, wall, way_round) = (to_room(b), to_room(wall), to_room(way_round));

        course.now.broken_rules += self.outside(&area) + self.outside(&way_round) + self.outside(&wall);
        course.now.broken_rules += (from.area.w().min(from.area.h()) < STRAFE_SIZE) as usize;
        // Otherwise someone could walk under the wall and jump back up
        course.now.broken_rules += (from.top < self.out_of_reach) as usize;

        let stop = course.stops.len();
        let solid = Solid { part: Part::StrafeWall, area: wall, bottom: from.top - THICKNESS, top: from.top + STRAFE_WALL_HEIGHT, stop };
        self.add_solid(course, solid);
        self.add_path(course, Path::new(way_round, way_round, 0, (from.top, from.top + self.clearance), stop));

        let hardness = 0.3 + 0.25 * part_of(STRAFE_GAP, gap) + 0.25 * part_of(STICKS_OUT, sticks_out);
        let skill = self.difficulty(&from.area, &area, 0) + self.edge_friction(&from);
        self.add_platform(course, Stop { kind: Kind::Strafe, area, top: from.top, reached_like: from.top, skill, hardness });
        heading
    }

    // The player jumps onto the ladder, climbs it, and jumps back to a platform above the one before the ladder
    fn add_ladder(&self, course: &mut Course, gene: &Gene, next: Option<&Gene>) -> i32 {
        let from = course.stops[course.stops.len() - 1];
        let onto_gap = on_grid(LADDER_GAP, gene.shift, GRID);
        let climb = on_grid(LADDER_CLIMB, gene.rise, GRID).min(self.highest(course) - from.top).max(LADDER_CLIMB.0);
        let drop = on_grid(LADDER_DROP, gene.detail, GRID);
        let top = from.top + climb;
        let ladder_top = top + drop;
        let ladder_bottom = from.top.max(self.floor + LADDER_BOTTOM);
        let ladder_width = LADDER_WIDTH.0.max(gene.across).min(LADDER_WIDTH.1);

        // Counted from the ladder or from the block behind it, it's never too hard or too easy
        let reach = ladder_reach(self.rules, drop);
        let (shortest, longest) = (LADDER_REACH.0 * reach, LADDER_REACH.1 * reach - LADDER_THICKNESS as f64);
        let steps = (longest / FINE_GRID as f64).floor() as i32 - (shortest / FINE_GRID as f64).ceil() as i32;
        let gap = ((shortest / FINE_GRID as f64).ceil() as i32 + (gene.difficulty * (steps + 1) as f64) as i32) * FINE_GRID;

        let towards = straight(course.now.heading, gene);
        let away = towards + 4;
        let (w, h) = self.landing_size(gene, next, away);
        let (along, across) = if away.rem_euclid(4) == 0 { (w, h) } else { (h, w) };
        let direction = HEADINGS[towards.rem_euclid(8) as usize];
        let to_room = |rect: Rect| turned(&rect, (direction.0, -direction.1));

        // As if the ladder is to the right
        let a = turned(&from.area, direction);
        let middle = fine((a.y0 + a.y1) / 2);
        let face = Rect { x0: a.x1 + onto_gap, x1: a.x1 + onto_gap + LADDER_THICKNESS, y0: middle - ladder_width / 2, y1: middle + ladder_width / 2 };
        let block = Rect { x0: face.x1, x1: face.x1 + WALL_THICKNESS, ..face };
        let aside = (ladder_width + across) / 2 - LADDER_OVERLAP;
        let y0 = fine(middle - across / 2 + ((gene.shift * 2.0 - 1.0) * aside as f64) as i32);
        let b = Rect { x0: face.x0 - gap - along, x1: face.x0 - gap, y0, y1: y0 + across };
        let (area, face, block) = (to_room(b), to_room(face), to_room(block));
        let direction = match away.rem_euclid(8) {
            0 => Direction::East,
            2 => Direction::North,
            4 => Direction::West,
            _ => Direction::South,
        };

        course.now.broken_rules += self.outside(&area) + self.outside(&block);
        course.now.broken_rules += (ladder_top > self.highest) as usize + (ladder_bottom > from.top + LADDER_HANGS) as usize;

        let stop = course.stops.len();
        let ladder = Stop {
            kind: Kind::Ladder,
            area: face,
            top: ladder_top,
            // The feet are this much lower than on a platform, where they can also be pulled up
            reached_like: ladder_bottom - self.rules.player_height + self.rules.duck_jump_bonus(),
            skill: self.difficulty(&from.area, &face, 0),
            hardness: 0.0,
        };
        self.check_reach(course, &ladder);
        self.add_solid(course, Solid { part: Part::Ladder(direction), area: block, bottom: ladder_bottom, top: self.sky, stop });
        self.add_path(course, self.path(&from, &ladder, stop));
        self.add_path(course, Path::new(face, face, self.rules.player_width, (ladder_bottom, ladder_top + self.clearance), stop));
        course.stops.push(ladder);

        let part = gap as f64 / reach;
        let hardness = 0.3 + 0.5 * (part - LADDER_REACH.0) / (LADDER_REACH.1 - LADDER_REACH.0);
        self.add_platform(course, Stop { kind: Kind::Ladder, area, top, reached_like: top, skill: part, hardness });
        away
    }

    fn highest(&self, course: &Course) -> i32 {
        course.highest[course.before.len() - 1]
    }

    // Only the first two platforms can be reached from the floor. The second one has to be high enough for the next jump.
    fn lowest(&self, course: &Course, next: Option<&Gene>) -> i32 {
        let first = self.floor + FIRST_RISE.0;
        match (course.stops.len(), next) {
            (3.., _) => self.out_of_reach,
            (2, Some(next)) => first.max(self.out_of_reach - next.kind.rises().1),
            _ => first,
        }
    }

    fn landing_size(&self, gene: &Gene, next: Option<&Gene>, heading: i32) -> (i32, i32) {
        let smallest = match next.map(|next| next.kind) {
            None => MIN_LAST_SIZE,
            Some(Kind::Strafe) => STRAFE_SIZE,
            _ => SIZES[0],
        };
        let (along, across) = (gene.along.max(smallest), gene.across.max(smallest));
        let (mut w, mut h) = if heading.rem_euclid(4) < 2 { (along, across) } else { (across, along) };
        if let Some(next) = next.filter(|next| next.kind == Kind::Long) {
            if straight(heading, next).rem_euclid(4) == 0 { w = w.max(RUN_UP) } else { h = h.max(RUN_UP) }
        }
        (w, h)
    }

    // Places a block at this distance, where the player already hangs off both edges
    fn landing(&self, from: &Rect, heading: i32, w: i32, h: i32, travel: f64, gene: &Gene) -> Rect {
        let edge = self.rules.player_width;
        let direction = HEADINGS[heading.rem_euclid(8) as usize];
        let shift = gene.shift * 2.0 - 1.0;
        if direction.0 != 0 && direction.1 != 0 {
            let (x, y) = (1.0 + 0.4 * shift, 1.0 - 0.4 * shift);
            let length = (x * x + y * y).sqrt();
            let gap = |part: f64| edge + fine((travel * part / length) as i32);
            let (gap_x, gap_y) = (gap(x), gap(y));
            let x0 = if direction.0 > 0 { from.x1 + gap_x } else { from.x0 - gap_x - w };
            let y0 = if direction.1 > 0 { from.y1 + gap_y } else { from.y0 - gap_y - h };
            return Rect { x0, y0, x1: x0 + w, y1: y0 + h };
        }

        let from = turned(from, direction);
        let (along, across) = if direction.1 == 0 { (w, h) } else { (h, w) };
        let halves = (from.h() + across) / 2;
        // Long jumps stay straight, others can also go a little to the side
        let furthest = if gene.kind == Kind::Long { halves - edge } else { halves + edge * 2 };
        let y0 = fine((from.y0 + from.y1 - across) / 2 + (shift * furthest as f64) as i32);
        let aside = ((y0 - from.y1).max(from.y0 - y0 - across) - edge).max(0) as f64;
        let ahead = (travel * travel - aside * aside).max(0.0).sqrt();
        let x0 = from.x1 + edge + fine(ahead as i32);
        turned(&Rect { x0, y0, x1: x0 + along, y1: y0 + across }, (direction.0, -direction.1))
    }

    fn air_time(&self, rise: i32) -> f64 {
        air_time(self.rules, rise - self.rules.duck_jump_bonus()).unwrap_or(0.0)
    }

    fn travel(&self, difficulty: f64, rise: i32) -> f64 {
        (difficulty - self.rules.player_width as f64).max(0.0) * self.air_time(rise) / self.air_time(0)
    }

    // The gap of a straight, level jump that's just as hard
    fn difficulty(&self, from: &Rect, to: &Rect, rise: i32) -> f64 {
        let time = self.air_time(rise);
        if time == 0.0 {
            return f64::INFINITY;
        }
        let (dx, dy) = self.travels(from, to);
        self.rules.player_width as f64 + ((dx * dx + dy * dy) as f64).sqrt() * self.air_time(0) / time
    }

    // Without the parts where the player hangs over the edges
    fn travels(&self, from: &Rect, to: &Rect) -> (i32, i32) {
        let edge = self.rules.player_width;
        (((to.x0 - from.x1).max(from.x0 - to.x1) - edge).max(0), ((to.y0 - from.y1).max(from.y0 - to.y1) - edge).max(0))
    }

    fn is_reachable(&self, from: &Rect, to: &Rect, rise: i32) -> bool {
        let down = self.out_of_reach - self.floor - rise;
        let (dx, dy) = self.travels(from, to);
        // Courses that break rules can be higher than the room
        down >= 0 && self.furthest.get(down as usize).is_none_or(|furthest| dx * dx + dy * dy <= *furthest)
    }

    fn outside(&self, area: &Rect) -> usize {
        let by = (self.room.x0 - area.x0).max(area.x1 - self.room.x1).max(self.room.y0 - area.y0).max(area.y1 - self.room.y1);
        if by <= 0 { 0 } else { 1 + by as usize / 128 }
    }

    fn path(&self, from: &Stop, to: &Stop, stop: usize) -> Path {
        let to_top = if to.is_ladder() { from.top } else { to.top };
        let heights = (from.top.min(to_top), from.top.max(to_top) + self.clearance);
        Path::new(from.area, to.area, self.rules.player_width, heights, stop)
    }

    fn add_platform(&self, course: &mut Course, to: Stop) {
        let stop = course.stops.len();
        let from = course.stops[stop - 1];
        course.now.broken_rules += (to.top > self.highest(course)) as usize + (to.top < self.lowest(course, None)) as usize;
        self.check_reach(course, &to);
        self.add_solid(course, Solid { part: Part::Platform, area: to.area, bottom: to.top - THICKNESS, top: to.top, stop });
        self.add_path(course, self.path(&from, &to, stop));
        if !from.is_ladder() && self.edge_friction(&from) > 0.0 {
            self.keep_edge_free(course, &from.area, &to.area, from.top, stop);
        }
        course.stops.push(to);
    }

    // There has to be friction at all of the edge or at none of it. So if there's a drop, nothing can be close under it.
    fn keep_edge_free(&self, course: &mut Course, from: &Rect, to: &Rect, top: i32, stop: usize) {
        let heights = (top - EDGE_DROP, top);
        let mut keep_free = |is_past_it: bool, strip: Rect| {
            if is_past_it {
                self.add_path(course, Path::new(strip, strip, 0, heights, stop));
            }
        };
        keep_free(to.x0 > from.x1, Rect { x0: from.x1, x1: from.x1 + EDGE_WIDTH, ..*from });
        keep_free(to.x1 < from.x0, Rect { x0: from.x0 - EDGE_WIDTH, x1: from.x0, ..*from });
        keep_free(to.y0 > from.y1, Rect { y0: from.y1, y1: from.y1 + EDGE_WIDTH, ..*from });
        keep_free(to.y1 < from.y0, Rect { y0: from.y0 - EDGE_WIDTH, y1: from.y0, ..*from });
    }

    // Skipping a jump isn't allowed. Going back is.
    fn check_reach(&self, course: &mut Course, to: &Stop) {
        if course.now.broken_rules >= course.enough {
            return;
        }
        let earlier = &course.stops[1..(course.stops.len() - 1).max(1)];
        let too_easy: usize = earlier.iter()
            .filter(|stop| self.is_reachable(&stop.area, &to.area, to.reached_like - stop.top))
            .map(|stop| 1 + (REACHABLE - self.difficulty(&stop.area, &to.area, to.reached_like - stop.top)) as usize / 64)
            .sum();
        course.now.broken_rules += too_easy;
    }

    fn add_solid(&self, course: &mut Course, solid: Solid) {
        if course.now.broken_rules >= course.enough {
            return;
        }
        let space = solid.area.grown(BLOCK_CLEARANCE);
        let too_close = |other: &&Solid| {
            overlaps(&space, &other.area) && solid.bottom < other.top + BLOCK_CLEARANCE && other.bottom < solid.top + BLOCK_CLEARANCE
        };
        course.now.broken_rules += course.solids.iter().filter(too_close).count();
        course.now.broken_rules += course.paths.iter().filter(|path| path.is_blocked_by(&solid)).count();
        course.now.broken_rules += (solid.bottom < self.floor + LADDER_BOTTOM && overlaps(&space, &self.arrival)) as usize;
        course.solids.push(solid);
    }

    fn add_path(&self, course: &mut Course, path: Path) {
        if course.now.broken_rules >= course.enough {
            return;
        }
        course.now.broken_rules += course.solids.iter().filter(|solid| path.is_blocked_by(solid)).count();
        course.paths.push(path);
    }

    // How high a wall has to be so nobody can land on it
    fn wall_top(&self, course: &Course, wall: &Solid) -> i32 {
        let can_land = |stop: &&Stop| self.is_reachable(&stop.area, &wall.area, wall.top - stop.top);
        let highest = course.stops[1..].iter().filter(can_land).map(|stop| stop.top + self.out_of_reach - self.floor).max();
        // Without a gap that's too low to be of any use
        highest.map_or(wall.top, |top| if top + self.rules.player_height > self.sky { self.sky } else { top })
    }

    fn badly_raised_walls(&self, course: &Course) -> usize {
        course.solids.iter().enumerate().filter(|(_, solid)| solid.part == Part::StrafeWall).map(|(i, wall)| {
            let top = self.wall_top(course, wall);
            if top == wall.top {
                return 0;
            }
            let added = Solid { bottom: wall.top, top, ..*wall };
            let space = added.area.grown(BLOCK_CLEARANCE);
            let is_close = |other: &Solid| {
                other.top + BLOCK_CLEARANCE > added.bottom && other.bottom < added.top + BLOCK_CLEARANCE && overlaps(&space, &other.area)
            };
            course.solids.iter().enumerate().filter(|(k, other)| *k != i && is_close(other)).count()
                + course.paths.iter().filter(|path| path.is_blocked_by(&added)).count()
        }).sum()
    }

    fn quality(&self, course: &Course) -> f64 {
        let qualities = self.qualities(course);
        qualities.iter().sum::<f64>() / qualities.len() as f64
    }

    // All from 0 to 1: variety in the kinds of jumps, in their directions and in their heights and sizes, few jumps that
    // are like an earlier one, an even range of difficulties, and filling the whole room
    fn qualities(&self, course: &Course) -> [f64; 6] {
        // Getting onto a ladder isn't really a jump
        let jumps: Vec<(&Stop, &Stop)> = course.stops.windows(2).skip(1).map(|pair| (&pair[0], &pair[1])).filter(|(_, to)| !to.is_ladder()).collect();
        let count = jumps.len() as f64;

        let kinds: Vec<usize> = jumps.iter().map(|(_, to)| to.kind as usize - 1).collect();
        let directions: Vec<usize> = jumps.iter().map(|(from, to)| direction_of(from.area.offset_to(&to.area))).collect();
        let rises: Vec<usize> = jumps.iter().map(|(from, to)| match to.top - from.top {
            ..=-32 => 0,
            -31..=-8 => 1,
            -7..=15 => 2,
            _ => 3,
        }).collect();
        let sizes: Vec<usize> = jumps.iter().map(|(_, to)| match to.area.w() * to.area.h() {
            ..4096 => 0,
            4096..6400 => 1,
            _ => 2,
        }).collect();
        let mut different: Vec<(usize, usize, usize)> = (0..jumps.len()).map(|i| (kinds[i], directions[i], rises[i])).collect();
        different.sort();
        different.dedup();

        let hardness: Vec<f64> = jumps.iter().map(|(_, to)| to.hardness).collect();
        let mut sorted = hardness.clone();
        sorted.sort_by(f64::total_cmp);
        let uneven: f64 = sorted.iter().enumerate().map(|(i, hardness)| (hardness - (i as f64 + 0.5) / count).abs()).sum();
        let spread = (1.0 - 3.0 * uneven / count).max(0.0);

        [
            variety(&kinds, 5),
            variety(&directions, 8),
            (variety(&rises, 4) + variety(&sizes, 3)) / 2.0,
            different.len() as f64 / count,
            spread,
            self.filled(course),
        ]
    }

    // How evenly the course fills the room: how much of the floor it covers, and how much of the height. A course that
    // still has to get longer does better by staying low, because later platforms have to be out of reach of the earlier ones.
    fn filled(&self, course: &Course) -> f64 {
        let stops = &course.stops[1..];
        let cells_of = |size: i32| (size + CELL / 2) / CELL;
        let (across, along) = (cells_of(self.room.w()), cells_of(self.room.h()));
        let mut cells: Vec<(i32, i32)> = stops.iter().map(|stop| {
            let (x, y) = stop.area.centre();
            ((x as i32 - self.room.x0) * across / self.room.w(), (y as i32 - self.room.y0) * along / self.room.h())
        }).collect();
        cells.sort();
        cells.dedup();
        let covered = cells.len() as f64 / stops.len().min((across * along) as usize) as f64;

        let height = self.highest_platform - self.floor;
        let is_finished = stops.len() >= self.stages[self.stages.len() - 1].fewest;
        let height_quality = if is_finished {
            let mut levels: Vec<i32> = stops.iter().filter(|stop| !stop.is_ladder()).map(|stop| (stop.top - self.floor) / LEVEL).collect();
            levels.sort();
            levels.dedup();
            levels.len() as f64 / (height / LEVEL + 1) as f64
        } else {
            1.0 - stops.iter().map(|stop| (stop.top - self.floor) as f64).sum::<f64>() / (height as usize * stops.len()) as f64
        };
        (covered + height_quality) / 2.0
    }
}

// The size of the parts of the floor and of the height, to see how many of them have a stop
const CELL: i32 = 240;
const LEVEL: i32 = 64;

// 1 if all choices are used as often, and never twice in a row
fn variety(used: &[usize], choices: usize) -> f64 {
    let count = used.len() as f64;
    let same: f64 = (0..choices).map(|choice| (used.iter().filter(|&&one| one == choice).count() as f64 / count).powi(2)).sum();
    let different = (1.0 - same) / (1.0 - 1.0 / choices.min(used.len()) as f64);
    let changes = used.windows(2).filter(|pair| pair[0] != pair[1]).count() as f64 / (count - 1.0);
    (different + changes) / 2.0
}

// Best first, and never more than the population. Equal ones are in the order that `goes_first` gives them.
fn insert(population: &mut Vec<Individual>, new: Individual, goes_first: impl Fn(&Individual, &Individual) -> bool) {
    let at = population.partition_point(|other| !goes_first(&new, other));
    if at < POPULATION {
        population.truncate(POPULATION - 1);
        population.insert(at, new);
    }
}

fn tournament<'a>(rng: &mut dyn Rng, population: &'a [Individual]) -> &'a Individual {
    // They are sorted, so the first one is the best
    let best = (0..TOURNAMENT).map(|_| rng.range(0, population.len() as i32 - 1)).min().unwrap();
    &population[best as usize]
}

fn random_kind(rng: &mut dyn Rng) -> Kind {
    RANDOM_KINDS[rng.range(0, RANDOM_KINDS.len() as i32 - 1) as usize]
}

fn random_gene(rng: &mut dyn Rng, kind: Kind) -> Gene {
    let mut size = || SIZES[rng.range(0, SIZES.len() as i32 - 1) as usize];
    let (along, across) = (size(), size());
    Gene {
        kind,
        turn: rng.range(-3, 3),
        difficulty: rng.next_f64(),
        rise: rng.next_f64(),
        shift: rng.next_f64(),
        detail: rng.next_f64(),
        along,
        across,
        left: rng.chance(0.5),
    }
}

// Only if it still has the right number of jumps
fn change(stage: &Stage, genome: &mut Genome, changed: Genome) {
    if (stage.fewest..=stage.most).contains(&count_jumps(&changed)) {
        *genome = changed;
    }
}

// Changes one thing, but nothing before `first`. The jump off the floor always stays the first.
fn mutated(rng: &mut dyn Rng, genome: &Genome, first: usize) -> Genome {
    let mut genome = genome.clone();
    let mut any = || rng.range(first as i32, genome.len() as i32 - 1) as usize;
    let (at, other) = (any(), any());
    // Turns are relative, so usually the next jump turns back. Then the rest of the course stays much the same.
    let turns_back = rng.chance(0.7);
    let turn_back = |genome: &mut Genome, at: usize, by: i32| {
        if let Some(gene) = genome.get_mut(at).filter(|_| turns_back) {
            gene.turn -= by;
        }
    };
    match rng.range(0, 9) {
        0 => {
            let kind = random_kind(rng);
            let new = random_gene(rng, kind);
            genome.insert(at, new);
            turn_back(&mut genome, at + 1, new.turn);
        }
        1 => {
            let old = genome.remove(at);
            turn_back(&mut genome, at, -old.turn);
        }
        2 => genome.swap(at, other),
        3 => genome[at].kind = random_kind(rng),
        _ => {
            let at = if first == 1 && rng.chance(0.1) { 0 } else { at };
            let gene = &mut genome[at];
            let new = random_gene(rng, gene.kind);
            match rng.range(0, 6) {
                0 | 1 => {
                    let by = new.turn - gene.turn;
                    gene.turn = new.turn;
                    turn_back(&mut genome, at + 1, by);
                }
                2 => gene.difficulty = new.difficulty,
                3 => gene.rise = new.rise,
                4 => gene.shift = new.shift,
                5 => (gene.detail, gene.left) = (new.detail, new.left),
                _ => (gene.along, gene.across) = (new.along, new.across),
            }
        }
    }
    genome
}

// A ladder is two: onto it and off it again
fn jumps_of(gene: &Gene) -> usize {
    if gene.kind == Kind::Ladder { 2 } else { 1 }
}

fn count_jumps(genome: &[Gene]) -> usize {
    genome.iter().map(jumps_of).sum()
}

// The new heading, for jumps that have to go straight along the room
fn straight(heading: i32, gene: &Gene) -> i32 {
    let heading = heading + gene.turn;
    if heading % 2 == 0 { heading } else if gene.left { heading + 1 } else { heading - 1 }
}

// How far you get when you jump off a ladder. It pushes you away, without any lift.
fn ladder_reach(rules: &JumpRules, drop: i32) -> f64 {
    LADDER_PUSH * (2.0 * (drop + rules.duck_jump_bonus()) as f64 / rules.gravity).sqrt() + rules.player_width as f64
}

fn direction_of((x, y): (f64, f64)) -> usize {
    // The tangent of an eighth of a half circle
    const NARROW: f64 = 0.414;
    let sign = |part: f64, other: f64| if part.abs() < NARROW * other.abs() { 0 } else { part.signum() as i32 };
    let direction = (sign(x, y), sign(y, x));
    HEADINGS.iter().position(|heading| *heading == direction).unwrap_or(0)
}

fn overlaps(a: &Rect, b: &Rect) -> bool {
    a.x0 < b.x1 && b.x0 < a.x1 && a.y0 < b.y1 && b.y0 < a.y1
}

// Turns this direction to the right. With the second part negated, it turns back.
fn turned(rect: &Rect, (ux, uy): (i32, i32)) -> Rect {
    let turn = |x: i32, y: i32| (x * ux + y * uy, y * ux - x * uy);
    let ((ax, ay), (bx, by)) = (turn(rect.x0, rect.y0), turn(rect.x1, rect.y1));
    Rect { x0: ax.min(bx), y0: ay.min(by), x1: ax.max(bx), y1: ay.max(by) }
}

fn mirrored(rect: &Rect) -> Rect {
    Rect { y0: -rect.y1, y1: -rect.y0, ..*rect }
}

fn fine(v: i32) -> i32 {
    v.div_euclid(FINE_GRID) * FINE_GRID
}

// `part` from 0 to 1 gives a multiple of the grid from the first to the second number
fn on_grid((low, high): (i32, i32), part: f64, grid: i32) -> i32 {
    let steps = (high - low) / grid;
    low + ((part * (steps + 1) as f64) as i32).min(steps) * grid
}

fn part_of((low, high): (i32, i32), value: i32) -> f64 {
    (value - low) as f64 / (high - low) as f64
}

#[cfg(test)]
mod tests {
    use std::sync::LazyLock;
    use super::*;
    use crate::jump_generators::jump_generator::MapRules;
    use crate::jump_generators::jump_physics::run_up_speed;
    use crate::map_il_generator::MapGenerator;
    use crate::rng::SplitMix64;
    use crate::segment::SegmentPoint;
    use crate::settings::{InputFlags, InputSettings, MapType};
    use kz_map_il::map_il::MapIL;

    const SEEDS: u64 = 24;
    const PLAYER_WIDTH: i32 = 32;
    const PLAYER_HEIGHT: i32 = 72;
    // The player's height and the 45 units of a jump
    const HEADROOM: i32 = 117;
    // Players that run off an edge with a drop from this height are slowed down, which costs this much distance
    const HIGH_EDGE: i32 = 70;
    const FRICTION_COST: f64 = 10.0;

    #[derive(Debug, Clone, Copy, PartialEq)]
    struct Solid3 {
        area: Rect,
        bottom: i32,
        top: i32,
    }

    impl Solid3 {
        fn of(block: &Block) -> Solid3 {
            let Block { origin, size, .. } = block;
            Solid3 {
                area: Rect { x0: origin.x, y0: origin.y, x1: origin.x + size.w, y1: origin.y + size.h },
                bottom: origin.z,
                top: origin.z + size.d,
            }
        }

        fn overlaps(&self, other: &Solid3) -> bool {
            overlaps(&self.area, &other.area) && self.bottom < other.top && other.bottom < self.top
        }
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum Jump {
        First,
        Plain,
        Long,
        Duck,
        Strafe,
        ToLadder,
        FromLadder,
    }

    #[derive(Debug, Clone, Copy)]
    struct Place {
        // What the player stands on, or the part of a ladder that can be climbed
        solid: Solid3,
        jump: Jump,
        // The wall in the way of the jump to this place
        wall: Option<Solid3>,
        ladder: Option<Direction>,
    }

    // A finished room, put together from nothing but the blocks on the map. The platforms are in the order they're
    // played, and the wall or the ladder that belongs to a jump comes just before its landing.
    struct Room {
        length: Length,
        seed: u64,
        inside: Solid3,
        solids: Vec<Solid3>,
        ladders: Vec<Ladder>,
        // The floor, and then every stop
        places: Vec<Place>,
        start: Point,
        exit: Point,
    }

    impl Room {
        fn read(map_il: &MapIL, group_id: &str, length: Length, seed: u64, start: Point, exit: Point) -> Room {
            let shell = |block_type: BlockType| {
                map_il.blocks.iter().find(|block| block.group_id == group_id && block.block_type == block_type).map(Solid3::of).unwrap()
            };
            let (floor, sky) = (shell(BlockType::Floor), shell(BlockType::Sky));
            let ladders: Vec<Ladder> = map_il.ladders.iter().filter(|ladder| ladder.block.group_id == group_id).cloned().collect();
            let blocks: Vec<&Block> = map_il.jump_blocks.iter().filter(|block| block.group_id == group_id).collect();
            let solids: Vec<Solid3> = blocks.iter().map(|block| Solid3::of(block)).chain(ladders.iter().map(|ladder| Solid3::of(&ladder.block))).collect();

            let mut places = vec![Place { solid: floor, jump: Jump::First, wall: None, ladder: None }];
            let mut wall = None;
            for block in &blocks {
                let solid = Solid3::of(block);
                let from = places[places.len() - 1];
                if block.block_type == BlockType::Structure {
                    match ladders.iter().find(|ladder| Solid3::of(&ladder.block).area == solid.area) {
                        Some(ladder) => places.push(Place {
                            solid: Solid3::of(&ladder.climbable()),
                            jump: Jump::ToLadder,
                            wall: None,
                            ladder: Some(ladder.direction),
                        }),
                        None => wall = Some(solid),
                    }
                    continue;
                }
                assert_eq!(block.block_type, BlockType::Jump);
                let rise = solid.top - from.solid.top;
                let jump = if places.len() == 1 {
                    Jump::First
                } else if from.ladder.is_some() {
                    Jump::FromLadder
                } else if wall.is_some() {
                    Jump::Strafe
                } else if rise > 45 {
                    Jump::Duck
                } else if skill(&solids, floor.top, &from.solid, &solid) >= 215.0 {
                    Jump::Long
                } else {
                    Jump::Plain
                };
                places.push(Place { solid, jump, wall: wall.take(), ladder: None });
            }
            assert_eq!(wall, None, "a wall without a jump");
            assert_eq!(places.iter().filter(|place| place.ladder.is_some()).count(), ladders.len());

            Room {
                length,
                seed,
                inside: Solid3 { area: floor.area, bottom: floor.top, top: sky.bottom },
                solids,
                ladders,
                places,
                start,
                exit,
            }
        }

        fn name(&self) -> String {
            format!("{:?}, seed {}", self.length, self.seed)
        }

        // Without the one off the floor
        fn jumps(&self) -> impl Iterator<Item = (Place, Place)> {
            self.places.windows(2).skip(1).map(|pair| (pair[0], pair[1]))
        }

        fn skill(&self, from: &Place, to: &Place) -> f64 {
            skill(&self.solids, self.inside.bottom, &from.solid, &to.solid)
        }

        // The kinds of all the jumps that nobody can skip
        fn required(&self) -> Vec<Jump> {
            // Someone can skip the jump to the second platform if it can be reached from the floor
            let first = if self.places[2].solid.top <= self.inside.bottom + 64 { 3 } else { 2 };
            self.places[first..].iter().map(|place| place.jump).collect()
        }

        fn walls(&self) -> impl Iterator<Item = Solid3> {
            self.places.iter().filter_map(|place| place.wall)
        }

        fn is_part_of(&self, solid: &Solid3, place: &Place) -> bool {
            match place.ladder {
                None => *solid == place.solid,
                // The block behind it, and the one that keeps going up to the ceiling
                Some(direction) => self.ladders.iter()
                    .filter(|ladder| ladder.direction == direction && Solid3::of(&ladder.climbable()) == place.solid)
                    .any(|ladder| Solid3::of(&ladder.block).area == solid.area),
            }
        }
    }

    // The same formulas as in the rules for these maps, and not the ones that the generator uses
    fn air_time_factor(rise: i32) -> Option<f64> {
        let under_root = 72000.0 - 1600.0 * (rise - 18) as f64;
        (under_root >= 0.0).then(|| (268.328 + under_root.sqrt()) / 800.0)
    }

    fn difficulty(from: &Rect, to: &Rect, rise: i32) -> f64 {
        let Some(time) = air_time_factor(rise) else { return f64::INFINITY };
        let apart = |a0: i32, a1: i32, b0: i32, b1: i32| (b0 - a1).max(a0 - b1).max(0);
        let (dx, dy) = (apart(from.x0, from.x1, to.x0, to.x1), apart(from.y0, from.y1, to.y0, to.y1));
        let travel = ((dx - 32).max(0) as f64).hypot((dy - 32).max(0) as f64);
        32.0 + travel * air_time_factor(0).unwrap() / time
    }

    // How far down it is just past the edge, on the sides where the player can jump off: the least and the most
    fn drops(solids: &[Solid3], floor: i32, from: &Solid3, to: &Solid3) -> (i32, i32) {
        let (a, b) = (from.area, to.area);
        let sides = [
            (b.x0 > a.x1, Rect { x0: a.x1, x1: a.x1 + 32, ..a }),
            (b.x1 < a.x0, Rect { x0: a.x0 - 32, x1: a.x0, ..a }),
            (b.y0 > a.y1, Rect { y0: a.y1, y1: a.y1 + 32, ..a }),
            (b.y1 < a.y0, Rect { y0: a.y0 - 32, y1: a.y0, ..a }),
        ];
        let is_below = |solid: &&Solid3| solid.bottom < from.top && sides.iter().any(|(jumps_off, strip)| *jumps_off && overlaps(strip, &solid.area));
        let highest = solids.iter().filter(is_below).map(|solid| solid.top).max().unwrap_or(floor);
        (from.top - highest, from.top - floor)
    }

    // The difficulty, and how much edge friction adds to it
    fn skill(solids: &[Solid3], floor: i32, from: &Solid3, to: &Solid3) -> f64 {
        let friction = if drops(solids, floor, from, to).0 >= HIGH_EDGE { FRICTION_COST } else { 0.0 };
        difficulty(&from.area, &to.area, to.top - from.top) + friction
    }

    fn reach_from_ladder(drop: i32) -> f64 {
        270.0 * (2.0 * (drop + 18) as f64 / 800.0).sqrt() + 32.0
    }

    fn segment(map_il: &mut MapIL, length: Length) -> Segment {
        let settings = InputSettings::new(GameType::CS16, MapType::Simple, 0, 1, 1 << InputFlags::EmbedTextures as u32).unwrap();
        MapGenerator::new(settings, 0, String::new())
            .generate_segment(map_il, SegmentPoint { x: -1, y: -2, z: -1 }, EvolveGenerator.room(GameType::CS16, length), 0)
    }

    fn make_map(length: Length, seed: u64) -> (MapIL, Point, Point) {
        let mut map_il = MapIL::default();
        let segment = segment(&mut map_il, length);
        let mut ctx = JumpContext {
            rng: &mut SplitMix64::new(seed),
            map_il: &mut map_il,
            jump_rules: &JumpRules::cs16(),
            map_rules: &MapRules::cs16(),
            segments: &mut vec![],
            segment_index: 0,
        };
        let exit = EvolveGenerator.generate_jumps(&mut ctx, segment).unwrap_or_else(|e| panic!("{length:?}, seed {seed}: {e}")).convert(segment);
        (map_il, EvolveGenerator.start(segment).0, exit)
    }

    // Made once for all the tests, because it's the slow part
    static ROOMS: LazyLock<Vec<Room>> = LazyLock::new(|| {
        std::thread::scope(|scope| {
            let parts: Vec<_> = (0..8).map(|part| scope.spawn(move || {
                (part..SEEDS * 3).step_by(8).map(|i| {
                    // Every thread gets as many big rooms
                    let (length, seed) = (Length::ALL[(i / 8 % 3) as usize], i / 24 * 8 + part);
                    let (map_il, start, exit) = make_map(length, seed);
                    Room::read(&map_il, "0", length, seed, start, exit)
                }).collect::<Vec<Room>>()
            })).collect();
            parts.into_iter().flat_map(|part| part.join().unwrap()).collect()
        })
    });

    fn is_between(value: f64, (low, high): (f64, f64)) -> bool {
        value > low - 0.001 && value < high + 0.001
    }

    #[test]
    fn there_are_rooms_of_every_length_and_seed() {
        for length in Length::ALL {
            let mut seeds: Vec<u64> = ROOMS.iter().filter(|room| room.length == length).map(|room| room.seed).collect();
            seeds.sort();
            assert_eq!(seeds, (0..SEEDS).collect::<Vec<u64>>());
        }
    }

    #[test]
    fn every_room_has_enough_jumps_of_all_kinds() {
        for room in ROOMS.iter() {
            let jumps = room.places.len() - 1;
            // And how many of them are at least long, duck, strafe and ladder jumps
            let (expected, least) = match room.length {
                Length::Min => (10..=14, [2, 1, 1, 1]),
                Length::Medium => (30..=36, [5, 3, 3, 2]),
                Length::Long => (42..=48, [7, 4, 4, 2]),
            };
            assert!(expected.contains(&jumps), "{}: {jumps} jumps", room.name());

            let required = room.required();
            for (jump, least) in [Jump::Long, Jump::Duck, Jump::Strafe, Jump::FromLadder].into_iter().zip(least) {
                let count = required.iter().filter(|other| **other == jump).count();
                assert!(count >= least, "{}: {count} {jump:?} jumps", room.name());
            }
        }
    }

    #[test]
    fn rooms_have_different_numbers_of_jumps() {
        for length in Length::ALL {
            let mut counts: Vec<usize> = ROOMS.iter().filter(|room| room.length == length).map(|room| room.places.len() - 1).collect();
            counts.sort();
            counts.dedup();
            assert!(counts.len() >= 3, "{length:?}: {counts:?}");
        }
    }

    #[test]
    fn the_kinds_are_spread_over_the_room() {
        for room in ROOMS.iter() {
            let mut required = room.required();
            for (jump, longest_wait) in [(Jump::Long, 6), (Jump::Duck, 10), (Jump::Strafe, 10), (Jump::FromLadder, 16)] {
                let waits = required.split(|other| *other == jump).map(|others| others.len()).max().unwrap();
                assert!(waits <= longest_wait, "{}: {waits} jumps without a {jump:?} jump", room.name());
            }
            // Getting off a ladder is part of the same jump
            required.retain(|jump| *jump != Jump::ToLadder);
            assert!(required.windows(4).all(|jumps| jumps.iter().any(|jump| *jump != jumps[0])), "{}: {required:?}", room.name());
        }
    }

    #[test]
    fn every_jump_is_as_hard_as_it_should_be() {
        for room in ROOMS.iter() {
            let mut hard = vec![];
            for (from, to) in room.jumps() {
                let (a, b) = (&from.solid, &to.solid);
                let rise = b.top - a.top;
                let skill = room.skill(&from, &to);
                let what = format!("{}: {:?}, rise {rise}, skill {skill}", room.name(), to.jump);
                let (gap_x, gap_y) = ((b.area.x0 - a.area.x1).max(a.area.x0 - b.area.x1), (b.area.y0 - a.area.y1).max(a.area.y0 - b.area.y1));
                match to.jump {
                    Jump::Plain => assert!(is_between(skill, (160.0, 215.0)) && rise <= 45, "{what}"),
                    Jump::Duck => assert!(is_between(skill, (170.0, 215.0)) && (48..=60).contains(&rise), "{what}"),
                    Jump::Long => {
                        assert!(is_between(skill, (215.0, 240.0)), "{what}");
                        hard.push(skill);
                        // Straight, with a run-up
                        assert!(gap_x.min(gap_y) <= -32, "{what}");
                        let (run_up, landing) = if gap_x > gap_y { (a.area.w(), b.area.w()) } else { (a.area.h(), b.area.h()) };
                        assert!(run_up >= 96 && landing >= 48, "{what}");
                    }
                    Jump::Strafe => {
                        let gap = gap_x.max(gap_y) as f64 + skill - difficulty(&a.area, &b.area, rise);
                        assert!(rise == 0 && gap_x.min(gap_y) <= 0 && is_between(gap, (144.0, 176.0)), "{what}");
                    }
                    Jump::ToLadder | Jump::FromLadder | Jump::First => {}
                }
                if from.ladder.is_none() && to.ladder.is_none() {
                    assert!(rise >= -96, "{what}");
                }
            }
            assert!(hard.iter().any(|skill| *skill >= 225.0), "{}: {hard:?}", room.name());
            assert!(hard.iter().filter(|skill| **skill > 235.0).count() <= 1, "{}: {hard:?}", room.name());
        }
    }

    #[test]
    fn edge_friction_is_the_same_along_all_of_an_edge() {
        for room in ROOMS.iter() {
            for (from, to) in room.jumps().filter(|(from, _)| from.ladder.is_none()) {
                let (least, most) = drops(&room.solids, room.inside.bottom, &from.solid, &to.solid);
                assert!(least >= HIGH_EDGE || most < HIGH_EDGE, "{}: a drop from {least} to {most}", room.name());
            }
        }
    }

    #[test]
    fn platforms_are_not_too_high_and_the_course_goes_up_and_down() {
        for room in ROOMS.iter() {
            let highest = room.places.iter().filter(|place| place.ladder.is_none()).map(|place| place.solid.top).max().unwrap() - room.inside.bottom;
            let limit = match room.length {
                Length::Min | Length::Medium => 550,
                Length::Long => 640,
            };
            assert!(highest <= limit, "{}: {highest}", room.name());
            let (up, down) = (room.jumps().filter(|(a, b)| b.solid.top > a.solid.top).count(), room.jumps().filter(|(a, b)| b.solid.top < a.solid.top).count());
            let least = (room.places.len() - 1) / 10;
            assert!(up >= least && down >= least, "{}: {up} up, {down} down", room.name());
        }
    }

    #[test]
    fn players_can_stand_on_every_platform_and_get_up_to_speed() {
        // With half of the player over the edge
        assert!(run_up_speed(&JumpRules::cs16(), (SIZES[0] + PLAYER_WIDTH / 2) as f64) > 249.0);
        for room in ROOMS.iter() {
            for place in room.places.iter().filter(|place| place.ladder.is_none()) {
                assert!(place.solid.area.w() >= SIZES[0] && place.solid.area.h() >= SIZES[0], "{}", room.name());
            }
        }
    }

    #[test]
    fn blocks_are_inside_the_room_and_apart() {
        for room in ROOMS.iter() {
            let off_the_walls = room.inside.area.grown(-WALL_CLEARANCE);
            for (i, solid) in room.solids.iter().enumerate() {
                assert!(off_the_walls.contains(&solid.area), "{}: {solid:?}", room.name());
                assert!(solid.bottom >= room.inside.bottom && solid.top <= room.inside.top, "{}: {solid:?}", room.name());
                assert!(!room.solids[..i].iter().any(|other| solid.overlaps(other)), "{}: {solid:?}", room.name());
            }

            let (start, side) = EvolveGenerator.start(segment(&mut MapIL::default(), room.length));
            assert_eq!(start, room.start);
            let arrival = Solid3 { area: Rect::point(start.x, start.y).grown(side / 2), bottom: room.inside.bottom, top: room.inside.bottom + HEADROOM };
            assert!(!room.solids.iter().any(|solid| solid.overlaps(&arrival)), "{}: the start isn't clear", room.name());
        }
    }

    #[test]
    fn nothing_is_in_the_way_of_a_jump() {
        for room in ROOMS.iter() {
            // The player walks to the first platform from the start
            let start = Rect::point(room.start.x, room.start.y).grown(PLAYER_WIDTH / 2);
            let first = (Place { solid: Solid3 { area: start, ..room.places[0].solid }, ..room.places[0] }, room.places[1]);
            for (from, to) in room.jumps().chain([first]) {
                let (a, b) = (&from.solid, &to.solid);
                // You can grab a ladder at any height, and be on it at any height
                let lowest = if to.ladder.is_some() { a.top.min(b.bottom) } else { a.top.min(b.top) };
                let highest = if to.ladder.is_some() { a.top } else { a.top.max(b.top) } + HEADROOM;
                for solid in &room.solids {
                    if room.is_part_of(solid, &from) || room.is_part_of(solid, &to) || to.wall == Some(*solid) {
                        continue;
                    }
                    let near = solid.area.grown(PLAYER_WIDTH);
                    let is_in_the_way = solid.top > lowest && solid.bottom < highest && sweep_hits(&a.area, &b.area, &near);
                    assert!(!is_in_the_way, "{}: {solid:?} is in the way of the {:?} jump", room.name(), to.jump);

                    let next_to_the_ladder = to.ladder.is_some() && solid.top > b.bottom && solid.bottom < b.top + HEADROOM && overlaps(&near, &b.area);
                    assert!(!next_to_the_ladder, "{}: {solid:?} is in the way of someone on a ladder", room.name());
                }
            }
        }
    }

    #[test]
    fn no_jump_can_be_skipped() {
        for room in ROOMS.iter() {
            let floor = room.inside.bottom;
            for (i, to) in room.places.iter().enumerate().skip(3) {
                match to.ladder {
                    Some(_) => assert!(to.solid.bottom >= floor + 128, "{}: the floor reaches ladder {i}", room.name()),
                    None => assert!(to.solid.top > floor + 64, "{}: the floor reaches platform {i}", room.name()),
                }
                // Someone can grab a ladder until their head is below it
                let height = if to.ladder.is_some() { to.solid.bottom - PLAYER_HEIGHT + 18 } else { to.solid.top };
                for (earlier, from) in room.places.iter().enumerate().take(i - 1).skip(1) {
                    let difficulty = difficulty(&from.solid.area, &to.solid.area, height - from.solid.top);
                    assert!(difficulty > 250.0, "{}: {earlier} reaches {i}, with a difficulty of {difficulty}", room.name());
                }
            }
            // The first ladder can't be the first or second thing either
            assert!(room.places[..3].iter().all(|place| place.ladder.is_none_or(|_| place.solid.bottom >= floor + 128)), "{}", room.name());
        }
    }

    #[test]
    fn nobody_can_stand_on_a_wall_or_a_ladder() {
        for room in ROOMS.iter() {
            for wall in room.walls().filter(|wall| wall.top < room.inside.top) {
                assert!(wall.top - room.inside.bottom > 64, "{}", room.name());
                for from in &room.places[1..] {
                    let difficulty = difficulty(&from.solid.area, &wall.area, wall.top - from.solid.top);
                    assert!(difficulty > 250.0, "{}: someone can land on a wall, with a difficulty of {difficulty}", room.name());
                }
            }
            for ladder in &room.ladders {
                let block = Solid3::of(&ladder.block);
                let above = Solid3 { area: block.area, bottom: block.top, top: room.inside.top };
                assert!(above.top - above.bottom > 0 && room.solids.contains(&above), "{}: nothing is on top of a ladder", room.name());
            }
        }
    }

    #[test]
    fn a_strafe_wall_blocks_everything_but_the_way_around_it() {
        for (room, plan) in ROOMS.iter().flat_map(strafe_plans) {
            let StrafePlan { a, b, wall, .. } = plan;
            assert!(a.x1 < wall.x0 && wall.x1 < b.x0, "{}", room.name());
            // Players can have half their width over the edge, so they still touch the wall at both ends of it
            let sticks_out = wall.y1 - a.y1.max(b.y1);
            assert!((8..=24).contains(&sticks_out), "{}: a wall sticks out {sticks_out}", room.name());
            // There's no way around the other end: it's too far, or right next to the side of the room
            let other_side = a.y0.min(b.y0) - wall.y0;
            assert!(other_side >= 128 || (other_side >= 0 && wall.y0 - plan.room.y0 < PLAYER_WIDTH), "{}: {other_side}", room.name());

            let beside = Rect { x0: a.x0, x1: b.x1, y0: a.y1, y1: wall.y1 + 64 };
            assert!(plan.room.contains(&beside), "{}", room.name());
            assert!(!plan.others.iter().any(|other| overlaps(other, &beside)), "{}: something is in the way around a wall", room.name());
        }
        for room in ROOMS.iter() {
            for (from, to) in room.jumps() {
                let Some(wall) = to.wall else { continue };
                let (lowest, highest) = (from.solid.top.min(to.solid.top), from.solid.top.max(to.solid.top));
                assert!(wall.top >= highest + 112 && wall.bottom < lowest, "{}", room.name());
                assert!(to.solid.top > room.inside.bottom + 64, "{}: someone can walk under a wall", room.name());
            }
        }
    }

    #[test]
    fn a_turn_gets_around_every_strafe_wall() {
        for (room, plan) in ROOMS.iter().flat_map(strafe_plans) {
            assert!(plan.turning_jump_lands(), "{}: {plan:?}", room.name());
        }
    }

    // A strafe jump as if it goes to the right, with the way around its wall above it
    #[derive(Debug)]
    struct StrafePlan {
        a: Rect,
        b: Rect,
        wall: Rect,
        room: Rect,
        has_friction: bool,
        // What else is at the height of the player
        others: Vec<Rect>,
    }

    fn strafe_plans(room: &Room) -> impl Iterator<Item = (&Room, StrafePlan)> {
        room.jumps().filter_map(move |(from, to)| {
            let solid = to.wall?;
            let (dx, dy) = from.solid.area.offset_to(&to.solid.area);
            let direction = if dx.abs() > dy.abs() { (dx.signum() as i32, 0) } else { (0, dy.signum() as i32) };
            let (a, wall, inside) = (turned(&from.solid.area, direction), turned(&solid.area, direction), turned(&room.inside.area, direction));
            let way_is_above = (8..=24).contains(&(wall.y1 - a.y1)) && inside.y1 - wall.y1 >= 64;
            let on_plan = |rect: &Rect| if way_is_above { turned(rect, direction) } else { mirrored(&turned(rect, direction)) };
            let is_other = |other: &&Solid3| {
                ![solid, from.solid, to.solid].contains(*other) && other.top > from.solid.top && other.bottom < from.solid.top + HEADROOM
            };
            Some((room, StrafePlan {
                a: on_plan(&from.solid.area),
                b: on_plan(&to.solid.area),
                wall: on_plan(&solid.area),
                room: on_plan(&room.inside.area),
                has_friction: drops(&room.solids, room.inside.bottom, &from.solid, &to.solid).0 >= HIGH_EDGE,
                others: room.solids.iter().filter(is_other).map(|other| on_plan(&other.area)).collect(),
            }))
        })
    }

    impl StrafePlan {
        // Jumps off the corner next to the way around the wall, and turns back while strafing
        fn turning_jump_lands(&self) -> bool {
            [90.0, 120.0, 150.0_f64].into_iter().any(|turn| (0..90).step_by(2).any(|degrees| self.jump_lands((degrees as f64).to_radians(), turn.to_radians())))
        }

        fn jump_lands(&self, mut direction: f64, turn: f64) -> bool {
            let rules = JumpRules::cs16();
            let tick = 1.0 / rules.tick_rate;
            let half = PLAYER_WIDTH as f64 / 2.0;
            // The last tick of the run-up can end a bit before the edge
            let hangs_over = half - rules.max_speed * tick;
            let runway = (self.a.w() as f64 / direction.cos()).min(self.a.h() as f64 / direction.sin());
            // Edge friction costs distance because it costs speed
            let time_in_air = 2.0 * rules.jump_speed / rules.gravity;
            let speed = run_up_speed(&rules, runway) - if self.has_friction { FRICTION_COST / time_in_air } else { 0.0 };

            let (mut x, mut y) = (self.a.x1 as f64 + hangs_over, self.a.y1 as f64 + hangs_over);
            let mut velocity = (speed * direction.cos(), speed * direction.sin());
            let (mut height, mut climb) = (0.0, rules.jump_speed - rules.gravity * tick / 2.0);
            loop {
                direction -= turn * tick;
                let sideways = (direction.sin(), -direction.cos());
                let missing = rules.air_max_wish_speed - (velocity.0 * sideways.0 + velocity.1 * sideways.1);
                let push = (rules.air_accelerate * rules.max_speed * tick).min(missing).max(0.0);
                velocity = (velocity.0 + push * sideways.0, velocity.1 + push * sideways.1);

                x += velocity.0 * tick;
                y += velocity.1 * tick;
                height += climb * tick;
                climb -= rules.gravity * tick;
                let touches = |rect: &Rect| x + half > rect.x0 as f64 && x - half < rect.x1 as f64 && y + half > rect.y0 as f64 && y - half < rect.y1 as f64;
                if touches(&self.wall) || y + half > (self.wall.y1 + 64) as f64 {
                    return false;
                }
                if climb < 0.0 && height <= 0.0 {
                    return touches(&self.b);
                }
            }
        }
    }

    #[test]
    fn every_ladder_jump_can_be_made() {
        for room in ROOMS.iter() {
            for (from, to) in room.jumps() {
                // Straight in front of the ladder, and how far the blocks are next to each other
                let (ladder, platform) = if let Some(direction) = to.ladder { ((to, direction), from) } else if let Some(direction) = from.ladder { ((from, direction), to) } else { continue };
                let (face, area) = (ladder.0.solid.area, platform.solid.area);
                let (gap, width) = match ladder.1 {
                    Direction::East => (area.x0 - face.x1, face.h()),
                    Direction::West => (face.x0 - area.x1, face.h()),
                    Direction::North => (area.y0 - face.y1, face.w()),
                    _ => (face.y0 - area.y1, face.w()),
                };
                let beside = if matches!(ladder.1, Direction::East | Direction::West) {
                    face.y1.min(area.y1) - face.y0.max(area.y0)
                } else {
                    face.x1.min(area.x1) - face.x0.max(area.x0)
                };
                assert!(width >= 64 && beside >= 48, "{}: {width} {beside}", room.name());

                if to.ladder.is_some() {
                    assert!((64..=144).contains(&gap) && (0..=56).contains(&(to.solid.bottom - from.solid.top)), "{}: {gap}", room.name());
                    // The next platform can't be reached without the ladder
                    assert!(to.solid.top - from.solid.top > 128, "{}", room.name());
                } else {
                    let drop = from.solid.top - to.solid.top;
                    assert!((64..=128).contains(&drop), "{}: {drop}", room.name());
                    // Counted from the ladder, and from the block behind it
                    for gap in [gap, gap + 4] {
                        assert!(is_between(gap as f64 / reach_from_ladder(drop), (0.78, 0.88)), "{}: a gap of {gap} at a drop of {drop}", room.name());
                    }
                }
            }
        }
    }

    #[test]
    fn the_teleporter_is_on_the_last_platform() {
        for room in ROOMS.iter() {
            let last = room.places[room.places.len() - 1].solid;
            assert!(last.area.w() >= 64 && last.area.h() >= 64, "{}", room.name());
            assert_eq!(room.exit.z, last.top, "{}", room.name());
            assert!(last.area.contains(&Rect::point(room.exit.x, room.exit.y).grown(24)), "{}", room.name());
        }
    }

    #[test]
    fn a_seed_always_gives_the_same_room_and_others_are_different() {
        let blocks = |seed: u64| make_map(Length::Medium, seed).0.jump_blocks;
        assert_eq!(blocks(1), blocks(1));
        assert_ne!(blocks(1), blocks(2));

        // The jumps come in a different order
        let mut orders: Vec<String> = ROOMS.iter().filter(|room| room.length == Length::Medium)
            .map(|room| room.places.iter().map(|place| format!("{:?} ", place.jump)).collect()).collect();
        orders.sort();
        orders.dedup();
        assert!(orders.len() as u64 > SEEDS * 9 / 10, "only {} different orders", orders.len());
    }

    #[test]
    fn a_room_without_space_is_an_error() {
        let mut map_il = MapIL::default();
        let settings = InputSettings::new(GameType::CS16, MapType::Simple, 0, 1, 1 << InputFlags::EmbedTextures as u32).unwrap();
        let tiny = MapGenerator::new(settings, 0, String::new())
            .generate_segment(&mut map_il, SegmentPoint { x: 0, y: 0, z: 0 }, SegmentDimension { w: 1, h: 1, d: 1 }, 3);
        let mut ctx = JumpContext {
            rng: &mut SplitMix64::new(1),
            map_il: &mut map_il,
            jump_rules: &JumpRules::cs16(),
            map_rules: &MapRules::cs16(),
            segments: &mut vec![],
            segment_index: 3,
        };
        assert_eq!(EvolveGenerator.generate_jumps(&mut ctx, tiny).err(), Some("EvolveGenerator found no valid course for room 3".to_string()));
    }

    #[test]
    fn a_course_can_go_through_the_ceiling_and_back() {
        // It's a bad one, but it can't be a crash
        let rules = JumpRules::cs16();
        let segment = segment(&mut MapIL::default(), Length::Medium);
        let mut rng = SplitMix64::new(1);
        let space = Space::new(&segment, &rules, &mut rng);
        let mut genome = vec![random_gene(&mut rng, Kind::First)];
        for (kind, count) in [(Kind::Ladder, 20), (Kind::Plain, 40)] {
            genome.extend((0..count).map(|_| random_gene(&mut rng, kind)));
        }
        assert!(space.lay_out(&genome, None, usize::MAX).unwrap().1 > 0);
    }

    #[test]
    fn a_block_close_under_an_edge_breaks_a_rule() {
        let rules = JumpRules::cs16();
        let segment = segment(&mut MapIL::default(), Length::Medium);
        let mut rng = SplitMix64::new(1);
        let space = Space::new(&segment, &rules, &mut rng);
        let genome = space.random_genome(&mut rng, &space.stages[0], &[]);
        let from = Rect { x0: 0, y0: 0, x1: 96, y1: 64 };
        let to = Rect { x0: 300, y0: 0, x1: 364, y1: 64 };
        let top = 200;
        // Only on the side of the jump, and only if it's less than 70 lower
        for (x0, down, expected) in [(112, 64, 1), (112, 72, 0), (128, 64, 0), (-64, 64, 0)] {
            let (mut course, _) = space.lay_out(&genome, None, usize::MAX).unwrap();
            course.go_back(course.before[0]);
            course.solids.push(Solid { part: Part::Platform, area: Rect { x0, y0: 32, x1: x0 + 48, y1: 80 }, bottom: top - down - THICKNESS, top: top - down, stop: 1 });
            space.keep_edge_free(&mut course, &from, &to, top, 9);
            assert_eq!(course.now.broken_rules, expected, "{x0} {down}");
        }
    }

    #[test]
    fn copying_the_start_of_the_parent_changes_nothing() {
        let rules = JumpRules::cs16();
        let segment = segment(&mut MapIL::default(), Length::Medium);
        let mut rng = SplitMix64::new(1);
        let space = Space::new(&segment, &rules, &mut rng);
        let stage = &space.stages[1];
        for _ in 0..300 {
            let genome = space.random_genome(&mut rng, stage, &[]);
            let (course, broken_rules) = space.lay_out(&genome, None, usize::MAX).unwrap();
            let parent = Individual { genome, course, broken_rules, quality: 0.0 };
            let child = space.child(&mut rng, stage, &parent.genome, &parent.genome);
            let (copied, broken_rules) = space.lay_out(&child, Some(&parent), usize::MAX).unwrap();
            let (new, expected) = space.lay_out(&child, None, usize::MAX).unwrap();
            assert_eq!(broken_rules, expected);
            assert_eq!((copied.stops, copied.solids, copied.paths), (new.stops, new.solids, new.paths));
        }
    }

    #[test]
    fn evolution_makes_better_courses() {
        const COMPARED: u64 = 12;
        let rules = JumpRules::cs16();
        let average = |values: &[f64]| values.iter().sum::<f64>() / values.len() as f64;
        let children = |history: &[Vec<f64>]| history.iter().map(|stage| stage.len()).sum::<usize>();
        let compare = |length: Length| {
            let segment = segment(&mut MapIL::default(), length);
            let (mut firsts, mut randoms, mut evolved) = (vec![], vec![], vec![]);
            for seed in 0..COMPARED {
                let mut rng = SplitMix64::new(seed);
                let space = Space::new(&segment, &rules, &mut rng);
                let (course, history) = space.evolve(&mut rng, NEWCOMERS).unwrap();
                assert!(history.iter().all(|stage| stage.is_sorted()), "{length:?}, seed {seed}: {history:?}");
                let last = &history[history.len() - 1];
                assert_eq!(last[last.len() - 1], space.quality(&course));
                // The best of the first generation that had a valid course
                firsts.push(*last.iter().find(|quality| **quality > 0.0).unwrap());
                evolved.push(space.quality(&course));

                // At least as many random courses, which also continue the best shorter ones. Only without evolution.
                let (mut tried, mut best) = (0, 0.0_f64);
                while tried < children(&history) {
                    let Some((course, history)) = space.evolve(&mut rng, 1.0) else { break };
                    tried += children(&history);
                    best = best.max(space.quality(&course));
                }
                randoms.push(best);
            }
            for (others, what) in [(&firsts, "the first generation"), (&randoms, "random courses")] {
                let better = evolved.iter().zip(others).filter(|(evolved, other)| evolved > other).count() as u64;
                assert!(better >= COMPARED * 3 / 4, "{length:?}: only better than {what} for {better} seeds");
                let (evolved, other) = (average(&evolved), average(others));
                assert!(evolved > other + 0.01, "{length:?}: {evolved}, and {other} for {what}");
            }
        };
        std::thread::scope(|scope| {
            for length in Length::ALL {
                let compare = &compare;
                scope.spawn(move || compare(length));
            }
        });
    }
}
