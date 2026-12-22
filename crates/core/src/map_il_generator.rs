use std::collections::HashSet;
use std::ops::Add;
use crate::geometry::{Dimension, Point, WALL_THICKNESS, TEXT_BLOCK_SIDE};
use crate::segment::{IntraSegmentPoint, Segment, SegmentDimension, SegmentIndex, SegmentPoint, SEGMENT_UNIT};
use crate::map_il::{Block, BlockType, Direction, MapIL, SpawnPoint, TeleportDestination, TeleportTrigger, TextBlock};
use crate::rng::{Rng, SplitMix64};
use crate::settings::{GameType, InputFlags, InputSettings};
use crate::jump_generators::wander_generator::WanderGenerator;
use crate::jump_generators::jump_generator::{JumpContext, JumpGenerator, JumpRules, MapRules};

const LJ_START: &str = "lj_start";
const STRAFE_START: &str = "strafe_start";
const END_START: &str = "end_start";

pub struct MapGenerator {
    pub settings: InputSettings,
    pub seed: u64,
    pub settings_b64: String,
}

impl MapRules {
    pub fn get_segment_min(&self) -> i32 {
        self.min_unit / SEGMENT_UNIT
    }

    pub fn get_segment_max(&self) -> i32 {
        self.max_unit / SEGMENT_UNIT
    }
}

impl MapGenerator {
    pub fn new(settings: InputSettings, seed: u64, settings_b64: String) -> MapGenerator {
        MapGenerator{
            settings,
            seed,
            settings_b64,
        }
    }
    pub fn generate_map(&mut self, seed: u64) -> MapIL {

        let mut map_il = MapIL {
            blocks: vec![],
            jump_blocks: vec![],
            spawns: vec![],
            teleport_trigger: vec![],
            teleport_destination: vec![],
            env_light: Point{x: 0,y: 0,z: 0},
            timer_clock: None,
            timer_start: None,
            timer_end: None,
            text_blocks: vec![],
        };

        let mut rng: Box<dyn Rng> = Box::new(SplitMix64::new(seed));
        let mut ctx = JumpContext {
            rng: rng.as_mut(),
            map_il: &mut map_il,
            jump_rules: &JumpRules::for_game(self.settings.game_type),
            map_rules: &MapRules::for_game(self.settings.game_type),
            segments: &mut vec![],
            segment_index: SegmentIndex::Start as usize,
        };

        self.generate_start_segment(&mut ctx );
        for i in 0..self.jump_segment_count() {
            ctx.segment_index = SegmentIndex::Jump as usize + i;
            // TODO find an available starting index
            let segment = self.generate_jump_segment(&mut ctx);
            ctx.segments.push(segment);
        }
        let segment = self.generate_end_segment(&mut ctx);
        ctx.segments.push(segment);
        map_il
    }

    fn generate_start_segment(&self, ctx: &mut JumpContext) -> Segment {
        let segment_dimension = SegmentDimension{w: 1, h: 2, d: 1 };
        let segment_point: SegmentPoint = self.find_segment_start_point(ctx, segment_dimension);
        let starting_point: Point = segment_point.into();


        ctx.map_il.env_light = Point {x: starting_point.x + 2*WALL_THICKNESS, y: starting_point.y + 2*WALL_THICKNESS, z: starting_point.z + 2*WALL_THICKNESS};

        let segment_index = SegmentIndex::Start as usize;
        let segment = self.generate_segment(ctx.map_il, segment_point, segment_dimension, segment_index);

        for a in (0 .. 4) {
            for b in (0 .. 4) {
                ctx.map_il.spawns.append(&mut vec![
                    SpawnPoint {
                        origin: IntraSegmentPoint  {
                            x: a * 3 * WALL_THICKNESS + WALL_THICKNESS,
                            y: b * 3 * WALL_THICKNESS + WALL_THICKNESS,
                            z: 0,
                        }.convert(segment),
                    },
                ]);
            }
        }

        self.generate_starting_text(ctx, segment);
        if self.settings.has_flag(InputFlags::Timer) {
            ctx.map_il.timer_clock = Some(IntraSegmentPoint{x: 224, y: 2 * SEGMENT_UNIT - WALL_THICKNESS * 2, z: 56}.convert(segment));
            ctx.map_il.timer_start = Some(IntraSegmentPoint{x: 168, y: 440, z: 56}.convert(segment));
            // CS2 maps don't have the button yet
            if self.settings.game_type == GameType::CS16 {
                ctx.map_il.jump_blocks.push(Block {
                    block_type: BlockType::Wall,
                    origin: IntraSegmentPoint{x: 152, y: 440, z: 0}.convert(segment),
                    size: Dimension{w: 32, h: 16, d: 96},
                    group_id: segment_index.to_string(),
                });
            }
        }
        ctx.map_il.teleport_destination.push(TeleportDestination{ name: Self::start_name(segment_index), origin: segment.player_start});
        self.add_teleporter(ctx, segment, IntraSegmentPoint{x: 224, y: 480, z: 0}, self.next_start_name(segment_index), "Start".to_string());
        ctx.segments.push(segment);
        if(self.settings.has_flag(InputFlags::LJRoom)) {
            let lj_segment = self.generate_lj_segment(ctx);
            ctx.segments.push(lj_segment);
            self.add_teleporter(ctx, segment, IntraSegmentPoint{x: 100, y: 700, z: 0}, LJ_START.to_string(), "LJs".to_string())
        }
        if(self.settings.has_flag(InputFlags::StrafeRoom)) {
            let strafe_segment = self.generate_strafe_segment(ctx);
            ctx.segments.push(strafe_segment);
            self.add_teleporter(ctx, segment, IntraSegmentPoint{x: 348, y: 700, z: 0}, STRAFE_START.to_string(), "Strafe".to_string())
        }
        segment
    }

