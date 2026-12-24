use std::collections::HashSet;
use std::ops::Add;
use kz_map_il::geometry::{Dimension, Point};
use crate::segment::{start_name, Segment, SegmentDimension, SegmentIndex, SegmentPoint, SEGMENT_UNIT};
use crate::map_check::check_map;
use kz_map_il::map_il::{Block, BlockType, MapIL};
use crate::rng::{Rng, SplitMix64};
use crate::settings::{InputSettings, VERSION};
use crate::jump_generators::jump_generator::{JumpContext, JumpRules, MapRules};
use end_segment::END_START;

mod end_segment;
mod jump_segment;
mod ladder_segment;
mod long_jump_segment;
mod start_segment;
mod strafe_segment;

pub const ZONE_SIDE: i32 = 96;
pub const WALL_THICKNESS: i32 = 32;

pub struct MapGenerator {
    pub settings: InputSettings,
    pub seed: u64,
    pub settings_b64: String,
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

        let start_segment = self.generate_start_segment(&mut ctx)?;
        let mut algorithms = vec![];
        for i in 0..self.jump_segment_count() {
            ctx.segment_index = SegmentIndex::Jump as usize + i;
            // TODO find an available starting index
            let (segment, algorithm) = self.generate_jump_segment(&mut ctx)?;
            ctx.segments.push(segment);
            algorithms.push(algorithm);
        }
        self.generate_algorithm_list(&mut ctx, start_segment, &algorithms);
        let segment = self.generate_end_segment(&mut ctx)?;
        ctx.segments.push(segment);

        check_map(&map_il, &segments, &map_rules)?;
        Ok(map_il)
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
        self.settings.jump_segments as usize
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
}

