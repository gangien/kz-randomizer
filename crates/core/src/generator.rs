use crate::geometry::{Dimension, Point};
use crate::level::{Block, BlockType, Level, SpawnPoint, TeleportDestination, TeleportTrigger};
use crate::rng::{Rng, SplitMix64};
use crate::settings::InputSettings;
use crate::jump_generators::wander_generator::WanderGenerator;
use crate::jump_generators::jump_generator::{JumpContext, JumpGenerator, JumpRules};

pub struct Segment {
    pub(crate) origin: Point,
    pub(crate) size: Dimension,
    pub(crate) player_start: Point,
    pub(crate) player_end: Point,
}

const SEGMENT_UNIT: i32 = 512;
pub(crate) const WALL_THICKNESS: i32 = 32;
const STARTING_POINT: Point = Point { x: -SEGMENT_UNIT, y: -SEGMENT_UNIT, z: -SEGMENT_UNIT };

pub struct SegmentDimension {
    pub(crate) w: i32,
    pub(crate) h: i32,
    pub(crate) d: i32,
}

impl From<SegmentDimension> for Dimension {
    fn from(c: SegmentDimension) -> Dimension {
        Dimension { w: c.w * SEGMENT_UNIT, h: c.h * SEGMENT_UNIT, d: c.d * SEGMENT_UNIT }
    }
}


pub struct MapGenerator {
    pub(crate) rng: Box<dyn Rng>,
    pub settings: InputSettings, // TODO use the segments, segment length, difficulty and map type
    pub(crate) segments: Vec<Segment>,
}

impl MapGenerator {
    pub fn new(seed: u64, settings: InputSettings) -> MapGenerator {

        MapGenerator{
            rng: Box::new(SplitMix64::new(seed)),
            settings,
            segments: vec![],
        }
    }
    pub fn generate_map(&mut self) -> Level {
        let mut level = Level {
            blocks: vec![],
            jump_blocks: vec![],
            spawns: vec![],
            teleport_trigger: vec![],
            teleport_destination: vec![],
            env_light:  Point {x: STARTING_POINT.x + 2*WALL_THICKNESS, y: STARTING_POINT.y + 2*WALL_THICKNESS, z: STARTING_POINT.z + 2*WALL_THICKNESS},
        };

        level.spawns.append(&mut vec![
            SpawnPoint {
                origin: Point {
                    x: STARTING_POINT.x + 3*WALL_THICKNESS,
                    y: STARTING_POINT.y + 3*WALL_THICKNESS,
                    z: STARTING_POINT.z + 2*WALL_THICKNESS - (WALL_THICKNESS / 2),
                },
            }, // TODO 16 spawn points, evenly spaced out
        ]);
        // TODO make sure once end point is reached, only end point can advance to next round
        // TODO flag for teleporting people back to start of segment?
        // TODO have it generate segments close to the edge of the map for more space?
        // TODO pack segments?
        self.generate_segment(&mut level, STARTING_POINT, SegmentDimension{w: 1, h: 4, d: 1 });

        let mut gene = WanderGenerator;
        let mut ctx = JumpContext {
            rng: self.rng.as_mut(),
            segment: &self.segments[0],
            level: &mut level,
            jump_rules: &JumpRules::cs16(),
        };

        gene.generate_jumps(&mut ctx);
        ctx.level.teleport_destination.push(TeleportDestination{ origin: self.segments[0].player_start.clone()});
        ctx.level.teleport_trigger.push(TeleportTrigger{ block: Block {block_type: BlockType::Trigger, origin: self.segments[0].player_end, size: Dimension {
            w: 16,
            h: 16,
            d: 16,
        } }, destination: String::from("seg1_start") });

        level
    }

    fn generate_segment(&mut self, level: &mut Level, starting_point: Point, dimension: impl Into<Dimension>) {
        let dimension: Dimension = dimension.into();
        level.blocks.append(&mut vec![
            Block {
                block_type: BlockType::Floor,
                origin: Point { x: starting_point.x + WALL_THICKNESS, y: starting_point.y + WALL_THICKNESS, z: starting_point.z},
                size: Dimension { w: dimension.w - WALL_THICKNESS * 2, h: dimension.h - WALL_THICKNESS * 2, d: WALL_THICKNESS },
            },
            Block {
                block_type: BlockType::Sky,
                origin: Point { x: starting_point.x + WALL_THICKNESS, y: starting_point.y + WALL_THICKNESS, z: starting_point.z + dimension.d - WALL_THICKNESS},
                size: Dimension { w: dimension.w - WALL_THICKNESS * 2, h: dimension.h - WALL_THICKNESS * 2, d: WALL_THICKNESS },
            },

            Block {
                block_type: BlockType::Wall,
                origin: Point { x: starting_point.x, y: starting_point.y + WALL_THICKNESS, z: starting_point.z },
                size: Dimension { w: WALL_THICKNESS, h: dimension.h - WALL_THICKNESS * 2, d: dimension.d },
            },
            Block {
                block_type: BlockType::Wall,
                origin: Point { x: starting_point.x + dimension.w - WALL_THICKNESS, y: starting_point.y + WALL_THICKNESS, z: starting_point.z },
                size: Dimension { w: WALL_THICKNESS, h: dimension.h - WALL_THICKNESS * 2, d: dimension.d },
            },

            Block {
                block_type: BlockType::Wall,
                origin: Point { x: starting_point.x, y: starting_point.y, z: starting_point.z},
                size: Dimension {  w: dimension.w, h: WALL_THICKNESS, d: dimension.d },
            },
            Block {
                block_type: BlockType::Wall,
                origin: Point { x: starting_point.x, y: starting_point.y + dimension.h - WALL_THICKNESS, z: starting_point.z},
                size: Dimension { w: dimension.w, h: WALL_THICKNESS, d: dimension.d },
            },
        ]);

        self.segments.push(Segment {
            origin: starting_point,
            size: Dimension {
                w: dimension.w,
                h: dimension.h,
                d: dimension.d,
            },
            player_start: Point {
                x: STARTING_POINT.x + 3*WALL_THICKNESS,
                y: STARTING_POINT.y + 3*WALL_THICKNESS,
                z: STARTING_POINT.z + 2*WALL_THICKNESS - (WALL_THICKNESS / 2),
            },
            player_end: Point {
                x: starting_point.x + dimension.w - WALL_THICKNESS *2,
                y: starting_point.y + dimension.h - WALL_THICKNESS *2,
                z: starting_point.z + dimension.d - WALL_THICKNESS *2,
            },
        });
    }
}