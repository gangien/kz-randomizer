use kz_map_il::geometry::{Dimension, Point};
use kz_map_il::map_il::{Block, BlockType};
use crate::map_il_generator::WALL_THICKNESS;
use crate::rng::Rng;
use crate::segment::{IntraSegmentPoint, Segment, SegmentDimension, SEGMENT_UNIT};
use crate::settings::{GameType, Length};
use super::jump_generator::{JumpContext, JumpGenerator};

// Leaves corridors 106 to 109 wide
const CELLS_PER_UNIT: i32 = 4;
const MAZE_WALL: i32 = 16;
// How far it is from cell to cell for a player who cuts corners, and how much shorter each turn makes that. Measured over
// 600 mazes, where this was between 6% too low and 3% too high. It's only used to choose a maze.
const CELL_WALK: f64 = 121.0;
const CUT_PER_TURN: f64 = 50.0;
// About one maze in 18 is as long as it should be
const ATTEMPTS: usize = 1000;

// A maze without loops, so there's one way to the exit and everything else is a dead end. The walls go up to the sky:
// players can't see over them, and can't get over them on each other's heads either. That hardly costs lightmap, because
// only the textures of sides higher than 256 are stretched when a map would need too much of it.
pub struct MazeGenerator;

impl JumpGenerator for MazeGenerator {
    fn name(&self) -> &'static str {
        "Maze"
    }

    fn room(&self, _game_type: GameType, length: Length) -> SegmentDimension {
        let side = match length {
            Length::Min => 2,
            Length::Medium => 3,
            Length::Long => 4,
        };
        SegmentDimension { w: side, h: side, d: 1 }
    }

    // The middle of the first cell
    fn start(&self, segment: Segment) -> (Point, i32) {
        let corner = Lanes::new(segment.segment_dimension).point(0);
        let side = corner.x.min(corner.y) * 2;
        (Point { z: segment.player_start.z, ..corner.convert(segment) }, side)
    }

    fn floor_teleports(&self) -> bool {
        false
    }

    fn generate_jumps(&self, ctx: &mut JumpContext, segment: Segment) -> Result<IntraSegmentPoint, String> {
        let lanes = Lanes::new(segment.segment_dimension);
        let (shortest, longest) = seconds(segment.segment_dimension);
        let speed = ctx.jump_rules.max_speed;

        let (maze, exit) = (0..ATTEMPTS)
            .find_map(|_| {
                let maze = Maze::dig(&mut *ctx.rng, lanes.x.len(), lanes.y.len());
                let (exit, distance) = maze.farthest();
                (shortest * speed..=longest * speed).contains(&distance).then_some((maze, exit))
            })
            .ok_or_else(|| format!("MazeGenerator found no maze of the right length for room {}", ctx.segment_index))?;

        let height = Dimension::from(segment.segment_dimension).d - WALL_THICKNESS * 2;
        ctx.map_il.jump_blocks.extend(maze.walls(&lanes).into_iter().map(|wall| Block {
            block_type: BlockType::Wall,
            origin: IntraSegmentPoint { x: wall.x.0, y: wall.y.0, z: 0 }.convert(segment),
            size: Dimension { w: wall.x.1 - wall.x.0, h: wall.y.1 - wall.y.0, d: height },
            group_id: ctx.segment_index.to_string(),
        }));
        Ok(lanes.point(exit))
    }
}

// How long the way to the exit may take without mistakes. A bit less than what's wanted, because the distance is a guess.
fn seconds(room: SegmentDimension) -> (f64, f64) {
    match room.w {
        ..=2 => (9.3, 10.7),
        3 => (25.8, 29.2),
        _ => (46.0, 58.8),
    }
}

type Span = (i32, i32);

struct Wall {
    x: Span,
    y: Span,
}

// Where the cells are, from wall to wall
struct Lanes {
    x: Vec<Span>,
    y: Vec<Span>,
}

impl Lanes {
    fn new(room: SegmentDimension) -> Lanes {
        let along = |units: i32| {
            let count = units * CELLS_PER_UNIT;
            let size = units * SEGMENT_UNIT - WALL_THICKNESS * 2 + MAZE_WALL;
            (0..count).map(|i| (size * i / count, size * (i + 1) / count - MAZE_WALL)).collect()
        };
        Lanes { x: along(room.w), y: along(room.h) }
    }

