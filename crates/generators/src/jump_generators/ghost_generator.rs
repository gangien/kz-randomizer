use kz_map_il::geometry::{Dimension, Point, WALL_THICKNESS};
use kz_map_il::map_il::{Block, BlockType, Direction, Ladder};
use crate::rng::Rng;
use crate::segment::{IntraSegmentPoint, Segment, SegmentDimension};
use crate::settings::{GameType, Length};
use super::jump_generator::{JumpContext, JumpGenerator, JumpRules};
use super::jump_physics::{air_time, sweep_hits, Rect};

// A ghost plays a room that doesn't exist yet, and the room is built around what it did: a platform goes where it lands,
// a wall inside the curve it flew. It plays every jump many times, with mistakes, and the platform moves until as many
// of those attempts land as the room wants at that point.

const WALL_CLEARANCE: i32 = 16;
// Between blocks that have nothing to do with each other
const BLOCK_CLEARANCE: i32 = 16;
// How high platforms and ladders can be above the floor. A fall from 656 is deadly.
const HIGHEST: i32 = 544;
const HIGHEST_LADDER: i32 = 640;
// About how high the course ends, and the part of it that stays near the floor before it climbs there
const LAST_HEIGHT: i32 = 500;
const LOW_PART: f64 = 0.25;
// On the way up it goes this far above and below that line, once every so many jumps
const SWING: f64 = 100.0;
const JUMPS_PER_SWING: f64 = 7.0;
// From the floor you can only get onto the first platform, and you can't grab a ladder
const OFF_THE_FLOOR: i32 = 68;
const LADDER_OFF_THE_FLOOR: i32 = 128;
// A jump that takes up to this much skill counts as possible when looking for shortcuts
const REACHABLE: f64 = 250.0;

// Friction doubles in the last steps before an edge with a drop of 70 or more behind it
const EDGE_FRICTION: f64 = 2.0;
const EDGE_FRICTION_DROP: i32 = 70;
// How far it is to the very edge then, where a player falls off
const EDGE_FRICTION_STARTS: f64 = 16.0;
// It makes a jump as hard as one that is this much longer
const EDGE_FRICTION_SKILL: f64 = 10.0;

// How often the ghost plays every jump
const ATTEMPTS: usize = 64;
// The part of them that lands at the start and at the end of a wave, in the first and in the last wave of a room
const EASY_SUCCESS: (f64, f64) = (0.95, 0.8);
const HARD_SUCCESS: (f64, f64) = (0.6, 0.35);
const SUCCESS_NOISE: f64 = 0.08;
// Of the hardest long jump in a room, whatever is around it
const LONGEST_SUCCESS: f64 = 0.2;
const JUMPS_PER_WAVE: f64 = 11.0;
// Stop looking for a better place when the success rate is this close
const CLOSE_ENOUGH: f64 = 0.04;

// The size of the ghost's mistakes, as standard deviations. Distances are in units, angles in radians, times in seconds.
const EARLY: f64 = 6.0;
const LANE: f64 = 3.0;
const AIM: f64 = 0.02;
const ANGLE: f64 = 0.03;
const LATE_DUCK: f64 = 0.05;
const BELOW_TOP: f64 = 26.0;
const TURN: f64 = 0.08;
const PACE: f64 = 0.1;
const KEY: f64 = 0.005;
// Even without mistakes it jumps this far before the very edge. With edge friction, a jump goes the furthest when it starts
// before most of it. Only a jump around a wall is still better from the very edge.
const EDGE: f64 = 1.0;
const SLOW_EDGE: f64 = 13.0;
// How long before landing it means to duck
const DUCK_LEAD: f64 = 0.08;
// How far inside the edge it has to land without mistakes
const SURE_LANDING: i32 = 2;

// The run-up that a platform has room for, in the direction of the jump
const RUN_UP: f64 = 88.0;
// The one for a long jump, from one edge to the other with a bit of the player's width over both
const LONG_RUN_UP: f64 = 116.0;
// Longer than any jump in a room
const FLIGHT_TICKS: usize = 110;
// A long jump has this many strafes, and turns this fast in them
const STRAFES: usize = 6;
const LONG_TURN: f64 = 6.0;
// Between two strafes it holds no key, until the turn has gone far enough for the next one to make it faster
const LET_GO: f64 = 0.02;
// The turns that the ghost tries to get around a wall with
const CURVES: usize = 6;
const SLOWEST_CURVE: f64 = 0.8;
const FASTEST_CURVE: f64 = 2.8;
const LADDER_PUSH: f64 = 270.0;

const MIN_SIZE: i32 = 48;
// In the direction of the jump from it
const MIN_RUNWAY: i32 = 64;
const MIN_LONG_RUNWAY: i32 = 96;
// The part of the jumps that go from corner to corner, and their angle
const DIAGONAL: f64 = 0.5;
const SHARPEST: f64 = 0.2;
const FLATTEST: f64 = 1.35;
// How much of the platforms is next to each other in the other jumps
const MIN_OVERLAP: i32 = 24;
const MIN_LONG_OVERLAP: i32 = 32;
const RISE_STEP: i32 = 4;

const MIN_STRAFE_SKILL: i32 = 144;
const MAX_STRAFE_SKILL: i32 = 176;
const STRAFE_GAP_STEP: usize = 4;
// The platforms on both sides are at least this big
const STRAFE_SIZE: i32 = 64;
const STRAFE_WALL_THICKNESS: i32 = 16;
const STRAFE_WALL_HEIGHT: i32 = 128;
const STRAFE_WALL_OVERHANG: i32 = 104;
const MIN_STICK_OUT: i32 = 8;
const MAX_STICK_OUT: i32 = 24;
// Two walls after each other don't stick out equally far
const OTHER_STICK_OUT: i32 = 3;
// The free space beside the wall
const STRAFE_SPACE: i32 = 64;
// The direction of the run-up, away from straight ahead
const SMALLEST_LEAN: f64 = 0.2;
const BIGGEST_LEAN: f64 = 1.0;
const LEANS: usize = 9;
// How far from the side of the platform the ghost means to jump
const STRAFE_LANE: f64 = 5.0;

const LADDER_THICKNESS: i32 = 4;
const LADDER_DEPTH: i32 = 32;
const MIN_LADDER_WIDTH: i32 = 64;
const MAX_LADDER_WIDTH: i32 = 96;
// Between the ladder and the far side of the platform before it
const MIN_FACE_DISTANCE: i32 = 40;
const MAX_FACE_DISTANCE: i32 = 200;
const MAX_LADDER_ASIDE: i32 = 160;
const MIN_TO_LADDER: f64 = 110.0;
const MAX_TO_LADDER: f64 = 190.0;
// The platform after a ladder is too high to jump to without it
const MIN_LADDER_RISE: i32 = 64;
const MAX_LADDER_RISE: i32 = 136;
const MIN_LADDER_DROP: i32 = 64;
const MAX_LADDER_DROP: i32 = 128;
const LADDER_GRAB: i32 = 56;
// The gap of a ladder jump, as a part of the longest one without strafing
const EASIEST_LADDER: f64 = 0.78;
const HARDEST_LADDER: f64 = 0.88;
// Climbing goes about this far in a tick, so nobody leaves from the very top
const LADDER_TICK: f64 = 2.0;

const TRIES_PER_JUMP: usize = 160;
// There's less space where a ladder fits
const TRIES_PER_LADDER: usize = 480;
const MAX_DEAD_ENDS: usize = 80;
const ROOMS: usize = 400;

pub struct GhostGenerator;

impl JumpGenerator for GhostGenerator {
    fn name(&self) -> &'static str {
        "Ghost"
    }

    fn game_types(&self) -> &'static [GameType] {
        &[GameType::CS16]
    }

    fn room(&self, _game_type: GameType, length: Length) -> SegmentDimension {
        let (w, h, d) = match length {
            Length::Min => (2, 2, 2),
            Length::Medium => (2, 3, 2),
            Length::Long => (3, 4, 2),
            Length::Max => (4, 5, 2),
        };
        SegmentDimension { w, h, d }
    }

    fn generate_jumps(&self, ctx: &mut JumpContext, segment: Segment) -> Result<IntraSegmentPoint, String> {
        let ghost = Ghost::new(&mut *ctx.rng, ctx.jump_rules, &segment);
        let route = (0..ROOMS)
            .find_map(|_| ghost.play(&mut *ctx.rng))
            .ok_or_else(|| format!("GhostGenerator found no way through room {}", ctx.segment_index))?;

        let group_id = ctx.segment_index.to_string();
        let block = |block_type: BlockType, solid: &Solid| Block {
            block_type,
            origin: Point { x: solid.area.x0, y: solid.area.y0, z: solid.bottom },
            size: Dimension { w: solid.area.w(), h: solid.area.h(), d: solid.top - solid.bottom },
            group_id: group_id.clone(),
        };
        // In the order they're played. What's between two platforms also comes between them here.
        for (i, landing) in route.iter().enumerate() {
            if let Some(wall) = &landing.wall {
                ctx.map_il.jump_blocks.push(block(BlockType::Structure, &Solid { top: ghost.wall_top(&route, i), ..wall.solid }));
            }
            if let Some(climb) = &landing.climb {
                ctx.map_il.ladders.push(Ladder { block: block(BlockType::Structure, &climb.block), direction: climb.way.direction() });
                ctx.map_il.jump_blocks.push(block(BlockType::Structure, &climb.pillar(ghost.sky)));
            }
            ctx.map_il.jump_blocks.push(block(BlockType::Jump, &landing.platform));
        }

        let last = route[route.len() - 1].platform;
        let (x, y) = last.area.centre();
        Ok(segment.point_inside(Point { x: x as i32, y: y as i32, z: last.top }))
    }
}

type Spot = (f64, f64);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Plain,
    Duck,
    Long,
    // A long jump that can be harder than the others. Every room has one.
    Longest,
    Strafe,
    Ladder,
}

impl Kind {
    // The least and most skill it can take, as the length of a flat jump near the floor
    fn skills(self) -> (f64, f64) {
        match self {
            Kind::Long => (215.0, 235.0),
            Kind::Longest => (225.0, 240.0),
            Kind::Duck => (170.0, 215.0),
            _ => (160.0, 214.0),
        }
    }

    fn rises(self) -> (i32, i32) {
        match self {
            Kind::Long | Kind::Longest => (-64, 24),
            Kind::Duck => (48, 60),
            _ => (-88, 40),
        }
    }

    fn is_long(self) -> bool {
        matches!(self, Kind::Long | Kind::Longest)
    }
}

#[derive(Debug, Clone, Copy)]
struct Solid {
    area: Rect,
    bottom: i32,
    top: i32,
}

// What the ghost flies through between two areas
#[derive(Debug, Clone, Copy)]
struct Space {
    from: Rect,
    to: Rect,
    bottom: i32,
    top: i32,
}

#[derive(Debug, Clone, Copy)]
struct Wall {
    // Its top isn't decided until the route is done, so it's up to the sky
    solid: Solid,
    // How far past the side of the platforms
    sticks_out: i32,
}

#[derive(Debug, Clone, Copy)]
struct Climb {
    block: Solid,
    climbable: Rect,
    // Straight ahead is away from the ladder
    way: Way,
}

impl Climb {
    // Continues the ladder up to the sky, so nobody can stand on it
    fn pillar(&self, sky: i32) -> Solid {
        Solid { bottom: self.block.top, top: sky, ..self.block }
    }
}

#[derive(Debug, Clone)]
struct Landing {
    platform: Solid,
    // Stands in the way of the jump to this platform
    wall: Option<Wall>,
    // The way to this platform
    climb: Option<Climb>,
    spaces: Vec<Space>,
}

// How many jumps a room has and how many of them are of each kind, as the lowest and highest number. A ladder takes two
// jumps, and what's left are plain ones.
struct Mix {
    jumps: (i32, i32),
    long: (i32, i32),
    duck: (i32, i32),
    strafe: (i32, i32),
    ladder: (i32, i32),
}

impl Mix {
    fn for_room(size: SegmentDimension) -> Mix {
        match size.w * size.h {
            ..=4 => Mix { jumps: (18, 22), long: (3, 4), duck: (2, 3), strafe: (2, 3), ladder: (1, 2) },
            5..=9 => Mix { jumps: (31, 36), long: (6, 8), duck: (4, 6), strafe: (3, 5), ladder: (2, 3) },
            10..=16 => Mix { jumps: (48, 56), long: (9, 12), duck: (6, 9), strafe: (6, 8), ladder: (3, 4) },
            _ => Mix { jumps: (70, 80), long: (13, 17), duck: (9, 13), strafe: (8, 11), ladder: (4, 6) },
        }
    }
}

// The mistakes of one attempt
#[derive(Debug, Clone, Copy, Default)]
struct Mistakes {
    // How far before the very edge it jumps
    early: f64,
    lane: f64,
    aim: f64,
    // Of the push in a curved run-up
    angle: f64,
    late_duck: f64,
    below_top: f64,
    turns: [f64; STRAFES],
    keys: [f64; STRAFES],
}

