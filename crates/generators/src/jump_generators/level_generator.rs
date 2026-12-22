use kz_map_il::geometry::{Dimension, Point, WALL_THICKNESS};
use kz_map_il::map_il::{Block, BlockType, TeleportDestination};
use crate::segment::{level_start_name, IntraSegmentPoint, Segment, SegmentDimension};
use super::jump_generator::{start_on_pad, JumpContext, JumpGenerator};
use super::wander_generator::{add_path, Floor, WanderGenerator};

// Two levels of jumps in one room. A fall takes you back to the start of the level, and the teleporter at the end of
// the first is the only way up to the second, so no jump can be skipped.
pub struct LevelGenerator;

impl JumpGenerator for LevelGenerator {
    fn room(&self) -> SegmentDimension {
        WanderGenerator.room()
    }

    fn start(&self, segment: &Segment) -> Point {
        start_on_pad(&segment.level(0))
    }

    fn generate_jumps(&self, ctx: &mut JumpContext, segment: Segment) -> Result<IntraSegmentPoint, String> {
        let (first, second) = (segment.level(0), segment.level(1));

        ctx.add_trigger_floor(&first, level_start_name(ctx.segment_index, 0));
        let way_up = add_path(ctx, &first, Floor::Trigger)?;

        ctx.map_il.jump_blocks.push(Block {
            block_type: BlockType::Floor,
            origin: second.origin + Point { x: WALL_THICKNESS, y: WALL_THICKNESS, z: 0 },
            size: Dimension { w: second.size.w - WALL_THICKNESS * 2, h: second.size.h - WALL_THICKNESS * 2, d: WALL_THICKNESS },
            group_id: ctx.segment_index.to_string(),
        });
        let second_start = level_start_name(ctx.segment_index, 1);
        ctx.map_il.teleport_destination.push(TeleportDestination { name: second_start.clone(), origin: start_on_pad(&second) });
        ctx.add_teleporter(segment, segment.point_inside(way_up), second_start.clone(), "2nd".to_string());

        ctx.add_trigger_floor(&second, second_start);
        let exit = add_path(ctx, &second, Floor::Trigger)?;
        Ok(segment.point_inside(exit))
    }
}

#[cfg(test)]
mod tests {
    use kz_map_il::map_il::{MapIL, TeleportTrigger};

    use super::*;
    use crate::jump_generators::jump_generator::{JumpRules, MapRules};
    use crate::map_il_generator::MapGenerator;
    use crate::rng::SplitMix64;
    use crate::segment::SegmentPoint;
    use crate::settings::{GameType, InputFlags, InputSettings, MapType};

    // Checks 300 rooms with every game's rules
    fn check_rooms(check: impl Fn(&Segment, &JumpRules, &MapIL) + Sync) {
        let settings = InputSettings::new(GameType::CS16, MapType::Simple, 0, 1, 1 << InputFlags::EmbedTextures as u32).unwrap();
        let place = SegmentPoint { x: -1, y: -1, z: -1 };
        let check_with = |jump_rules: JumpRules| {
            for seed in 0..300 {
                let room = MapGenerator::new(settings, seed, String::new()).generate_segment(&mut MapIL::default(), place, LevelGenerator.room(), 7);
                let mut map_il = MapIL::default();
                let mut ctx = JumpContext {
                    rng: &mut SplitMix64::new(seed),
                    map_il: &mut map_il,
                    jump_rules: &jump_rules,
                    map_rules: &MapRules::cs16(),
                    segments: &mut vec![],
                    segment_index: 7,
                };
                LevelGenerator.generate_jumps(&mut ctx, room).unwrap();
                check(&room, &jump_rules, &map_il);
            }
        };
        std::thread::scope(|scope| {
            for jump_rules in [JumpRules::cs16(), JumpRules::cs2(), JumpRules::cs2kz()] {
                let check_with = &check_with;
                scope.spawn(move || check_with(jump_rules));
            }
        });
    }

    fn floor_of(level: &Segment) -> i32 {
        level.origin.z + WALL_THICKNESS
    }

    fn ceiling_of(level: &Segment) -> i32 {
        level.origin.z + level.size.d - WALL_THICKNESS
    }

    fn top_of(block: &Block) -> i32 {
        block.origin.z + block.size.d
    }