    // The middle of a cell, on the floor
    fn point(&self, cell: usize) -> IntraSegmentPoint {
        let (x, y) = (self.x[cell % self.x.len()], self.y[cell / self.x.len()]);
        IntraSegmentPoint { x: (x.0 + x.1) / 2, y: (y.0 + y.1) / 2, z: 0 }
    }
}

// Cells are numbered from west to east, and then from south to north
struct Maze {
    width: usize,
    height: usize,
    // The cell that each one was dug from
    from: Vec<Option<usize>>,
    // In the order they were dug
    cells: Vec<usize>,
}

impl Maze {
    fn dig(rng: &mut dyn Rng, width: usize, height: usize) -> Maze {
        // Digging on from the newest cell makes long winding corridors (a recursive backtracker), and from any other cell
        // makes many short dead ends (like Prim's algorithm). Each maze has its own mix, and its own taste for corridors
        // that are straight, or go one way more than the other.
        let newest = 0.6 + 0.4 * rng.next_f64();
        let straight = 0.6 * rng.next_f64();
        let sideways = 0.3 + 0.4 * rng.next_f64();

        // Players arrive looking north, so that's never a wall
        let mut maze = Maze { width, height, from: vec![None; width * height], cells: vec![0, width] };
        maze.from[width] = Some(0);
        let mut open = maze.cells.clone();
        while !open.is_empty() {
            let i = if rng.chance(newest) { open.len() - 1 } else { rng.range(0, open.len() as i32 - 1) as usize };
            let cell = open[i];
            let ways: Vec<usize> = maze.neighbours(cell).into_iter().filter(|next| *next != 0 && maze.from[*next].is_none()).collect();
            if ways.is_empty() {
                open.remove(i);
                continue;
            }

            let ahead = maze.from[cell].map(|from| 2 * cell as i32 - from as i32);
            let ahead = ways.iter().copied().find(|next| Some(*next as i32) == ahead);
            let next = match ahead {
                Some(ahead) if rng.chance(straight) => ahead,
                _ => {
                    let wants_sideways = rng.chance(sideways);
                    let mut liked: Vec<usize> = ways.iter().copied().filter(|next| maze.is_sideways(cell, *next) == wants_sideways).collect();
                    if liked.is_empty() {
                        liked = ways;
                    }
                    liked[rng.range(0, liked.len() as i32 - 1) as usize]
                }
            };
            maze.from[next] = Some(cell);
            maze.cells.push(next);
            open.push(next);
        }
        maze
    }

    fn neighbours(&self, cell: usize) -> Vec<usize> {
        let (x, y) = (cell % self.width, cell / self.width);
        [
            (x > 0).then(|| cell - 1),
            (x + 1 < self.width).then(|| cell + 1),
            (y > 0).then(|| cell - self.width),
            (y + 1 < self.height).then(|| cell + self.width),
        ].into_iter().flatten().collect()
    }

    fn is_sideways(&self, a: usize, b: usize) -> bool {
        a / self.width == b / self.width
    }

    // The cell with the longest way from the start, which is always a dead end, and about how far a player has to walk
    fn farthest(&self) -> (usize, f64) {
        let mut distances = vec![0.0_f64; self.from.len()];
        for &cell in &self.cells {
            let Some(from) = self.from[cell] else { continue };
            let turns = self.from[from].is_some_and(|before| self.is_sideways(before, from) != self.is_sideways(from, cell));
            distances[cell] = distances[from] + CELL_WALK - if turns { CUT_PER_TURN } else { 0.0 };
        }
        let exit = (0..distances.len()).max_by(|a, b| distances[*a].total_cmp(&distances[*b])).unwrap();
        (exit, distances[exit])
    }

    fn is_wall(&self, a: usize, b: usize) -> bool {
        self.from[a] != Some(b) && self.from[b] != Some(a)
    }