impl Mistakes {
    fn new(rng: &mut dyn Rng) -> Mistakes {
        // About a normal distribution, but never more than 3
        let mut wobble = || (0..3).map(|_| rng.next_f64() * 2.0 - 1.0).sum::<f64>();
        let pace = wobble() * PACE;
        Mistakes {
            early: wobble().abs() * EARLY,
            lane: wobble() * LANE,
            aim: wobble() * AIM,
            angle: wobble() * ANGLE,
            late_duck: wobble() * LATE_DUCK,
            below_top: wobble().abs() * BELOW_TOP,
            turns: [0; STRAFES].map(|_| pace + wobble() * TURN),
            keys: [0; STRAFES].map(|_| wobble() * KEY),
        }
    }
}

// One attempt in the air, seen from where it takes off. Straight ahead is the direction of the run-up.
struct Flight {
    mistakes: Mistakes,
    // Where it is after every tick
    path: Vec<Spot>,
}

impl Flight {
    // Only uses the strafe keys, because that's how you turn and get faster in the air. Every strafe turns the other way.
    fn new(rules: &JumpRules, speed: f64, strafes: usize, turn: f64, mistakes: Mistakes) -> Flight {
        let tick = 1.0 / rules.tick_rate;
        // The first strafe is half as long, so they go equally far to both sides
        let beat = air_time(rules, -rules.duck_jump_bonus()).unwrap() / (strafes as f64 - 0.5);
        let begins = |strafe: usize| (strafe as f64 - 0.5) * beat;
        let side = |strafe: usize| if strafe % 2 == 0 { -1.0 } else { 1.0 };

        let mut view = turned((1.0, 0.0), mistakes.aim);
        let mut velocity = (view.0 * speed, view.1 * speed);
        let mut at = (0.0, 0.0);
        let mut path = vec![at];
        for step in 0..FLIGHT_TICKS {
            let time = step as f64 * tick;
            if let Some(strafe) = (0..strafes).rev().find(|&strafe| begins(strafe) <= time) {
                view = turned(view, side(strafe) * turn * (1.0 + mistakes.turns[strafe]).max(0.0) * tick);
            }
            // The key can go down before the turn, or after it
            let pressed = (0..strafes).rev().find(|&strafe| begins(strafe) + mistakes.keys[strafe] <= time);
            if let Some(strafe) = pressed.filter(|&strafe| strafe + 1 == strafes || time < begins(strafe + 1) - LET_GO) {
                air_accelerate(rules, &mut velocity, (-view.1 * side(strafe), view.0 * side(strafe)));
            }
            at = (at.0 + velocity.0 * tick, at.1 + velocity.1 * tick);
            path.push(at);
        }
        Flight { mistakes, path }
    }

    // Aims so that a jump that ends at `end` would end straight ahead
    fn aimed(mut self, end: Spot) -> Flight {
        let length = (end.0 * end.0 + end.1 * end.1).sqrt();
        let (cos, sin) = (end.0 / length, end.1 / length);
        for (x, y) in &mut self.path {
            (*x, *y) = (*x * cos + *y * sin, *y * cos - *x * sin);
        }
        self
    }

    fn at(&self, time: f64, rules: &JumpRules) -> Spot {
        let ticks = (time * rules.tick_rate).max(0.0);
        let tick = (ticks as usize).min(self.path.len() - 2);
        let (a, b, part) = (self.path[tick], self.path[tick + 1], ticks - tick as f64);
        (a.0 + (b.0 - a.0) * part, a.1 + (b.1 - a.1) * part)
    }
}

// The speed at the end of a run-up. A player who curves gets faster than one who runs straight: friction slows them down,
// but a push from the side adds more. The best angle for it changes with the speed.
fn speed_after_run_up(rules: &JumpRules, runway: f64, curved: bool, slow_edge: bool, mistakes: &Mistakes) -> f64 {
    let tick = 1.0 / rules.tick_rate;
    let most = rules.accelerate * rules.max_speed * tick;
    let (mut speed, mut left) = (0.0_f64, runway);
    while left > mistakes.early {
        let edge_friction = if slow_edge && left < EDGE_FRICTION_STARTS { EDGE_FRICTION } else { 1.0 };
        let slowed = (speed - speed.max(rules.stop_speed) * rules.friction * edge_friction * tick).max(0.0);
        let (forward, aside) = if curved {
            let best = ((rules.max_speed - most) / slowed.max(1.0)).min(1.0);
            turned((best, (1.0 - best * best).sqrt()), mistakes.angle)
        } else {
            (1.0, 0.0)
        };
        let push = (rules.max_speed - slowed * forward).min(most).max(0.0);
        speed = ((slowed + push * forward) * (slowed + push * forward) + push * aside * push * aside).sqrt();
        left -= speed * tick;
    }
    speed
}

// One tick of holding a strafe key, which pushes towards `wish`
fn air_accelerate(rules: &JumpRules, velocity: &mut Spot, wish: Spot) {
    let missing = rules.air_max_wish_speed - (velocity.0 * wish.0 + velocity.1 * wish.1);
    let push = (rules.air_accelerate * rules.max_speed / rules.tick_rate).min(missing).max(0.0);
    *velocity = (velocity.0 + push * wish.0, velocity.1 + push * wish.1);
}

// Turns to the left. Works out the sine and cosine itself, because those of the system could give another map on
// another computer.
fn turned((x, y): Spot, radians: f64) -> Spot {
    let (mut sin, mut cos, mut term) = (0.0, 0.0, 1.0);
    for power in 1..18 {
        match power % 4 {
            1 => cos += term,
            2 => sin += term,
            3 => cos -= term,
            _ => sin -= term,
        }
        term *= radians / power as f64;
    }
    (x * cos - y * sin, x * sin + y * cos)
}

// The line that the ghost runs and jumps along
#[derive(Debug, Clone, Copy)]
struct Line {
    start: Spot,
    heading: Spot,
}

impl Line {
    // The shortest way from one area to the other, for a player who can stand with half their width over the edges
    fn between(from: &Rect, to: &Rect, half: f64) -> Option<Line> {
        let nearest = |a0: i32, a1: i32, b0: i32, b1: i32| {
            let (a0, a1, b0, b1) = (a0 as f64 - half, a1 as f64 + half, b0 as f64 - half, b1 as f64 + half);
            if b0 > a1 {
                (a1, b0)
            } else if b1 < a0 {
                (a0, b1)
            } else {
                let middle = (a0.max(b0) + a1.min(b1)) / 2.0;
                (middle, middle)
            }
        };
        let (ax, bx) = nearest(from.x0, from.x1, to.x0, to.x1);
        let (ay, by) = nearest(from.y0, from.y1, to.y0, to.y1);
        let length = ((bx - ax) * (bx - ax) + (by - ay) * (by - ay)).sqrt();
        (length > 0.0).then(|| Line { start: (ax, ay), heading: ((bx - ax) / length, (by - ay) / length) })
    }

    // Where an attempt leaves the ground: a bit before it would run off the platform
    fn takeoff(&self, from: &Rect, half: f64, mistakes: &Mistakes) -> Spot {
        let (dx, dy) = self.heading;
        let (x, y) = (self.start.0 - dy * mistakes.lane, self.start.1 + dx * mistakes.lane);
        let left = |at: f64, d: f64, low: i32, high: i32| {
            if d > 1e-9 { (high as f64 + half - at) / d } else if d < -1e-9 { (low as f64 - half - at) / d } else { f64::INFINITY }
        };
        let far = left(x, dx, from.x0, from.x1).min(left(y, dy, from.y0, from.y1)) - mistakes.early;
        (x + dx * far, y + dy * far)
    }

    // From how an attempt sees it to where that is
    fn place(&self, takeoff: Spot, (ahead, aside): Spot) -> Spot {
        let (dx, dy) = self.heading;
        (takeoff.0 + dx * ahead - dy * aside, takeoff.1 + dy * ahead + dx * aside)
    }
}

// One of the 8 ways to turn and mirror things, so every jump can be worked out as if it goes towards +x
#[derive(Debug, Clone, Copy)]
struct Way(i32);

impl Way {
    fn any(rng: &mut dyn Rng) -> Way {
        Way(rng.range(0, 7))
    }

    fn to_world(self, (x, y): (i32, i32)) -> (i32, i32) {
        let y = if self.0 >= 4 { -y } else { y };
        match self.0 % 4 {
            0 => (x, y),
            1 => (-y, x),
            2 => (-x, -y),
            _ => (y, -x),
        }
    }

    fn from_world(self, (x, y): (i32, i32)) -> (i32, i32) {
        let (x, y) = match self.0 % 4 {
            0 => (x, y),
            1 => (y, -x),
            2 => (-x, -y),
            _ => (-y, x),
        };
        (x, if self.0 >= 4 { -y } else { y })
    }

    fn rect(turn: impl Fn((i32, i32)) -> (i32, i32), area: &Rect) -> Rect {
        let ((ax, ay), (bx, by)) = (turn((area.x0, area.y0)), turn((area.x1, area.y1)));
        Rect { x0: ax.min(bx), y0: ay.min(by), x1: ax.max(bx), y1: ay.max(by) }
    }

    fn rect_to_world(self, area: &Rect) -> Rect {
        Way::rect(|point| self.to_world(point), area)
    }

    fn rect_from_world(self, area: &Rect) -> Rect {
        Way::rect(|point| self.from_world(point), area)
    }

    fn direction(self) -> Direction {
        [Direction::East, Direction::North, Direction::West, Direction::South][self.0 as usize % 4]
    }
}

fn half(rules: &JumpRules) -> f64 {
    rules.player_width as f64 / 2.0
}

fn stands_on(rules: &JumpRules, area: &Rect, (x, y): Spot) -> bool {
    let half = half(rules);
    x > area.x0 as f64 - half && x < area.x1 as f64 + half && y > area.y0 as f64 - half && y < area.y1 as f64 + half
}

// How long a jump to a platform takes
#[derive(Debug, Clone, Copy)]
struct AirTime {
    // From the ground, back to that height
    flat: f64,
    // With the feet pulled up at the end
    ducked: f64,
    // Nothing if it's too high for that
    standing: Option<f64>,
}

impl AirTime {
    fn new(rules: &JumpRules, rise: i32) -> Option<AirTime> {
        let ducked = air_time(rules, rise - rules.duck_jump_bonus())?;
        Some(AirTime { flat: 2.0 * rules.jump_speed / rules.gravity, ducked, standing: air_time(rules, rise) })
    }

    // When the feet of an attempt get above the platform, and when they land on it. Ducking only helps if it's in time.
    fn above_and_down(&self, mistakes: &Mistakes) -> (f64, f64) {
        match self.standing {
            Some(standing) => (self.flat - standing, if mistakes.late_duck < DUCK_LEAD { self.ducked } else { standing }),
            // It ducks around the highest point
            None => ((self.flat / 2.0 - DUCK_LEAD + mistakes.late_duck).max(self.flat - self.ducked), self.ducked),
        }
    }
}

// How long a flat jump has to be to be just as hard, or nothing if it's too high
fn difficulty(rules: &JumpRules, from: &Rect, to: &Rect, rise: i32) -> Option<f64> {
    Some(rules.player_width as f64 + travel(rules, from, to) / time_factor(rules, rise)?)
}

// How far the middle of the player has to go, who can stand with half their width over both edges
fn travel(rules: &JumpRules, from: &Rect, to: &Rect) -> f64 {
    travel_squared(rules, from, to).sqrt()
}

fn travel_squared(rules: &JumpRules, from: &Rect, to: &Rect) -> f64 {
    let apart = |a0: i32, a1: i32, b0: i32, b1: i32| ((b0 - a1).max(a0 - b1) - rules.player_width).max(0);
    let (dx, dy) = (apart(from.x0, from.x1, to.x0, to.x1), apart(from.y0, from.y1, to.y0, to.y1));
    (dx * dx + dy * dy) as f64
}

fn highest_rise(rules: &JumpRules) -> i32 {
    rules.jump_height() as i32 + rules.duck_jump_bonus()
}

// The air time of a jump, compared to a flat one
fn time_factor(rules: &JumpRules, rise: i32) -> Option<f64> {
    let ducked = |rise: i32| air_time(rules, rise - rules.duck_jump_bonus());
    Some(ducked(rise)? / ducked(0)?)
}

// How often the ghost gets around a wall in the middle of this gap, for how far it sticks out past the platforms
struct Curved {
    gap: i32,
    success: Vec<(i32, f64)>,
}

