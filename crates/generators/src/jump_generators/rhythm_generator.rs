use kz_map_il::geometry::{Dimension, Point, WALL_THICKNESS};
use kz_map_il::map_il::{Block, BlockType, Direction, Ladder};
use crate::map_il_generator::ZONE_SIDE;
use crate::rng::Rng;
use crate::segment::{IntraSegmentPoint, Segment, SegmentDimension};
use crate::settings::{GameType, Length};
use super::jump_generator::{JumpContext, JumpGenerator, JumpRules};
use super::jump_physics::{air_time, sweep_hits, Rect};

const WALL_CLEARANCE: i32 = 16;
const PLATFORM_THICKNESS: i32 = 16;

// Any harder, and a jump counts as impossible, even without friction
const REACH: f64 = 252.0;
// Nobody gets this much higher with one jump
const TOO_HIGH: i32 = 68;
// Players slow down in front of an edge that's this far above what's below it, and jump less far
const FRICTION_DROP: i32 = 70;
const FRICTION: i32 = 10;
// A ledge below the edge of a platform keeps players from slowing down. They can't jump back up from there.
const LEDGE_DROP: i32 = 68;
const LEDGE_LENGTH: i32 = 48;
const LEDGE_CHANCE: f64 = 0.5;
const LADDER_ABOVE_FLOOR: i32 = 128;
// Strafing gets you this much further off a ladder than the push alone
const LADDER_STRAFE: f64 = 1.25;
const LADDER_PUSH: f64 = 270.0;

const FIRST_TOP: (i32, i32) = (32, 44);
const PLAIN_RISE: (i32, i32) = (-80, 36);
const CLIMB_NOISE: i32 = 32;
// Blocks are on whole units, but that can't make a jump much easier or harder than planned
const ROUNDING: f64 = 1.0;
// The last bit of a duck jump is too precise to ask for
const DUCK_RISE: (i32, i32) = (48, 58);
// Someone who falls from here can still survive it
const HIGHEST_TOP: i32 = 550;
const END_TOP: (i32, i32) = (380, 480);
// Never down, or the gap itself would be longer than the hardest jump
const LONG_RISES: [i32; 4] = [0, 0, 8, 16];

const RUN_UP: i32 = 96;
// Platforms in a straight line face each other for at least this much
const OVERLAP: i32 = 48;

const STRAFE_SKILL: (i32, i32) = (144, 176);
const STICKS_OUT: (i32, i32) = (8, 18);
// Each unit that a wall sticks out is about as hard as this many units of gap
const STICKS_OUT_EFFORT: i32 = 2;
const WAY_ROUND: i32 = 64;
// How far the wall goes on past the other side of the platforms. Nobody can stay in the air for that long.
const WALL_BEHIND: i32 = 160;
const WALL_HEIGHT: i32 = 128;

const LADDER_WIDTHS: [i32; 3] = [64, 80, 96];
const LADDER_DEPTH: i32 = 32;
const LADDER_THICKNESS: i32 = 4;
// How far the ladder starts above the platform before it
const LADDER_BOTTOM: i32 = 32;
const LADDER_BOTTOM_LIMIT: i32 = 56;
const LADDER_DROP: (i32, i32) = (64, 128);
// How much of the ladder's reach the easiest and the hardest gap take, and the efforts these stand for
const LADDER_PART: (f64, f64) = (0.806, 0.874);
const LADDER_EFFORT: (f64, f64) = (160.0, 212.0);

const SHORTEST_BUILD_UP: usize = 3;
const LONGEST_BUILD_UP: usize = 7;

const TRIES_PER_BEAT: usize = 60;
const MAX_DEAD_ENDS: usize = 60;
const STUCK_PER_STEP: usize = 5;
const RHYTHMS: usize = 3000;

// Makes a room in two steps. A small grammar writes a rhythm first: which jumps there are and how hard each one is.
// It comes in waves that build up, peak and ease off, and the hardest jump is the last one. Then each beat becomes a
// jump that is as hard as planned.
// This is how Launchpad makes levels: https://expressiveintelligence.github.io/papers/smith-fdg-09.pdf
pub struct RhythmGenerator;

impl JumpGenerator for RhythmGenerator {
    fn name(&self) -> &'static str {
        "Rhythm"
    }

    fn game_types(&self) -> &'static [GameType] {
        &[GameType::CS16]
    }

    fn room(&self, _game_type: GameType, length: Length) -> SegmentDimension {
        match length {
            Length::Min => SegmentDimension { w: 2, h: 3, d: 1 },
            Length::Medium => SegmentDimension { w: 3, h: 3, d: 2 },
            Length::Long => SegmentDimension { w: 4, h: 4, d: 2 },
            Length::Max => SegmentDimension { w: 5, h: 5, d: 2 },
        }
    }

    fn generate_jumps(&self, ctx: &mut JumpContext, segment: Segment) -> Result<IntraSegmentPoint, String> {
        let (_, path) = make_course(ctx.rng, ctx.jump_rules, &segment)
            .ok_or_else(|| format!("RhythmGenerator found no rhythm that fits in room {}", ctx.segment_index))?;

        let group_id = ctx.segment_index.to_string();
        let block = |block_type: BlockType, solid: &Solid| Block {
            block_type,
            origin: Point { x: solid.area.x0, y: solid.area.y0, z: solid.bottom },
            size: Dimension { w: solid.area.w(), h: solid.area.h(), d: solid.top - solid.bottom },
            group_id: group_id.clone(),
        };
        for played in &path {
            ctx.map_il.jump_blocks.push(block(BlockType::Jump, &played.platform));
            for structure in [&played.wall, &played.ledge].into_iter().flatten() {
                ctx.map_il.jump_blocks.push(block(BlockType::Structure, structure));
            }
            if let Some(climb) = &played.climb {
                // All of a ladder's block can be climbed, so what's above it has to be another one
                ctx.map_il.ladders.push(Ladder { block: block(BlockType::Structure, &Solid { top: climb.top, ..climb.column }), direction: climb.faces });
                ctx.map_il.jump_blocks.push(block(BlockType::Structure, &Solid { bottom: climb.top, ..climb.column }));
            }
        }

        let last = path[path.len() - 1].platform;
        let (x, y) = last.area.centre();
        Ok(segment.point_inside(Point { x: x as i32, y: y as i32, z: last.top }))
    }
}

// Also returns the rhythm, so the tests can see if the course follows it
fn make_course(rng: &mut dyn Rng, rules: &JumpRules, segment: &Segment) -> Option<(Vec<Beat>, Vec<Played>)> {
    let length = Length::ALL.into_iter().find(|&length| RhythmGenerator.room(GameType::CS16, length) == segment.segment_dimension)?;
    let course = Course::new(segment, rules);
    (0..RHYTHMS).find_map(|_| {
        let beats = write_rhythm(rng, length);
        let path = course.play(rng, &beats)?;
        Some((beats, path))
    })
}