    // As few blocks as possible, which touch but never overlap
    fn walls(&self, lanes: &Lanes) -> Vec<Wall> {
        let cell = |x: usize, y: usize| y * self.width + x;
        // Walls that go east, on the north side of a cell, and walls that go north, on the east side of one
        let east = |x: usize, y: usize| self.is_wall(cell(x, y), cell(x, y + 1));
        let north = |x: usize, y: usize| self.is_wall(cell(x, y), cell(x + 1, y));
        // What's between four cells belongs to a wall that goes on past it, so that one isn't cut in two. Without loops,
        // there's always a wall that ends there.
        let post_goes_east = |x: usize, y: usize| {
            let (west_side, east_side) = (east(x, y), east(x + 1, y));
            west_side && east_side || (west_side || east_side) && !(north(x, y) && north(x, y + 1))
        };

        let mut walls = vec![];
        for y in 0..self.height - 1 {
            let across = (lanes.y[y].1, lanes.y[y + 1].0);
            let runs = join(&lanes.x, |x| east(x, y), |x| post_goes_east(x, y));
            walls.extend(runs.into_iter().map(|along| Wall { x: along, y: across }));
        }
        for x in 0..self.width - 1 {
            let across = (lanes.x[x].1, lanes.x[x + 1].0);
            let runs = join(&lanes.y, |y| north(x, y), |y| !post_goes_east(x, y));
            walls.extend(runs.into_iter().map(|along| Wall { x: across, y: along }));
        }
        walls
    }
}

// Makes one long wall of the pieces that have the post between them
fn join(lanes: &[Span], is_wall: impl Fn(usize) -> bool, has_post: impl Fn(usize) -> bool) -> Vec<Span> {
    let mut runs: Vec<Span> = vec![];
    for i in (0..lanes.len()).filter(|i| is_wall(*i)) {
        let start = if i > 0 && has_post(i - 1) { lanes[i - 1].1 } else { lanes[i].0 };
        let end = if i + 1 < lanes.len() && has_post(i) { lanes[i + 1].0 } else { lanes[i].1 };
        match runs.last_mut() {
            Some(run) if run.1 > start => run.1 = end,
            _ => runs.push((start, end)),
        }
    }
    runs
}

#[cfg(test)]
mod tests {
    use std::cmp::Reverse;
    use std::collections::{BinaryHeap, HashSet};
    use std::sync::LazyLock;

    use kz_map_il::map_il::MapIL;

    use super::*;
    use crate::jump_generators::jump_generator::{JumpRules, MapRules};
    use crate::map_il_generator::MapGenerator;
    use crate::rng::SplitMix64;
    use crate::segment::SegmentPoint;
    use crate::settings::{InputFlags, InputSettings, MapType};

    const SEEDS: u64 = 200;
    const NARROWEST: i32 = 96;
    // Between the places where a player is tried
    const STEP: i32 = 8;

    // Everything here comes from the finished blocks, and not from the maze they were made of
    struct Room {
        name: String,
        length: Length,
        map_il: MapIL,
        segment: Segment,
        start: Point,
        free_side: i32,
        exit: Point,
    }

    static ROOMS: LazyLock<Vec<Room>> = LazyLock::new(|| {
        Length::ALL.into_iter().flat_map(|length| (0..SEEDS).map(move |seed| Room::new(GameType::CS16, length, seed))).collect()
    });

    // Runs the check on every room, in several threads
    fn check_rooms(check: impl Fn(&Room) + Sync) {
        const THREADS: usize = 4;
        let rooms = &*ROOMS;
        std::thread::scope(|scope| {
            for thread in 0..THREADS {
                let check = &check;
                scope.spawn(move || rooms.iter().skip(thread).step_by(THREADS).for_each(check));
            }
        });
    }

    impl Room {
        fn new(game_type: GameType, length: Length, seed: u64) -> Room {
            let name = format!("{game_type:?}, {length:?}, seed {seed}");
            let settings = InputSettings::new(game_type, MapType::Simple, 0, 1, 1 << InputFlags::EmbedTextures as u32).unwrap();
            let mut map_il = MapIL::default();
            // Somewhere that isn't 0 0 0
            let at = SegmentPoint { x: -3, y: 2, z: 1 };
            let segment = MapGenerator::new(settings, seed, String::new()).generate_segment(&mut map_il, at, MazeGenerator.room(game_type, length), 0);
            let mut ctx = JumpContext {
                rng: &mut SplitMix64::new(seed),
                map_il: &mut map_il,
                jump_rules: &JumpRules::for_game(game_type),
                map_rules: &MapRules::for_game(game_type),
                segments: &mut vec![],
                segment_index: 0,
            };
            let exit = MazeGenerator.generate_jumps(&mut ctx, segment).unwrap_or_else(|e| panic!("{name}: {e}")).convert(segment);
            let (start, free_side) = MazeGenerator.start(segment);
            Room { name, length, map_il, segment, start, free_side, exit }
        }