impl Curved {
    // The ghost runs towards a corner of a platform and turns back in the air, in all kinds of curves. What it can do
    // doesn't depend on the room, so this is only done once for every gap.
    fn new(rules: &JumpRules, curves: &[Vec<Flight>], gap: i32) -> Curved {
        let from = Rect { x0: 0, y0: 0, x1: STRAFE_SIZE, y1: STRAFE_SIZE };
        let to = Rect { x0: STRAFE_SIZE + gap, x1: 2 * STRAFE_SIZE + gap, ..from };
        let corner = STRAFE_SIZE as f64 + half(rules);
        let flat = AirTime::new(rules, 0).unwrap();
        let mut best = vec![0.0_f64; (MAX_STICK_OUT - MIN_STICK_OUT + 1) as usize];
        for step in 0..LEANS {
            let lean = SMALLEST_LEAN + (BIGGEST_LEAN - SMALLEST_LEAN) * step as f64 / (LEANS - 1) as f64;
            let line = Line { start: (corner, corner - STRAFE_LANE), heading: turned((1.0, 0.0), lean) };
            for flights in curves {
                let Some(most) = space_inside_curve(rules, &flat, &flights[0], &line, &from, &to.grown(-SURE_LANDING), gap) else { continue };
                let spaces: Vec<f64> = flights[1..].iter().filter_map(|flight| space_inside_curve(rules, &flat, flight, &line, &from, &to, gap)).collect();
                for (sticks_out, best) in (MIN_STICK_OUT..).zip(&mut best) {
                    if sticks_out as f64 <= most - 1.0 {
                        *best = best.max(spaces.iter().filter(|&&space| space >= sticks_out as f64).count() as f64 / ATTEMPTS as f64);
                    }
                }
            }
        }
        Curved { gap, success: (MIN_STICK_OUT..).zip(best).filter(|(_, success)| *success > 0.0).collect() }
    }
}

// How far a wall can stick out past the side of the platforms without this attempt hitting it, if it lands
fn space_inside_curve(rules: &JumpRules, flat: &AirTime, flight: &Flight, line: &Line, from: &Rect, to: &Rect, gap: i32) -> Option<f64> {
    let half = half(rules);
    let takeoff = line.takeoff(from, half, &flight.mistakes);
    let (_, down) = flat.above_and_down(&flight.mistakes);
    if !stands_on(rules, to, line.place(takeoff, flight.at(down, rules))) {
        return None;
    }
    let (wall_x0, wall_x1) = wall_in(from, gap);
    let (near, far) = (wall_x0 as f64 - half, wall_x1 as f64 + half);
    let beside = flight.path.iter().map(|&spot| line.place(takeoff, spot)).skip_while(|spot| spot.0 <= near).take_while(|spot| spot.0 < far);
    Some(beside.map(|spot| spot.1).fold(f64::INFINITY, f64::min) - half - from.y1 as f64)
}

// Everything that the ghost can do. The first attempt of each kind has no mistakes.
struct Skills {
    straight: Vec<Flight>,
    long: Vec<Flight>,
    curved: Vec<Curved>,
}

impl Skills {
    fn new(rules: &JumpRules, mistakes: &[Mistakes], slow_edge: bool) -> Skills {
        let fly = |strafes: usize, turn: f64| -> Vec<Flight> {
            let (runway, curved) = if strafes > 1 { (LONG_RUN_UP, true) } else { (RUN_UP, false) };
            let edge = if slow_edge && strafes != 1 { SLOW_EDGE } else { EDGE };
            let attempt = |mistakes: &Mistakes| {
                let mistakes = Mistakes { early: edge + mistakes.early, ..*mistakes };
                Flight::new(rules, speed_after_run_up(rules, runway, curved, slow_edge, &mistakes), strafes, turn, mistakes)
            };
            mistakes.iter().map(attempt).collect()
        };
        let long = fly(STRAFES, LONG_TURN);
        let long_end = long[0].at(air_time(rules, -rules.duck_jump_bonus()).unwrap(), rules);
        let curve = |i: usize| SLOWEST_CURVE + (FASTEST_CURVE - SLOWEST_CURVE) * i as f64 / (CURVES - 1) as f64;
        let curves: Vec<Vec<Flight>> = (0..CURVES).map(|i| fly(1, curve(i))).collect();
        let less = if slow_edge { EDGE_FRICTION_SKILL as i32 } else { 0 };
        let gaps = (MIN_STRAFE_SKILL - less..=MAX_STRAFE_SKILL - less).step_by(STRAFE_GAP_STEP);
        Skills {
            straight: fly(0, 0.0),
            long: long.into_iter().map(|flight| flight.aimed(long_end)).collect(),
            curved: gaps.map(|gap| Curved::new(rules, &curves, gap)).collect(),
        }
    }
}

// Where the wall in front of this platform begins and ends
fn wall_in(from: &Rect, gap: i32) -> (i32, i32) {
    let near = from.x1 + (gap - STRAFE_WALL_THICKNESS) / 2;
    (near, near + STRAFE_WALL_THICKNESS)
}

struct Ghost<'a> {
    rules: &'a JumpRules,
    room: Rect,
    floor: i32,
    sky: i32,
    start: Space,
    mix: Mix,
    // The air time compared to a flat jump, for every rise from the highest one down
    time_factors: Vec<f64>,
    near_floor: Skills,
    // With edge friction
    high_up: Skills,
}