    fn generate_lj_segment(&self, ctx: &mut JumpContext) -> Segment {
        let block_length = 128;
        let left_width = 128;
        let block_height = 16;
        let gap_step = 1;
        let mut gap = 240;
        let mut y = 320;

        let dim = SegmentDimension{w: 1, h: 8, d: 1 };
        let starting_point = self.find_segment_start_point(ctx, dim);

        let previous_index = ctx.segment_index;
        ctx.segment_index = SegmentIndex::LongJump as usize;
        let segment = self.generate_segment(ctx.map_il, starting_point, dim, ctx.segment_index);

        ctx.map_il.teleport_destination.push(TeleportDestination{ name: LJ_START.to_string(), origin: segment.player_start});
        self.add_teleporter(ctx, segment, IntraSegmentPoint{x: 384, y: 64, z: 0}, Self::start_name(SegmentIndex::Start as usize), "Back".to_string());

        let end = segment.get_end_intra_segment_point();
        while y + block_length <= end.y {
            let right_width = end.x - left_width - gap;
            for (x, width) in [(0, left_width), (end.x - right_width, right_width)] {
                ctx.map_il.jump_blocks.push(Block {
                    block_type: BlockType::Jump,
                    origin: IntraSegmentPoint{x, y, z: 0}.convert(segment),
                    size: Dimension{w: width, h: block_length, d: block_height},
                    group_id: ctx.segment_index.to_string(),
                });
            }

            let text = gap.to_string();
            let text_length = text.len() as i32 * TEXT_BLOCK_SIDE;
            let text_origin = IntraSegmentPoint {
                x: end.x - TEXT_BLOCK_SIDE,
                y: y + (block_length + text_length) / 2 - TEXT_BLOCK_SIDE,
                z: 96,
            };
            self.generate_text_blocks(text_origin.convert(segment), ctx, text, Direction::South, HashSet::from([Direction::West]));

            y += block_length + WALL_THICKNESS;
            gap += gap_step;
        }

        ctx.segment_index = previous_index;
        segment
    }