        fn block(&self, block_type: BlockType) -> &Block {
            self.map_il.blocks.iter().find(|block| block.block_type == block_type).unwrap()
        }

        fn floor(&self) -> i32 {
            let floor = self.block(BlockType::Floor);
            floor.origin.z + floor.size.d
        }

        // The walls of the maze and of the room
        fn walls(&self) -> impl Iterator<Item = &Block> {
            self.map_il.jump_blocks.iter().chain(self.map_il.blocks.iter().filter(|block| block.block_type == BlockType::Wall))
        }

        fn is_free(&self, x: Span, y: Span) -> bool {
            !self.walls().any(|wall| wall.origin.x < x.1 && wall.origin.x + wall.size.w > x.0 && wall.origin.y < y.1 && wall.origin.y + wall.size.h > y.0)
        }

        // What isn't solid on a line from one side of the room to the other
        fn openings(&self, at: i32, goes_north: bool) -> Vec<Span> {
            let mut solid: Vec<Span> = self.walls().filter_map(|wall| {
                let (x, y) = ((wall.origin.x, wall.origin.x + wall.size.w), (wall.origin.y, wall.origin.y + wall.size.h));
                let (across, along) = if goes_north { (x, y) } else { (y, x) };
                (across.0 <= at && at < across.1).then_some(along)
            }).collect();
            solid.sort();
            let mut openings = vec![];
            let mut end = solid[0].1;
            for (from, to) in solid {
                if from > end {
                    openings.push((end, from));
                }
                end = end.max(to);
            }
            openings
        }

        fn size(&self) -> Dimension {
            self.segment.size
        }

        // The number of open sides of every cell
        fn ways_out(&self) -> Vec<usize> {
            let (columns, rows) = (self.size().w / SEGMENT_UNIT * CELLS_PER_UNIT, self.size().h / SEGMENT_UNIT * CELLS_PER_UNIT);
            let along = |i: i32, count: i32, size: i32| WALL_THICKNESS + (size - WALL_THICKNESS * 2) * (2 * i + 1) / (2 * count);
            (0..rows).flat_map(|row| (0..columns).map(move |column| (column, row))).map(|(column, row)| {
                let x = self.segment.origin.x + along(column, columns, self.size().w);
                let y = self.segment.origin.y + along(row, rows, self.size().h);
                let reach = SEGMENT_UNIT / CELLS_PER_UNIT;
                [((x - reach, x), (y, y + 1)), ((x, x + reach), (y, y + 1)), ((x, x + 1), (y - reach, y)), ((x, x + 1), (y, y + reach))]
                    .into_iter().filter(|(x, y)| self.is_free(*x, *y)).count()
            }).collect()
        }

