use std::collections::HashSet;
use std::ops::Add;
use kz_map_il::geometry::{Dimension, Point, WALL_THICKNESS, TEXT_BLOCK_SIDE};
use crate::segment::{start_name, IntraSegmentPoint, Segment, SegmentDimension, SegmentIndex, SegmentPoint, SEGMENT_UNIT};
use crate::map_check::check_map;
use kz_map_il::map_il::{Block, BlockType, Direction, Ladder, MapIL, SpawnPoint, TeleportDestination};
use crate::rng::{Rng, SplitMix64};
use crate::settings::{GameType, InputFlags, InputSettings, VERSION};
use crate::jump_generators;
use crate::jump_generators::jump_generator::{JumpContext, JumpRules, MapRules};

const LJ_START: &str = "lj_start";
const STRAFE_START: &str = "strafe_start";
const LADDER_START: &str = "ladder_start";
const END_START: &str = "end_start";

// The names the CS2KZ plugin looks for
const KZ_COURSE_START: &str = "timer_start";
const KZ_JUMPSTAT_AREA: &str = "timer_jumpstat_area";

// Any wider, and jump blocks could stick into the start zone
const ZONE_SIDE: i32 = 96;
// Flat, so that jumping leaves it too
const START_ZONE_HEIGHT: i32 = 4;
// Players arrive in this one from a teleporter, a little above the floor. It's high enough to touch them straight away.
const END_ZONE_HEIGHT: i32 = 32;