    fn generate_strafe_segment(&self, ctx: &mut JumpContext) -> Segment {
        let block_length = 128;
        let block_width = 128;
        let block_height = 16;
        let gap = 160;
        let barrier_height = 128;
        let level_height = 224;
        let first_y = 320;
        let first_strafe = 0;
        let strafe_step = 2;

        let dim = SegmentDimension{w: 1, h: 5, d: 1 };
        let starting_point = self.find_segment_start_point(ctx, dim);

        let previous_index = ctx.segment_index;
        ctx.segment_index = SegmentIndex::Strafe as usize;
        let segment = self.generate_segment(ctx.map_il, starting_point, dim, ctx.segment_index);

        let end = segment.get_end_intra_segment_point();
        let rows = (end.y - first_y + gap) / (block_length + gap);
        let turn = rows - 1;
        let last = turn * 2;
        for level in 0..2 {
            let z = level * level_height;
            if level > 0 {
                ctx.map_il.jump_blocks.push(Block {
                    block_type: BlockType::Floor,
                    origin: IntraSegmentPoint{x: 0, y: 0, z: z - WALL_THICKNESS}.convert(segment),
                    size: Dimension{w: end.x, h: end.y, d: WALL_THICKNESS},
                    group_id: ctx.segment_index.to_string(),
                });
            }

            ctx.map_il.teleport_destination.push(TeleportDestination{ name: Self::strafe_start_name(level), origin: segment.player_start + Point{x: 0, y: 0, z}});
            self.add_teleporter(ctx, segment, IntraSegmentPoint{x: 384, y: 64, z}, Self::start_name(SegmentIndex::Start as usize), "Back".to_string());
            let (other_level, other_text) = if level == 0 { (1, "2nd") } else { (0, "1st") };
            self.add_teleporter(ctx, segment, IntraSegmentPoint{x: 384, y: 192, z}, Self::strafe_start_name(other_level), other_text.to_string());

            for i in 0..=last {
                let row = if i <= turn { i } else { last - i };
                let y = first_y + row * (block_length + gap);
                let (x, width, length) = if i < turn {
                    (0, block_width, block_length)
                } else if i == turn {
                    (0, end.x, end.y - y)
                } else {
                    (end.x - block_width, block_width, block_length)
                };
                ctx.map_il.jump_blocks.push(Block {
                    block_type: BlockType::Jump,
                    origin: IntraSegmentPoint{x, y, z}.convert(segment),
                    size: Dimension{w: width, h: length, d: block_height},
                    group_id: ctx.segment_index.to_string(),
                });

                if i == last {
                    break;
                }

                let strafe = first_strafe + (level * last + i) * strafe_step;
                let barrier_width = block_width + strafe;
                let text = strafe.to_string();
                let text_length = text.len() as i32 * TEXT_BLOCK_SIDE;
                let text_z = z + 80;

                let (barrier_x, barrier_y, text_origin, text_direction, text_face) = if i < turn {
                    let barrier_y = y + block_length + (gap - WALL_THICKNESS) / 2;
                    let text_x = (block_width - text_length) / 2;
                    (0, barrier_y, IntraSegmentPoint{x: text_x, y: barrier_y - TEXT_BLOCK_SIDE, z: text_z}, Direction::East, Direction::South)
                } else {
                    let barrier_y = y - (gap + WALL_THICKNESS) / 2;
                    let text_x = end.x - (block_width - text_length) / 2 - TEXT_BLOCK_SIDE;
                    (end.x - barrier_width, barrier_y, IntraSegmentPoint{x: text_x, y: barrier_y + WALL_THICKNESS, z: text_z}, Direction::West, Direction::North)
                };
                ctx.map_il.jump_blocks.push(Block {
                    block_type: BlockType::Wall,
                    origin: IntraSegmentPoint{x: barrier_x, y: barrier_y, z}.convert(segment),
                    size: Dimension{w: barrier_width, h: WALL_THICKNESS, d: barrier_height},
                    group_id: ctx.segment_index.to_string(),
                });
                self.generate_text_blocks(text_origin.convert(segment), ctx, text, text_direction, HashSet::from([text_face]));
            }
        }

        ctx.segment_index = previous_index;
        segment
    }

    fn strafe_start_name(level: i32) -> String {
        if level == 0 { STRAFE_START.to_string() } else { format!("strafe{}_start", level + 1) }
    }

    fn generate_text_blocks(&self, origin: Point, ctx: &mut JumpContext, str: String, direction: Direction, face_directions: HashSet<Direction>) {
        let mut origin = origin.snap_to_grid(TEXT_BLOCK_SIDE);

        for (i, c) in str.chars().enumerate() {
            let block = TextBlock {
                origin,
                size: Dimension {d: TEXT_BLOCK_SIDE, h: TEXT_BLOCK_SIDE, w: TEXT_BLOCK_SIDE},
                directions: face_directions.clone(),
                character: c,
                group_id: ctx.segment_index.to_string(),
            };
            ctx.map_il.text_blocks.push(block);
            match direction {
                Direction::Up => {origin.z += TEXT_BLOCK_SIDE},
                Direction::Down => {origin.z -= TEXT_BLOCK_SIDE}
                Direction::North => {origin.y += TEXT_BLOCK_SIDE}
                Direction::East => {origin.x += TEXT_BLOCK_SIDE}
                Direction::South => {origin.y -= TEXT_BLOCK_SIDE}
                Direction::West => {origin.x -= TEXT_BLOCK_SIDE}
            }
        }
    }