impl<'a> Ghost<'a> {
    fn new(rng: &mut dyn Rng, rules: &'a JumpRules, seg: &Segment) -> Ghost<'a> {
        let inset = WALL_THICKNESS + WALL_CLEARANCE;
        let room = Rect { x0: seg.origin.x, y0: seg.origin.y, x1: seg.origin.x + seg.size.w, y1: seg.origin.y + seg.size.h }.grown(-inset);
        let floor = seg.origin.z + WALL_THICKNESS;
        let arrival = Rect::point(seg.player_start.x, seg.player_start.y).grown(rules.player_width);
        // A flight doesn't depend on where the platforms are, so the ghost only has to make each one once
        let mistakes: Vec<Mistakes> = [Mistakes::default()].into_iter().chain((0..ATTEMPTS).map(|_| Mistakes::new(&mut *rng))).collect();
        Ghost {
            rules,
            room,
            floor,
            sky: seg.origin.z + seg.size.d - WALL_THICKNESS,
            start: Space { from: arrival, to: arrival, bottom: floor, top: floor + rules.jump_clearance() },
            mix: Mix::for_room(seg.segment_dimension),
            time_factors: (-seg.size.d..=highest_rise(rules)).rev().map(|rise| time_factor(rules, rise).unwrap()).collect(),
            near_floor: Skills::new(rules, &mistakes, false),
            high_up: Skills::new(rules, &mistakes, true),
        }
    }

    // Whether there's edge friction. The space above every block stays free, so nothing is closer below an edge than the
    // floor.
    fn is_high(&self, top: i32) -> bool {
        top - self.floor >= EDGE_FRICTION_DROP
    }

    // How much more skill than its difficulty a jump from here takes
    fn extra_skill(&self, top: i32) -> f64 {
        if self.is_high(top) { EDGE_FRICTION_SKILL } else { 0.0 }
    }

    fn skills_from(&self, top: i32) -> &Skills {
        if self.is_high(top) { &self.high_up } else { &self.near_floor }
    }

    // The kinds of jumps after the first one, which goes from the floor to a platform
    fn plan(&self, rng: &mut dyn Rng) -> Vec<Kind> {
        let mut number = |(lowest, highest): (i32, i32)| rng.range(lowest, highest);
        let (jumps, long, duck) = (number(self.mix.jumps), number(self.mix.long), number(self.mix.duck));
        let (strafe, ladder) = (number(self.mix.strafe), number(self.mix.ladder));
        let plain = jumps - 1 - long - duck - strafe - 2 * ladder;
        let counts = [(Kind::Long, long), (Kind::Duck, duck), (Kind::Strafe, strafe), (Kind::Ladder, ladder), (Kind::Plain, plain)];
        loop {
            // Every kind is spread over the whole room
            let mut dealt: Vec<(f64, Kind)> = vec![];
            for (kind, count) in counts {
                dealt.extend((0..count).map(|i| ((i as f64 + rng.next_f64()) / count as f64, kind)));
            }
            dealt.sort_by(|a, b| a.0.total_cmp(&b.0));
            let mut plan: Vec<Kind> = dealt.into_iter().map(|(_, kind)| kind).collect();
            // The second platform is the first one that can't be reached from the floor. A wall can only be on the way from
            // one of those, or you could walk around it, and a ladder starts even higher.
            if matches!(plan[0], Kind::Strafe | Kind::Ladder) || plan.windows(3).any(|kinds| kinds.iter().all(|&kind| kind == kinds[0])) {
                continue;
            }
            // Sometimes the luck puts all of a kind in one half
            let (first, second) = plan.split_at(plan.len() / 2);
            if counts.iter().any(|(kind, count)| *count > 1 && !(first.contains(kind) && second.contains(kind))) {
                continue;
            }
            let longest = plan.iter().rposition(|&kind| kind == Kind::Long).unwrap();
            plan[longest] = Kind::Longest;
            return plan;
        }
    }

    // How often the ghost should land a jump. It gets harder in waves, and every wave ends harder than the one before.
    fn target(&self, rng: &mut dyn Rng, jump: usize, jumps: usize) -> f64 {
        let waves = (jumps as f64 / JUMPS_PER_WAVE).round().max(1.0);
        let at = jump as f64 / jumps as f64 * waves;
        let later = at.floor() / (waves - 1.0).max(1.0);
        let between = |(first, last): (f64, f64), part: f64| first + (last - first) * part;
        between((between(EASY_SUCCESS, later), between(HARD_SUCCESS, later)), at.fract()) + (rng.next_f64() * 2.0 - 1.0) * SUCCESS_NOISE
    }

    fn play(&self, rng: &mut dyn Rng) -> Option<Vec<Landing>> {
        let plan = self.plan(rng);
        let mut route = vec![self.first_landing(rng, plan[0])?];
        let mut dead_ends = 0;
        // How far it got, and how often it got stuck since then
        let (mut furthest, mut stuck) = (0, 0);
        while route.len() <= plan.len() {
            let jump = route.len() - 1;
            let target = if plan[jump] == Kind::Longest { LONGEST_SUCCESS } else { self.target(rng, jump, plan.len()) };
            match self.next_landing(rng, &route, plan[jump], plan.get(jump + 1).copied(), target) {
                Some(landing) => {
                    route.push(landing);
                    if route.len() > furthest {
                        (furthest, stuck) = (route.len(), 0);
                    }
                }
                None if route.len() > 1 && dead_ends < MAX_DEAD_ENDS => {
                    // Often it's not the last platform that is in a bad place, but one before it. The longer it's stuck,
                    // the further it goes back.
                    stuck += 1;
                    let back = rng.range(1, 2 + ((stuck as f64).sqrt() / 2.0) as i32).min(route.len() as i32 - 1) as usize;
                    route.truncate(route.len() - back);
                    dead_ends += 1;
                }
                None => return None,
            }
        }
        Some(route)
    }

    fn first_landing(&self, rng: &mut dyn Rng, next: Kind) -> Option<Landing> {
        // Low enough to get onto from the floor, and high enough for the next jump to end higher up
        let height = if next.is_long() { 56 } else { rng.range(10, 14) * 4 };
        let (w, h) = platform_size(rng, Some(next));
        (0..TRIES_PER_JUMP).find_map(|_| {
            let away = |rng: &mut dyn Rng| 2 * rng.range(0, 200);
            let (x0, y0) = (self.room.x0 + away(rng), self.room.y0 + away(rng));
            let platform = Solid { area: Rect { x0, y0, x1: x0 + w, y1: y0 + h }, bottom: self.floor, top: self.floor + height };
            let above = Space { from: platform.area, to: platform.area, bottom: platform.top, top: platform.top + self.rules.jump_clearance() };
            let landing = Landing { platform, wall: None, climb: None, spaces: vec![above] };
            self.fits(&[], &landing).then_some(landing)
        })
    }

    // The place to land where the success rate is the closest to the target
    fn next_landing(&self, rng: &mut dyn Rng, route: &[Landing], kind: Kind, next: Option<Kind>, target: f64) -> Option<Landing> {
        let mut best: Option<(f64, Landing)> = None;
        let tries = if kind == Kind::Ladder { TRIES_PER_LADDER } else { TRIES_PER_JUMP };
        for _ in 0..tries {
            let from = route[route.len() - 1].platform;
            let way = Way::any(rng);
            let (w, h) = platform_size(rng, next);
            let smallest = if kind == Kind::Strafe { STRAFE_SIZE } else { MIN_SIZE };
            let size = (w.max(smallest), h.max(smallest));
            let found = match kind {
                Kind::Strafe => self.strafe_jump(rng, route, &from, way, size, target),
                Kind::Ladder => self.ladder_jump(rng, route, &from, way, size, target),
                _ => self.straight_jump(rng, route, &from, (kind, next), way, size, target),
            };
            if let Some((success, landing)) = found {
                let off = (success - target).abs();
                if best.as_ref().is_none_or(|(closest, _)| off < *closest) {
                    best = Some((off, landing));
                }
                if off <= CLOSE_ENOUGH {
                    break;
                }
            }
        }
        best.map(|(_, landing)| landing)
    }

    fn straight_jump(&self, rng: &mut dyn Rng, route: &[Landing], from: &Solid, (kind, next): (Kind, Option<Kind>), way: Way, (w, h): (i32, i32), target: f64) -> Option<(f64, Landing)> {
        let skills = self.skills_from(from.top);
        let flights = if kind.is_long() { &skills.long } else { &skills.straight };
        let area = way.rect_from_world(&from.area);
        let runway = if kind.is_long() { MIN_LONG_RUNWAY } else { MIN_RUNWAY };
        let diagonal = !kind.is_long() && area.h() >= runway && rng.chance(DIAGONAL);
        if area.w() < runway {
            return None;
        }

        let (lowest, highest) = kind.rises();
        let lowest = lowest.max(self.floor + OFF_THE_FLOOR - from.top);
        if lowest > highest {
            return None;
        }
        let wanted = self.wanted_height(route);
        let rise = if wanted == self.floor + OFF_THE_FLOOR && next.is_some_and(Kind::is_long) {
            // As low as possible, because a jump from near the floor has no edge friction and can be longer
            lowest
        } else {
            // Of two heights, the one that is closer to how high the course should be by now
            let [a, b] = [0; 2].map(|_| rng.range(lowest / RISE_STEP, highest / RISE_STEP) * RISE_STEP);
            if (from.top + b - wanted).abs() < (from.top + a - wanted).abs() { b } else { a }
        };
        let top = from.top + rise;
        if !self.good_height(top) {
            return None;
        }
        let factor = time_factor(self.rules, rise)?;

        // Straight ahead with part of the platforms next to each other, or from corner to corner
        let angle = SHARPEST + (FLATTEST - SHARPEST) * rng.next_f64();
        let heading = if diagonal { turned((1.0, 0.0), angle) } else { (1.0, 0.0) };
        let overlap = if kind.is_long() { MIN_LONG_OVERLAP } else { MIN_OVERLAP };
        let most_aside = (area.h() + h) / 2 - overlap;
        let aside = (area.y0 + area.y1 - h) / 2 + rng.range(-most_aside, most_aside);
        let hang = self.rules.player_width as f64;
        let place = |skill: f64| {
            let travel = (skill - self.extra_skill(from.top) - hang) * factor;
            let x0 = area.x1 + (hang + travel * heading.0).round() as i32;
            let y0 = if diagonal { area.y1 + (hang + travel * heading.1).round() as i32 } else { aside };
            way.rect_to_world(&Rect { x0, y0, x1: x0 + w, y1: y0 + h })
        };

        let (easiest, hardest) = kind.skills();
        let landing = |skill: f64| {
            let platform = Solid { area: place(skill), bottom: top - WALL_THICKNESS, top };
            Landing { platform, wall: None, climb: None, spaces: vec![self.space_between(from, &platform)] }
        };
        // Most places are bad for a reason that has nothing to do with the success rate
        if !self.fits(route, &landing((easiest + hardest) / 2.0)) {
            return None;
        }
        let success = |skill: i32| self.success(flights, &from.area, &place(skill as f64), rise).unwrap_or(0.0);
        let (success, skill) = closest(easiest as i32, hardest as i32, target, success);
        let landing = landing(skill as f64);
        let allowed = self.skill(from, &landing.platform.area, top).is_some_and(|skill| (easiest..=hardest).contains(&skill));
        (allowed && success > 0.0 && self.fits(route, &landing)).then_some((success, landing))
    }

    // Straight ahead, with a wall that fills the inside of the curve that the ghost flies
    fn strafe_jump(&self, rng: &mut dyn Rng, route: &[Landing], from: &Solid, way: Way, (w, h): (i32, i32), target: f64) -> Option<(f64, Landing)> {
        let area = way.rect_from_world(&from.area);
        let gaps = &self.skills_from(from.top).curved;
        let curved = &gaps[rng.range(0, gaps.len() as i32 - 1) as usize];
        // The side of the blocks where the way around is
        let edge = area.y1;
        let to = Rect { x0: area.x1 + curved.gap, y0: edge - h, x1: area.x1 + curved.gap + w, y1: edge };
        let platform = Solid { area: way.rect_to_world(&to), bottom: from.top - WALL_THICKNESS, top: from.top };
        if !self.good_height(platform.top) || !self.is_free(route, &platform) {
            return None;
        }
        // How far the wall sticks out decides how hard it is, and it can't be the same as the last time
        let last = route.iter().rev().find_map(|landing| landing.wall).map_or(-MAX_STICK_OUT, |wall| wall.sticks_out);
        let others = curved.success.iter().filter(|(sticks_out, _)| (sticks_out - last).abs() >= OTHER_STICK_OUT);
        let &(sticks_out, success) = others.min_by(|a, b| (a.1 - target).abs().total_cmp(&(b.1 - target).abs()))?;

        // On the other side it goes on for so long that nobody can get around it there
        let (wall_x0, wall_x1) = wall_in(&area, curved.gap);
        let wall = way.rect_to_world(&Rect { x0: wall_x0, y0: area.y0.min(to.y0) - STRAFE_WALL_OVERHANG, x1: wall_x1, y1: edge + sticks_out });
        let wall = Rect { x0: wall.x0.max(self.room.x0), y0: wall.y0.max(self.room.y0), x1: wall.x1.min(self.room.x1), y1: wall.y1.min(self.room.y1) };
        // Or it would look like there's a way around on both sides
        if area.y0.min(to.y0) - way.rect_from_world(&wall).y0 <= MAX_STICK_OUT {
            return None;
        }
        let wall = Wall { solid: Solid { area: wall, bottom: platform.bottom, top: self.sky }, sticks_out };

        let way_round = way.rect_to_world(&Rect { x0: area.x0, y0: edge, x1: to.x1, y1: edge + sticks_out + STRAFE_SPACE });
        if !self.room.contains(&way_round) {
            return None;
        }
        // It's already as wide as it has to be, but a space is checked for a player who sticks out on all sides
        let way_round = way_round.grown(-self.rules.player_width / 2);
        let around = Space { from: way_round, to: way_round, bottom: platform.top, top: platform.top + self.rules.jump_clearance() };
        let landing = Landing { platform, wall: Some(wall), climb: None, spaces: vec![self.space_between(from, &platform), around] };
        self.fits(route, &landing).then_some((success, landing))
    }

    // The ladder looks out over the previous platform or past it, and the ghost pushes itself off it
    fn ladder_jump(&self, rng: &mut dyn Rng, route: &[Landing], from: &Solid, way: Way, (w, h): (i32, i32), target: f64) -> Option<(f64, Landing)> {
        let area = way.rect_from_world(&from.area);
        let width = rng.range(MIN_LADDER_WIDTH / 32, MAX_LADDER_WIDTH / 32) * 32;
        let face = area.x0 - rng.range(MIN_FACE_DISTANCE / 4, MAX_FACE_DISTANCE / 4) * 4;
        let y0 = area.y1 + rng.range(-area.h() / 4, MAX_LADDER_ASIDE / 4) * 4;
        let climbable = Rect { x0: face, y0, x1: face + LADDER_THICKNESS, y1: y0 + width };
        if !difficulty(self.rules, &area, &climbable, 0).is_some_and(|number| (MIN_TO_LADDER..=MAX_TO_LADDER).contains(&number)) {
            return None;
        }

        let rise = rng.range(MIN_LADDER_RISE / 8, MAX_LADDER_RISE / 8) * 8;
        let drop = rng.range(MIN_LADDER_DROP / 8, MAX_LADDER_DROP / 8) * 8;
        let bottom = (from.top + rng.range(0, 3) * 8).max(self.floor + LADDER_OFF_THE_FLOOR);
        let top = from.top + rise;
        // It has to be low enough to grab in a normal jump
        if !self.good_height(top) || bottom > from.top + LADDER_GRAB {
            return None;
        }

        let reach = LADDER_PUSH * self.fall_time((drop + self.rules.duck_jump_bonus()) as f64) + self.rules.player_width as f64;
        let aside = rng.range(-h / 8, h / 8) * 2;
        let place = |gap: i32| {
            let y0 = climbable.y0 + (width - h) / 2 + aside;
            Rect { x0: face + gap, y0, x1: face + gap + w, y1: y0 + h }
        };
        // Within the limits, also when it's measured from the front of the climbable part
        let easiest = (reach * EASIEST_LADDER).ceil() as i32 + LADDER_THICKNESS;
        let hardest = (reach * HARDEST_LADDER).floor() as i32;
        if easiest > hardest || !self.is_free(route, &Solid { area: way.rect_to_world(&place(easiest)), bottom: top - WALL_THICKNESS, top }) {
            return None;
        }
        let (success, gap) = closest(easiest, hardest, target, |gap| self.ladder_success(&climbable, &place(gap), drop).unwrap_or(0.0));
        if success == 0.0 {
            return None;
        }

        let platform = Solid { area: way.rect_to_world(&place(gap)), bottom: top - WALL_THICKNESS, top };
        let block = Rect { x0: face - LADDER_DEPTH, x1: face, ..climbable };
        let block = Solid { area: way.rect_to_world(&block), bottom, top: top + drop };
        let climbable = way.rect_to_world(&climbable);
        let head = block.top + self.rules.player_height;
        if head > self.sky || block.top > self.floor + HIGHEST_LADDER {
            return None;
        }

        let to_ladder = Space { from: from.area, to: climbable, bottom: from.top, top: from.top + self.rules.jump_clearance() };
        let climbing = Space { from: climbable, to: climbable, bottom: from.top, top: head };
        let flying = Space { from: climbable, to: platform.area, bottom: top, top: head.max(top + self.rules.jump_clearance()) };
        if self.blocks(&platform, &to_ladder) || self.blocks(&platform, &climbing) {
            return None;
        }
        let climb = Climb { block, climbable, way };
        let landing = Landing { platform, wall: None, climb: Some(climb), spaces: vec![to_ladder, climbing, flying] };
        self.fits(route, &landing).then_some((success, landing))
    }

    // The part of the attempts that lands, or nothing if it doesn't even work without mistakes
    fn success(&self, flights: &[Flight], from: &Rect, to: &Rect, rise: i32) -> Option<f64> {
        let line = Line::between(from, to, half(self.rules))?;
        let air_time = AirTime::new(self.rules, rise)?;
        let lands = |flight: &Flight, to: &Rect| {
            let takeoff = line.takeoff(from, half(self.rules), &flight.mistakes);
            let spot = |time: f64| line.place(takeoff, flight.at(time, self.rules));
            // It hits the side of the platform if it's there before it's high enough
            let (above, down) = air_time.above_and_down(&flight.mistakes);
            stands_on(self.rules, to, spot(down)) && !stands_on(self.rules, to, spot(above))
        };
        lands(&flights[0], &to.grown(-SURE_LANDING)).then(|| share(&flights[1..], |flight| lands(flight, to)))
    }

    // `climbable` and `to` are seen from the ladder, so straight ahead is +x
    fn ladder_success(&self, climbable: &Rect, to: &Rect, drop: i32) -> Option<f64> {
        let lands = |mistakes: &Mistakes, to: &Rect| {
            let fall = (drop as f64 - mistakes.below_top - LADDER_TICK).max(0.0);
            let standing = self.fall_time(fall);
            let ducks = mistakes.late_duck < DUCK_LEAD;
            let time = if ducks { self.fall_time(fall + self.rules.duck_jump_bonus() as f64) } else { standing };
            let ahead = climbable.x0 as f64 + half(self.rules) + LADDER_PUSH * time;
            let aside = climbable.centre().1 + mistakes.lane + LADDER_PUSH * time * mistakes.aim;
            stands_on(self.rules, to, (ahead, aside))
        };
        lands(&Mistakes::default(), &to.grown(-SURE_LANDING)).then(|| share(&self.near_floor.straight[1..], |flight| lands(&flight.mistakes, to)))
    }

    fn fall_time(&self, height: f64) -> f64 {
        (2.0 * height / self.rules.gravity).sqrt()
    }

    // The course stays low at first and then climbs, because a platform can be reached from every higher one near it. On
    // the way up it goes down a few times.
    fn wanted_height(&self, route: &[Landing]) -> i32 {
        let progress = (route.len() as f64 / self.mix.jumps.0 as f64).min(1.0);
        let climbed = ((progress - LOW_PART) / (1.0 - LOW_PART)).max(0.0);
        let line = (LAST_HEIGHT - OFF_THE_FLOOR) as f64 * climbed;
        let wave = (route.len() as f64 / JUMPS_PER_SWING).fract();
        let swing = if climbed > 0.0 { SWING * (1.0 - 4.0 * (wave - 0.5).abs()) } else { 0.0 };
        self.floor + OFF_THE_FLOOR + (line + swing).max(0.0) as i32
    }

    fn good_height(&self, top: i32) -> bool {
        let highest = (self.floor + HIGHEST).min(self.sky - self.rules.jump_clearance());
        (self.floor + OFF_THE_FLOOR..=highest).contains(&top)
    }

    fn space_between(&self, from: &Solid, to: &Solid) -> Space {
        Space { from: from.area, to: to.area, bottom: from.top.min(to.top), top: from.top.max(to.top) + self.rules.jump_clearance() }
    }

    fn blocks(&self, solid: &Solid, space: &Space) -> bool {
        solid.top > space.bottom && solid.bottom < space.top && sweep_hits(&space.from, &space.to, &solid.area.grown(self.rules.player_width))
    }

    // Whether a platform can be here, apart from the way to it
    fn is_free(&self, route: &[Landing], platform: &Solid) -> bool {
        self.room.contains(&platform.area)
            && !self.blocks(platform, &self.start)
            && route.iter().flat_map(|landing| &landing.spaces).all(|space| !self.blocks(platform, space))
            && self.no_shortcuts_to(route, platform)
    }

    // Only the last platform can be close enough to jump from
    fn no_shortcuts_to(&self, route: &[Landing], platform: &Solid) -> bool {
        let earlier = &route[..route.len().max(1) - 1];
        !earlier.iter().any(|landing| self.reaches(&landing.platform, &platform.area, platform.top))
            && !route.iter().filter_map(|landing| landing.climb).any(|climb| self.ladder_reaches(&climb, &platform.area, platform.top))
    }

    // How hard a jump is, as the length of a flat one without edge friction
    fn skill(&self, from: &Solid, to: &Rect, top: i32) -> Option<f64> {
        Some(difficulty(self.rules, &from.area, to, top - from.top)? + self.extra_skill(from.top))
    }

    // The same as whether that's low enough, but faster
    fn reaches(&self, from: &Solid, to: &Rect, top: i32) -> bool {
        let below_highest = highest_rise(self.rules) - (top - from.top);
        let Some(factor) = usize::try_from(below_highest).ok().and_then(|i| self.time_factors.get(i)) else { return false };
        let furthest = (REACHABLE - self.extra_skill(from.top) - self.rules.player_width as f64) * factor;
        travel_squared(self.rules, &from.area, to) <= furthest * furthest + 0.001
    }

    // Also for someone who strafes without any mistakes
    fn ladder_reaches(&self, climb: &Climb, to: &Rect, top: i32) -> bool {
        let fall = climb.block.top - top + self.rules.duck_jump_bonus();
        if fall <= 0 || climb.way.rect_from_world(to).x1 <= climb.way.rect_from_world(&climb.climbable).x0 {
            return false;
        }
        // Rounded up to a whole tick
        let time = self.fall_time(fall as f64) + 1.0 / self.rules.tick_rate;
        let push = (self.rules.air_accelerate * self.rules.max_speed / self.rules.tick_rate).min(self.rules.air_max_wish_speed);
        let gain = (2.0 * self.rules.air_max_wish_speed - push) * push * time * self.rules.tick_rate;
        let speed = (LADDER_PUSH * LADDER_PUSH + gain / 2.0).sqrt();
        travel(self.rules, &climb.climbable, to) <= speed * time
    }

    fn fits(&self, route: &[Landing], new: &Landing) -> bool {
        let solids = |landing: &Landing| {
            let climb = landing.climb.map(|climb| Solid { top: self.sky, ..climb.block });
            [Some(landing.platform), landing.wall.map(|wall| wall.solid), climb].into_iter().flatten()
        };
        let earlier = &route[..route.len().max(1) - 1];

        self.is_free(route, &new.platform)
            && solids(new).all(|solid| {
                self.room.contains(&solid.area)
                    && !self.blocks(&solid, &self.start)
                    && route.iter().flat_map(|landing| &landing.spaces).all(|space| !self.blocks(&solid, space))
                    && route.iter().flat_map(solids).all(|other| {
                        solid.bottom >= other.top || solid.top <= other.bottom || solid.area.gap(&other.area) >= BLOCK_CLEARANCE as f64
                    })
            })
            // The platform that a jump starts from can be higher than the one it goes to, so that one doesn't count
            && new.spaces.iter().all(|space| {
                let last = route.last().into_iter().flat_map(solids).skip(1);
                !earlier.iter().flat_map(solids).chain(last).any(|solid| self.blocks(&solid, space))
            })
            && new.climb.is_none_or(|climb| {
                // You already hold on to a ladder when your head is next to it
                let lowest = climb.block.bottom - self.rules.player_height;
                !earlier.iter().any(|landing| self.reaches(&landing.platform, &climb.climbable, lowest))
                    && !route.iter().filter_map(|landing| landing.climb).any(|other| self.ladder_reaches(&other, &climb.climbable, lowest))
            })
    }

    // High enough to not get over it. If there's a platform or a ladder that you could get onto it from, it goes up to
    // the sky.
    fn wall_top(&self, route: &[Landing], walled: usize) -> i32 {
        let Some(wall) = route[walled].wall else { return self.sky };
        let top = route[walled].platform.top + STRAFE_WALL_HEIGHT;
        let on_top = route.iter().any(|landing| {
            self.reaches(&landing.platform, &wall.solid.area, top) || landing.climb.is_some_and(|climb| self.ladder_reaches(&climb, &wall.solid.area, top))
        });
        if on_top { self.sky } else { top.min(self.sky) }
    }
}

// Which of these numbers has the success rate that is the closest to the target. It falls when the number goes up.
fn closest(mut low: i32, mut high: i32, target: f64, success: impl Fn(i32) -> f64) -> (f64, i32) {
    let (mut at_low, mut at_high) = (success(low), success(high));
    while high - low > 1 {
        let middle = (low + high) / 2;
        let at_middle = success(middle);
        if at_middle >= target { (low, at_low) = (middle, at_middle) } else { (high, at_high) = (middle, at_middle) }
    }
    if at_low - target <= target - at_high || at_high == 0.0 { (at_low, low) } else { (at_high, high) }
}

fn share(flights: &[Flight], lands: impl Fn(&Flight) -> bool) -> f64 {
    flights.iter().filter(|flight| lands(flight)).count() as f64 / flights.len() as f64
}

// Depends on the next jump, because some need a longer run-up
fn platform_size(rng: &mut dyn Rng, next: Option<Kind>) -> (i32, i32) {
    let mut side = |min: i32, max: i32| rng.range(min / 16, max / 16) * 16;
    match next {
        Some(Kind::Long | Kind::Longest) => {
            let (long, short) = (side(MIN_LONG_RUNWAY, 128), side(64, 112));
            if rng.chance(0.5) { (long, short) } else { (short, long) }
        }
        Some(Kind::Strafe) => (side(STRAFE_SIZE, 80), side(STRAFE_SIZE, 80)),
        Some(_) => (side(MIN_SIZE, 80), side(MIN_SIZE, 80)),
        // The teleporter to the next room stands on the last one
        None => (side(64, 96), side(64, 96)),
    }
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
    const HEIGHT: i32 = 72;
    // The height of a player who jumps
    const CLEAR: i32 = 117;
    const TICK: f64 = 0.01;

    // A room, as it is in the finished map
    struct Room {
        name: String,
        length: Length,
        segment: Segment,
        solids: Vec<Solid>,
        exit: Point,
        jumps: Vec<Jump>,
    }

    #[derive(Debug, Clone, Copy, PartialEq)]
    enum What {
        First,
        Plain,
        Long,
        Duck,
        Strafe,
        ToLadder,
        FromLadder,
    }

    #[derive(Debug, Clone, Copy)]
    struct Jump {
        what: What,
        from: Solid,
        to: Solid,
        // Only for strafe jumps
        wall: Option<Solid>,
        // Only for jumps to and from a ladder, away from the wall it's on
        facing: Option<Direction>,
        difficulty: f64,
        // Only for jumps with a run-up. How far you fall past the edge.
        drop: i32,
        // The difficulty, with edge friction
        skill: f64,
    }

    impl Jump {
        fn rise(&self) -> i32 {
            self.to.top - self.from.top
        }
    }

    fn generate(length: Length, seed: u64) -> (Segment, MapIL, Point) {
        let settings = InputSettings::new(GameType::CS16, MapType::Simple, 0, 1, 1 << InputFlags::EmbedTextures as u32).unwrap();
        let mut map_il = MapIL::default();
        let segment = MapGenerator::new(settings, seed, String::new())
            .generate_segment(&mut map_il, SegmentPoint { x: -3, y: -1, z: -2 }, GhostGenerator.room(GameType::CS16, length), 0);
        let mut ctx = JumpContext {
            rng: &mut SplitMix64::new(seed),
            map_il: &mut map_il,
            jump_rules: &JumpRules::cs16(),
            map_rules: &MapRules::cs16(),
            segments: &mut vec![],
            segment_index: 0,
        };
        let exit = GhostGenerator.generate_jumps(&mut ctx, segment).unwrap_or_else(|e| panic!("{length:?}, seed {seed}: {e}")).convert(segment);
        (segment, map_il, exit)
    }

    fn solid(block: &Block) -> Solid {
        let (origin, top) = (block.origin, block.origin + block.size);
        Solid { area: Rect { x0: origin.x, y0: origin.y, x1: top.x, y1: top.y }, bottom: origin.z, top: top.z }
    }

    fn read_room(length: Length, seed: u64) -> Room {
        let (segment, map_il, exit) = generate(length, seed);
        Room { name: format!("{length:?}, seed {seed}"), length, segment, solids: solids(&map_il, "0"), exit, jumps: read_jumps(&map_il, "0") }
    }

    fn solids(map_il: &MapIL, group_id: &str) -> Vec<Solid> {
        let ladders = map_il.ladders.iter().map(|ladder| &ladder.block);
        map_il.blocks.iter().chain(&map_il.jump_blocks).chain(ladders).filter(|block| block.group_id == group_id).map(solid).collect()
    }

    // The jumps are in the order of the blocks, and what's between two platforms also comes between them there
    fn read_jumps(map_il: &MapIL, group_id: &str) -> Vec<Jump> {
        let mut jumps: Vec<Jump> = vec![];
        let solids = solids(map_il, group_id);
        let in_room = |block: &&Block| block.group_id == group_id;
        let mut from = solid(map_il.blocks.iter().find(in_room).unwrap());
        let sky = solid(map_il.blocks.iter().filter(in_room).nth(1).unwrap());
        let (mut wall, mut facing) = (None, None);
        for block in map_il.jump_blocks.iter().filter(in_room) {
            let here = solid(block);
            if block.block_type == BlockType::Jump {
                let rise = here.top - from.top;
                let (what, difficulty) = if jumps.is_empty() {
                    (What::First, 0.0)
                } else if facing.is_some() {
                    let gap = apart(&from.area, &here.area).iter().sum::<f64>() + LADDER_THICKNESS as f64;
                    (What::FromLadder, gap / (270.0 * (2.0 * (-rise + 18) as f64 / 800.0).sqrt() + 32.0))
                } else {
                    let number = flat_equivalent(&from.area, &here.area, rise).expect("the next platform is too high");
                    let what = if wall.is_some() { What::Strafe } else if rise >= 48 { What::Duck } else { What::Plain };
                    (what, number)
                };
                let drop = if matches!(what, What::First | What::FromLadder) { 0 } else { drop_past_edge(&solids, &from, &here.area) };
                let what = if what == What::Plain && difficulty + edge_friction(drop) >= 215.0 { What::Long } else { what };
                jumps.push(Jump { what, from, to: here, wall, facing, difficulty, drop, skill: difficulty + edge_friction(drop) });
                (from, wall, facing) = (here, None, None);
            } else if let Some(ladder) = map_il.ladders.iter().find(|ladder| in_room(&&ladder.block) && solid(&ladder.block).area == here.area) {
                let to = solid(&ladder.climbable());
                facing = Some(ladder.direction);
                assert_eq!((to.top, here.top), (here.bottom, sky.bottom), "the ladder should go on up to the sky");
                jumps.push(Jump { what: What::ToLadder, from, to, wall: None, facing, difficulty: flat_equivalent(&from.area, &to.area, 0).unwrap(), drop: 0, skill: 0.0 });
                from = to;
            } else {
                assert!(wall.replace(here).is_none(), "two walls in one jump");
            }
        }
        jumps
    }

    // From the edge that a jump starts from to the highest surface in the 32 units past it. If that's only next to a part
    // of the edge, the rest counts, because the player picks where to run.
    fn drop_past_edge(solids: &[Solid], from: &Solid, to: &Rect) -> i32 {
        let area = from.area;
        let mut strips = vec![];
        if to.x0 > area.x1 { strips.push(Rect { x0: area.x1, x1: area.x1 + 32, ..area }) }
        if to.x1 < area.x0 { strips.push(Rect { x0: area.x0 - 32, x1: area.x0, ..area }) }
        if to.y0 > area.y1 { strips.push(Rect { y0: area.y1, y1: area.y1 + 32, ..area }) }
        if to.y1 < area.y0 { strips.push(Rect { y0: area.y0 - 32, y1: area.y0, ..area }) }
        let parts = strips.iter().flat_map(|strip| {
            let along_y = strip.w() == 32 && (strip.x0 == area.x1 || strip.x1 == area.x0);
            (0..if along_y { strip.h() } else { strip.w() }).map(move |at| {
                if along_y { Rect { y0: strip.y0 + at, y1: strip.y0 + at + 1, ..*strip } } else { Rect { x0: strip.x0 + at, x1: strip.x0 + at + 1, ..*strip } }
            })
        });
        let near: Vec<&Solid> = solids.iter().filter(|solid| solid.top <= from.top && solid.area.gap(&area) < 32.0).collect();
        let below = |part: Rect| near.iter().filter(|solid| {
            solid.area.x0 < part.x1 && part.x0 < solid.area.x1 && solid.area.y0 < part.y1 && part.y0 < solid.area.y1
        }).map(|solid| from.top - solid.top).min().unwrap();
        parts.map(below).max().unwrap_or(0)
    }

    fn edge_friction(drop: i32) -> f64 {
        if drop >= 70 { 10.0 } else { 0.0 }
    }

    // Made once for all the tests, because it's the slow part
    static ROOMS_TO_TEST: LazyLock<Vec<Room>> = LazyLock::new(|| {
        const PARTS: u64 = 6;
        let make = |part: u64| (part..SEEDS).step_by(PARTS as usize).flat_map(|seed| Length::ALL.map(|length| read_room(length, seed))).collect::<Vec<Room>>();
        std::thread::scope(|scope| {
            let parts: Vec<_> = (0..PARTS).map(|part| scope.spawn(move || make(part))).collect();
            parts.into_iter().flat_map(|part| part.join().unwrap()).collect()
        })
    });

    fn every_jump(check: impl Fn(&Room, usize, &Jump) + Sync) {
        let check = &check;
        std::thread::scope(|scope| {
            for rooms in ROOMS_TO_TEST.chunks(ROOMS_TO_TEST.len().div_ceil(4)) {
                scope.spawn(move || {
                    for room in rooms {
                        room.jumps.iter().enumerate().for_each(|(i, jump)| check(room, i, jump));
                    }
                });
            }
        });
    }

    // From edge to edge, on both axes
    fn apart(a: &Rect, b: &Rect) -> [f64; 2] {
        [(b.x0 - a.x1).max(a.x0 - b.x1).max(0) as f64, (b.y0 - a.y1).max(a.y0 - b.y1).max(0) as f64]
    }

    // Turned so that a strafe jump goes towards +x, and the way around its wall is on the +y side
    fn wall_way(jump: &Jump) -> Option<(Way, [Rect; 3])> {
        let wall = jump.wall?;
        (0..8).map(|way| (Way(way), [jump.from.area, jump.to.area, wall.area].map(|area| Way(way).rect_from_world(&area))))
            .find(|(_, [from, to, wall])| to.x0 > from.x1 && (8..=24).contains(&(wall.y1 - from.y1.max(to.y1))))
    }

    fn flat_equivalent(a: &Rect, b: &Rect, rise: i32) -> Option<f64> {
        let [dx, dy] = apart(a, b).map(|gap| (gap - 32.0).max(0.0));
        let air_time = |rise: i32| (268.328 + (72000.0 - 1600.0 * (rise - 18) as f64).sqrt()) / 800.0;
        (rise <= 63).then(|| 32.0 + dx.hypot(dy) * air_time(0) / air_time(rise))
    }

    fn count(room: &Room, what: What) -> usize {
        room.jumps.iter().filter(|jump| jump.what == what).count()
    }

    #[test]
    fn a_higher_platform_makes_a_jump_harder() {
        let from = Rect { x0: 0, y0: 0, x1: 96, y1: 64 };
        for (gap, rise) in [(230, 0), (254, -32), (215, 16), (198, 32), (158, 56)] {
            let to = Rect { x0: 96 + gap, y0: 0, x1: 160 + gap, y1: 64 };
            let number = flat_equivalent(&from, &to, rise).unwrap();
            assert!((number - 230.0).abs() < 1.0, "{gap} at {rise} is {number}");
            assert!((number - difficulty(&JumpRules::cs16(), &from, &to, rise).unwrap()).abs() < 0.01);
        }
        assert_eq!(difficulty(&JumpRules::cs16(), &from, &from, 64), None);
    }

    #[test]
    fn every_room_has_every_kind_of_jump() {
        for room in ROOMS_TO_TEST.iter() {
            let (jumps, long, duck, strafe, ladder) = match room.length {
                Length::Min => (18..=22, 3, 2, 2, 1),
                Length::Medium => (31..=36, 6, 4, 3, 2),
                Length::Long => (48..=56, 9, 6, 6, 3),
                Length::Max => (70..=80, 13, 9, 8, 4),
            };
            assert!(jumps.contains(&room.jumps.len()), "{}: {} jumps", room.name, room.jumps.len());
            for (what, least) in [(What::Long, long), (What::Duck, duck), (What::Strafe, strafe), (What::ToLadder, ladder), (What::FromLadder, ladder)] {
                assert!(count(room, what) >= least, "{}: {} times {what:?}", room.name, count(room, what));
                // A ladder counts once here
                let jumps: Vec<&Jump> = room.jumps[1..].iter().filter(|jump| jump.what != What::ToLadder || what == What::ToLadder).collect();
                let jumps: Vec<&Jump> = jumps.into_iter().filter(|jump| jump.what != What::FromLadder || what != What::ToLadder).collect();
                let (first, second) = jumps.split_at(jumps.len() / 2);
                let has = |half: &[&Jump]| half.iter().any(|jump| jump.what == what);
                assert!(least == 1 || has(first) && has(second), "{}: {what:?} is only in one half", room.name);
            }
            assert!(!room.jumps.windows(3).any(|jumps| jumps.iter().all(|jump| jump.what == jumps[0].what)), "{}", room.name);
        }
    }

    #[test]
    fn every_jump_is_as_hard_as_it_should_be() {
        every_jump(|room, i, jump| {
            let hardness = match jump.what {
                What::First => return,
                What::Plain => 160.0..=215.0,
                What::Long => 215.0..=240.0,
                What::Duck => 170.0..=215.0,
                What::Strafe => 144.0..=176.0,
                What::ToLadder => 100.0..=190.0,
                What::FromLadder => 0.78..=0.88,
            };
            let hard = if matches!(jump.what, What::ToLadder | What::FromLadder) { jump.difficulty } else { jump.skill };
            assert!(hardness.contains(&hard), "{}: jump {i} is {jump:?}", room.name);
            assert!(jump.what != What::Duck || jump.rise() <= 60, "{}: jump {i} is {jump:?}", room.name);
        });
        for room in ROOMS_TO_TEST.iter() {
            let hardest = |over: f64| room.jumps.iter().filter(|jump| jump.what == What::Long && jump.skill >= over).count();
            assert!(hardest(225.0) >= 1 && hardest(235.001) <= 1, "{}", room.name);
        }
    }

    #[test]
    fn long_jumps_go_straight() {
        let from_low = std::sync::atomic::AtomicUsize::new(0);
        every_jump(|room, i, jump| {
            if jump.what == What::Long {
                let (from, to) = (jump.from.area, jump.to.area);
                let along = [(from.x0, from.x1, to.x0, to.x1), (from.y0, from.y1, to.y0, to.y1)].map(|(a0, a1, b0, b1)| a1.min(b1) - a0.max(b0));
                assert!(along.iter().filter(|&&overlap| overlap < 0).count() == 1 && along[0].max(along[1]) >= 32, "{}: jump {i} is {jump:?}", room.name);
                from_low.fetch_add((jump.drop < 70) as usize, std::sync::atomic::Ordering::Relaxed);
            }
        });
        // Some of them start near the floor, without edge friction
        assert!(from_low.into_inner() > ROOMS_TO_TEST.len());
    }

    #[test]
    fn walls_stick_out_differently() {
        for room in ROOMS_TO_TEST.iter() {
            let sticks_out: Vec<i32> = room.jumps.iter().filter_map(wall_way).map(|(_, [from, _, wall])| wall.y1 - from.y1).collect();
            assert!(sticks_out.windows(2).all(|two| (two[0] - two[1]).abs() >= 3), "{}: {sticks_out:?}", room.name);
        }
    }

    #[test]
    fn a_fall_is_not_deadly() {
        every_jump(|room, i, jump| {
            let highest = if jump.what == What::ToLadder { 650 } else { 550 };
            assert!(jump.to.top - room.jumps[0].from.top <= highest, "{}: jump {i}", room.name);
        });
    }

    #[test]
    fn platforms_are_big_enough() {
        every_jump(|room, i, jump| {
            let (from, to) = (jump.from.area, jump.to.area);
            if jump.what != What::ToLadder {
                assert!(to.w() >= 32 && to.h() >= 32, "{}: jump {i}", room.name);
            }
            if jump.what == What::Long {
                let [dx, dy] = apart(&from, &to);
                assert!(dx == 0.0 || from.w() >= 96, "{}: jump {i} is {jump:?}", room.name);
                assert!(dy == 0.0 || from.h() >= 96, "{}: jump {i} is {jump:?}", room.name);
                assert!(to.w() >= 48 && to.h() >= 48, "{}: jump {i}", room.name);
            }
            if matches!(jump.what, What::FromLadder | What::ToLadder) {
                let ladder = if jump.what == What::ToLadder { to } else { from };
                assert!(ladder.w().max(ladder.h()) >= 64 && ladder.w().min(ladder.h()) == LADDER_THICKNESS);
            }
        });
        for room in ROOMS_TO_TEST.iter() {
            let last = room.jumps[room.jumps.len() - 1].to;
            let trigger = Rect::point(room.exit.x, room.exit.y).grown(24);
            assert!(last.area.w() >= 64 && last.area.h() >= 64 && last.area.contains(&trigger) && room.exit.z == last.top, "{}", room.name);
        }
    }

    #[test]
    fn landings_do_not_hurt() {
        every_jump(|room, i, jump| match jump.what {
            What::ToLadder => {}
            What::FromLadder => assert!((64..=128).contains(&-jump.rise()), "{}: jump {i}", room.name),
            _ => assert!(jump.rise() >= -96, "{}: jump {i}", room.name),
        });
    }

    #[test]
    fn walls_have_only_one_way_around() {
        every_jump(|room, i, jump| {
            let Some(wall) = jump.wall else { return };
            let (way, [from, to, area]) = wall_way(jump).unwrap_or_else(|| panic!("{}: jump {i} is {jump:?}", room.name));
            assert!((8..=24).contains(&(area.y1 - from.y1)) && (8..=24).contains(&(area.y1 - to.y1)));
            let less = edge_friction(jump.drop) as i32;
            assert!((144 - less..=176 - less).contains(&(to.x0 - from.x1)) && jump.rise() == 0);
            assert!(area.x0 >= from.x1 + 16 && area.x1 <= to.x0 - 16);
            assert!(wall.top >= jump.to.top + 112 && wall.bottom <= jump.to.top - 32);

            // On the other side it's too far, or there's no space between the wall and the side of the room
            let inside = way.rect_from_world(&inside_of(room));
            let around = 2.0 * ((from.y0.min(to.y0) - area.y0) as f64).hypot((area.x0 - from.x1 - 16) as f64);
            assert!(around + 32.0 > 250.0 || area.y0 - inside.y0 < PLAYER, "{}: jump {i} is {jump:?}", room.name);

            let free = Rect { x0: from.x0, y0: area.y1, x1: to.x1, y1: area.y1 + 64 };
            assert!(inside.contains(&free), "{}: there's no space for jump {i}", room.name);
            let free = Solid { area: way.rect_to_world(&free), bottom: jump.to.top, top: jump.to.top + CLEAR };
            assert!(!room.solids.iter().any(|solid| overlap(solid, &free)), "{}: something is in the way of jump {i}", room.name);
        });
    }

    #[test]
    fn nobody_can_stand_on_a_wall_or_a_ladder() {
        for room in ROOMS_TO_TEST.iter() {
            let sky = room.segment.origin.z + room.segment.size.d - WALL_THICKNESS;
            for wall in room.jumps.iter().filter_map(|jump| jump.wall).filter(|wall| wall.top != sky) {
                for jump in &room.jumps {
                    assert!(jump.what == What::ToLadder || !in_reach(room, &jump.to, &wall.area, wall.top), "{}: {wall:?} from {jump:?}", room.name);
                    assert!(jump.what != What::ToLadder || !in_reach_of_ladder(jump, &wall.area, wall.top), "{}: {wall:?} from {jump:?}", room.name);
                }
            }
        }
    }

    fn in_reach(room: &Room, from: &Solid, to: &Rect, top: i32) -> bool {
        flat_equivalent(&from.area, to, top - from.top).is_some_and(|number| {
            number <= 240.0 || number <= 250.0 && edge_friction(drop_past_edge(&room.solids, from, to)) == 0.0
        })
    }

    // By pushing yourself off it and strafing without a single mistake
    fn in_reach_of_ladder(to_ladder: &Jump, to: &Rect, top: i32) -> bool {
        let (ladder, fall) = (to_ladder.to, to_ladder.to.top - top + 18);
        let behind = match to_ladder.facing.unwrap() {
            Direction::East => to.x1 <= ladder.area.x0,
            Direction::West => to.x0 >= ladder.area.x1,
            Direction::North => to.y1 <= ladder.area.y0,
            _ => to.y0 >= ladder.area.y1,
        };
        let ticks = (2.0 * fall.max(0) as f64 / 800.0).sqrt() / TICK;
        let furthest: f64 = (0..=ticks as i32).map(|tick| (270.0 * 270.0 + 875.0 * tick as f64).sqrt() * TICK).sum();
        let [dx, dy] = apart(&ladder.area, to).map(|gap| (gap - 32.0).max(0.0));
        fall > 0 && !behind && dx.hypot(dy) <= furthest
    }

    #[test]
    fn no_jump_can_be_skipped() {
        for room in ROOMS_TO_TEST.iter() {
            let floor = room.jumps[0].from.top;
            // Where every jump ends, which is a ladder or a platform
            for (i, jump) in room.jumps.iter().enumerate() {
                for (k, later) in room.jumps.iter().enumerate().skip(i + 1) {
                    let next = k == i + 1;
                    let (on_ladder, to_ladder) = (jump.what == What::ToLadder, later.what == What::ToLadder);
                    // Your head only has to be next to a ladder to grab it
                    let low = if to_ladder { later.to.bottom - HEIGHT } else { later.to.top };
                    let skips = if on_ladder {
                        in_reach_of_ladder(jump, &later.to.area, low)
                    } else {
                        in_reach(room, &jump.to, &later.to.area, low)
                    };
                    assert!(next || !skips, "{}: jump {k} is possible right after jump {i}, {jump:?} {later:?}", room.name);
                }
                match jump.what {
                    What::First => {}
                    What::ToLadder => assert!(jump.to.bottom - floor >= 128, "{}: jump {i}", room.name),
                    _ => assert!(jump.to.top - floor > 64, "{}: jump {i}", room.name),
                }
            }
            assert!((32..=60).contains(&(room.jumps[0].to.top - floor)), "{}", room.name);
        }
    }

    fn overlap(a: &Solid, b: &Solid) -> bool {
        a.area.x0 < b.area.x1 && b.area.x0 < a.area.x1 && a.area.y0 < b.area.y1 && b.area.y0 < a.area.y1 && a.bottom < b.top && b.bottom < a.top
    }

    fn inside_of(room: &Room) -> Rect {
        let Segment { origin, size, .. } = room.segment;
        Rect { x0: origin.x, y0: origin.y, x1: origin.x + size.w, y1: origin.y + size.h }.grown(-WALL_THICKNESS)
    }

    #[test]
    fn blocks_are_inside_the_room_and_apart() {
        for room in ROOMS_TO_TEST.iter() {
            for (i, a) in room.solids.iter().enumerate() {
                assert!(!room.solids[..i].iter().any(|b| overlap(a, b)), "{}: {a:?} overlaps something", room.name);
                // The first six are the room itself
                if i >= 6 {
                    let Segment { origin, size, .. } = room.segment;
                    assert!(inside_of(room).grown(-1).contains(&a.area) && a.bottom >= origin.z + 32 && a.top <= origin.z + size.d - 32, "{}: {a:?}", room.name);
                }
            }
            let start = GhostGenerator.start(room.segment);
            let arrival = Rect::point(start.0.x, start.0.y).grown(start.1 / 2);
            let arrival = Solid { area: arrival, bottom: room.jumps[0].from.top, top: room.jumps[0].from.top + CLEAR };
            assert!(!room.solids.iter().any(|solid| overlap(solid, &arrival)), "{}: something is where the player arrives", room.name);
        }
    }

    // Straight lines from everywhere on one platform to everywhere on the next one, for a player who can stand over the
    // edges with half their width
    fn sweep(room: &Room, (a, b): (&Rect, &Rect), bottom: i32, top: i32, ignore: &[Solid]) -> Option<Solid> {
        let spots = |area: &Rect| -> Vec<Spot> {
            let along = |low: i32, high: i32| [0.0, 0.25, 0.5, 0.75, 1.0].map(|part| low as f64 - 15.5 + (high - low + 31) as f64 * part);
            let inside = inside_of(room).grown(-PLAYER / 2);
            let fits = |&(x, y): &Spot| (inside.x0 as f64..=inside.x1 as f64).contains(&x) && (inside.y0 as f64..=inside.y1 as f64).contains(&y);
            along(area.x0, area.x1).into_iter().flat_map(|x| along(area.y0, area.y1).map(|y| (x, y))).filter(fits).collect()
        };
        let around = Rect { x0: a.x0.min(b.x0), y0: a.y0.min(b.y0), x1: a.x1.max(b.x1), y1: a.y1.max(b.y1) }.grown(PLAYER);
        let near = |solid: &Solid| solid.area.gap(&around) == 0.0 && solid.bottom < top && solid.top > bottom && !ignore.iter().any(|other| other.area == solid.area && other.top >= solid.top);
        let (starts, ends) = (spots(a), spots(b));
        room.solids.iter().copied().filter(near).find(|solid| {
            let blocked = |(x, y): Spot| x + 16.0 > solid.area.x0 as f64 && x - 16.0 < solid.area.x1 as f64 && y + 16.0 > solid.area.y0 as f64 && y - 16.0 < solid.area.y1 as f64;
            let line = |s: Spot, e: Spot| (0..=24).any(|step| {
                let part = step as f64 / 24.0;
                blocked((s.0 + (e.0 - s.0) * part, s.1 + (e.1 - s.1) * part))
            });
            starts.iter().any(|&start| ends.iter().any(|&end| line(start, end)))
        })
    }

    #[test]
    fn nothing_is_in_the_way() {
        every_jump(|room, i, jump| {
            let (from, to) = (jump.from, jump.to);
            let above = |solid: &Solid| sweep(room, (&solid.area, &solid.area), solid.top, solid.top + CLEAR, &[]);
            let found = match jump.what {
                What::First => above(&to),
                What::ToLadder => {
                    // The climbable part is on the side of this
                    let behind = room.solids.iter().filter(|solid| solid.area.gap(&to.area) == 0.0).copied().collect::<Vec<Solid>>();
                    let ignore: Vec<Solid> = behind.into_iter().filter(|solid| solid.area.w().min(solid.area.h()) == LADDER_DEPTH && solid.top >= to.top).chain([from]).collect();
                    sweep(room, (&from.area, &to.area), from.top, from.top + CLEAR, &ignore)
                        .or_else(|| sweep(room, (&to.area, &to.area), from.top, to.top + HEIGHT, &ignore))
                        .or_else(|| {
                            let landing = room.jumps[i + 1].to;
                            let ignore: Vec<Solid> = ignore.into_iter().chain([landing]).collect();
                            sweep(room, (&to.area, &landing.area), landing.top, to.top + HEIGHT, &ignore)
                        })
                }
                What::FromLadder => above(&to),
                _ => {
                    let ignore: Vec<Solid> = [from, to].into_iter().chain(jump.wall).collect();
                    sweep(room, (&from.area, &to.area), from.top.min(to.top), from.top.max(to.top) + CLEAR, &ignore).or_else(|| above(&to))
                }
            };
            assert!(found.is_none(), "{}: {found:?} is in the way of jump {i}, {jump:?}", room.name);
        });
    }

    #[test]
    fn a_wall_blocks_every_straight_line() {
        every_jump(|room, i, jump| {
            let Some(wall) = jump.wall else { return };
            let edges = |area: &Rect| {
                let along = |low: i32, high: i32| (0..=8).map(move |step| low as f64 - 16.0 + (high - low + 32) as f64 * step as f64 / 8.0);
                along(area.x0, area.x1).flat_map(|x| along(area.y0, area.y1).map(move |y| (x, y))).collect::<Vec<Spot>>()
            };
            let ends = edges(&jump.to.area);
            for start in edges(&jump.from.area) {
                for end in &ends {
                    let free = (0..=100).all(|step| {
                        let part = step as f64 / 100.0;
                        !touches(&wall, start.0 + (end.0 - start.0) * part, start.1 + (end.1 - start.1) * part, wall.bottom as f64, 1.0)
                    });
                    assert!(!free, "{}: jump {i} can be made in a straight line from {start:?} to {end:?}", room.name);
                }
            }
        });
    }

    fn touches(solid: &Solid, x: f64, y: f64, feet: f64, height: f64) -> bool {
        x + 16.0 > solid.area.x0 as f64 && x - 16.0 < solid.area.x1 as f64 && y + 16.0 > solid.area.y0 as f64 && y - 16.0 < solid.area.y1 as f64
            && feet < solid.top as f64 && feet + height > solid.bottom as f64
    }

    // Written without looking at the flights of the generator, so they check each other
    #[derive(Debug, Clone, Copy)]
    struct Player {
        x: f64,
        y: f64,
        vx: f64,
        vy: f64,
    }

    impl Player {
        // Pushed to a side: at most 25 a tick, until it goes 30 that way
        fn strafe(&mut self, angle: f64) {
            let (wx, wy) = (angle.cos(), angle.sin());
            let push = (30.0 - self.vx * wx - self.vy * wy).clamp(0.0, 25.0);
            (self.vx, self.vy) = (self.vx + push * wx, self.vy + push * wy);
        }

        // Slowed down by the floor, and then pushed at most 12.5 a tick, until it goes 250 that way
        fn run(&mut self, angle: f64, friction: f64) {
            let speed = self.vx.hypot(self.vy);
            let keep = if speed > 0.0 { (speed - speed.max(75.0) * friction * TICK).max(0.0) / speed } else { 0.0 };
            (self.vx, self.vy) = (self.vx * keep, self.vy * keep);
            let (wx, wy) = (angle.cos(), angle.sin());
            let push = (250.0 - self.vx * wx - self.vy * wy).clamp(0.0, 12.5);
            (self.vx, self.vy) = (self.vx + push * wx, self.vy + push * wy);
        }

        fn go(&mut self) {
            (self.x, self.y) = (self.x + self.vx * TICK, self.y + self.vy * TICK);
        }

        fn angle(&self) -> f64 {
            self.vy.atan2(self.vx)
        }
    }

    // A whole jump from where the player stood still, as if nothing is around
    struct Practice {
        on_floor: Vec<Spot>,
        in_air: Vec<Spot>,
        // How far it takes off before it would fall off the platform
        early: f64,
    }

    // The last ticks on the floor can have edge friction, which starts 16 units before falling off
    fn practice(run_ticks: usize, slow_ticks: Option<usize>, curved: bool, strafes: usize, turn: f64) -> Practice {
        let mut player = Player { x: 0.0, y: 0.0, vx: 0.0, vy: 0.0 };
        let mut on_floor = vec![(0.0, 0.0)];
        let mut early = if slow_ticks.is_some() { 16.0 } else { 1.0 };
        for tick in 0..run_ticks {
            let slow = tick + slow_ticks.unwrap_or(0) >= run_ticks;
            let friction = if slow { 8.0 } else { 4.0 };
            let slowed = (1.0 - friction * TICK) * player.vx.hypot(player.vy);
            let aside = if curved && slowed > 237.5 { (237.5 / slowed).acos() } else { 0.0 };
            player.run(player.angle() + aside, friction);
            player.go();
            early -= if slow { player.vx.hypot(player.vy) * TICK } else { 0.0 };
            on_floor.push((player.x, player.y));
        }
        let mut in_air = vec![(player.x, player.y)];
        let mut view = player.angle();
        let long = 73.0 / (strafes as f64 - 0.5);
        for tick in 0..110 {
            let strafe = ((tick as f64 / long + 0.5) as usize).min(strafes.max(1) - 1);
            let side = if strafe % 2 == 0 { -1.0 } else { 1.0 };
            view += side * turn * TICK;
            let until_next = (strafe as f64 + 0.5) * long - tick as f64;
            if strafes > 0 && (until_next > 2.0 || strafe + 1 == strafes) {
                player.strafe(view + side * 90f64.to_radians());
            }
            player.go();
            in_air.push((player.x, player.y));
        }
        Practice { on_floor, in_air, early }
    }

    // With every number of ticks of edge friction before it would fall off, or without any
    fn practices(run_ticks: std::ops::Range<usize>, high: bool, curved: bool, strafes: usize, turn: f64) -> Vec<Practice> {
        let slow = if high { (0..8).map(Some).collect() } else { vec![None] };
        // The longest run-ups first
        let all = run_ticks.rev().flat_map(|run| slow.iter().map(move |&slow| practice(run, slow, curved, strafes, turn)).collect::<Vec<Practice>>());
        all.filter(|practice| practice.early >= 1.0).collect()
    }

    // Puts a practiced jump in the room, with the jump from `start` in the direction of `heading`. Returns whether it
    // stays on the platform during the run-up, and lands on the next one without touching anything else.
    fn lands(room: &Room, jump: &Jump, Practice { on_floor, in_air, .. }: &Practice, start: Spot, turn: (f64, bool)) -> bool {
        let takeoff = in_air[0];
        let place = |(x, y): Spot| {
            let (x, y) = (x - takeoff.0, if turn.1 { takeoff.1 - y } else { y - takeoff.1 });
            let (sin, cos) = turn.0.sin_cos();
            (start.0 + x * cos - y * sin, start.1 + x * sin + y * cos)
        };
        let feet = jump.from.top as f64;
        let on_platform = |(x, y): Spot| touches(&jump.from, x, y, feet - 1.0, HEIGHT as f64);
        let near: Vec<&Solid> = room.solids.iter().filter(|solid| solid.area.gap(&jump.from.area) < 400.0).collect();
        let free = |(x, y): Spot, feet: f64, height: f64| !near.iter().any(|solid| touches(solid, x, y, feet, height));
        if !on_floor.iter().map(|&spot| place(spot)).all(|spot| on_platform(spot) && free(spot, feet, HEIGHT as f64)) {
            return false;
        }

        let mut before = (place(takeoff), feet);
        for (tick, &spot) in in_air.iter().enumerate().skip(1) {
            let time = tick as f64 * TICK;
            // Ducks at the highest point, which pulls up the feet
            let ducked = tick >= 30;
            let height = feet + 268.328 * time - 400.0 * time * time + if ducked { 18.0 } else { 0.0 };
            let spot = place(spot);
            let top = jump.to.top as f64;
            if tick > 34 && before.1 >= top && height < top {
                let part = (before.1 - top) / (before.1 - height);
                let (x, y) = (before.0.0 + (spot.0 - before.0.0) * part, before.0.1 + (spot.1 - before.0.1) * part);
                if touches(&jump.to, x, y, top - 1.0, 1.0) {
                    return true;
                }
            }
            if !free(spot, height, if ducked { 36.0 } else { 72.0 }) {
                return false;
            }
            before = (spot, height);
        }
        false
    }

    // The two spots on the way between two platforms that are the closest together
    fn closest(a: &Rect, b: &Rect) -> (Spot, Spot) {
        let along = |a0: i32, a1: i32, b0: i32, b1: i32| {
            let (a0, a1, b0, b1) = (a0 as f64 - 16.0, a1 as f64 + 16.0, b0 as f64 - 16.0, b1 as f64 + 16.0);
            let middle = (a0.max(b0) + a1.min(b1)) / 2.0;
            // Always 1 inside both, also when the player exactly fits between them
            if b0 > a1 - 2.0 { (a1 - 1.0, b0 + 1.0) } else if b1 < a0 + 2.0 { (a0 + 1.0, b1 - 1.0) } else { (middle, middle) }
        };
        let ((ax, bx), (ay, by)) = (along(a.x0, a.x1, b.x0, b.x1), along(a.y0, a.y1, b.y0, b.y1));
        ((ax, ay), (bx, by))
    }

    // From a block near the floor, and from a high one
    type Both = LazyLock<[Vec<Practice>; 2]>;
    static STRAIGHT: Both = LazyLock::new(|| [false, true].map(|high| practices(25..45, high, false, 0, 0.0)));
    static LONG: Both = LazyLock::new(|| [false, true].map(|high| practices(40..60, high, true, 6, 6.0)));
    static CURVED: Both = LazyLock::new(|| [false, true].map(|high| (0..12).flat_map(|step| practices(40..41, high, false, 1, 0.7 + 0.2 * step as f64)).collect()));

    // Straight jumps without strafing, and long ones with it
    fn direct_jump_lands(room: &Room, jump: &Jump, practices: &Both) -> bool {
        let (start, end) = closest(&jump.from.area, &jump.to.area);
        let wanted = (end.1 - start.1).atan2(end.0 - start.0);
        practices[(jump.drop >= 70) as usize].iter().any(|practice| {
            // Turned so that a flat jump ends in the right direction
            let in_air = &practice.in_air;
            let (dx, dy) = (in_air[73].0 - in_air[0].0, in_air[73].1 - in_air[0].1);
            let back = practice.early - 1.0;
            let start = (start.0 - back * wanted.cos(), start.1 - back * wanted.sin());
            [false, true].into_iter().any(|mirrored| {
                let own = if mirrored { -dy } else { dy }.atan2(dx);
                lands(room, jump, practice, start, (wanted - own, mirrored))
            })
        })
    }

    // From a corner, away from the direction of the jump at first, and then curving back
    fn strafe_jump_lands(room: &Room, jump: &Jump) -> bool {
        let ((ax, ay), (bx, by)) = closest(&jump.from.area, &jump.to.area);
        let ahead = (by - ay).atan2(bx - ax);
        let area = &jump.from.area;
        let corners: Vec<Spot> = [area.x0 - 11, area.x1 + 11].into_iter().flat_map(|x| [area.y0 - 11, area.y1 + 11].map(|y| (x as f64, y as f64))).collect();
        CURVED[(jump.drop >= 70) as usize].iter().any(|practice| {
            corners.iter().any(|&corner| (4..30).any(|step| {
                let lean = (step as f64 * 2.0).to_radians();
                // It turns to the right, or to the left when it's mirrored
                [(ahead + lean, false), (ahead - lean, true)].into_iter().any(|turn| {
                    let back = practice.early - 1.0;
                    lands(room, jump, practice, (corner.0 - back * turn.0.cos(), corner.1 - back * turn.0.sin()), turn)
                })
            }))
        })
    }

    // Grabs the ladder with any part of the body, before touching anything else
    fn gets_on_ladder(room: &Room, jump: &Jump) -> bool {
        let (start, end) = closest(&jump.from.area, &jump.to.area);
        let wanted = (end.1 - start.1).atan2(end.0 - start.0);
        let speed = 250.0;
        (1..=70).any(|tick| {
            let spot = |tick: i32| {
                let time = tick as f64 * TICK;
                let (x, y) = (start.0 + speed * time * wanted.cos(), start.1 + speed * time * wanted.sin());
                (x, y, jump.from.top as f64 + 268.328 * time - 400.0 * time * time)
            };
            let (x, y, feet) = spot(tick);
            let free = (1..tick).map(spot).all(|(x, y, feet)| !room.solids.iter().any(|solid| touches(solid, x, y, feet, 72.0)));
            free && touches(&jump.to, x, y, feet, 72.0)
        })
    }

    fn push_off_lands(room: &Room, jump: &Jump) -> bool {
        let (dx, dy) = match jump.facing.unwrap() {
            Direction::East => (1.0, 0.0),
            Direction::West => (-1.0, 0.0),
            Direction::North => (0.0, 1.0),
            _ => (0.0, -1.0),
        };
        let (cx, cy) = jump.from.area.centre();
        // Against the block that the ladder is on
        let start = (cx + dx * 14.0, cy + dy * 14.0);
        let mut feet = jump.from.top as f64 - 2.0;
        for tick in 1..=80 {
            let time = tick as f64 * TICK;
            let (x, y) = (start.0 + 270.0 * time * dx, start.1 + 270.0 * time * dy);
            let now = jump.from.top as f64 - 2.0 - 400.0 * time * time + if tick > 20 { 18.0 } else { 0.0 };
            if feet >= jump.to.top as f64 && now < jump.to.top as f64 && touches(&jump.to, x, y, now, 36.0) {
                return true;
            }
            if room.solids.iter().any(|solid| touches(solid, x, y, now, if tick > 20 { 36.0 } else { 72.0 })) {
                return false;
            }
            feet = now;
        }
        false
    }

    #[test]
    fn a_ghost_without_mistakes_lands_every_jump() {
        every_jump(|room, i, jump| {
            let lands = match jump.what {
                What::First => jump.rise() < 63,
                What::Plain | What::Duck => direct_jump_lands(room, jump, &STRAIGHT),
                What::Long => direct_jump_lands(room, jump, &LONG),
                What::Strafe => strafe_jump_lands(room, jump),
                What::ToLadder => gets_on_ladder(room, jump),
                What::FromLadder => push_off_lands(room, jump),
            };
            assert!(lands, "{}: jump {i} doesn't land, {jump:?}", room.name);
        });
    }

    fn ghosts<'a>(rules: &'a JumpRules, seeds: std::ops::Range<u64>) -> Vec<Ghost<'a>> {
        let segment = ROOMS_TO_TEST[0].segment;
        seeds.map(|seed| Ghost::new(&mut SplitMix64::new(seed), rules, &segment)).collect()
    }

    fn skills_at<'a>(ghost: &'a Ghost, drop: i32) -> &'a Skills {
        if drop >= 70 { &ghost.high_up } else { &ghost.near_floor }
    }

    // How often the attempts of these ghosts land a jump
    fn success_rate(ghosts: &[Ghost], jump: &Jump) -> f64 {
        let (from, to) = (jump.from.area, jump.to.area);
        let one = |ghost: &Ghost| match jump.what {
            What::First | What::ToLadder => Some(1.0),
            What::Plain | What::Duck => ghost.success(&skills_at(ghost, jump.drop).straight, &from, &to, jump.rise()),
            What::Long => ghost.success(&skills_at(ghost, jump.drop).long, &from, &to, jump.rise()),
            What::Strafe => {
                let (_, [from, _, wall]) = wall_way(jump).unwrap();
                let sticks_out = wall.y1 - from.y1;
                let curved = skills_at(ghost, jump.drop).curved.iter().find(|curved| curved.gap as f64 == jump.difficulty).unwrap();
                curved.success.iter().find(|(out, _)| *out == sticks_out).map(|(_, success)| *success)
            }
            What::FromLadder => {
                let way = (0..4).map(Way).find(|way| way.direction() == jump.facing.unwrap()).unwrap();
                ghost.ladder_success(&way.rect_from_world(&from), &way.rect_from_world(&to), -jump.rise())
            }
        };
        ghosts.iter().map(|ghost| one(ghost).unwrap_or(0.0)).sum::<f64>() / ghosts.len() as f64
    }

    // Over a flat gap from a platform with this drop past its edge
    fn flat_success(ghosts: &[Ghost], gap: i32, long: bool, drop: i32) -> f64 {
        let (from, to) = (Rect { x0: 0, y0: 0, x1: 96, y1: 64 }, Rect { x0: 96 + gap, y0: 0, x1: 160 + gap, y1: 64 });
        let one = |ghost: &Ghost| {
            let skills = skills_at(ghost, drop);
            ghost.success(if long { &skills.long } else { &skills.straight }, &from, &to, 0).unwrap_or(0.0)
        };
        ghosts.iter().map(one).sum::<f64>() / ghosts.len() as f64
    }

    #[test]
    fn mistakes_make_230_much_easier_than_240() {
        let rules = JumpRules::cs16();
        let ghosts = ghosts(&rules, 0..50);
        let flat = |gap: i32, long: bool| flat_success(&ghosts, gap, long, 0);
        let [easy, medium, hard] = [215, 230, 240].map(|gap| flat(gap, true));
        assert!(easy > 0.9 && (0.5..0.8).contains(&medium) && (0.05..0.3).contains(&hard), "{easy} {medium} {hard}");
        assert_eq!((flat(256, true), flat(215, false)), (0.0, 0.0));
        let rates: Vec<f64> = (205..=250).map(|gap| flat(gap, true)).collect();
        assert!(rates.is_sorted_by(|a, b| a >= b), "{rates:?}");
    }

    // Friction takes some speed near a deep edge, so the ghost has to jump earlier. That costs about as much as the 10 units
    // that are counted for it.
    #[test]
    fn edge_friction_costs_more_than_10_units() {
        let rules = JumpRules::cs16();
        let ghosts = ghosts(&rules, 0..50);
        for (long, gap) in [(true, 215), (true, 225), (true, 235), (false, 200), (false, 205)] {
            let low = flat_success(&ghosts, gap, long, 0);
            let cost = (0..40).find(|cost| flat_success(&ghosts, gap - cost, long, 100) >= low).unwrap();
            assert!((10..=16).contains(&cost), "{gap}: {cost}");
        }
    }

    // Judged by other ghosts than the one that made the room
    #[test]
    fn rooms_get_harder_in_waves() {
        let rules = JumpRules::cs16();
        let ghosts = ghosts(&rules, 1000..1004);
        // For the first and the last wave of a room, how often jumps in the first and in the second half of it land
        let mut rates: [[Vec<f64>; 2]; 2] = Default::default();
        for room in ROOMS_TO_TEST.iter() {
            // The two jumps of a ladder are one in the plan, and the first jump isn't in it
            let jumps: Vec<&Jump> = room.jumps.iter().filter(|jump| !matches!(jump.what, What::First | What::ToLadder)).collect();
            let waves = (jumps.len() as f64 / JUMPS_PER_WAVE).round().max(1.0);
            for (i, jump) in jumps.iter().enumerate() {
                let rate = success_rate(&ghosts, jump);
                assert!(rate > 0.05, "{}: jump {i} is too hard, {rate}, {jump:?}", room.name);
                let at = i as f64 / jumps.len() as f64 * waves;
                if at < 1.0 || at >= waves - 1.0 {
                    rates[(at >= 1.0) as usize][(at.fract() >= 0.5) as usize].push(rate);
                }
            }
        }
        let [[a, b], [c, d]] = rates.map(|wave| wave.map(|rates| rates.iter().sum::<f64>() / rates.len() as f64));
        assert!(a > b + 0.05 && c > d + 0.1 && a > c + 0.05 && b > d + 0.1, "{a} {b}, {c} {d}");
    }

    #[test]
    fn the_same_seed_gives_the_same_room() {
        for length in Length::ALL {
            assert_eq!(generate(length, 5).1, generate(length, 5).1);
            assert_ne!(generate(length, 5).1, generate(length, 6).1);
        }
    }
}