pub struct MapGenerator {
    pub settings: InputSettings,
    pub seed: u64,
    pub settings_b64: String,
    // Goes on the wall of the start room. The settings can come from another version than the one that makes the map.
    pub version: String,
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
            version: VERSION.to_string(),
        }
    }
    pub fn generate_map(&self) -> Result<MapIL, String> {

        let mut map_il = MapIL::default();

        let mut rng: Box<dyn Rng> = Box::new(SplitMix64::new(self.seed));
        let map_rules = MapRules::for_game(self.settings.game_type);
        let mut segments = vec![];
        let mut ctx = JumpContext {
            rng: rng.as_mut(),
            map_il: &mut map_il,
            jump_rules: &JumpRules::for_game(self.settings.game_type),
            map_rules: &map_rules,
            segments: &mut segments,
            segment_index: SegmentIndex::Start as usize,
        };

        self.generate_start_segment(&mut ctx)?;
        for i in 0..self.jump_segment_count() {
            ctx.segment_index = SegmentIndex::Jump as usize + i;
            // TODO find an available starting index
            let segment = self.generate_jump_segment(&mut ctx)?;
            ctx.segments.push(segment);
        }
        let segment = self.generate_end_segment(&mut ctx)?;
        ctx.segments.push(segment);

        check_map(&map_il, &segments, &map_rules)?;
        Ok(map_il)
    }

    fn generate_start_segment(&self, ctx: &mut JumpContext) -> Result<Segment, String> {
        let segment_dimension = SegmentDimension{w: 1, h: 2, d: 1 };
        let segment_point: SegmentPoint = self.find_segment_start_point(ctx, segment_dimension)?;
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
        ctx.map_il.teleport_destination.push(TeleportDestination{ name: start_name(segment_index), origin: segment.player_start});
        ctx.add_teleporter(segment, IntraSegmentPoint{x: 224, y: 480, z: 0}, self.next_start_name(segment_index), "Start".to_string());
        ctx.segments.push(segment);
        if(self.settings.has_flag(InputFlags::LJRoom)) {
            let lj_segment = self.generate_lj_segment(ctx)?;
            ctx.segments.push(lj_segment);
            ctx.add_teleporter(segment, IntraSegmentPoint{x: 100, y: 700, z: 0}, LJ_START.to_string(), "LJs".to_string())
        }
        if(self.settings.has_flag(InputFlags::StrafeRoom)) {
            let strafe_segment = self.generate_strafe_segment(ctx)?;
            ctx.segments.push(strafe_segment);
            ctx.add_teleporter(segment, IntraSegmentPoint{x: 348, y: 700, z: 0}, STRAFE_START.to_string(), "Strafe".to_string())
        }
        if self.settings.has_flag(InputFlags::LadderRoom) {
            let ladder_segment = self.generate_ladder_segment(ctx)?;
            ctx.segments.push(ladder_segment);
            ctx.add_teleporter(segment, IntraSegmentPoint{x: 224, y: 700, z: 0}, LADDER_START.to_string(), "Ladder".to_string())
        }
        Ok(segment)
    }

    fn generate_lj_segment(&self, ctx: &mut JumpContext) -> Result<Segment, String> {
        let block_length = 128;
        let left_width = 128;
        let block_height = 16;
        let gap_step = 1;
        let mut gap = 240;
        let mut y = 320;

        let dim = SegmentDimension{w: 1, h: 8, d: 1 };
        let starting_point = self.find_segment_start_point(ctx, dim)?;

        let previous_index = ctx.segment_index;
        ctx.segment_index = SegmentIndex::LongJump as usize;
        let segment = self.generate_segment(ctx.map_il, starting_point, dim, ctx.segment_index);

        ctx.map_il.teleport_destination.push(TeleportDestination{ name: LJ_START.to_string(), origin: segment.player_start});
        if self.settings.game_type == GameType::CS2KZ {
            ctx.map_il.teleport_destination.push(TeleportDestination{ name: KZ_JUMPSTAT_AREA.to_string(), origin: segment.player_start});
        }
        ctx.add_teleporter(segment, IntraSegmentPoint{x: 384, y: 64, z: 0}, start_name(SegmentIndex::Start as usize), "Back".to_string());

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
            ctx.generate_text_blocks(text_origin.convert(segment), text, Direction::South, HashSet::from([Direction::West]));

            y += block_length + WALL_THICKNESS;
            gap += gap_step;
        }

        ctx.segment_index = previous_index;
        Ok(segment)
    }

    fn generate_strafe_segment(&self, ctx: &mut JumpContext) -> Result<Segment, String> {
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
        let starting_point = self.find_segment_start_point(ctx, dim)?;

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
            ctx.add_teleporter(segment, IntraSegmentPoint{x: 384, y: 64, z}, start_name(SegmentIndex::Start as usize), "Back".to_string());
            let (other_level, other_text) = if level == 0 { (1, "2nd") } else { (0, "1st") };
            ctx.add_teleporter(segment, IntraSegmentPoint{x: 384, y: 192, z}, Self::strafe_start_name(other_level), other_text.to_string());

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
                ctx.generate_text_blocks(text_origin.convert(segment), text, text_direction, HashSet::from([text_face]));
            }
        }

        ctx.segment_index = previous_index;
        Ok(segment)
    }

    // Rows of a ladder and a block to jump to. You leave a ladder at a fixed speed without going up, so the block is
    // lower. The first six gaps only need a jump, and the last four need ducking, strafing or both.
    fn generate_ladder_segment(&self, ctx: &mut JumpContext) -> Result<Segment, String> {
        let block_length = 128;
        let ladder_width = 64;
        // Falling from any higher would hurt
        let ladder_height = 152;
        let block_height = 24;
        let gap_step = 4;
        let mut gap = 160;
        let mut y = 320;

        let dim = SegmentDimension{w: 1, h: 4, d: 1 };
        let starting_point = self.find_segment_start_point(ctx, dim)?;

        let previous_index = ctx.segment_index;
        ctx.segment_index = SegmentIndex::Ladder as usize;
        let segment = self.generate_segment(ctx.map_il, starting_point, dim, ctx.segment_index);

        ctx.map_il.teleport_destination.push(TeleportDestination{ name: LADDER_START.to_string(), origin: segment.player_start});
        ctx.add_teleporter(segment, IntraSegmentPoint{x: 384, y: 64, z: 0}, start_name(SegmentIndex::Start as usize), "Back".to_string());

        let end = segment.get_end_intra_segment_point();
        while y + block_length <= end.y {
            ctx.map_il.ladders.push(Ladder {
                block: Block {
                    block_type: BlockType::Structure,
                    origin: IntraSegmentPoint{x: 0, y, z: 0}.convert(segment),
                    size: Dimension{w: ladder_width, h: block_length, d: ladder_height},
                    group_id: ctx.segment_index.to_string(),
                },
                direction: Direction::East,
            });
            let x = ladder_width + gap;
            ctx.map_il.jump_blocks.push(Block {
                block_type: BlockType::Jump,
                origin: IntraSegmentPoint{x, y, z: 0}.convert(segment),
                size: Dimension{w: end.x - x, h: block_length, d: block_height},
                group_id: ctx.segment_index.to_string(),
            });

            let text = gap.to_string();
            let text_length = text.len() as i32 * TEXT_BLOCK_SIDE;
            let text_origin = IntraSegmentPoint {
                x: end.x - TEXT_BLOCK_SIDE,
                y: y + (block_length + text_length) / 2 - TEXT_BLOCK_SIDE,
                z: 112,
            };
            ctx.generate_text_blocks(text_origin.convert(segment), text, Direction::South, HashSet::from([Direction::West]));

            y += block_length + WALL_THICKNESS;
            gap += gap_step;
        }

        ctx.segment_index = previous_index;
        Ok(segment)
    }

    fn strafe_start_name(level: i32) -> String {
        if level == 0 { STRAFE_START.to_string() } else { format!("strafe{}_start", level + 1) }
    }

    fn generate_jump_segment(&self, ctx: &mut JumpContext) -> Result<Segment, String> {
        let generator = jump_generators::pick(jump_generators::ALL, self.settings.game_type, ctx.rng)?;
        let dim = generator.room();
        let starting_point = self.find_segment_start_point(ctx, dim)?;
        let segment = self.generate_segment(ctx.map_il, starting_point, dim, ctx.segment_index);

        let exit = generator.generate_jumps(ctx, segment)?;
        let start = generator.start(&segment);
        ctx.map_il.teleport_destination.push(TeleportDestination{ name: start_name(ctx.segment_index), origin: start});
        // Not in the start room, because the plugin ignores players who have only just been teleported out of a zone
        if self.settings.game_type == GameType::CS2KZ && ctx.segment_index == SegmentIndex::Jump as usize {
            ctx.map_il.start_zone = Some(timer_zone(start, START_ZONE_HEIGHT, ctx.segment_index));
            ctx.map_il.teleport_destination.push(TeleportDestination{ name: KZ_COURSE_START.to_string(), origin: start});
        }

        let destination = self.next_start_name(ctx.segment_index);
        let text = if destination == END_START { "End" } else { "Next" };
        ctx.add_teleporter(segment, exit, destination, text.to_string());
        Ok(segment)
    }

    fn generate_end_segment(&self, ctx: &mut JumpContext) -> Result<Segment, String> {
        let dim = SegmentDimension{w: 1, h: 1, d: 1 };
        let starting_point = self.find_segment_start_point(ctx, dim)?;

        ctx.segment_index = SegmentIndex::End as usize;
        let segment = self.generate_segment(ctx.map_il, starting_point, dim, ctx.segment_index);

        if self.settings.has_flag(InputFlags::Timer) {
            ctx.map_il.timer_end = Some(IntraSegmentPoint{x: 224, y: SEGMENT_UNIT - WALL_THICKNESS * 2, z: 56}.convert(segment));
        }
        if self.settings.game_type == GameType::CS2KZ {
            ctx.map_il.end_zone = Some(timer_zone(segment.player_start, END_ZONE_HEIGHT, ctx.segment_index));
        }
        ctx.map_il.teleport_destination.push(TeleportDestination{ name: END_START.to_string(), origin: segment.player_start});
        ctx.add_teleporter(segment, IntraSegmentPoint{x: 256, y: 256, z: 0}, start_name(SegmentIndex::Start as usize), "Start".to_string());
        Ok(segment)
    }

    fn find_segment_start_point(&self, ctx: &mut JumpContext, dimension: SegmentDimension) -> Result<SegmentPoint, String> {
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
                        return Ok(SegmentPoint{x, y, z});
                    }
                }
            }
        }
        Err(format!("the world has no space left for a {}x{}x{} room", dimension.w, dimension.h, dimension.d))
    }

    fn jump_segment_count(&self) -> usize {
        (self.settings.segments as usize).saturating_sub(1)
    }

    fn next_start_name(&self, segment_index: usize) -> String {
        let first_jump = SegmentIndex::Jump as usize;
        let next = if segment_index == SegmentIndex::Start as usize { first_jump } else { segment_index + 1 };
        let last = next >= first_jump + self.jump_segment_count();
        if last { END_START.to_string() } else { start_name(next) }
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
            index: segment_index,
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
            ctx.generate_text_blocks(credits_origin, str.clone(), Direction::North, HashSet::from([Direction::East]));
            credits_origin.z += 16;
        }

        let mut settings_lines = vec![
            "Settings:".to_string(),
            self.settings_b64.clone(),
            format!("Seed: {}", self.seed),
            format!("Version: {}", self.version),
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
            ctx.generate_text_blocks(settings_origin, str.clone(), Direction::West, HashSet::from([Direction::North]));
            settings_origin.z += 16;
        }
    }

}