    fn add_teleporter(&self, ctx: &mut JumpContext, segment: Segment, point: IntraSegmentPoint, destination: String, text: String) {
        let base = point.convert(segment);
        let text_height = text.chars().count() as i32 * TEXT_BLOCK_SIDE;

        let text_origin = base + Point{x: -TEXT_BLOCK_SIDE / 2, y: -TEXT_BLOCK_SIDE / 2, z: text_height - TEXT_BLOCK_SIDE};
        let sides = HashSet::from([Direction::North, Direction::East, Direction::South, Direction::West]);
        self.generate_text_blocks(text_origin, ctx, text, Direction::Down, sides);

        let trigger_side = TEXT_BLOCK_SIDE * 3;
        ctx.map_il.teleport_trigger.push(TeleportTrigger {
            block: Block {
                block_type: BlockType::Trigger,
                origin: base - Point{x: trigger_side / 2, y: trigger_side / 2, z: 0},
                size: Dimension{w: trigger_side, h: trigger_side, d: text_height.max(ctx.jump_rules.player_height)},
                group_id: ctx.segment_index.to_string(),
            },
            destination,
        });
    }

    fn generate_jump_segment(&self, ctx: &mut JumpContext) -> Segment {
        let mut gene = WanderGenerator;
        let dim = SegmentDimension{w: 1, h: 4, d: 1 };
        let starting_point = self.find_segment_start_point(ctx, dim);
        let segment = self.generate_segment(ctx.map_il, starting_point, dim, ctx.segment_index);

        gene.generate_jumps(ctx, segment.clone());
        ctx.map_il.teleport_destination.push(TeleportDestination{ name: Self::start_name(ctx.segment_index), origin: segment.player_start});

        let end = segment.get_end_intra_segment_point() - IntraSegmentPoint{x: 80, y: 80, z: 88};
        let destination = self.next_start_name(ctx.segment_index);
        let text = if destination == END_START { "End" } else { "Next" };
        self.add_teleporter(ctx, segment, end, destination, text.to_string());
        segment
    }

    fn generate_end_segment(&self, ctx: &mut JumpContext) -> Segment {
        let dim = SegmentDimension{w: 1, h: 1, d: 1 };
        let starting_point = self.find_segment_start_point(ctx, dim);

        ctx.segment_index = SegmentIndex::End as usize;
        let segment = self.generate_segment(ctx.map_il, starting_point, dim, ctx.segment_index);

        if self.settings.has_flag(InputFlags::Timer) {
            ctx.map_il.timer_end = Some(IntraSegmentPoint{x: 224, y: SEGMENT_UNIT - WALL_THICKNESS * 2, z: 56}.convert(segment));
        }
        ctx.map_il.teleport_destination.push(TeleportDestination{ name: END_START.to_string(), origin: segment.player_start});
        self.add_teleporter(ctx, segment, IntraSegmentPoint{x: 256, y: 256, z: 0}, Self::start_name(SegmentIndex::Start as usize), "Start".to_string());
        segment
    }

    fn find_segment_start_point(&self, ctx: &mut JumpContext, dimension: SegmentDimension) -> SegmentPoint {
        let mut used: HashSet<SegmentPoint> = HashSet::new();
        for segment in ctx.segments.iter() {
            let size = segment.segment_dimension;
            for x in 0..size.w {
                for y in 0..size.h {
                    for z in 0..size.d {
                        used.insert(segment.segment_point.add(SegmentPoint{x,y,z}));
                    }
                }
            }
        }
        let min = ctx.map_rules.get_segment_min();
        let max = ctx.map_rules.get_segment_max();
        for x in min..=max - dimension.w {
            for y in min..=max - dimension.h {
                for z in min..=max - dimension.d {
                    let mut found = false;
                    for a in 0..dimension.w {
                        for b in 0..dimension.h {
                            for c in 0..dimension.d {
                                if used.contains(&SegmentPoint{x: x + a, y: y + b, z: z + c}) {
                                    found = true;
                                }
                            }
                        }
                    }
                    if !found {
                        return SegmentPoint{x, y, z};
                    }
                }
            }
        }
        panic!("Cannot find starting point!");
    }

    fn jump_segment_count(&self) -> usize {
        (self.settings.segments as usize).saturating_sub(1)
    }

    fn start_name(segment_index: usize) -> String {
        format!("seg{segment_index}_start")
    }

    fn next_start_name(&self, segment_index: usize) -> String {
        let first_jump = SegmentIndex::Jump as usize;
        let next = if segment_index == SegmentIndex::Start as usize { first_jump } else { segment_index + 1 };
        let last = next >= first_jump + self.jump_segment_count();
        if last { END_START.to_string() } else { Self::start_name(next) }
    }

