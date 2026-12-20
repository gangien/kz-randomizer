use crate::geometry::{Dimension, Point};
use crate::level::{Block, BlockType, Level, SpawnPoint, TeleportDestination, TeleportTrigger};
use crate::rng::{Rng, SplitMix64};
use crate::settings::InputSettings;
use crate::jump_generators::wander_generator::WanderGenerator;
use crate::jump_generators::jump_generator::{JumpContext, JumpGenerator, JumpRules};

#[derive(Clone, Copy)]
pub struct Segment {
    pub(crate) origin: Point,
    pub(crate) size: Dimension,
    pub(crate) player_start: Point,
    pub(crate) player_end: Point,
}

const SEGMENT_UNIT: i32 = 512;
pub(crate) const WALL_THICKNESS: i32 = 32;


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
    pub settings: InputSettings, // TODO use the segments, segment length, difficulty and map type
    pub(crate) segments: Vec<Segment>,
}

impl MapGenerator {
    pub fn new(settings: InputSettings) -> MapGenerator {
        MapGenerator{
            settings,
            segments: vec![],
        }
    }
    pub fn generate_map(&mut self, seed: u64) -> Level {
        // TODO find an available starting index
        let starting_point: Point = Point { x: -SEGMENT_UNIT, y: -SEGMENT_UNIT, z: -SEGMENT_UNIT };
        let mut level = Level {
            blocks: vec![],
            jump_blocks: vec![],
            spawns: vec![],
            teleport_trigger: vec![],
            teleport_destination: vec![],
            env_light:  Point {x: starting_point.x + 2*WALL_THICKNESS, y: starting_point.y + 2*WALL_THICKNESS, z: starting_point.z + 2*WALL_THICKNESS},
        };


        let mut rng: Box<dyn Rng> = Box::new(SplitMix64::new(seed));
        let mut ctx = JumpContext {
            rng: rng.as_mut(),
            level: &mut level,
            jump_rules: &JumpRules::cs16(),
        };

        let segment = self.generate_start_segment(starting_point, &mut ctx, 0);
        self.segments.push(segment);
        for i  in 1..self.settings.segments as usize {
            // TODO find an available starting index
            let segment = self.generate_jump_segment(starting_point.add(Point{x: 0,y: 0,z: SEGMENT_UNIT * i as i32}), &mut ctx, i);
            self.segments.push(segment);
        }
        level
    }

    fn generate_start_segment(&self, starting_point: Point, ctx: &mut JumpContext, segment_index: usize) -> Segment {
        let mut gene = WanderGenerator;

        ctx.level.spawns.append(&mut vec![
            SpawnPoint {
                origin: Point {
                    x: starting_point.x + 3*WALL_THICKNESS,
                    y: starting_point.y + 3*WALL_THICKNESS,
                    z: starting_point.z + 2*WALL_THICKNESS - (WALL_THICKNESS / 2),
                },
            }, // TODO 16 spawn points, evenly spaced out
        ]);
        // TODO make sure once end point is reached, only end point can advance to next round
        // TODO flag for teleporting people back to start of segment?
        // TODO have it generate segments close to the edge of the map for more space?
        // TODO pack segments?
        let segment = self.generate_segment(ctx.level, starting_point, SegmentDimension{w: 1, h: 4, d: 1 });


        gene.generate_jumps(ctx, segment);
        ctx.level.teleport_destination.push(TeleportDestination{ name: Self::start_name(segment_index), origin: segment.player_start});
        ctx.level.teleport_trigger.push(TeleportTrigger{ block: Block {block_type: BlockType::Trigger, origin: segment.player_end, size: Dimension {
            w: 16,
            h: 16,
            d: 16,
        } }, destination: self.next_start_name(segment_index) });
        segment
    }

    fn generate_jump_segment(&self, starting_point: Point, ctx: &mut JumpContext, segment_index: usize) -> Segment {
        let mut gene = WanderGenerator;

        let segment = self.generate_segment(ctx.level, starting_point, SegmentDimension{w: 1, h: 4, d: 1 });

        gene.generate_jumps(ctx, segment.clone());
        ctx.level.teleport_destination.push(TeleportDestination{ name: Self::start_name(segment_index), origin: segment.player_start});
        ctx.level.teleport_trigger.push(TeleportTrigger{ block: Block {block_type: BlockType::Trigger, origin: segment.player_end, size: Dimension {
            w: 16,
            h: 16,
            d: 16,
        } }, destination: self.next_start_name(segment_index) });
        segment
    }

    fn start_name(segment_index: usize) -> String {
        format!("seg{segment_index}_start")
    }

    fn next_start_name(&self, segment_index: usize) -> String {
        let next = segment_index + 1;
        let last = next >= self.settings.segments as usize;
        Self::start_name(if last { 0 } else { next })
    }

    fn generate_segment(&self, level: &mut Level, starting_point: Point, dimension: impl Into<Dimension>) -> Segment {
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
                size: Dimension { w: dimension.w - WALL_THICKNESS * 2, h: dimension.h - WALL_THICKNESS * 2, d: WALL_THICKNESS},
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
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::{InputFlags, MapType};

    fn teleports(segments: u8) -> (Vec<String>, Vec<String>) {
        let settings = InputSettings::new(MapType::Simple, 0, segments, 4, InputFlags::EmbedTextures.into()).unwrap();
        let level = MapGenerator::new(settings).generate_map(0);
        (
            level.teleport_destination.into_iter().map(|d| d.name).collect(),
            level.teleport_trigger.into_iter().map(|t| t.destination).collect(),
        )
    }

    #[test]
    fn each_segment_leads_to_the_next_and_the_last_to_the_first() {
        let (names, targets) = teleports(3);
        assert_eq!(names, ["seg0_start", "seg1_start", "seg2_start"]);
        assert_eq!(targets, ["seg1_start", "seg2_start", "seg0_start"]);

        let (names, targets) = teleports(1);
        assert_eq!(names, ["seg0_start"]);
        assert_eq!(targets, ["seg0_start"]);
    }
}