// On the floor around the place where players arrive, which is a little above it
fn timer_zone(arrival: Point, height: i32, segment_index: usize) -> Block {
    Block {
        block_type: BlockType::Trigger,
        origin: arrival - Point { x: ZONE_SIDE / 2, y: ZONE_SIDE / 2, z: WALL_THICKNESS / 2 },
        size: Dimension { w: ZONE_SIDE, h: ZONE_SIDE, d: height },
        group_id: segment_index.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::jump_generators::jump_generator::JumpGenerator;
    use crate::jump_generators::wander_generator::WanderGenerator;
    use crate::settings::MapType;

    // Runs `make` on an empty CS 1.6 map
    fn with_context<T>(jump_rules: JumpRules, map_rules: MapRules, make: impl FnOnce(&MapGenerator, &mut JumpContext) -> T) -> T {
        let settings = InputSettings::new(GameType::CS16, MapType::Simple, 0, 1, 1 << InputFlags::EmbedTextures as u32).unwrap();
        let mut ctx = JumpContext {
            rng: &mut SplitMix64::new(1),
            map_il: &mut MapIL::default(),
            jump_rules: &jump_rules,
            map_rules: &map_rules,
            segments: &mut vec![],
            segment_index: 3,
        };
        make(&MapGenerator::new(settings, 1, String::new()), &mut ctx)
    }

    #[test]
    fn a_full_world_is_an_error() {
        let world = MapRules { min_unit: 0, max_unit: 3 * SEGMENT_UNIT };
        let room = SegmentDimension { w: 1, h: 4, d: 1 };
        let result = with_context(JumpRules::cs16(), world, |generator, ctx| generator.find_segment_start_point(ctx, room));
        assert_eq!(result, Err("the world has no space left for a 1x4x1 room".to_string()));
    }

    #[test]
    fn a_room_without_a_makeable_path_is_an_error() {
        let slow = JumpRules { max_speed: 20.0, ..JumpRules::cs16() };
        let error = with_context(slow, MapRules::cs16(), |generator, ctx| {
            let room = generator.generate_segment(ctx.map_il, SegmentPoint { x: 0, y: 0, z: 0 }, WanderGenerator.room(), ctx.segment_index);
            WanderGenerator.generate_jumps(ctx, room).err()
        });
        assert_eq!(error, Some("WanderGenerator found no makeable path for room 3".to_string()));
    }

    // How far you can get from a ladder: a push straight out at 270, and no lift. The tricks are ducking just before
    // landing and strafing perfectly.
    fn furthest_ladder_jump(rules: &JumpRules, drop: i32, tricks: bool) -> f64 {
        let (lift, gain) = if tricks {
            let push = (rules.air_accelerate * rules.max_speed / rules.tick_rate).min(rules.air_max_wish_speed);
            let along = rules.air_max_wish_speed - push;
            ((rules.player_height - rules.player_duck_height) as f64 / 2.0, 2.0 * along * push + push * push)
        } else {
            (0.0, 0.0)
        };
        let ticks = (2.0 * (drop as f64 + lift) / rules.gravity).sqrt() * rules.tick_rate;
        let speed = |tick: i32| (270.0 * 270.0 + gain * tick as f64).sqrt();
        let whole_ticks: f64 = (1..=ticks as i32).map(speed).sum();
        (whole_ticks + ticks.fract() * speed(ticks as i32 + 1)) / rules.tick_rate + rules.player_width as f64
    }

    #[test]
    fn ladder_jumps_get_harder_but_stay_possible() {
        let map_il = with_context(JumpRules::cs16(), MapRules::cs16(), |generator, ctx| {
            generator.generate_ladder_segment(ctx).unwrap();
            ctx.map_il.clone()
        });
        assert_eq!((map_il.ladders.len(), map_il.jump_blocks.len()), (10, 10));

        let mut last_gap = 0;
        for (row, (ladder, landing)) in map_il.ladders.iter().zip(&map_il.jump_blocks).enumerate() {
            let climbable = ladder.climbable();
            let gap = landing.origin.x - (ladder.block.origin.x + ladder.block.size.w);
            assert_eq!(ladder.direction, Direction::East);
            assert_eq!(climbable.origin.x, ladder.block.origin.x + ladder.block.size.w);
            assert_eq!((climbable.origin.y, climbable.size.h, climbable.size.d), (landing.origin.y, landing.size.h, ladder.block.size.d));
            assert!(gap > last_gap);
            last_gap = gap;

            let in_row = |y| y >= landing.origin.y && y < landing.origin.y + landing.size.h;
            let text: String = map_il.text_blocks.iter().filter(|t| in_row(t.origin.y)).map(|t| t.character).collect();
            assert_eq!(text, gap.to_string());

            // You climb about 3 units a tick, so you rarely leave from the very top
            let drop = ladder.block.size.d - 3 - landing.size.d;
            for rules in [JumpRules::cs16(), JumpRules::cs2(), JumpRules::cs2kz()] {
                // Landing faster than 500 hurts
                assert!((2.0 * rules.gravity * ladder.block.size.d as f64).sqrt() < 500.0);
                assert_eq!((gap as f64) < furthest_ladder_jump(&rules, drop, false), row < 6, "{gap}");
                assert!((gap as f64) < furthest_ladder_jump(&rules, drop, true), "{gap}");
            }
        }
    }

    fn map_for(game_type: GameType, seed: u64) -> MapIL {
        let flags = 1 << InputFlags::EmbedTextures as u32 | 1 << InputFlags::LJRoom as u32;
        let settings = InputSettings::new(game_type, MapType::Simple, 0, 2, flags).unwrap();
        MapGenerator::new(settings, seed, settings.to_base64()).generate_map().unwrap()
    }

    fn destination(map_il: &MapIL, name: &str) -> Option<Point> {
        map_il.teleport_destination.iter().find(|d| d.name == name).map(|d| d.origin)
    }

    #[test]
    fn only_cs2kz_maps_have_timer_zones() {
        for game_type in GameType::ALL {
            let map_il = map_for(game_type, 1);
            let has_all = map_il.start_zone.is_some() && map_il.end_zone.is_some()
                && destination(&map_il, "timer_start").is_some() && destination(&map_il, "timer_jumpstat_area").is_some();
            let has_any = map_il.start_zone.is_some() || map_il.end_zone.is_some()
                || map_il.teleport_destination.iter().any(|d| d.name.starts_with("timer_"));
            assert_eq!((has_all, has_any), if game_type == GameType::CS2KZ { (true, true) } else { (false, false) });
        }
    }

    #[test]
    fn players_arrive_in_the_timer_zones() {
        for seed in 0..300 {
            let map_il = map_for(GameType::CS2KZ, seed);
            let (start_zone, end_zone) = (map_il.start_zone.as_ref().unwrap(), map_il.end_zone.as_ref().unwrap());
            let (start, end) = (destination(&map_il, "seg0_start").unwrap(), destination(&map_il, END_START).unwrap());
            assert_eq!(destination(&map_il, "timer_start"), Some(start));
            assert_eq!((start_zone.group_id.as_str(), end_zone.group_id.as_str()), ("0", "258"));

            for (zone, arrival) in [(start_zone, start), (end_zone, end)] {
                assert_eq!(zone.origin + Point { x: zone.size.w / 2, y: zone.size.h / 2, z: 0 }, Point { z: zone.origin.z, ..arrival });

                // The zone lies on whatever is under the player
                let under = |b: &&Block| {
                    b.origin.x <= zone.origin.x && b.origin.x + b.size.w >= zone.origin.x + zone.size.w
                        && b.origin.y <= zone.origin.y && b.origin.y + b.size.h >= zone.origin.y + zone.size.h
                        && b.origin.z + b.size.d == zone.origin.z
                };
                assert!(map_il.blocks.iter().chain(&map_il.jump_blocks).any(|b| under(&b)), "nothing under a zone, seed {seed}");

                // And nothing else is in it, up to where a player's head is
                let top = zone.origin.z + JumpRules::cs2kz().player_height;
                let teleporters = map_il.teleport_trigger.iter().map(|t| &t.block);
                let in_the_way = map_il.blocks.iter().chain(&map_il.jump_blocks).chain(teleporters).find(|b| {
                    b.origin.x < zone.origin.x + zone.size.w && b.origin.x + b.size.w > zone.origin.x
                        && b.origin.y < zone.origin.y + zone.size.h && b.origin.y + b.size.h > zone.origin.y
                        && b.origin.z < top && b.origin.z + b.size.d > zone.origin.z
                });
                assert_eq!(in_the_way, None, "seed {seed}");
            }

            // They're in the end zone before they land, so the time doesn't depend on the fall
            assert!(end.z < end_zone.origin.z + end_zone.size.d);
        }
    }
}
