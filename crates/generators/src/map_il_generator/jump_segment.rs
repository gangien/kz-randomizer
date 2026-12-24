use kz_map_il::geometry::{Dimension, Point};
use kz_map_il::map_il::{Block, BlockType, TeleportDestination, TeleportTrigger};
use crate::jump_generators;
use crate::jump_generators::jump_generator::{JumpContext, JumpGenerator};
use crate::jump_generators::jump_physics::Rect;
use crate::segment::{start_name, Segment, SegmentIndex};
use crate::settings::{GameType, GeneratorType};
use super::end_segment::END_START;
use super::{timer_zone, MapGenerator, WALL_THICKNESS};

const KZ_COURSE_START: &str = "timer_start";
const START_ZONE_HEIGHT: i32 = 4;
// Low enough that nobody touches it from a platform, not even from the lowest ones
const FLOOR_TELEPORTER_HEIGHT: i32 = 4;
// How much floor around the start and the first platform doesn't teleport
const FREE_FLOOR_MARGIN: i32 = 48;

impl MapGenerator {
    // Also returns the name of the generator that made it
    pub fn generate_jump_segment(&self, ctx: &mut JumpContext) -> Result<(Segment, &'static str), String> {
        let chosen: Vec<&dyn JumpGenerator> = GeneratorType::ALL.into_iter()
            .filter(|generator| self.settings.has_generator(*generator)).map(GeneratorType::generator).collect();
        let generator = jump_generators::pick(&chosen, self.settings.game_type, ctx.rng)?;
        let dim = generator.room(self.settings.game_type, self.settings.length);
        let starting_point = self.find_segment_start_point(ctx, dim)?;
        let segment = self.generate_segment(ctx.map_il, starting_point, dim, ctx.segment_index);

        let (earlier_blocks, earlier_chains) = (ctx.map_il.jump_blocks.len(), ctx.map_il.bhop_chains.len());
        let exit = generator.generate_jumps(ctx, segment)?;
        let (start, free_side) = generator.start(segment);
        ctx.map_il.teleport_destination.push(TeleportDestination{ name: start_name(ctx.segment_index), origin: start});
        // Not in the start room, because the plugin ignores players who have only just been teleported out of a zone
        if self.settings.game_type == GameType::CS2KZ && ctx.segment_index == SegmentIndex::Jump as usize {
            ctx.map_il.start_zone = Some(timer_zone(start, free_side, START_ZONE_HEIGHT, ctx.segment_index));
            ctx.map_il.teleport_destination.push(TeleportDestination{ name: KZ_COURSE_START.to_string(), origin: start});
        }

        let destination = self.next_start_name(ctx.segment_index);
        let text = if destination == END_START { "End" } else { "Next" };
        ctx.add_teleporter(segment, exit, destination, text.to_string());
        if generator.floor_teleports() {
            let free = generator.first_platform(&ctx.map_il.jump_blocks[earlier_blocks..]).map(|platform| free_floor(start, free_side, platform));
            // Bhop blocks near the start already have a destination there
            let back = ctx.map_il.bhop_chains[earlier_chains..].first().map_or_else(|| start_name(ctx.segment_index), |chain| chain.start.name.clone());
            add_floor_teleporters(ctx, segment, free, &back);
        }
        Ok((segment, generator.name()))
    }
}

// Where players can walk from the start to the first platform, and try again when they miss it
fn free_floor(start: Point, side: i32, platform: &Block) -> Rect {
    let (origin, size) = (platform.origin, platform.size);
    Rect {
        x0: origin.x.min(start.x - side / 2) - FREE_FLOOR_MARGIN,
        y0: origin.y.min(start.y - side / 2) - FREE_FLOOR_MARGIN,
        x1: (origin.x + size.w).max(start.x + side / 2) + FREE_FLOOR_MARGIN,
        y1: (origin.y + size.h).max(start.y + side / 2) + FREE_FLOOR_MARGIN,
    }
}

