use std::collections::HashSet;
use std::ops::Add;
use crate::geometry::{Dimension, Point};
use crate::map_il::{Block, BlockType, Direction, MapIL, SpawnPoint, TeleportDestination, TeleportTrigger, TextBlock};
use crate::rng::{Rng, SplitMix64};
use crate::settings::InputSettings;
use crate::jump_generators::wander_generator::WanderGenerator;
use crate::jump_generators::jump_generator::{JumpContext, JumpGenerator, JumpRules, MapRules};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Segment {
    pub(crate) origin: Point,
    pub(crate) size: Dimension,
    pub(crate) player_start: Point,
    pub(crate) player_end: Point,
    pub segment_point: SegmentPoint,
    pub segment_dimension: SegmentDimension,
}

const SEGMENT_UNIT: i32 = 512;
pub(crate) const WALL_THICKNESS: i32 = 32;
pub const TEXT_BLOCK_SIDE: i32 = 16;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct SegmentPoint {
    pub x: i32,
    pub y: i32,
    pub z: i32,
}

impl Add for SegmentPoint {
    type Output = SegmentPoint;
    fn add(self, other: Self) -> SegmentPoint {
        SegmentPoint{ x: self.x + other.x, y: self.y + other.y, z: self.z + other.z }
    }
}