    fn is_in(level: &Segment, block: &Block) -> bool {
        (floor_of(level)..=ceiling_of(level)).contains(&top_of(block))
    }

    // The triggers of a level, with the one that is its floor first
    fn triggers<'a>(level: &Segment, map_il: &'a MapIL) -> Vec<&'a TeleportTrigger> {
        let mut triggers: Vec<_> = map_il.teleport_trigger.iter().filter(|t| is_in(level, &t.block)).collect();
        triggers.sort_by_key(|t| -t.block.size.w);
        triggers
    }

    #[test]
    fn triggers_only_lead_to_the_start_of_the_level_or_to_the_next_one() {
        check_rooms(|room, _, map_il| {
            let destinations = |level| -> Vec<&str> { triggers(&room.level(level), map_il).iter().map(|t| t.destination.as_str()).collect() };
            // The room itself adds the first start and the teleporter to the next room
            assert_eq!(destinations(0), ["seg7_start", "seg7_l2_start"]);
            assert_eq!(destinations(1), ["seg7_l2_start"]);

            let [second_start] = map_il.teleport_destination.as_slice() else { panic!("there should be one other start") };
            assert_eq!(second_start.name, "seg7_l2_start");
            assert_eq!(second_start.origin, start_on_pad(&room.level(1)));
        });
    }

    #[test]
    fn a_fall_always_ends_on_the_trigger_floor() {
        check_rooms(|room, _, map_il| {
            let (width, length) = (room.size.w - WALL_THICKNESS * 2, room.size.h - WALL_THICKNESS * 2);
            for level in [room.level(0), room.level(1)] {
                let floor = &triggers(&level, map_il)[0].block;
                assert_eq!(floor.origin, Point { x: room.origin.x + WALL_THICKNESS, y: room.origin.y + WALL_THICKNESS, z: floor_of(&level) });
                assert_eq!((floor.size.w, floor.size.h), (width, length));

                // Everything you can stand on is well above it
                let blocks: Vec<&Block> = map_il.jump_blocks.iter().filter(|b| b.block_type == BlockType::Jump && is_in(&level, b)).collect();
                assert!(blocks.len() > 5);
                assert!(blocks.iter().all(|block| top_of(block) >= top_of(floor) + 8));
            }

            // The floor between the levels has no holes
            let between: Vec<&Block> = map_il.jump_blocks.iter().filter(|b| b.block_type == BlockType::Floor).collect();
            assert_eq!(between.len(), 1);
            assert_eq!((between[0].size.w, between[0].size.h), (width, length));
            assert_eq!((between[0].origin.z, top_of(between[0])), (ceiling_of(&room.level(0)), floor_of(&room.level(1))));
        });
    }

    #[test]
    fn players_start_on_the_pad_and_reach_the_way_up() {
        check_rooms(|room, jump_rules, map_il| {
            let half = jump_rules.player_width / 2;
            for (level, start) in [(room.level(0), LevelGenerator.start(room)), (room.level(1), map_il.teleport_destination[0].origin)] {
                let pad = map_il.jump_blocks.iter().find(|b| {
                    b.origin.x <= start.x - half && b.origin.x + b.size.w >= start.x + half
                        && b.origin.y <= start.y - half && b.origin.y + b.size.h >= start.y + half
                        && is_in(&level, b) && b.block_type == BlockType::Jump
                });
                let above = start.z - top_of(pad.expect("there should be a pad under the start"));
                assert!((1..=16).contains(&above));
                assert!(start.z + jump_rules.player_height <= ceiling_of(&level));
            }

            let way_up = &triggers(&room.level(0), map_il)[1].block;
            let middle = way_up.origin + Point { x: way_up.size.w / 2, y: way_up.size.h / 2, z: 0 };
            let stands_on = |b: &&Block| {
                (b.origin.x..b.origin.x + b.size.w).contains(&middle.x) && (b.origin.y..b.origin.y + b.size.h).contains(&middle.y) && top_of(b) == middle.z
            };
            assert!(map_il.jump_blocks.iter().any(|b| stands_on(&b)), "the way up should be on a block");
            assert!(top_of(way_up) <= ceiling_of(&room.level(0)));
        });
    }
}