// The first step: the rhythm

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phrase {
    Intro, BuildUp, Peak, Breather
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    First, Plain, Duck, Strafe, Ladder, Long
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Beat {
    phrase: Phrase,
    kind: Kind,
    // How hard it is, as the skill of a plain jump that's just as hard. The first jump, from the floor, doesn't have one.
    effort: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Slot {
    phrase: Phrase,
    wave: usize,
    kind: Option<Kind>,
}

// The grammar:
//   Room     -> Intro (Wave Breather)+ Wave
//   Intro    -> First Trick
//   Wave     -> BuildUp Peak
//   BuildUp  -> Trick Trick Trick+
//   Peak     -> Long | Long Hard Long
//   Breather -> Easy Easy?
//   Trick    -> Plain | Duck | Strafe | Ladder
//   Hard     -> Plain | Duck | Strafe
//   Easy     -> Plain | Duck | Ladder
// Every wave, together with its breather, has a duck and a strafe jump, and at least every other wave has a ladder.
// The last peak always has two long jumps. There's never the same kind of jump twice in a row.
fn write_rhythm(rng: &mut dyn Rng, length: Length) -> Vec<Beat> {
    let (waves, jumps) = match length {
        Length::Min => (2, rng.range(18, 22)),
        Length::Medium => (rng.range(3, 4) as usize, rng.range(30, 36)),
        Length::Long => (rng.range(5, 6) as usize, rng.range(46, 54)),
        Length::Max => (rng.range(7, 8) as usize, rng.range(62, 72)),
    };
    let last = waves - 1;
    let ladders = ladder_waves(rng, waves);
    let long_peaks: Vec<bool> = (0..waves).map(|wave| wave == last || waves == 3 || rng.chance(0.3)).collect();

    // The shortest version of every phrase, and then more beats until there are enough jumps
    let mut build_ups = vec![SHORTEST_BUILD_UP; waves];
    let mut breathers = vec![1; last];
    let peaks: usize = long_peaks.iter().map(|&long| if long { 3 } else { 1 }).sum();
    // Getting on a ladder and off it are two jumps
    let shortest = 2 + waves * SHORTEST_BUILD_UP + peaks + last + ladders.iter().filter(|&&ladder| ladder).count();
    for _ in shortest..jumps as usize {
        let shorter: Vec<usize> = (0..waves).filter(|&wave| build_ups[wave] < LONGEST_BUILD_UP).collect();
        let single: Vec<usize> = (0..last).filter(|&wave| breathers[wave] == 1).collect();
        if single.is_empty() || !shorter.is_empty() && rng.chance(0.75) {
            build_ups[choose(rng, &shorter)] += 1;
        } else {
            breathers[choose(rng, &single)] += 1;
        }
    }

    let mut slots = vec![
        Slot { phrase: Phrase::Intro, wave: 0, kind: Some(Kind::First) },
        Slot { phrase: Phrase::Intro, wave: 0, kind: None },
    ];
    for wave in 0..waves {
        slots.extend((0..build_ups[wave]).map(|_| Slot { phrase: Phrase::BuildUp, wave, kind: None }));
        let peak: &[Option<Kind>] = if long_peaks[wave] { &[Some(Kind::Long), None, Some(Kind::Long)] } else { &[Some(Kind::Long)] };
        slots.extend(peak.iter().map(|&kind| Slot { phrase: Phrase::Peak, wave, kind }));
        if wave < last {
            slots.extend((0..breathers[wave]).map(|_| Slot { phrase: Phrase::Breather, wave, kind: None }));
        }
    }
    fill(rng, &mut slots, 1, &ladders);

    let mut beats: Vec<Beat> = slots.iter().map(|slot| Beat { phrase: slot.phrase, kind: slot.kind.unwrap(), effort: 0.0 }).collect();
    let mut at = 0;
    for phrase in slots.chunk_by(|a, b| a.phrase == b.phrase) {
        set_efforts(rng, &mut beats[at..at + phrase.len()], phrase[0].wave as f64 / last as f64);
        at += phrase.len();
    }
    beats
}

// Which waves have a ladder: every other one, and some of those in between
fn ladder_waves(rng: &mut dyn Rng, waves: usize) -> Vec<bool> {
    let first = if waves % 2 == 0 { rng.range(0, 1) as usize } else { 0 };
    (0..waves).map(|wave| wave % 2 == first || rng.chance(0.25)).collect()
}

// Chooses a kind for each open slot from here on. It goes back if there's no way to finish, and returns whether it did.
fn fill(rng: &mut dyn Rng, slots: &mut [Slot], at: usize, ladders: &[bool]) -> bool {
    if at == slots.len() {
        return true;
    }
    if slots[at].kind.is_some() {
        return fill(rng, slots, at + 1, ladders);
    }
    // What should be more common is in there more often
    let mut kinds = vec![Kind::Plain, Kind::Plain, Kind::Plain, Kind::Duck, Kind::Strafe, Kind::Strafe, Kind::Ladder];
    while !kinds.is_empty() {
        let kind = kinds.swap_remove(rng.range(0, kinds.len() as i32 - 1) as usize);
        if !can_be(slots, at, kind, ladders) {
            continue;
        }
        slots[at].kind = Some(kind);
        if has_space_for_the_rest(slots, slots[at].wave, ladders) && fill(rng, slots, at + 1, ladders) {
            return true;
        }
        slots[at].kind = None;
    }
    false
}

fn can_be(slots: &[Slot], at: usize, kind: Kind, ladders: &[bool]) -> bool {
    let Slot { phrase, wave, .. } = slots[at];
    let kind_at = |at: Option<usize>| at.and_then(|at| slots.get(at)).and_then(|slot| slot.kind);
    if kind_at(at.checked_sub(1)) == Some(kind) || kind_at(Some(at + 1)) == Some(kind) {
        return false;
    }
    // Two jumps that are repeated right away are just as dull
    if at >= 3 && kind_at(Some(at - 2)) == Some(kind) && kind_at(Some(at - 1)) == kind_at(Some(at - 3)) {
        return false;
    }
    match kind {
        // The second platform has to be out of reach of the floor, but a strafe is level and starts on the first one
        Kind::Strafe => at > 1 && phrase != Phrase::Breather,
        // It starts too high for the first platform, and takes too long for a peak
        Kind::Ladder => at > 1 && phrase != Phrase::Peak && ladders[wave] && !slots.iter().any(|slot| slot.wave == wave && slot.kind == Some(kind)),
        _ => true,
    }
}

fn has_space_for_the_rest(slots: &[Slot], wave: usize, ladders: &[bool]) -> bool {
    let kinds: Vec<Option<Kind>> = slots.iter().filter(|slot| slot.wave == wave).map(|slot| slot.kind).collect();
    let needed = [Some(Kind::Duck), Some(Kind::Strafe), ladders[wave].then_some(Kind::Ladder)];
    let missing = needed.into_iter().filter(|kind| kind.is_some() && !kinds.contains(kind)).count();
    kinds.iter().filter(|kind| kind.is_none()).count() >= missing
}

// The curve. Build-ups get harder with every beat, up to the long jumps of the peak, and a breather is as easy as it gets.
// Later waves are harder. `part` is how far this one is from the first wave to the last.
fn set_efforts(rng: &mut dyn Rng, beats: &mut [Beat], part: f64) {
    let later = |first: f64, last: f64| first + (last - first) * part;
    match beats[0].phrase {
        Phrase::Intro => beats[1].effort = between(rng, 164.0, 170.0).max(easiest(beats[1].kind)),
        Phrase::Breather => beats.iter_mut().for_each(|beat| beat.effort = between(rng, 161.0, 169.0).max(easiest(beat.kind))),
        Phrase::BuildUp => {
            let (low, high) = (later(174.0, 184.0), later(200.0, 206.0));
            let steps = beats.len() as f64 - 1.0;
            for (i, beat) in beats.iter_mut().enumerate() {
                beat.effort = low + (high - low) * i as f64 / steps + between(rng, -0.5, 0.5);
            }
        }
        Phrase::Peak => {
            let peak = if part < 1.0 {
                later(218.5, 230.0) + between(rng, 0.0, 0.5)
            } else if rng.chance(0.25) {
                between(rng, 236.0, 239.0)
            } else {
                between(rng, 231.0, 234.5)
            };
            let end = beats.len() - 1;
            beats[end].effort = peak;
            if end > 0 {
                beats[0].effort = peak.min(234.0) - between(rng, 2.0, 3.0);
                beats[1].effort = between(rng, 209.5, 212.0);
            }
        }
    }
}

fn easiest(kind: Kind) -> f64 {
    if kind == Kind::Duck { 171.5 } else { 160.0 }
}

// The second step: the jumps

#[derive(Debug, Clone, Copy, PartialEq)]
struct Solid {
    area: Rect,
    bottom: i32,
    top: i32,
}

// The space a player needs, from one place to another
#[derive(Debug, Clone, Copy, PartialEq)]
struct Flight {
    from: Rect,
    to: Rect,
    bottom: i32,
    top: i32,
}

impl Flight {
    fn hits(&self, solid: &Solid) -> bool {
        solid.bottom < self.top && solid.top > self.bottom && sweep_hits(&self.from, &self.to, &solid.area)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Climb {
    // The ladder and everything above it
    column: Solid,
    faces: Direction,
    // The part you can climb
    ladder: Rect,
    top: i32,
}

// Everything that one beat adds to the room
#[derive(Debug, Clone, PartialEq)]
struct Played {
    platform: Solid,
    wall: Option<Solid>,
    climb: Option<Climb>,
    // Under the platform that the jump starts from
    ledge: Option<Solid>,
    flights: Vec<Flight>,
}

impl Played {
    fn solids(&self) -> impl Iterator<Item = Solid> {
        [Some(self.platform), self.wall, self.climb.map(|climb| climb.column), self.ledge].into_iter().flatten()
    }
}

// Turns and mirrors the room, so that every jump can be made as if it goes along x, and past the high y side
#[derive(Debug, Clone, Copy)]
struct View {
    swapped: bool,
    backwards: bool,
    mirrored: bool,
}

impl View {
    fn random(rng: &mut dyn Rng) -> View {
        View { swapped: rng.chance(0.5), backwards: rng.chance(0.5), mirrored: rng.chance(0.5) }
    }

    fn see(&self, r: Rect) -> Rect {
        let r = if self.swapped { swap(r) } else { r };
        let r = if self.backwards { Rect { x0: -r.x1, x1: -r.x0, ..r } } else { r };
        if self.mirrored { Rect { y0: -r.y1, y1: -r.y0, ..r } } else { r }
    }

    fn back(&self, r: Rect) -> Rect {
        let r = if self.mirrored { Rect { y0: -r.y1, y1: -r.y0, ..r } } else { r };
        let r = if self.backwards { Rect { x0: -r.x1, x1: -r.x0, ..r } } else { r };
        if self.swapped { swap(r) } else { r }
    }

    fn forwards(&self) -> Direction {
        match (self.swapped, self.backwards) {
            (false, false) => Direction::East,
            (false, true) => Direction::West,
            (true, false) => Direction::North,
            (true, true) => Direction::South,
        }
    }
}

fn swap(r: Rect) -> Rect {
    Rect { x0: r.y0, y0: r.x0, x1: r.y1, y1: r.x1 }
}

struct Course<'a> {
    rules: &'a JumpRules,
    // Everything between the walls
    inside: Rect,
    // Where blocks can be
    room: Rect,
    // Where the player arrives
    start: Rect,
    floor: i32,
    sky: i32,
}

impl<'a> Course<'a> {
    fn new(segment: &Segment, rules: &'a JumpRules) -> Course<'a> {
        let (origin, size) = (segment.origin, segment.size);
        let walls = Rect { x0: origin.x, y0: origin.y, x1: origin.x + size.w, y1: origin.y + size.h };
        let inside = walls.grown(-WALL_THICKNESS);
        Course {
            rules,
            inside,
            room: inside.grown(-WALL_CLEARANCE),
            start: Rect::point(segment.player_start.x, segment.player_start.y).grown(ZONE_SIDE / 2),
            floor: origin.z + WALL_THICKNESS,
            sky: origin.z + size.d - WALL_THICKNESS,
        }
    }

    // Tries other geometry for a beat first, then for the beats before it. Without a result it's time for another rhythm.
    // The longer it's stuck at the same place, the further it goes back.
    fn play(&self, rng: &mut dyn Rng, beats: &[Beat]) -> Option<Vec<Played>> {
        let mut path: Vec<Played> = vec![];
        let (mut dead_ends, mut furthest, mut stuck) = (0, 0, 0);
        // It climbs about as far as it can, because platforms that get higher are the easiest to keep out of reach
        let highest = self.sky - self.floor - self.rules.jump_clearance();
        let end_top = self.floor + rng.range(END_TOP.0.min(highest), END_TOP.1.min(highest));
        while path.len() < beats.len() {
            let beat = &beats[path.len()];
            let next = beats.get(path.len() + 1);
            let climb = path.last().map_or(0, |last| climb_for_plain(&beats[path.len()..], end_top - last.platform.top));
            let found = (0..TRIES_PER_BEAT).find_map(|_| {
                let played = self.play_beat(rng, path.last(), beat, next, climb)?;
                self.fits(&path, &played).then_some(played)
            });
            match found {
                Some(played) => {
                    path.push(played);
                    if path.len() > furthest {
                        (furthest, stuck) = (path.len(), 0);
                    }
                }
                None if dead_ends < MAX_DEAD_ENDS && !path.is_empty() => {
                    dead_ends += 1;
                    stuck += 1;
                    path.truncate(path.len().saturating_sub(1 + stuck / STUCK_PER_STEP));
                }
                None => return None,
            }
        }
        self.lower_walls(&mut path);
        Some(path)
    }

    fn play_beat(&self, rng: &mut dyn Rng, last: Option<&Played>, beat: &Beat, next: Option<&Beat>, climb: i32) -> Option<Played> {
        let Some(last) = last else { return Some(self.first_jump(rng, next)) };
        let view = View::random(rng);
        let from = view.see(last.platform.area);
        let size = Self::platform_size(rng, beat, next);
        match beat.kind {
            Kind::First => None,
            Kind::Plain | Kind::Duck | Kind::Long => self.jump(rng, view, from, last.platform.top, climb, beat, size),
            Kind::Strafe => self.strafe_jump(rng, view, from, last.platform.top, beat, size),
            Kind::Ladder => self.ladder_jump(rng, view, from, last.platform.top, beat, size),
        }
    }

    // The size along the jump and across it. Hard jumps end on small platforms, and there's space to rest after a peak.
    fn platform_size(rng: &mut dyn Rng, beat: &Beat, next: Option<&Beat>) -> (i32, i32) {
        let (small, big) = match beat.phrase {
            Phrase::Breather => (112, 144),
            _ if next.is_none() => (80, 96),
            _ if beat.effort < 190.0 => (64, 96),
            _ => (48, 80),
        };
        let mut side = || step(rng, (small, big), 16);
        let (along, across) = (side(), side());
        match next.map(|next| next.kind) {
            Some(Kind::Long) if rng.chance(0.5) => (along.max(RUN_UP), across.max(64)),
            Some(Kind::Long) => (along.max(64), across.max(RUN_UP)),
            Some(Kind::Strafe) => (along.max(64), across.max(64)),
            _ => (along, across),
        }
    }

    fn first_jump(&self, rng: &mut dyn Rng, next: Option<&Beat>) -> Played {
        let beat = Beat { phrase: Phrase::Intro, kind: Kind::First, effort: 0.0 };
        let (w, h) = Self::platform_size(rng, &beat, next);
        let (angle, distance) = (between(rng, 0.0, std::f64::consts::FRAC_PI_2), between(rng, 176.0, 320.0));
        let (x, y) = self.start.centre();
        let area = Rect::centred(x + distance * angle.cos(), y + distance * angle.sin(), w, h);
        let top = self.floor + step(rng, FIRST_TOP, 4);
        Played {
            platform: Solid { area, bottom: self.floor, top },
            wall: None,
            climb: None,
            ledge: None,
            flights: vec![Flight { from: self.start, to: self.room_for_player(area), bottom: self.floor, top: top + self.rules.jump_clearance() }],
        }
    }

    fn jump(&self, rng: &mut dyn Rng, view: View, from: Rect, top: i32, climb: i32, beat: &Beat, (along, across): (i32, i32)) -> Option<Played> {
        let width = self.rules.player_width;
        let rise = match beat.kind {
            Kind::Long => choose(rng, &LONG_RISES),
            Kind::Duck => step(rng, DUCK_RISE, 2),
            _ => {
                let rise = (climb + rng.range(-CLIMB_NOISE, CLIMB_NOISE)).clamp(PLAIN_RISE.0, PLAIN_RISE.1);
                if beat.phrase == Phrase::Breather { rise.min(-8) } else { rise }
            }
        };
        let straight = beat.kind == Kind::Long || rng.chance(0.5);
        if beat.kind == Kind::Long && from.w() < RUN_UP {
            return None;
        }
        let ledge_top = top - LEDGE_DROP;
        let ledge = (beat.kind == Kind::Long && ledge_top >= self.floor + TOO_HIGH && rng.chance(LEDGE_CHANCE)).then(|| {
            Self::platform(view.back(Rect { x1: from.x1 + LEDGE_LENGTH, ..from }), ledge_top)
        });
        let friction = if ledge.is_some() { 0 } else { self.friction(top) };
        let stretch = self.stretch(rise)?;
        let travel = (beat.effort - (friction + width) as f64) * stretch;
        let angle = if straight { 0.0 } else { between(rng, 20.0, 70.0).to_radians() };
        let (dx, dy) = ((travel * angle.cos()).round(), (travel * angle.sin()).round());
        if (dx.hypot(dy) - travel).abs() / stretch > ROUNDING {
            return None;
        }
        let x0 = from.x1 + width + dx as i32;
        let y0 = if straight { rng.range(from.y0 - across + OVERLAP, from.y1 - OVERLAP) } else { from.y1 + width + dy as i32 };
        let platform = Self::platform(view.back(Rect { x0, y0, x1: x0 + along, y1: y0 + across }), top + rise);
        Some(Played { platform, wall: None, climb: None, ledge, flights: vec![self.flight(view.back(from), top, &platform)] })
    }

    // Both platforms end at the same y, so every straight line between them hits a wall that sticks out past that.
    // The other end of the wall is too far away to get around.
    fn strafe_jump(&self, rng: &mut dyn Rng, view: View, from: Rect, top: i32, beat: &Beat, (along, across): (i32, i32)) -> Option<Played> {
        let effort = beat.effort.round() as i32;
        let least = STICKS_OUT.0.max((effort - STRAFE_SKILL.1 + STICKS_OUT_EFFORT - 1) / STICKS_OUT_EFFORT);
        let most = STICKS_OUT.1.min((effort - STRAFE_SKILL.0) / STICKS_OUT_EFFORT);
        if least > most {
            return None;
        }
        let sticks_out = rng.range(least, most);
        let gap = effort - STICKS_OUT_EFFORT * sticks_out - self.friction(top);

        let to = Rect { x0: from.x1 + gap, x1: from.x1 + gap + along, y0: from.y1 - across, y1: from.y1 };
        let x0 = from.x1 + (gap - WALL_THICKNESS) / 2;
        let wall = Rect { x0, x1: x0 + WALL_THICKNESS, y0: (from.y0.min(to.y0) - WALL_BEHIND).max(view.see(self.room).y0), y1: from.y1 + sticks_out };
        let way_round = view.back(Rect { x0: from.x0, x1: to.x1, y0: wall.y1, y1: wall.y1 + WAY_ROUND });
        if !self.inside.contains(&way_round) {
            return None;
        }

        let platform = Self::platform(view.back(to), top);
        let flight = self.flight(view.back(from), top, &platform);
        Some(Played {
            platform,
            wall: Some(Solid { area: view.back(wall), bottom: platform.bottom, top: self.sky }),
            climb: None,
            ledge: None,
            flights: vec![flight, Flight { from: way_round, to: way_round, ..flight }],
        })
    }

    // The ladder faces along x, and pushes the player to a platform that's too high to jump to
    fn ladder_jump(&self, rng: &mut dyn Rng, view: View, from: Rect, top: i32, beat: &Beat, (along, across): (i32, i32)) -> Option<Played> {
        let player = self.rules.player_width;
        // Higher than that, and it can go over the player who jumps onto the ladder
        let above_player = self.rules.jump_clearance() + PLATFORM_THICKNESS;
        let rise = if rng.chance(0.7) { step(rng, (TOO_HIGH, 100), 4) } else { step(rng, (above_player + 3, above_player + 43), 4) };
        let drop = step(rng, LADDER_DROP, 4);
        let bottom = (top + LADDER_BOTTOM).max(self.floor + LADDER_ABOVE_FLOOR);
        let climb_top = top + rise + drop;
        if bottom - top > LADDER_BOTTOM_LIMIT || climb_top + self.rules.player_height > self.sky {
            return None;
        }

        // Getting on the ladder is easier than getting off
        let hop = beat.effort - between(rng, 10.0, 40.0) - player as f64;
        let width = choose(rng, &LADDER_WIDTHS);
        let (dx, y0) = if rng.chance(0.4) {
            (player + hop as i32, rng.range(from.y0 - width + OVERLAP, from.y1 - OVERLAP))
        } else {
            let angle = between(rng, 10.0, 80.0).to_radians();
            (player + (hop * angle.cos()) as i32, from.y1 + player + (hop * angle.sin()) as i32)
        };
        let face = from.x0 - dx - LADDER_THICKNESS;
        let ladder = Rect { x0: face, x1: face + LADDER_THICKNESS, y0, y1: y0 + width };
        let column = Solid { area: view.back(Rect { x0: face - LADDER_DEPTH, x1: face, ..ladder }), bottom, top: self.sky };

        let (easiest, hardest) = LADDER_PART;
        let per_effort = (hardest - easiest) / (LADDER_EFFORT.1 - LADDER_EFFORT.0);
        let part = easiest + per_effort * (beat.effort - LADDER_EFFORT.0);
        let reach = self.ladder_reach(drop);
        let gap = (part * reach).round() as i32;
        if (gap as f64 / reach - part).abs() / per_effort > ROUNDING {
            return None;
        }
        let across = across.max(64);
        let middle = y0 + width / 2 + rng.range(-16, 16);
        let to = Rect { x0: face + gap, x1: face + gap + along, y0: middle - across / 2, y1: middle - across / 2 + across };
        let platform = Self::platform(view.back(to), top + rise);

        // Where the player hangs on the ladder
        let on_ladder = view.back(Rect { x0: face, x1: face + player, y0: y0 - player / 2, y1: y0 + width + player / 2 });
        let hop_on = Flight { from: self.room_for_player(view.back(from)), to: on_ladder, bottom: top, top: top + self.rules.jump_clearance() };
        let climb = Flight { from: on_ladder, to: on_ladder, bottom: top, top: climb_top + self.rules.player_height };
        let push = Flight { from: on_ladder, to: self.room_for_player(platform.area), bottom: platform.top, ..climb };
        if hop_on.hits(&platform) || climb.hits(&platform) {
            return None;
        }
        Some(Played {
            platform,
            wall: None,
            climb: Some(Climb { column, faces: view.forwards(), ladder: view.back(ladder), top: climb_top }),
            ledge: None,
            flights: vec![hop_on, climb, push],
        })
    }

    fn fits(&self, path: &[Played], new: &Played) -> bool {
        let Some((last, earlier)) = path.split_last() else {
            return self.room.contains(&new.platform.area) && !touch(&self.start, &self.room_for_player(new.platform.area));
        };
        let platform = &new.platform;
        // Only the first platform can be reached from the floor
        let highest = (self.floor + HIGHEST_TOP).min(self.sky - self.rules.jump_clearance());
        if !(self.floor + TOO_HIGH..=highest).contains(&platform.top) {
            return false;
        }
        if !new.solids().all(|solid| self.room.contains(&solid.area)) {
            return false;
        }

        let solids = || path.iter().flat_map(Played::solids);
        let above_ledge = |solid: &Solid, other: &Solid| Some(*solid) == new.ledge && *other == last.platform;
        if new.solids().any(|solid| solids().any(|other| !above_ledge(&solid, &other) && !self.apart(&solid, &other))) {
            return false;
        }
        if path.iter().flat_map(|played| &played.flights).any(|flight| new.solids().any(|solid| flight.hits(&solid))) {
            return false;
        }
        if new.flights.iter().any(|flight| solids().any(|solid| solid != last.platform && flight.hits(&solid))) {
            return false;
        }

        // Nothing can be skipped
        let ladder = new.climb.map(|climb| Solid { area: climb.ladder, bottom: climb.column.bottom, top: climb.top });
        // A ladder can be grabbed with the head
        let grab = ladder.map(|ladder| (ladder.area, ladder.bottom - self.rules.player_height));
        let skips = |from: &Solid| self.reachable(from, &platform.area, platform.top) || grab.is_some_and(|(area, top)| self.reachable(from, &area, top));
        let skips_from_ladder = |climb: &Climb| self.pushes_to(climb, &platform.area, platform.top) || grab.is_some_and(|(area, top)| self.pushes_to(climb, &area, top));
        !earlier.iter().any(|played| skips(&played.platform))
            && !path.iter().filter_map(|played| played.ledge.as_ref()).any(skips)
            && !path.iter().filter_map(|played| played.climb.as_ref()).any(skips_from_ladder)
    }

    // Far enough to hang off one without touching the other, or to jump below it
    fn apart(&self, a: &Solid, b: &Solid) -> bool {
        let (low, high) = if a.bottom < b.bottom { (a, b) } else { (b, a) };
        high.bottom >= low.top + self.rules.jump_clearance() || !touch(&self.room_for_player(a.area), &b.area)
    }

    // Walls go up to the sky at first, so that nobody gets on top. Many can be lower now that all platforms are there.
    fn lower_walls(&self, path: &mut [Played]) {
        for i in 0..path.len() {
            let Some(wall) = path[i].wall else { continue };
            let top = path[i].platform.top + WALL_HEIGHT;
            let gets_on_top = |played: &Played| self.reachable(&played.platform, &wall.area, top)
                || played.ledge.is_some_and(|ledge| self.reachable(&ledge, &wall.area, top))
                || played.climb.is_some_and(|climb| self.pushes_to(&climb, &wall.area, top));
            if top < wall.top && !path.iter().any(gets_on_top) {
                path[i].wall = Some(Solid { top, ..wall });
            }
        }
    }

    fn platform(area: Rect, top: i32) -> Solid {
        Solid { area, bottom: top - PLATFORM_THICKNESS, top }
    }

    fn room_for_player(&self, area: Rect) -> Rect {
        area.grown(self.rules.player_width)
    }

    fn flight(&self, from: Rect, top: i32, to: &Solid) -> Flight {
        Flight {
            from: self.room_for_player(from),
            to: self.room_for_player(to.area),
            bottom: top.min(to.top),
            top: top.max(to.top) + self.rules.jump_clearance(),
        }
    }

    // Nothing but the floor is ever this close below the edge of a platform without a ledge
    fn friction(&self, top: i32) -> i32 {
        if top - self.floor >= FRICTION_DROP { FRICTION } else { 0 }
    }

    // How much further you get than in a flat jump, when you duck to land
    fn stretch(&self, rise: i32) -> Option<f64> {
        let time = |rise: i32| air_time(self.rules, rise - self.rules.duck_jump_bonus());
        Some(time(rise)? / time(0)?)
    }

    fn reachable(&self, from: &Solid, to: &Rect, top: i32) -> bool {
        // Everything between the highest jump and what's too high counts as the highest jump
        let rise = top - from.top;
        if rise >= TOO_HIGH {
            return false;
        }
        let stretch = self.stretch(rise.min(DUCK_RISE.1)).unwrap_or(0.0);
        travel(self.rules, &from.area, to) <= (REACH - self.rules.player_width as f64) * stretch
    }

    fn ladder_reach(&self, drop: i32) -> f64 {
        let fall = (drop + self.rules.duck_jump_bonus()) as f64;
        LADDER_PUSH * (2.0 * fall.max(0.0) / self.rules.gravity).sqrt() + self.rules.player_width as f64
    }

    fn pushes_to(&self, climb: &Climb, to: &Rect, top: i32) -> bool {
        let drop = climb.top - top;
        drop + self.rules.duck_jump_bonus() > 0 && travel(self.rules, &climb.ladder, to) <= (self.ladder_reach(drop) - self.rules.player_width as f64) * LADDER_STRAFE
    }
}

// The plain jumps do what's left of the climb after the other ones, all of them about as much
fn climb_for_plain(beats: &[Beat], climb: i32) -> i32 {
    let others: i32 = beats.iter().map(|beat| match beat.kind {
        Kind::Duck => (DUCK_RISE.0 + DUCK_RISE.1) / 2,
        Kind::Ladder => 100,
        Kind::Long => 6,
        _ => 0,
    }).sum();
    let plain = beats.iter().filter(|beat| beat.kind == Kind::Plain).count() as i32;
    (climb - others) / plain.max(1)
}

// How far a player has to move, who can hang off the edge of both by almost half their width
fn travel(rules: &JumpRules, from: &Rect, to: &Rect) -> f64 {
    let (dx, dy) = ((to.x0 - from.x1).max(from.x0 - to.x1), (to.y0 - from.y1).max(from.y0 - to.y1));
    let further = |d: i32| (d - rules.player_width).max(0) as f64;
    further(dx).hypot(further(dy))
}

fn touch(a: &Rect, b: &Rect) -> bool {
    sweep_hits(a, a, b)
}

fn between(rng: &mut dyn Rng, low: f64, high: f64) -> f64 {
    low + rng.next_f64() * (high - low)
}

fn step(rng: &mut dyn Rng, (low, high): (i32, i32), step: i32) -> i32 {
    low + rng.range(0, (high - low) / step) * step
}

fn choose<T: Copy>(rng: &mut dyn Rng, options: &[T]) -> T {
    options[rng.range(0, options.len() as i32 - 1) as usize]
}

#[cfg(test)]
mod tests {
    use std::sync::LazyLock;
    use kz_map_il::map_il::MapIL;

    use super::*;
    use crate::jump_generators::jump_generator::MapRules;
    use crate::jump_generators::jump_physics::run_up_speed;
    use crate::map_il_generator::MapGenerator;
    use crate::rng::SplitMix64;
    use crate::segment::SegmentPoint;
    use crate::settings::{InputFlags, InputSettings, MapType};

    const SEEDS: u64 = 40;
    const HALF: i32 = 16;
    // A player who stands and jumps
    const CLEARANCE: i32 = 72 + 45;
    const HIGHEST_DUCK_JUMP: i32 = 63;

    fn segment(dimension: SegmentDimension) -> Segment {
        let settings = InputSettings::new(GameType::CS16, MapType::Simple, 0, 1, 1 << InputFlags::EmbedTextures as u32).unwrap();
        let at = SegmentPoint { x: -1, y: -1, z: -1 };
        MapGenerator::new(settings, 0, String::new()).generate_segment(&mut MapIL::default(), at, dimension, 7)
    }

    fn generate(segment: Segment, seed: u64) -> Result<(MapIL, Point), String> {
        let mut map_il = MapIL::default();
        let mut ctx = JumpContext {
            rng: &mut SplitMix64::new(seed),
            map_il: &mut map_il,
            jump_rules: &JumpRules::cs16(),
            map_rules: &MapRules::cs16(),
            segments: &mut vec![],
            segment_index: 7,
        };
        let exit = RhythmGenerator.generate_jumps(&mut ctx, segment)?.convert(segment);
        Ok((map_il, exit))
    }

    // A finished room. Everything but the plan is worked out from the blocks that are in the map.
    struct Room {
        name: String,
        length: Length,
        segment: Segment,
        map_il: MapIL,
        exit: Point,
        plan: Vec<Beat>,
        legs: Vec<Leg>,
    }

    // A jump and the platform it ends on. Getting on a ladder and off it is one of these, just like in the plan.
    #[derive(Debug, Clone)]
    struct Leg {
        kind: Kind,
        // The first one starts on the floor
        from: Option<Solid>,
        to: Solid,
        // Without edge friction
        difficulty: f64,
        // How far it is down from the edge that the jump starts from
        drop: i32,
        wall: Option<Solid>,
        ladder: Option<Ladder>,
        ledge: Option<Solid>,
    }

    impl Leg {
        fn skill(&self) -> f64 {
            self.difficulty + if self.drop >= 70 { 10.0 } else { 0.0 }
        }
    }

    impl Room {
        fn new(length: Length, seed: u64) -> Room {
            let segment = segment(RhythmGenerator.room(GameType::CS16, length));
            let name = format!("{length:?}, seed {seed}");
            let (map_il, exit) = generate(segment, seed).unwrap_or_else(|error| panic!("{name}: {error}"));
            let plan = make_course(&mut SplitMix64::new(seed), &JumpRules::cs16(), &segment).unwrap().0;
            let legs = find_legs(&map_il, &segment);
            Room { name, length, segment, map_il, exit, plan, legs }
        }

        fn floor(&self) -> i32 {
            self.segment.origin.z + WALL_THICKNESS
        }

        fn sky(&self) -> i32 {
            self.segment.origin.z + self.segment.size.d - WALL_THICKNESS
        }

        fn solids(&self) -> Vec<Solid> {
            self.map_il.jump_blocks.iter().chain(self.map_il.ladders.iter().map(|ladder| &ladder.block)).map(solid).collect()
        }
    }

    // Made once for all the tests, because it's the slow part
    static ROOMS: LazyLock<Vec<Room>> = LazyLock::new(|| {
        std::thread::scope(|scope| {
            let makers: Vec<_> = Length::ALL.map(|length| scope.spawn(move || (0..SEEDS).map(|seed| Room::new(length, seed)).collect::<Vec<_>>())).into();
            makers.into_iter().flat_map(|maker| maker.join().unwrap()).collect()
        })
    });

    fn solid(block: &Block) -> Solid {
        let Point { x, y, z } = block.origin;
        Solid { area: Rect { x0: x, y0: y, x1: x + block.size.w, y1: y + block.size.h }, bottom: z, top: z + block.size.d }
    }

    fn platforms(map_il: &MapIL) -> Vec<Solid> {
        map_il.jump_blocks.iter().filter(|block| block.block_type == BlockType::Jump).map(solid).collect()
    }

    fn find_legs(map_il: &MapIL, segment: &Segment) -> Vec<Leg> {
        let platforms = platforms(map_il);
        // What's on top of a ladder isn't a wall
        let structures: Vec<Solid> = map_il.jump_blocks.iter().filter(|block| block.block_type == BlockType::Structure).map(solid)
            .filter(|structure| !map_il.ladders.iter().any(|ladder| solid(&ladder.block).area == structure.area)).collect();
        // A ledge is right below a platform
        let holds = |ledge: &Solid, platform: &Solid| ledge.area.contains(&platform.area) && (64..70).contains(&(platform.top - ledge.top));
        let (ledges, walls): (Vec<Solid>, Vec<Solid>) = structures.into_iter().partition(|structure| platforms.iter().any(|platform| holds(structure, platform)));
        let floor = segment.origin.z + WALL_THICKNESS;
        let first = Leg { kind: Kind::First, from: None, to: platforms[0], difficulty: 0.0, drop: 0, wall: None, ladder: None, ledge: None };
        assert_eq!(first.to.bottom, floor);

        let everything: Vec<Solid> = platforms.iter().chain(&ledges).chain(&walls).copied().chain(map_il.ladders.iter().map(|ladder| solid(&ladder.block))).collect();
        let mut legs = vec![first];
        for pair in platforms.windows(2) {
            let (from, to) = (pair[0], pair[1]);
            let rise = to.top - from.top;
            // Only a ladder gets you up that far, and it goes from the one platform to the other
            let needs_ladder = rise > HIGHEST_DUCK_JUMP;
            let between: Vec<&Solid> = walls.iter().filter(|wall| !needs_ladder && wall.top > to.top && wall.bottom < to.top && sweep_hits(&from.area, &to.area, &wall.area)).collect();
            let goes_up = |ladder: &Ladder| {
                let block = solid(&ladder.block);
                block.bottom - from.top < 72 && block.bottom > from.top && block.top > to.top && ladder_gap(ladder, &to).is_some_and(|gap| gap < 200)
            };
            let ladders: Vec<&Ladder> = map_il.ladders.iter().filter(|ladder| needs_ladder && goes_up(ladder)).collect();
            let (kind, difficulty) = match (between.as_slice(), ladders.as_slice()) {
                ([], [ladder]) => (Kind::Ladder, ladder_gap(ladder, &to).unwrap() as f64 / reach_off_ladder(solid(&ladder.block).top - to.top)),
                ([_], []) => (Kind::Strafe, flat_gap(&from.area, &to.area, rise)),
                ([], []) => (Kind::Plain, flat_gap(&from.area, &to.area, rise)),
                _ => panic!("too much is in the way from {from:?} to {to:?}: {between:?} and {ladders:?}"),
            };
            let mut leg = Leg {
                kind,
                from: Some(from),
                to,
                difficulty,
                drop: if needs_ladder { 0 } else { drop_at_edge(&from, &to, floor, &everything) },
                wall: between.first().map(|wall| **wall),
                ladder: ladders.first().map(|ladder| (*ladder).clone()),
                ledge: ledges.iter().find(|ledge| holds(ledge, &from)).copied(),
            };
            if kind == Kind::Plain && rise >= 48 {
                leg.kind = Kind::Duck;
            } else if kind == Kind::Plain && leg.skill() >= 215.0 {
                leg.kind = Kind::Long;
            }
            legs.push(leg);
        }
        for (found, all) in [
            (legs.iter().filter(|leg| leg.wall.is_some()).count(), walls.len()),
            (legs.iter().filter(|leg| leg.ladder.is_some()).count(), map_il.ladders.len()),
            (legs.iter().filter(|leg| leg.ledge.is_some()).count(), ledges.len()),
        ] {
            assert_eq!(found, all);
        }
        legs
    }

    // Down to the lowest place in the 32 units past the edge, on the side of the jump
    fn drop_at_edge(from: &Solid, to: &Solid, floor: i32, solids: &[Solid]) -> i32 {
        let (a, b) = (from.area, to.area);
        let past_the_edge = [
            (b.x0 > a.x1).then_some(Rect { x0: a.x1, x1: a.x1 + 32, ..a }),
            (b.x1 < a.x0).then_some(Rect { x0: a.x0 - 32, x1: a.x0, ..a }),
            (b.y0 > a.y1).then_some(Rect { y0: a.y1, y1: a.y1 + 32, ..a }),
            (b.y1 < a.y0).then_some(Rect { y0: a.y0 - 32, y1: a.y0, ..a }),
        ];
        past_the_edge.into_iter().flatten().map(|strip| {
            let below: Vec<&Solid> = solids.iter().filter(|solid| solid.top <= from.top && sweep_hits(&strip, &strip, &solid.area)).collect();
            let along_y = strip.x0 >= a.x1 || strip.x1 <= a.x0;
            let places = if along_y { strip.y0..strip.y1 } else { strip.x0..strip.x1 };
            let lowest = places.map(|at| {
                let place = if along_y { Rect { y0: at, y1: at + 1, ..strip } } else { Rect { x0: at, x1: at + 1, ..strip } };
                below.iter().filter(|solid| sweep_hits(&place, &place, &solid.area)).map(|solid| solid.top).max().unwrap_or(floor)
            }).min().unwrap();
            from.top - lowest
        }).max().unwrap()
    }

    // How far a platform is from the face of a ladder, if that faces at least half of the platform
    fn ladder_gap(ladder: &Ladder, to: &Solid) -> Option<i32> {
        let block = solid(&ladder.block).area;
        let shared = |a: (i32, i32), b: (i32, i32)| a.1.min(b.1) - a.0.max(b.0);
        let to = to.area;
        let (gap, shared) = match ladder.direction {
            Direction::East => (to.x0 - block.x1, shared((to.y0, to.y1), (block.y0, block.y1))),
            Direction::West => (block.x0 - to.x1, shared((to.y0, to.y1), (block.y0, block.y1))),
            Direction::North => (to.y0 - block.y1, shared((to.x0, to.x1), (block.x0, block.x1))),
            Direction::South => (block.y0 - to.y1, shared((to.x0, to.x1), (block.x0, block.x1))),
            _ => panic!("a ladder faces {:?}", ladder.direction),
        };
        (gap > 0 && shared >= 32).then_some(gap)
    }

    // The gap of a flat jump that's just as hard, or infinity if it's too high
    fn flat_gap(from: &Rect, to: &Rect, rise: i32) -> f64 {
        let apart = |a0: i32, a1: i32, b0: i32, b1: i32| (((b0 - a1).max(a0 - b1) - 32).max(0)) as f64;
        let travel = apart(from.x0, from.x1, to.x0, to.x1).hypot(apart(from.y0, from.y1, to.y0, to.y1));
        let under_root = |rise: i32| 72000.0 - 1600.0 * (rise - 18) as f64;
        if under_root(rise) < 0.0 {
            return f64::INFINITY;
        }
        let time = |rise: i32| (268.328 + under_root(rise).sqrt()) / 800.0;
        32.0 + travel * time(0) / time(rise)
    }

    fn reach_off_ladder(drop: i32) -> f64 {
        270.0 * (2.0 * (drop + 18).max(0) as f64 / 800.0).sqrt() + 32.0
    }

    // What a jump stands for in the plan, measured from the blocks
    fn effort(room: &Room, leg: &Leg) -> f64 {
        match leg.kind {
            Kind::Strafe => leg.skill() + 2.0 * around_wall(room, leg).sticks_out as f64,
            Kind::Ladder => 160.0 + (leg.difficulty - 0.806) / (0.874 - 0.806) * 52.0,
            _ => leg.skill(),
        }
    }

    struct AroundWall {
        // How far the wall sticks out past the platforms, on the side that you go around and on the other one
        sticks_out: i32,
        other_end: i32,
        // The space between the other end and the side of the room
        behind: i32,
        way_round: Rect,
        // The size of the platform before it, across the jump and along it
        run_up: (i32, i32),
    }

    // The side to go around is the one where both platforms end at the same place, with space beside the wall
    fn around_wall(room: &Room, leg: &Leg) -> AroundWall {
        let wall = leg.wall.unwrap().area;
        let ways: Vec<AroundWall> = [false, true].into_iter().filter_map(|mirrored| {
            let view = View { swapped: wall.w() > wall.h(), backwards: false, mirrored };
            let [from, to, wall, inside] = [leg.from.unwrap().area, leg.to.area, wall, inside(room)].map(|area| view.see(area));
            let way_round = Rect { x0: from.x0.min(to.x0), x1: from.x1.max(to.x1), y0: wall.y1, y1: wall.y1 + 64 };
            (from.y1 == to.y1 && inside.contains(&way_round)).then(|| AroundWall {
                sticks_out: wall.y1 - from.y1,
                other_end: from.y0.min(to.y0) - wall.y0,
                behind: wall.y0 - inside.y0,
                way_round: view.back(way_round),
                run_up: (from.h(), from.w()),
            })
        }).filter(|way| way.sticks_out <= 24).collect();
        assert_eq!(ways.len(), 1, "{}: {leg:?}", room.name);
        ways.into_iter().next().unwrap()
    }

    fn inside(room: &Room) -> Rect {
        let Segment { origin, size, .. } = room.segment;
        Rect { x0: origin.x, y0: origin.y, x1: origin.x + size.w, y1: origin.y + size.h }.grown(-WALL_THICKNESS)
    }

    #[test]
    fn the_flat_gap_matches_known_jumps() {
        for (gap, rise) in [(230, 0), (254, -32), (215, 16), (198, 32), (158, 56)] {
            let flat = flat_gap(&Rect { x0: 0, y0: 0, x1: 64, y1: 64 }, &Rect { x0: 64 + gap, y0: 0, x1: 128 + gap, y1: 64 }, rise);
            assert!((flat - 230.0).abs() < 1.0, "a gap of {gap} at {rise} is {flat}");
        }
    }

    #[test]
    fn every_room_has_every_kind_of_jump_within_its_limits() {
        for room in ROOMS.iter() {
            let of = |kind: Kind| room.legs.iter().filter(move |leg| leg.kind == kind);
            let longs: Vec<f64> = of(Kind::Long).map(Leg::skill).collect();
            assert!(longs.iter().any(|&long| long >= 225.0), "{}: {longs:?}", room.name);
            assert!(longs.iter().all(|long| (215.0..=240.0).contains(long)) && longs.iter().filter(|&&long| long > 235.0).count() <= 1, "{}: {longs:?}", room.name);
            assert!(of(Kind::Ladder).all(|leg| (0.78..=0.88).contains(&leg.difficulty)));
            for (kind, limits) in [(Kind::Plain, 160.0..=215.0), (Kind::Duck, 170.0..=215.0), (Kind::Strafe, 144.0..=176.0)] {
                for leg in of(kind) {
                    assert!(limits.contains(&leg.skill()), "{}: the skill of {leg:?} is {}", room.name, leg.skill());
                }
            }

            let fewest = match room.length {
                Length::Min => [3, 2, 2, 1],
                Length::Medium => [5, 3, 3, 2],
                Length::Long => [6, 5, 5, 3],
                Length::Max => [8, 7, 7, 4],
            };
            for (kind, fewest) in [Kind::Long, Kind::Duck, Kind::Strafe, Kind::Ladder].into_iter().zip(fewest) {
                assert!(of(kind).count() >= fewest, "{}: only {} {kind:?} jumps", room.name, of(kind).count());
                // And they aren't all at one end
                let at: Vec<f64> = (0..room.legs.len()).filter(|&i| room.legs[i].kind == kind).map(|i| i as f64 / room.legs.len() as f64).collect();
                assert!(at.len() == 1 || at[0] < 0.6 && at[at.len() - 1] > 0.4, "{}: all {kind:?} jumps are at {at:?}", room.name);
            }
            assert!(room.legs.windows(2).all(|pair| pair[0].kind != pair[1].kind));

            for leg in &room.legs {
                assert!(leg.to.area.w().min(leg.to.area.h()) >= 48);
                let Some(from) = leg.from else {
                    assert!((8..=45).contains(&(leg.to.top - room.floor())));
                    continue;
                };
                let rise = leg.to.top - from.top;
                match leg.kind {
                    Kind::Plain => assert!((-80..=36).contains(&rise)),
                    Kind::Duck => assert!((48..=60).contains(&rise)),
                    Kind::Long => {
                        assert!((0..=16).contains(&rise));
                        let (a, b) = (from.area, leg.to.area);
                        // Straight ahead, with a run-up. There's only a ledge if it makes a difference.
                        assert_eq!(leg.ledge.is_some(), leg.drop < 70 && from.top - room.floor() >= 70);
                        let (run_up, landing, shared) = if a.x0.max(b.x0) < a.x1.min(b.x1) {
                            (a.h(), b.h(), a.x1.min(b.x1) - a.x0.max(b.x0))
                        } else {
                            (a.w(), b.w(), a.y1.min(b.y1) - a.y0.max(b.y0))
                        };
                        assert!(run_up >= 96 && landing >= 48 && shared >= 48, "{}: {leg:?}", room.name);
                    }
                    Kind::Strafe => assert_eq!(rise, 0),
                    _ => {}
                }
                assert!(leg.kind == Kind::Long || leg.ledge.is_none());
            }
            let end = room.legs.last().unwrap().to;
            assert!(end.area.w().min(end.area.h()) >= 64);
            assert_eq!(room.exit, Point { x: (end.area.x0 + end.area.x1) / 2, y: (end.area.y0 + end.area.y1) / 2, z: end.top });
        }
    }

    #[test]
    fn rooms_follow_their_rhythm() {
        for room in ROOMS.iter() {
            assert_eq!(room.legs.len(), room.plan.len());
            for (leg, beat) in room.legs.iter().zip(&room.plan).skip(1) {
                assert_eq!(leg.kind, beat.kind, "{}", room.name);
                let effort = effort(room, leg);
                assert!((effort - beat.effort).abs() < 1.01, "{}: a {:?} jump is {effort:.1} instead of {:.1}", room.name, leg.kind, beat.effort);
            }

            // The curve is also there without the plan's numbers, which only say where the phrases are
            let played: Vec<(Phrase, f64)> = room.plan.iter().zip(&room.legs).skip(1).map(|(beat, leg)| (beat.phrase, effort(room, leg))).collect();
            let phrases: Vec<&[(Phrase, f64)]> = played.chunk_by(|a, b| a.0 == b.0).collect();
            let hardest = |phrase: &[(Phrase, f64)]| phrase.iter().map(|jump| jump.1).fold(0.0, f64::max);
            let easiest = |phrase: &[(Phrase, f64)]| phrase.iter().map(|jump| jump.1).fold(f64::MAX, f64::min);
            for (i, phrase) in phrases.iter().enumerate() {
                match phrase[0].0 {
                    Phrase::Intro => assert_eq!(i, 0),
                    Phrase::BuildUp => assert!(phrase.is_sorted_by(|a, b| a.1 < b.1) && hardest(phrase) < easiest(phrases[i + 1]), "{}: {phrases:?}", room.name),
                    Phrase::Peak => assert_eq!(phrase[phrase.len() - 1].1, hardest(phrase)),
                    Phrase::Breather => assert!(hardest(phrase) < 173.0 && hardest(phrase) < easiest(phrases[i - 1]).min(easiest(phrases[i + 1])), "{}: {phrases:?}", room.name),
                }
            }
            // Every peak is harder than the last one, and the room ends with the hardest
            let peaks: Vec<f64> = phrases.iter().filter(|phrase| phrase[0].0 == Phrase::Peak).map(|phrase| hardest(phrase)).collect();
            assert!(peaks.is_sorted_by(|a, b| a < b), "{}: {peaks:?}", room.name);
            assert_eq!(played[played.len() - 1].1, peaks[peaks.len() - 1]);
        }
    }

    // You can see the rhythm as well: there's space to rest after a peak, and the peak itself is on small platforms
    #[test]
    fn platforms_are_bigger_in_a_breather() {
        for room in ROOMS.iter() {
            let side = |leg: &Leg| leg.to.area.w().min(leg.to.area.h());
            for (at, beat) in room.plan.iter().enumerate() {
                let side = side(&room.legs[at]);
                match beat.phrase {
                    Phrase::Breather => assert!(side >= 112),
                    Phrase::Peak => assert!(side <= 96),
                    _ => {}
                }
            }
        }
    }

    #[test]
    fn nothing_can_be_skipped() {
        for room in ROOMS.iter() {
            let name = &room.name;
            for (i, leg) in room.legs.iter().enumerate() {
                let to = leg.to;
                assert!(i == 0 || to.top - room.floor() > 64, "{name}: platform {i} can be reached from the floor");
                if let Some(ladder) = &leg.ladder {
                    let (climbable, below) = (solid(&ladder.climbable()), leg.from.unwrap());
                    assert!(climbable.bottom - room.floor() >= 128);
                    assert!(to.top - below.top > HIGHEST_DUCK_JUMP, "{name}: platform {i} can be reached without its ladder");
                    // It can be grabbed with the head
                    for earlier in &room.legs[..i - 1] {
                        let difficulty = flat_gap(&earlier.to.area, &climbable.area, climbable.bottom - 72 - earlier.to.top);
                        assert!(difficulty > 250.0, "{name}: the ladder to platform {i} can be reached from {earlier:?}");
                    }
                    for later in &room.legs[i + 1..] {
                        let drop = climbable.top - later.to.top;
                        assert!(drop <= -18 || flat_gap(&climbable.area, &later.to.area, 0) - 32.0 > 1.2 * (reach_off_ladder(drop) - 32.0), "{name}: you can jump off a ladder to {later:?}");
                    }
                }
                if let Some(ledge) = leg.ledge {
                    // It doesn't lead anywhere, not even back up
                    assert!(ledge.top - room.floor() > 64 && leg.from.unwrap().top - ledge.top > HIGHEST_DUCK_JUMP);
                    for later in &room.legs[i..] {
                        assert!(flat_gap(&ledge.area, &later.to.area, later.to.top - ledge.top) > 250.0, "{name}: {later:?} can be reached from {ledge:?}");
                        let Some(climbable) = later.ladder.as_ref().map(|ladder| solid(&ladder.climbable())) else { continue };
                        assert!(flat_gap(&ledge.area, &climbable.area, climbable.bottom - 72 - ledge.top) > 250.0);
                    }
                }
                for later in room.legs.iter().skip(i + 2) {
                    let difficulty = flat_gap(&to.area, &later.to.area, later.to.top - to.top);
                    assert!(difficulty > 250.0, "{name}: platform {i} is only {difficulty} from {later:?}");
                }
            }
        }
    }

    #[test]
    fn blocks_are_in_the_room_and_do_not_touch() {
        for room in ROOMS.iter() {
            let (name, seg, solids) = (&room.name, &room.segment, room.solids());
            let off_the_walls = inside(room).grown(-16);
            for (i, a) in solids.iter().enumerate() {
                assert!(off_the_walls.contains(&a.area) && a.bottom >= room.floor() && a.top <= room.sky() && a.bottom < a.top, "{name}: {a:?}");
                for b in &solids[..i] {
                    assert!(a.bottom >= b.top || b.bottom >= a.top || !sweep_hits(&a.area, &a.area, &b.area), "{name}: {a:?} is in {b:?}");
                }
            }
            for platform in platforms(&room.map_il) {
                assert!(platform.top + CLEARANCE <= room.sky() && platform.top - room.floor() <= 550);
                let above = Flight { from: platform.area.grown(32), to: platform.area.grown(32), bottom: platform.top, top: platform.top + CLEARANCE };
                assert!(!solids.iter().any(|other| *other != platform && above.hits(other)), "{name}: no space above {platform:?}");
            }
            // The player arrives there, and also has some space to run
            let start = seg.player_start;
            let arrives = Rect::point(start.x, start.y).grown(ZONE_SIDE / 2);
            assert!(!solids.iter().any(|other| Flight { from: arrives, to: arrives, bottom: room.floor(), top: room.floor() + CLEARANCE }.hits(other)));

            let blocks = room.map_il.jump_blocks.iter().chain(room.map_il.ladders.iter().map(|ladder| &ladder.block));
            assert!(blocks.into_iter().all(|block| block.group_id == "7"));
        }
    }

    // The lines that a player's middle can take from one place to another, who can hang off the edge of both
    fn lines(from: Rect, to: Rect) -> impl Iterator<Item = ((f64, f64), (f64, f64))> {
        let spots = |r: Rect| -> Vec<(f64, f64)> {
            let r = r.grown(HALF);
            let along = |low: i32, high: i32| [low as f64 + 0.01, (low + high) as f64 / 2.0, high as f64 - 0.01];
            along(r.x0, r.x1).into_iter().flat_map(|x| along(r.y0, r.y1).map(|y| (x, y))).collect()
        };
        let ends = spots(to);
        spots(from).into_iter().flat_map(move |start| ends.clone().into_iter().map(move |end| (start, end)))
    }

    fn hits(((x0, y0), (x1, y1)): ((f64, f64), (f64, f64)), other: &Rect) -> bool {
        let (steps, half) = (40, HALF as f64);
        (0..=steps).any(|step| {
            let part = step as f64 / steps as f64;
            let (x, y) = (x0 + (x1 - x0) * part, y0 + (y1 - y0) * part);
            x + half > other.x0 as f64 && x - half < other.x1 as f64 && y + half > other.y0 as f64 && y - half < other.y1 as f64
        })
    }

    #[test]
    fn nothing_is_in_the_way() {
        std::thread::scope(|scope| {
            for part in ROOMS.chunks(ROOMS.len() / 4) {
                scope.spawn(move || part.iter().for_each(nothing_is_in_the_way_in));
            }
        });
    }

    fn nothing_is_in_the_way_in(room: &Room) {
        let solids = room.solids();
        let start = Rect::point(room.segment.player_start.x, room.segment.player_start.y);
        let check = |from: Rect, to: Rect, bottom: i32, top: i32, except: &[Option<Solid>]| {
            let around = Rect { x0: from.x0.min(to.x0), y0: from.y0.min(to.y0), x1: from.x1.max(to.x1), y1: from.y1.max(to.y1) }.grown(32);
            for other in solids.iter().filter(|other| other.top > bottom && other.bottom < top && sweep_hits(&around, &around, &other.area)) {
                assert!(except.contains(&Some(*other)) || !lines(from, to).any(|line| hits(line, &other.area)), "{}: {other:?} is in the way from {from:?} to {to:?}", room.name);
            }
        };
        for leg in &room.legs {
            let to = leg.to;
            let Some(from) = leg.from else {
                check(start, to.area, room.floor(), to.top + CLEARANCE, &[Some(to)]);
                continue;
            };
            if let Some(ladder) = &leg.ladder {
                // Up to the ladder, along it, and off it. A player who climbs is in front of it, and touches it.
                let (block, climbable) = (solid(&ladder.block), solid(&ladder.climbable()));
                let (x, y) = climbable.area.centre();
                let middle = Rect::point(x as i32, y as i32);
                let (dx, dy) = block.area.offset_to(&climbable.area);
                let out = |d: f64| if d == 0.0 { 0 } else { (HALF - 2) * d.signum() as i32 };
                let on_it = Rect { x0: middle.x0 + out(dx), y0: middle.y0 + out(dy), x1: middle.x1 + out(dx), y1: middle.y1 + out(dy) };
                let head = climbable.top + 72;
                let above = solids.iter().copied().find(|other| other.area == block.area && other.bottom == block.top);
                assert!(above.is_some_and(|above| above.top == room.sky()));
                let own = [Some(from), Some(block), above];
                check(from.area, on_it.grown(-HALF), from.top, from.top + CLEARANCE, &own);
                check(on_it.grown(-HALF), on_it.grown(-HALF), from.top, head, &own);
                check(on_it.grown(-HALF), to.area, to.top, head, &[Some(to), Some(block), above]);
            } else {
                check(from.area, to.area, from.top.min(to.top), from.top.max(to.top) + CLEARANCE, &[Some(from), Some(to), leg.wall]);
                assert!(leg.ledge.is_none_or(|ledge| ledge.top < from.top.min(to.top)));
            }
        }
    }

    #[test]
    fn walls_have_to_be_strafed_around() {
        for room in ROOMS.iter() {
            for leg in room.legs.iter().filter(|leg| leg.kind == Kind::Strafe) {
                let (name, from, to, wall) = (&room.name, leg.from.unwrap(), leg.to, leg.wall.unwrap());
                assert!(lines(from.area, to.area).all(|line| hits(line, &wall.area)), "{name}: there's a straight line past {wall:?}");
                assert!(wall.bottom < from.top && wall.top - from.top >= 112);

                let around = around_wall(room, leg);
                assert!((8..=24).contains(&around.sticks_out), "{name}: a wall sticks out {}", around.sticks_out);
                // Going around the other end is much too far, unless it's too close to the side of the room to get through
                let other_way = 2.0 * (around.other_end as f64).hypot((leg.difficulty - 32.0) / 2.0);
                assert!(other_way > 250.0 || around.behind < 32, "{name}: the other end of a wall sticks out {}", around.other_end);

                let flight = Flight { from: around.way_round, to: around.way_round, bottom: from.top, top: from.top + CLEARANCE };
                assert!(!room.solids().iter().any(|other| flight.hits(other)), "{name}: something is in the way around {wall:?}");
                let (width, length) = around.run_up;
                assert!(width >= 64 && length >= 64);
                assert!(turning_jump_lands(width, length, leg.difficulty as i32, around.sticks_out), "{name}: a turn doesn't get around {wall:?}");

                // Nobody can get on top, also not from a ladder
                if wall.top < room.sky() {
                    for other in &room.legs {
                        for place in [Some(other.to), other.ledge].into_iter().flatten() {
                            assert!(flat_gap(&place.area, &wall.area, wall.top - place.top) > 250.0, "{name}: {wall:?} can be reached from {place:?}");
                        }
                        if let Some(climbable) = other.ladder.as_ref().map(|ladder| solid(&ladder.climbable())) {
                            assert!(climbable.top + 18 <= wall.top || flat_gap(&climbable.area, &wall.area, 0) - 32.0 > 1.2 * (reach_off_ladder(climbable.top - wall.top) - 32.0));
                        }
                    }
                }
            }
        }
    }

    // Jumps off the corner next to the end of the wall, and turns back while strafing
    fn turning_jump_lands(width: i32, length: i32, gap: i32, sticks_out: i32) -> bool {
        let rules = JumpRules::cs16();
        let half = HALF as f64;
        let (near, far) = ((gap - WALL_THICKNESS) as f64 / 2.0 - half, (gap + WALL_THICKNESS) as f64 / 2.0 + half);
        let tick = 1.0 / rules.tick_rate;
        // `out` is how far the middle of the player is past the side of the platforms, `along` how far past the edge
        (0..60).step_by(2).flat_map(|degrees| [80.0, 120.0, 160.0].map(|turn| (degrees, turn))).any(|(degrees, turn)| {
            let mut direction = (degrees as f64).to_radians();
            let speed = run_up_speed(&rules, (length as f64 / direction.cos()).min(width as f64 / direction.sin()));
            let (mut out, mut along) = (half - 0.01, half - 0.01);
            let mut velocity = (speed * direction.sin(), speed * direction.cos());
            let (mut height, mut climb) = (0.0, rules.jump_speed - rules.gravity * tick / 2.0);
            loop {
                direction -= f64::to_radians(turn) * tick;
                let sideways = (-direction.cos(), direction.sin());
                let missing = rules.air_max_wish_speed - (velocity.0 * sideways.0 + velocity.1 * sideways.1);
                let push = (rules.air_accelerate * rules.max_speed * tick).min(missing).max(0.0);
                velocity = (velocity.0 + push * sideways.0, velocity.1 + push * sideways.1);

                out += velocity.0 * tick;
                along += velocity.1 * tick;
                height += climb * tick;
                climb -= rules.gravity * tick;
                let touches_wall = along > near && along < far && out < sticks_out as f64 + half;
                if touches_wall || out + half > (sticks_out + 64) as f64 {
                    return false;
                }
                if climb < 0.0 && height <= 0.0 {
                    return (gap as f64 - half..=gap as f64 + 48.0 + half).contains(&along) && (-48.0 - half..=half).contains(&out);
                }
            }
        })
    }

    #[test]
    fn ladders_can_be_reached_and_jumped_off() {
        for room in ROOMS.iter() {
            for leg in room.legs.iter().filter(|leg| leg.kind == Kind::Ladder) {
                let (name, ladder, from) = (&room.name, leg.ladder.as_ref().unwrap(), leg.from.unwrap());
                let climbable = solid(&ladder.climbable());
                assert!((64..=128).contains(&(climbable.top - leg.to.top)));
                assert!(climbable.area.w().max(climbable.area.h()) >= 64);
                assert!(climbable.top + 72 <= room.sky());

                // It starts below the head of a player on the platform, who is on the side where it can be climbed
                assert!(climbable.bottom - from.top < 72, "{name}: {climbable:?} is too high for {from:?}");
                let hop = flat_gap(&from.area, &climbable.area, 0);
                assert!((115.0..=205.0).contains(&hop), "{name}: the jump to a ladder is {hop}");
                assert!(!lines(from.area, climbable.area).any(|line| hits(line, &solid(&ladder.block).area)) || ladder_side(ladder, &from) >= 32);
                assert!(ladder_side(ladder, &from) >= 32, "{name}: {from:?} isn't in front of the ladder");
            }
        }
    }

    // How far a platform is in front of a ladder
    fn ladder_side(ladder: &Ladder, from: &Solid) -> i32 {
        let (block, from) = (solid(&ladder.block).area, from.area);
        match ladder.direction {
            Direction::East => from.x0 - block.x1,
            Direction::West => block.x0 - from.x1,
            Direction::North => from.y0 - block.y1,
            _ => block.y0 - from.y1,
        }
    }

    // A player who doesn't strafe, starts with their middle on one edge of the platform and jumps just before the other
    #[test]
    fn jumps_without_a_trick_land_when_played_tick_by_tick() {
        let rules = JumpRules::cs16();
        let tick = 1.0 / rules.tick_rate;
        for room in ROOMS.iter() {
            for leg in room.legs.iter().filter(|leg| matches!(leg.kind, Kind::Plain | Kind::Duck)) {
                let (from, to) = (leg.from.unwrap(), leg.to);
                let apart = |a0: i32, a1: i32, b0: i32, b1: i32| (((b0 - a1).max(a0 - b1) - 32).max(0)) as f64;
                let to_go = apart(from.area.x0, from.area.x1, to.area.x0, to.area.x1).hypot(apart(from.area.y0, from.area.y1, to.area.y0, to.area.y1));
                let speed = run_up_speed(&rules, from.area.w().min(from.area.h()) as f64 + 16.0);
                let rise = (to.top - from.top) as f64;
                // An edge that slows the player down makes it as hard as a jump that's a bit further
                let to_go = to_go * (leg.skill() - 32.0) / (leg.difficulty - 32.0);
                let (mut moved, mut height, mut climb) = (0.0, 0.0, rules.jump_speed - rules.gravity * tick / 2.0);
                // Ducking pulls the feet up by 18
                while climb > 0.0 || height + 18.0 > rise {
                    height += climb * tick;
                    climb -= rules.gravity * tick;
                    moved += speed * tick;
                }
                assert!(moved >= to_go, "{}: {leg:?} only gets {moved:.0} of {to_go:.0}", room.name);
            }
        }
    }

    #[test]
    fn longer_rooms_are_bigger_and_have_more_jumps() {
        // Getting on a ladder and off it are two jumps
        let jumps = |length: Length| ROOMS.iter().filter(move |room| room.length == length).map(|room| room.legs.len() + room.map_il.ladders.len());
        let range = |length: Length| (jumps(length).min().unwrap(), jumps(length).max().unwrap());
        assert_eq!(Length::ALL.map(range), [(18, 22), (30, 36), (46, 54), (62, 72)]);
        let space = Length::ALL.map(|length| RhythmGenerator.room(GameType::CS16, length)).map(|room| room.w * room.h * room.d);
        assert!(space.is_sorted_by(|a, b| a < b));
    }

    #[test]
    fn seeds_give_different_rooms_but_always_the_same_one() {
        for length in Length::ALL {
            let rooms: Vec<&Room> = ROOMS.iter().filter(|room| room.length == length).collect();
            let different = |mut found: Vec<String>| {
                found.sort();
                found.dedup();
                found.len()
            };
            assert_eq!(different(rooms.iter().map(|room| format!("{:?}", room.map_il.jump_blocks)).collect()), rooms.len());
            let orders = different(rooms.iter().map(|room| format!("{:?}", room.legs.iter().map(|leg| leg.kind).collect::<Vec<_>>())).collect());
            assert!(orders * 10 >= rooms.len() * 9, "{length:?} has only {orders} different orders");
            for (seed, room) in rooms.iter().enumerate().step_by(10) {
                assert_eq!(generate(room.segment, seed as u64).unwrap(), (room.map_il.clone(), room.exit));
            }
        }
    }

    // Some long jumps start above a ledge, which makes them longer. Players can tell from the ledge.
    #[test]
    fn long_jumps_are_longer_without_edge_friction() {
        let gaps = |low: bool| -> Vec<f64> {
            ROOMS.iter().flat_map(|room| &room.legs).filter(|leg| leg.kind == Kind::Long && (leg.drop < 70) == low).map(|leg| leg.difficulty).collect()
        };
        let (low, high) = (gaps(true), gaps(false));
        assert!(low.len() * 5 > high.len() && high.len() * 5 > low.len(), "{} and {}", low.len(), high.len());
        assert!(low.iter().all(|gap| *gap >= 215.0) && high.iter().all(|gap| *gap <= 230.0));
    }

    #[test]
    fn every_rhythm_is_complete_and_not_dull() {
        for (length, seed) in Length::ALL.into_iter().flat_map(|length| (0..1000).map(move |seed| (length, seed))) {
            let beats = write_rhythm(&mut SplitMix64::new(seed), length);
            let count = |kind: Kind| beats.iter().filter(|beat| beat.kind == kind).count();
            let waves = beats.chunk_by(|a, b| a.phrase == b.phrase).filter(|beats| beats[0].phrase == Phrase::Peak).count();
            assert!(count(Kind::First) == 1 && count(Kind::Long) > waves);
            assert!(count(Kind::Duck) >= waves && count(Kind::Strafe) >= waves && count(Kind::Ladder) >= waves / 2);
            let same = |a: usize, b: usize| beats[a].kind == beats[b].kind;
            assert!((1..beats.len()).all(|i| !same(i, i - 1)), "{beats:?}");
            // Only a peak's long jumps are in there before the others, so they can still be part of a repeat
            assert!((3..beats.len()).all(|i| !(same(i, i - 2) && same(i - 1, i - 3)) || beats[i].kind == Kind::Long), "{beats:?}");

            for beat in &beats {
                let limits = match beat.kind {
                    Kind::First => 0.0..=0.0,
                    Kind::Plain => 160.0..=214.0,
                    Kind::Duck => 171.0..=214.0,
                    Kind::Strafe | Kind::Ladder => 160.0..=212.0,
                    Kind::Long => 215.0..=239.5,
                };
                assert!(limits.contains(&beat.effort), "{beat:?}");
            }
        }
    }

    #[test]
    fn a_room_without_space_is_an_error() {
        let error = generate(segment(SegmentDimension { w: 1, h: 1, d: 1 }), 1).err();
        assert_eq!(error, Some("RhythmGenerator found no rhythm that fits in room 7".to_string()));
    }
}