fn add_floor_teleporters(ctx: &mut JumpContext, segment: Segment, free: Option<Rect>, destination: &str) {
    let corner = segment.origin + Point { x: WALL_THICKNESS, y: WALL_THICKNESS, z: WALL_THICKNESS };
    let floor = Rect {
        x0: corner.x,
        y0: corner.y,
        x1: segment.origin.x + segment.size.w - WALL_THICKNESS,
        y1: segment.origin.y + segment.size.h - WALL_THICKNESS,
    };
    let around = match free {
        Some(free) => {
            let (y0, y1) = (free.y0.max(floor.y0), free.y1.min(floor.y1));
            vec![
                Rect { y1: y0, ..floor },
                Rect { y0: y1, ..floor },
                Rect { x1: free.x0, y0, y1, ..floor },
                Rect { x0: free.x1, y0, y1, ..floor },
            ]
        }
        None => vec![floor],
    };
    for area in around.into_iter().filter(|area| area.x1 > area.x0 && area.y1 > area.y0) {
        ctx.map_il.teleport_trigger.push(TeleportTrigger {
            block: Block {
                block_type: BlockType::Trigger,
                origin: Point { x: area.x0, y: area.y0, z: corner.z },
                size: Dimension { w: area.x1 - area.x0, h: area.y1 - area.y0, d: FLOOR_TELEPORTER_HEIGHT },
                group_id: ctx.segment_index.to_string(),
            },
            destination: destination.to_string(),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::jump_generators::jump_generator::JumpRules;
    use crate::map_il_generator::tests::with_game;
    use crate::rng::SplitMix64;
    use crate::settings::Length;
    use std::collections::HashSet;

    fn touch(a: &Block, b: &Block) -> bool {
        a.origin.x < b.origin.x + b.size.w && b.origin.x < a.origin.x + a.size.w
            && a.origin.y < b.origin.y + b.size.h && b.origin.y < a.origin.y + a.size.h
            && a.origin.z < b.origin.z + b.size.d && b.origin.z < a.origin.z + a.size.d
    }

    fn player_at(rules: &JumpRules, x: i32, y: i32, feet: i32) -> Block {
        let side = rules.player_width;
        Block {
            block_type: BlockType::Trigger,
            origin: Point { x: x - side / 2, y: y - side / 2, z: feet },
            size: Dimension { w: side, h: side, d: rules.player_height },
            group_id: String::new(),
        }
    }

    // Walks everywhere without touching a teleporter
    fn can_walk_to(rules: &JumpRules, start: Point, feet: i32, platform: &Block, solid: &[&Block], teleporters: &[&Block]) -> bool {
        const STEP: i32 = 8;
        let beside = Block {
            origin: platform.origin - Point { x: STEP + 1, y: STEP + 1, z: 0 },
            size: Dimension { w: platform.size.w + STEP * 2 + 2, h: platform.size.h + STEP * 2 + 2, d: platform.size.d },
            ..platform.clone()
        };
        let (mut seen, mut next) = (HashSet::from([(start.x, start.y)]), vec![(start.x, start.y)]);
        while let Some((x, y)) = next.pop() {
            let player = player_at(rules, x, y, feet);
            if solid.iter().chain(teleporters).any(|block| touch(&player, block)) {
                continue;
            }
            if touch(&player, &beside) {
                return true;
            }
            next.extend([(x + STEP, y), (x - STEP, y), (x, y + STEP), (x, y - STEP)].into_iter().filter(|at| seen.insert(*at)));
        }
        false
    }

    fn check_floor(game_type: GameType, length: Length, chosen: GeneratorType, seed: u64) {
        let what = format!("{game_type:?} {length:?} {chosen:?} seed {seed}");
        with_game(game_type, |generator, ctx| {
            let mut settings = generator.settings;
            settings.set_length(length);
            for other in GeneratorType::ALL {
                settings.set_generator(other, other == chosen);
            }
            let mut ctx = JumpContext { rng: &mut SplitMix64::new(seed), map_il: &mut *ctx.map_il, segments: &mut *ctx.segments, ..*ctx };
            let (segment, _) = MapGenerator::new(settings, seed, String::new()).generate_jump_segment(&mut ctx).unwrap();
            let (rules, map_il) = (ctx.jump_rules, &*ctx.map_il);

            let name = start_name(segment.index);
            let start = map_il.teleport_destination.iter().find(|destination| destination.name == name).unwrap().origin;
            if let Some(chain) = map_il.bhop_chains.first() {
                assert_eq!(chain.start.origin, start, "{what}");
            }
            let back = map_il.bhop_chains.first().map_or(&name, |chain| &chain.start.name);
            let (floor, exits): (Vec<_>, Vec<_>) = map_il.teleport_trigger.iter().partition(|trigger| trigger.destination == *back);
            let floor: Vec<&Block> = floor.into_iter().map(|trigger| &trigger.block).collect();
            assert_eq!((floor.is_empty(), exits.len()), (chosen == GeneratorType::Maze, 1), "{what}");
            if floor.is_empty() {
                return;
            }

            let floor_top = segment.origin.z + WALL_THICKNESS;
            let ladders = map_il.ladders.iter().map(|ladder| &ladder.block);
            let bhop_blocks = map_il.bhop_chains.iter().flat_map(|chain| &chain.blocks);
            let walls = map_il.blocks.iter().filter(|block| matches!(block.block_type, BlockType::Wall | BlockType::Structure));
            let solid: Vec<&Block> = map_il.jump_blocks.iter().chain(ladders).chain(bhop_blocks).chain(walls).collect();
            for teleporter in &floor {
                assert_eq!(teleporter.origin.z, floor_top, "{what}");
                assert!(!touch(teleporter, &exits[0].block), "{what}");
            }
            // Nobody can stand on anything as low as the teleporters. The supports under a platform can be lower.
            for block in solid.iter().filter(|block| block.origin.z + block.size.d <= floor_top + FLOOR_TELEPORTER_HEIGHT) {
                let covers = |above: &&&Block| above.origin.z == block.origin.z + block.size.d
                    && above.origin.x <= block.origin.x && above.origin.x + above.size.w >= block.origin.x + block.size.w
                    && above.origin.y <= block.origin.y && above.origin.y + above.size.h >= block.origin.y + block.size.h;
                assert!(solid.iter().any(|above| covers(&above)), "{what}, {block:?}");
            }

            // Everywhere but in one rectangle around the start and the first platform
            let platform = chosen.generator().first_platform(&map_il.jump_blocks);
            assert_eq!(platform.is_none(), chosen == GeneratorType::Bhop, "{what}");
            let free = platform.map(|platform| free_floor(start, chosen.generator().start(segment).1, platform));
            let inside = segment.get_end_intra_segment_point();
            for (x, y) in (0..inside.x).step_by(16).flat_map(|x| (0..inside.y).step_by(16).map(move |y| (x, y))) {
                let (x, y) = (segment.origin.x + WALL_THICKNESS + x, segment.origin.y + WALL_THICKNESS + y);
                let is_free = free.is_some_and(|free| (free.x0..free.x1).contains(&x) && (free.y0..free.y1).contains(&y));
                let spot = Block { origin: Point { x, y, z: floor_top }, size: Dimension { w: 1, h: 1, d: 1 }, ..floor[0].clone() };
                assert_eq!(floor.iter().filter(|teleporter| touch(&spot, teleporter)).count(), !is_free as usize, "{what}, at {x} {y}");
            }

            match platform {
                Some(platform) => {
                    assert!(platform.origin.z + platform.size.d - floor_top < rules.jump_height() as i32 + rules.duck_jump_bonus(), "{what}");
                    assert!(can_walk_to(rules, start, floor_top, platform, &solid, &floor), "{what}");
                }
                None => assert!(start.z - rules.player_height / 2 > floor_top + FLOOR_TELEPORTER_HEIGHT, "{what}"),
            }
        });
    }

    #[test]
    fn the_floor_teleports_except_on_the_way_to_the_first_platform() {
        std::thread::scope(|scope| {
            for (game_type, length) in GameType::ALL.into_iter().flat_map(|game_type| Length::ALL.map(|length| (game_type, length))) {
                scope.spawn(move || for generator in GeneratorType::ALL.into_iter().filter(|generator| generator.supports(game_type)) {
                    (1..=6).for_each(|seed| check_floor(game_type, length, generator, seed));
                });
            }
        });
    }
}