        fn walk(&self) -> Walk {
            let half = JumpRules::cs16().player_width / 2;
            let (columns, rows) = ((self.size().w / STEP) as usize, (self.size().h / STEP) as usize);
            let mut free = vec![true; columns * rows];
            for wall in self.walls() {
                let covers = |from: i32, size: i32, origin: i32| {
                    // The places where a player would be in the wall, and not just against it
                    let first = (from - half - origin).div_euclid(STEP) + 1;
                    let last = (from + size + half - origin - 1).div_euclid(STEP);
                    first.max(0) as usize..=last.max(0) as usize
                };
                for y in covers(wall.origin.y, wall.size.h, self.segment.origin.y).take_while(|y| *y < rows) {
                    for x in covers(wall.origin.x, wall.size.w, self.segment.origin.x).take_while(|x| *x < columns) {
                        free[y * columns + x] = false;
                    }
                }
            }

            let place = |point: Point| {
                let (x, y) = ((point.x - self.segment.origin.x) / STEP, (point.y - self.segment.origin.y) / STEP);
                y as usize * columns + x as usize
            };
            let mut distances = vec![f64::INFINITY; free.len()];
            let first = place(self.start);
            assert!(free[first], "{}", self.name);
            distances[first] = 0.0;
            let mut queue = BinaryHeap::from([(Reverse(0_u64), first)]);
            while let Some((Reverse(at), here)) = queue.pop() {
                if at > (distances[here] * 1000.0) as u64 {
                    continue;
                }
                // Every way there is to go one or two places on, with what has to be free for it
                for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1), (1, 1), (1, -1), (-1, 1), (-1, -1),
                    (2, 1), (2, -1), (-2, 1), (-2, -1), (1, 2), (1, -2), (-1, 2), (-1, -2)] {
                    let go = |x: i32, y: i32| (here as i32 + y * columns as i32 + x) as usize;
                    let between = match (dx, dy) {
                        (-1..=1, -1..=1) => [go(dx, 0), go(0, dy)],
                        (_, -1..=1) => [go(dx / 2, 0), go(dx / 2, dy)],
                        _ => [go(0, dy / 2), go(dx, dy / 2)],
                    };
                    let next = go(dx, dy);
                    let distance = distances[here] + ((dx * dx + dy * dy) as f64).sqrt() * STEP as f64;
                    if free[next] && between.into_iter().all(|place| free[place]) && distance < distances[next] {
                        distances[next] = distance;
                        queue.push((Reverse((distance * 1000.0) as u64), next));
                    }
                }
            }
            let exit = place(self.exit);
            Walk { free, distances, exit }
        }
    }

    // How far a player has to walk from the start to every place in the room
    struct Walk {
        free: Vec<bool>,
        distances: Vec<f64>,
        exit: usize,
    }

    #[test]
    fn players_can_walk_everywhere() {
        check_rooms(|room| {
            let walk = room.walk();
            for (free, distance) in walk.free.iter().zip(&walk.distances) {
                assert_eq!(*free, distance.is_finite(), "{}: there's a place that's closed off", room.name);
            }
            // The whole floor is used
            let cells = room.ways_out();
            assert_eq!(cells.len() as i32, room.size().w * room.size().h / (128 * 128));
            assert!(cells.iter().all(|ways| *ways > 0), "{}", room.name);
        });
    }

    #[test]
    fn the_exit_is_far_away_but_not_too_far() {
        check_rooms(|room| {
            let walk = room.walk();
            let farthest = walk.distances.iter().copied().filter(|distance| distance.is_finite()).fold(0.0, f64::max);
            assert!(walk.distances[walk.exit] > farthest * 0.93, "{}: {} of {farthest}", room.name, walk.distances[walk.exit]);

            let seconds = walk.distances[walk.exit] / JumpRules::cs16().max_speed;
            let wanted = match room.length {
                Length::Min => 9.0..=11.5,
                Length::Medium => 25.0..=30.0,
                Length::Long => 45.0..=60.0,
            };
            assert!(wanted.contains(&seconds), "{}: {seconds} s", room.name);
        });
    }

    #[test]
    fn there_is_one_way_and_many_dead_ends() {
        for length in Length::ALL {
            let mut counts = vec![];
            for room in ROOMS.iter().filter(|room| room.length == length) {
                let cells = room.ways_out();
                // Every passage has two sides. With one fewer than there are cells, and all of them connected, there are no loops.
                assert_eq!(cells.iter().sum::<usize>(), 2 * (cells.len() - 1), "{}", room.name);
                counts.push(cells.iter().filter(|ways| **ways == 1).count());
            }
            counts.sort();
            let fewest = match length { Length::Min => 5, Length::Medium => 10, Length::Long => 15 };
            assert!(counts[0] >= fewest, "{length:?}: {counts:?}");
            // Some mazes are winding and others are full of short dead ends
            assert!(counts[counts.len() * 9 / 10] * 2 >= counts[counts.len() / 10] * 3, "{length:?}: {counts:?}");
        }
    }

    #[test]
    fn the_exit_is_in_a_dead_end() {
        check_rooms(|room| {
            let reach = SEGMENT_UNIT / CELLS_PER_UNIT;
            let Point { x, y, z } = room.exit;
            let sides = [((x - reach, x), (y, y + 1)), ((x, x + reach), (y, y + 1)), ((x, x + 1), (y - reach, y)), ((x, x + 1), (y, y + reach))];
            assert_eq!(sides.into_iter().filter(|(x, y)| room.is_free(*x, *y)).count(), 1, "{}", room.name);
            assert_eq!(z, room.floor());
            // The teleporter is 48 wide, and this leaves nothing of it in a wall
            assert!(room.is_free((x - 48, x + 48), (y - 48, y + 48)), "{}", room.name);
        });
    }

    #[test]
    fn nobody_gets_on_or_over_a_wall() {
        check_rooms(|room| {
            let sky = room.block(BlockType::Sky).origin.z;
            for wall in &room.map_il.jump_blocks {
                assert_eq!((wall.origin.z, wall.origin.z + wall.size.d), (room.floor(), sky), "{}", room.name);
            }
            assert!(room.map_il.ladders.is_empty());
        });
    }

    // On every line through the walls, what's open is as wide as a corridor. So there are no cracks to look through.
    #[test]
    fn corridors_are_wide_and_walls_have_no_cracks() {
        check_rooms(|room| {
            for (goes_north, from, size) in [(true, room.segment.origin.x, room.size().w), (false, room.segment.origin.y, room.size().h)] {
                for at in from + WALL_THICKNESS..from + size - WALL_THICKNESS {
                    let openings = room.openings(at, goes_north);
                    assert!(openings.iter().all(|(from, to)| to - from >= NARROWEST), "{}, at {at}: {openings:?}", room.name);
                }
            }
        });
    }

    #[test]
    fn walls_are_as_long_as_they_can_be() {
        check_rooms(|room| {
            let walls = &room.map_il.jump_blocks;
            for (i, a) in walls.iter().enumerate() {
                let (a0, a1) = (a.origin, a.origin + a.size);
                for b in &walls[i + 1..] {
                    let (b0, b1) = (b.origin, b.origin + b.size);
                    assert!(a0.x >= b1.x || b0.x >= a1.x || a0.y >= b1.y || b0.y >= a1.y, "{}: {a:?} is in {b:?}", room.name);
                    let same_x = (a0.x, a1.x) == (b0.x, b1.x) && (a0.y == b1.y || b0.y == a1.y);
                    let same_y = (a0.y, a1.y) == (b0.y, b1.y) && (a0.x == b1.x || b0.x == a1.x);
                    assert!(!same_x && !same_y, "{}: {a:?} and {b:?} could be one", room.name);
                }
            }
            let most = match room.length { Length::Min => 40, Length::Medium => 80, Length::Long => 135 };
            assert!(walls.len() <= most, "{} has {} walls", room.name, walls.len());
        });
    }

    #[test]
    fn players_start_on_free_floor_looking_down_a_corridor() {
        check_rooms(|room| {
            let (Point { x, y, z }, half) = (room.start, room.free_side / 2);
            assert!(room.free_side >= NARROWEST && room.free_side % 2 == 0, "{}", room.name);
            assert!(room.is_free((x - half, x + half), (y - half, y + half)), "{}", room.name);
            assert_eq!(z, room.segment.player_start.z);
            assert!(z > room.floor() && z - room.floor() <= JumpRules::cs16().step_height);
            // They arrive looking north
            assert!(room.is_free((x - 16, x + 16), (y, y + SEGMENT_UNIT / CELLS_PER_UNIT)), "{}", room.name);
        });
    }

    #[test]
    fn every_seed_has_its_own_maze() {
        for length in Length::ALL {
            let rooms: Vec<&Room> = ROOMS.iter().filter(|room| room.length == length).collect();
            let mazes: HashSet<String> = rooms.iter().map(|room| format!("{:?}", room.map_il.jump_blocks)).collect();
            assert_eq!(mazes.len(), rooms.len());
            let exits: HashSet<(i32, i32)> = rooms.iter().map(|room| (room.exit.x, room.exit.y)).collect();
            assert!(exits.len() >= 15, "{length:?} has exits in {} places", exits.len());
        }
    }

    // Players are as wide and as fast in all of them, so what holds for one holds for the others
    #[test]
    fn every_game_has_the_same_mazes() {
        for game_type in GameType::ALL {
            let rules = JumpRules::for_game(game_type);
            assert_eq!((rules.max_speed, rules.player_width), (JumpRules::cs16().max_speed, JumpRules::cs16().player_width));
        }
        check_rooms(|room| {
            let seed = room.name.rsplit(' ').next().unwrap().parse().unwrap();
            for game_type in GameType::ALL {
                let other = Room::new(game_type, room.length, seed);
                assert_eq!((&other.map_il, other.exit), (&room.map_il, room.exit), "{}", other.name);
            }
        });
    }
}