impl SegmentPoint {
    pub fn add(&self, SegmentPoint { x, y, z }: SegmentPoint) -> SegmentPoint {
        SegmentPoint{
            x: self.x + x,
            y: self.y + y,
            z: self.z + z,
        }
    }
}
impl From<SegmentPoint> for Point {
    fn from(sp: SegmentPoint) -> Point {
        Point{x: sp.x * SEGMENT_UNIT,y: sp.y * SEGMENT_UNIT,z: sp.z * SEGMENT_UNIT}
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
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
    pub seed: u64,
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
    pub fn new(settings: InputSettings, seed: u64) -> MapGenerator {
        MapGenerator{
            settings,
            seed,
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
            text_blocks: vec![],
        };

        let mut rng: Box<dyn Rng> = Box::new(SplitMix64::new(seed));
        let mut ctx = JumpContext {
            rng: rng.as_mut(),
            map_il: &mut map_il,
            jump_rules: &JumpRules::cs16(),
            map_rules: &MapRules::cs16(),
            segments: &mut vec![],
            segment_index: 0
        };

        let segment = self.generate_start_segment(&mut ctx );
        ctx.segments.push(segment);
        for i  in 1..self.settings.segments as usize {
            ctx.segment_index = i;
            // TODO find an available starting index
            let segment = self.generate_jump_segment(&mut ctx);
            ctx.segments.push(segment);
        }
        map_il
    }

    fn generate_start_segment(&self, ctx: &mut JumpContext) -> Segment {
        let segment_dimension = SegmentDimension{w: 1, h: 2, d: 1 };
        let segment_point: SegmentPoint = self.find_segment_start_point(ctx, segment_dimension);
        let starting_point: Point = segment_point.into();
        ctx.map_il.spawns.append(&mut vec![
            SpawnPoint {
                origin: Point {
                    x: starting_point.x + 3*WALL_THICKNESS,
                    y: starting_point.y + 3*WALL_THICKNESS,
                    z: starting_point.z + 2*WALL_THICKNESS - (WALL_THICKNESS / 2),
                },
            }, // TODO 16 spawn points, evenly spaced out
        ]);

        ctx.map_il.env_light = Point {x: starting_point.x + 2*WALL_THICKNESS, y: starting_point.y + 2*WALL_THICKNESS, z: starting_point.z + 2*WALL_THICKNESS};
        // TODO make sure once end point is reached, only end point can advance to next round
        // TODO flag for teleporting people back to start of segment?
        // TODO have it generate segments close to the edge of the map for more space?
        // TODO pack segments?

        let segment = self.generate_segment(ctx.map_il, segment_point, segment_dimension, 0);
        let segment_index = 0; // starting segment, can assume 0;
        self.generate_starting_text(ctx, segment);
        ctx.map_il.teleport_destination.push(TeleportDestination{ name: Self::start_name(segment_index), origin: segment.player_start});
        ctx.map_il.teleport_trigger.push(TeleportTrigger{ block: Block {block_type: BlockType::Trigger, origin: segment.player_end, size: Dimension {
            w: 16,
            h: 16,
            d: 16,
        },
        segment_index: ctx.segment_index}, destination: self.next_start_name(segment_index) });
        segment
    }
    fn generate_text_blocks(&self, origin: Point, ctx: &mut JumpContext, str: String, direction: Direction, face_direction: Direction) {
        let mut origin = origin.clone();

        for (i, c) in str.chars().enumerate() {
            let block = TextBlock {
                origin,
                size: Dimension {d: TEXT_BLOCK_SIDE, h: TEXT_BLOCK_SIDE, w: TEXT_BLOCK_SIDE},
                direction: face_direction,
                character: c,
                segment_index: ctx.segment_index,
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

    fn generate_jump_segment(&self, ctx: &mut JumpContext) -> Segment {
        let mut gene = WanderGenerator;
        let dim = SegmentDimension{w: 1, h: 4, d: 1 };
        let starting_point = self.find_segment_start_point(ctx, dim);
        let segment = self.generate_segment(ctx.map_il, starting_point, dim, ctx.segment_index);

        gene.generate_jumps(ctx, segment.clone());
        ctx.map_il.teleport_destination.push(TeleportDestination{ name: Self::start_name(ctx.segment_index), origin: segment.player_start});
        ctx.map_il.teleport_trigger.push(TeleportTrigger{ block: Block {block_type: BlockType::Trigger, origin: segment.player_end, size: Dimension {
            w: 16,
            h: 16,
            d: 16,
        },
            segment_index: ctx.segment_index,
        }, destination: self.next_start_name(ctx.segment_index) });
        segment
    }

    fn find_segment_start_point(&self, ctx: &mut JumpContext, dimension: SegmentDimension) -> SegmentPoint {
        let mut used: HashSet<SegmentPoint> = HashSet::new();
        for segment in ctx.segments.iter() {
            for x in (0..dimension.w) {
                for y in (0..dimension.h) {
                    for z in (0..dimension.d) {
                        used.insert(segment.segment_point.add(SegmentPoint{x,y,z}));
                    }
                }
            }
        }
        for x in (ctx.map_rules.get_segment_min()..ctx.map_rules.get_segment_max()) {
            for y in (ctx.map_rules.get_segment_min() .. ctx.map_rules.get_segment_max()) {
                for z in (ctx.map_rules.get_segment_min() .. ctx.map_rules.get_segment_max()) {
                    let mut found = false;
                    for a in (0 .. dimension.w) {
                        if(x + a >= ctx.map_rules.get_segment_max()) {
                            continue;
                        }
                        for b in (0 .. dimension.h) {
                            if(y + b >= ctx.map_rules.get_segment_max()) {
                                continue;
                            }
                            for c in (0 .. dimension.d) {
                                if(z + c >= ctx.map_rules.get_segment_max()) {
                                    continue;
                                }
                                if(used.contains(&SegmentPoint{x: x + a, y: y + b, z: z + c})) {
                                    found = true;
                                }
                            }
                        }
                    }
                    if(!found) {
                        return SegmentPoint{x, y, z};
                    }
                }
            }
        }
        panic!("Cannot find starting point!");
    }

    fn start_name(segment_index: usize) -> String {
        format!("seg{segment_index}_start")
    }

    fn next_start_name(&self, segment_index: usize) -> String {
        let next = segment_index + 1;
        let last = next >= self.settings.segments as usize;
        Self::start_name(if last { 0 } else { next })
    }

    pub(crate) fn generate_segment(&self, map_il: &mut MapIL, segment_point: SegmentPoint, segment_dimension: SegmentDimension, segment_index: usize) -> Segment {
        let dimension: Dimension = segment_dimension.into();
        let starting_point: Point = segment_point.into();
        map_il.blocks.append(&mut vec![
            Block {
                block_type: BlockType::Floor,
                origin: Point { x: starting_point.x + WALL_THICKNESS, y: starting_point.y + WALL_THICKNESS, z: starting_point.z},
                size: Dimension { w: dimension.w - WALL_THICKNESS * 2, h: dimension.h - WALL_THICKNESS * 2, d: WALL_THICKNESS },
                segment_index: segment_index,
            },
            Block {
                block_type: BlockType::Sky,
                origin: Point { x: starting_point.x + WALL_THICKNESS, y: starting_point.y + WALL_THICKNESS, z: starting_point.z + dimension.d - WALL_THICKNESS},
                size: Dimension { w: dimension.w - WALL_THICKNESS * 2, h: dimension.h - WALL_THICKNESS * 2, d: WALL_THICKNESS},
                segment_index: segment_index,
            },

            Block {
                block_type: BlockType::Wall,
                origin: Point { x: starting_point.x, y: starting_point.y + WALL_THICKNESS, z: starting_point.z },
                size: Dimension { w: WALL_THICKNESS, h: dimension.h - WALL_THICKNESS * 2, d: dimension.d },
                segment_index: segment_index,
            },
            Block {
                block_type: BlockType::Wall,
                origin: Point { x: starting_point.x + dimension.w - WALL_THICKNESS, y: starting_point.y + WALL_THICKNESS, z: starting_point.z },
                size: Dimension { w: WALL_THICKNESS, h: dimension.h - WALL_THICKNESS * 2, d: dimension.d },
                segment_index: segment_index,
            },

            Block {
                block_type: BlockType::Wall,
                origin: Point { x: starting_point.x, y: starting_point.y, z: starting_point.z},
                size: Dimension {  w: dimension.w, h: WALL_THICKNESS, d: dimension.d },
                segment_index: segment_index,
            },
            Block {
                block_type: BlockType::Wall,
                origin: Point { x: starting_point.x, y: starting_point.y + dimension.h - WALL_THICKNESS, z: starting_point.z},
                size: Dimension { w: dimension.w, h: WALL_THICKNESS, d: dimension.d },
                segment_index: segment_index,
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
        let credits = ["Credits: gangien"].map(String::from);
        let dimension: Dimension = segment.segment_dimension.into();
        let mut credits_origin = segment.origin + dimension;
        for str in credits.iter() {
            let p: Point = <SegmentPoint as Into<Point>>::into(segment.segment_point.into()) + Point{x: WALL_THICKNESS, y: WALL_THICKNESS*2, z: WALL_THICKNESS*2};
            self.generate_text_blocks(p, ctx, str.clone(), Direction::North, Direction::East);
            credits_origin.z -= 16;
        }

        let settings_lines = [
            format!("Seed: {}", self.seed),
            format!("Version: {}.{}.{}.{}", self.settings.major, self.settings.minor, self.settings.revision, self.settings.build),
        ].map(String::from);
        let mut settings_origin = segment.origin + SegmentPoint{x:1, y:0, z:0};
        settings_origin = settings_origin + Point{x: -WALL_THICKNESS*2, y: WALL_THICKNESS, z: 2*WALL_THICKNESS};
        for str in settings_lines.iter() {
            self.generate_text_blocks(settings_origin, ctx, str.clone(), Direction::West, Direction::North);
            settings_origin.z += 16;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::{InputFlags, MapType};

    fn teleports(segments: u8) -> (Vec<String>, Vec<String>) {
        let settings = InputSettings::new(MapType::Simple, 0, segments, 4, InputFlags::EmbedTextures.into()).unwrap();
        let map_il = MapGenerator::new(settings, 0).generate_map(0);
        (
            map_il.teleport_destination.into_iter().map(|d| d.name).collect(),
            map_il.teleport_trigger.into_iter().map(|t| t.destination).collect(),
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