fn timer_zone(arrival: Point, side: i32, height: i32, segment_index: usize) -> Block {
    Block {
        block_type: BlockType::Trigger,
        origin: arrival - Point { x: side / 2, y: side / 2, z: WALL_THICKNESS / 2 },
        size: Dimension { w: side, h: side, d: height },
        group_id: segment_index.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::jump_generators::jump_generator::JumpGenerator;
    use crate::jump_generators::wander_generator::WanderGenerator;
    use crate::settings::{GameType, GeneratorType, InputFlags, Length, MapType};
    use kz_map_il::map_il::Direction;

    // Runs `make` on an empty map
    pub fn with_game<T>(game_type: GameType, make: impl FnOnce(&MapGenerator, &mut JumpContext) -> T) -> T {
        with_context(game_type, JumpRules::for_game(game_type), MapRules::for_game(game_type), make)
    }

    fn with_context<T>(game_type: GameType, jump_rules: JumpRules, map_rules: MapRules, make: impl FnOnce(&MapGenerator, &mut JumpContext) -> T) -> T {
        let settings = InputSettings::new(game_type, MapType::Simple, 0, 1, 1 << InputFlags::EmbedTextures as u32).unwrap();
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
        let result = with_context(GameType::CS16, JumpRules::cs16(), world, |generator, ctx| generator.find_segment_start_point(ctx, room));
        assert_eq!(result, Err("the world has no space left for a 1x4x1 room".to_string()));
    }

    #[test]
    fn a_room_without_a_makeable_path_is_an_error() {
        let slow = JumpRules { max_speed: 20.0, ..JumpRules::cs16() };
        let error = with_context(GameType::CS16, slow, MapRules::cs16(), |generator, ctx| {
            let room = generator.generate_segment(ctx.map_il, SegmentPoint { x: 0, y: 0, z: 0 }, WanderGenerator.room(GameType::CS16, Length::Medium), ctx.segment_index);
            WanderGenerator.generate_jumps(ctx, room).err()
        });
        assert_eq!(error, Some("WanderGenerator found no makeable path for room 3".to_string()));
    }

    fn map_for(game_type: GameType, length: Length, seed: u64) -> MapIL {
        let flags = 1 << InputFlags::EmbedTextures as u32 | 1 << InputFlags::LJRoom as u32;
        let mut settings = InputSettings::new(game_type, MapType::Simple, 0, 1, flags).unwrap();
        settings.set_length(length);
        MapGenerator::new(settings, seed, settings.to_base64()).generate_map().unwrap()
    }

    fn destination(map_il: &MapIL, name: &str) -> Option<Point> {
        map_il.teleport_destination.iter().find(|d| d.name == name).map(|d| d.origin)
    }

    // Every line in the start room that faces west, read from north to south. Letters that aren't next to each other are on
    // lines of their own.
    fn algorithm_list(map_il: &MapIL) -> Vec<String> {
        let start_room = (SegmentIndex::Start as usize).to_string();
        let mut lines: Vec<(Point, String)> = vec![];
        for text in map_il.text_blocks.iter().filter(|t| t.group_id == start_room && t.directions == HashSet::from([Direction::West])) {
            match lines.last_mut() {
                Some((end, line)) if *end - Point { x: 0, y: text.size.h, z: 0 } == text.origin => {
                    *end = text.origin;
                    line.push(text.character);
                }
                _ => lines.push((text.origin, text.character.to_string())),
            }
        }
        lines.into_iter().map(|(_, line)| line).collect()
    }

    #[test]
    fn the_start_room_lists_the_algorithm_of_every_jump_room() {
        for (game_type, length) in GameType::ALL.into_iter().flat_map(|game_type| Length::ALL.map(|length| (game_type, length))) {
            for (jump_segments, seed) in [(1, 0), (game_type.max_jump_segments(length), 1)] {
                let flags = InputFlags::ALL.iter().map(|flag| 1 << *flag as u32).sum();
                let mut settings = InputSettings::new(game_type, MapType::Simple, 0, jump_segments, flags).unwrap();
                settings.set_length(length);
                let map_il = MapGenerator::new(settings, seed, settings.to_base64()).generate_map().unwrap();

                let lines = algorithm_list(&map_il);
                assert_eq!((lines[0].as_str(), lines.len()), ("Algorithm per section:", jump_segments as usize + 1));

                for (i, line) in lines[1..].iter().enumerate() {
                    let name = line.strip_prefix(&format!("{}: ", i + 1)).unwrap();
                    let generator = GeneratorType::ALL.map(GeneratorType::generator).into_iter().find(|generator| generator.name() == name).unwrap();
                    let floor = map_il.blocks.iter().find(|b| b.block_type == BlockType::Floor && b.group_id == i.to_string()).unwrap();
                    let room = Dimension::from(generator.room(game_type, length));
                    assert_eq!((floor.size.w, floor.size.h), (room.w - WALL_THICKNESS * 2, room.h - WALL_THICKNESS * 2), "{line}");
                }

                let places: HashSet<(i32, i32, i32)> = map_il.text_blocks.iter().map(|text| (text.origin.x, text.origin.y, text.origin.z)).collect();
                assert_eq!(places.len(), map_il.text_blocks.len(), "two letters are in the same place");
            }
        }
    }

    // The longest map with every other room on, and only these generators
    fn generators_in_a_map(game_type: GameType, length: Length, seed: u64, chosen: &[GeneratorType]) -> HashSet<String> {
        let flags = InputFlags::ALL.iter().map(|flag| 1 << *flag as u32).sum();
        let mut settings = InputSettings::new(game_type, MapType::Simple, 0, game_type.max_jump_segments(length), flags).unwrap();
        settings.set_length(length);
        for generator in GeneratorType::ALL {
            settings.set_generator(generator, chosen.contains(&generator));
        }
        let map_il = MapGenerator::new(settings, seed, settings.to_base64()).generate_map()
            .unwrap_or_else(|e| panic!("{game_type:?}, {length:?}, seed {seed}, {chosen:?}: {e}"));
        algorithm_list(&map_il)[1..].iter().map(|line| line.split_once(": ").unwrap().1.to_string()).collect()
    }

    fn names(generators: &[GeneratorType]) -> HashSet<String> {
        generators.iter().map(|generator| generator.generator().name().to_string()).collect()
    }

    // The world also has enough space for the longest map with only the biggest rooms
    #[test]
    fn every_generator_can_make_a_whole_map() {
        std::thread::scope(|scope| {
            for (game_type, length) in GameType::ALL.into_iter().flat_map(|game_type| Length::ALL.map(|length| (game_type, length))) {
                scope.spawn(move || for generator in GeneratorType::ALL.into_iter().filter(|generator| generator.supports(game_type)) {
                    assert_eq!(generators_in_a_map(game_type, length, 1, &[generator]), names(&[generator]));
                });
            }
        });
    }

    #[test]
    fn only_the_chosen_generators_make_rooms() {
        let chosen = [GeneratorType::Column, GeneratorType::Rhythm, GeneratorType::Ghost];
        assert_eq!(generators_in_a_map(GameType::CS16, Length::Min, 1, &chosen), names(&chosen));
        assert_eq!(generators_in_a_map(GameType::CS2KZ, Length::Min, 1, &chosen), names(&[GeneratorType::Column]));
        let most = GeneratorType::ALL.iter().filter(|generator| **generator != GeneratorType::Wander).copied().collect::<Vec<_>>();
        assert!((0..5).all(|seed| generators_in_a_map(GameType::CS16, Length::Min, seed, &most).is_subset(&names(&most))));
    }

    #[test]
    fn the_clock_is_with_the_button_that_stops_it() {
        let flags = 1 << InputFlags::EmbedTextures as u32 | 1 << InputFlags::Timer as u32;
        let settings = InputSettings::new(GameType::CS16, MapType::Simple, 0, 1, flags).unwrap();
        let map_il = MapGenerator::new(settings, 1, settings.to_base64()).generate_map().unwrap();
        let (clock, start, end) = (map_il.timer_clock.unwrap(), map_il.timer_start.unwrap(), map_il.timer_end.unwrap());

        // The button is 32 high, and the clock starts 16 above its point
        assert_eq!((clock.x, clock.y), (end.x, end.y));
        assert!(clock.z + 16 >= end.z + 32);

        let room_of = |point: Point| {
            let floor = |b: &&Block| b.block_type == BlockType::Floor && (b.origin.x..=b.origin.x + b.size.w).contains(&point.x)
                && (b.origin.y..=b.origin.y + b.size.h).contains(&point.y) && (b.origin.z..b.origin.z + SEGMENT_UNIT).contains(&point.z);
            map_il.blocks.iter().find(floor).map(|b| b.group_id.clone())
        };
        assert_eq!(room_of(clock), Some((SegmentIndex::End as usize).to_string()));
        assert_eq!(room_of(end), room_of(clock));
        assert_eq!(room_of(start), Some((SegmentIndex::Start as usize).to_string()));
    }

    #[test]
    fn every_game_can_have_a_timer() {
        let fewest = 1 << InputFlags::EmbedTextures as u32;
        for (game_type, on) in GameType::ALL.into_iter().flat_map(|game_type| [(game_type, false), (game_type, true)]) {
            let flags = if on { fewest | 1 << InputFlags::Timer as u32 } else { fewest };
            let settings = InputSettings::new(game_type, MapType::Simple, 0, 1, flags).unwrap();
            let map_il = MapGenerator::new(settings, 1, settings.to_base64()).generate_map().unwrap();
            let has_timer = [map_il.timer_start, map_il.timer_end, map_il.timer_clock].map(|point| point.is_some());
            assert_eq!(has_timer, [on; 3], "{game_type:?}");
        }
    }

    #[test]
    fn only_cs2kz_maps_have_timer_zones() {
        for game_type in GameType::ALL {
            let map_il = map_for(game_type, Length::Medium, 1);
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
            let map_il = map_for(GameType::CS2KZ, Length::ALL[seed as usize % Length::ALL.len()], seed);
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

            assert!(end.z < end_zone.origin.z + end_zone.size.d);
        }
    }
}