    pub fn generate_segment(&self, map_il: &mut MapIL, segment_point: SegmentPoint, segment_dimension: SegmentDimension, segment_index: usize) -> Segment {
        let dimension: Dimension = segment_dimension.into();
        let starting_point: Point = segment_point.into();
        map_il.blocks.append(&mut vec![
            Block {
                block_type: BlockType::Floor,
                origin: Point { x: starting_point.x + WALL_THICKNESS, y: starting_point.y + WALL_THICKNESS, z: starting_point.z},
                size: Dimension { w: dimension.w - WALL_THICKNESS * 2, h: dimension.h - WALL_THICKNESS * 2, d: WALL_THICKNESS },
                group_id: segment_index.to_string(),
            },
            Block {
                block_type: BlockType::Sky,
                origin: Point { x: starting_point.x + WALL_THICKNESS, y: starting_point.y + WALL_THICKNESS, z: starting_point.z + dimension.d - WALL_THICKNESS},
                size: Dimension { w: dimension.w - WALL_THICKNESS * 2, h: dimension.h - WALL_THICKNESS * 2, d: WALL_THICKNESS},
                group_id: segment_index.to_string(),
            },

            Block {
                block_type: BlockType::Wall,
                origin: Point { x: starting_point.x, y: starting_point.y + WALL_THICKNESS, z: starting_point.z },
                size: Dimension { w: WALL_THICKNESS, h: dimension.h - WALL_THICKNESS * 2, d: dimension.d },
                group_id: segment_index.to_string(),
            },
            Block {
                block_type: BlockType::Wall,
                origin: Point { x: starting_point.x + dimension.w - WALL_THICKNESS, y: starting_point.y + WALL_THICKNESS, z: starting_point.z },
                size: Dimension { w: WALL_THICKNESS, h: dimension.h - WALL_THICKNESS * 2, d: dimension.d },
                group_id: segment_index.to_string(),
            },

            Block {
                block_type: BlockType::Wall,
                origin: Point { x: starting_point.x, y: starting_point.y, z: starting_point.z},
                size: Dimension {  w: dimension.w, h: WALL_THICKNESS, d: dimension.d },
                group_id: segment_index.to_string(),
            },
            Block {
                block_type: BlockType::Wall,
                origin: Point { x: starting_point.x, y: starting_point.y + dimension.h - WALL_THICKNESS, z: starting_point.z},
                size: Dimension { w: dimension.w, h: WALL_THICKNESS, d: dimension.d },
                group_id: segment_index.to_string(),
            },
        ]);

        Segment {
            origin: starting_point,
            size: Dimension {
                w: dimension.w,
                h: dimension.h,
                d: dimension.d,
            },
            player_start: Point {
                x: starting_point.x + 3*WALL_THICKNESS,
                y: starting_point.y + 3*WALL_THICKNESS,
                z: starting_point.z + 2*WALL_THICKNESS - (WALL_THICKNESS / 2),
            },
            player_end: Point {
                x: starting_point.x + dimension.w - WALL_THICKNESS *2,
                y: starting_point.y + dimension.h - WALL_THICKNESS *2,
                z: starting_point.z + dimension.d - WALL_THICKNESS *2,
            },
            segment_dimension: segment_dimension,
            segment_point: segment_point,
        }
    }

    fn generate_starting_text(&self, ctx: &mut JumpContext, segment: Segment) {
        let credits = ["http://github.com/INSERTR HERE","Credits: gangien"].map(String::from);

        let mut credits_origin = IntraSegmentPoint{x: 0, y: WALL_THICKNESS, z: WALL_THICKNESS}.convert(segment);
        for str in credits.iter().rev() {
            self.generate_text_blocks(credits_origin, ctx, str.clone(), Direction::North, HashSet::from([Direction::East]));
            credits_origin.z += 16;
        }

        let mut settings_lines = vec![
            "Settings:".to_string(),
            self.settings_b64.clone(),
            format!("Seed: {}", self.seed),
            format!("Version: {}.{}.{}.{}", self.settings.major, self.settings.minor, self.settings.revision, self.settings.build),
            format!("Game: {:?}", self.settings.game_type),
            "Flags:".to_string(),
        ];
        // TODO make a little nicer I suppose
        settings_lines.append(
            &mut InputFlags::ALL.iter()
                .filter(|f| self.settings.has_flag(**f))
                .map(|f| format!("  {f:?}"))
                .collect::<Vec<_>>().as_mut()
        );
        let mut settings_origin = IntraSegmentPoint{x: SEGMENT_UNIT - WALL_THICKNESS*3, y: 0, z: WALL_THICKNESS}.convert(segment);
        for str in settings_lines.iter().rev() {
            self.generate_text_blocks(settings_origin, ctx, str.clone(), Direction::West, HashSet::from([Direction::North]));
            settings_origin.z += 16;
        }
    }

}

