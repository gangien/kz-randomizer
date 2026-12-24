use std::collections::HashSet;
use kz_map_il::geometry::{Dimension, TEXT_BLOCK_SIDE};
use kz_map_il::map_il::{Block, BlockType, Direction, Ladder, TeleportDestination};
use crate::jump_generators::jump_generator::JumpContext;
use crate::segment::{start_name, IntraSegmentPoint, Segment, SegmentDimension, SegmentIndex};
use crate::settings::GameType;
use super::{MapGenerator, WALL_THICKNESS};

pub const LADDER_START: &str = "ladder_start";

impl MapGenerator {
    pub fn generate_ladder_segment(&self, ctx: &mut JumpContext) -> Result<Segment, String> {
        let block_length = 128;
        let ladder_width = 64;
        let ladder_height = 152;
        let block_height = 24;
        let (min_gap, gap_step) = match self.settings.game_type {
            GameType::CS16 => (160, 4),
            GameType::CS2KZ => (160, 4),
            GameType::CS2Vanilla => (160, 3),
        };
        let mut gap = min_gap;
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
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::jump_generators::jump_generator::JumpRules;
    use crate::map_il_generator::tests::with_game;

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
        for (game_type, first, last) in [(GameType::CS16, 160, 196), (GameType::CS2KZ, 160, 196), (GameType::CS2Vanilla, 160, 187)] {
            let rules = JumpRules::for_game(game_type);
            let map_il = with_game(game_type, |generator, ctx| {
                generator.generate_ladder_segment(ctx).unwrap();
                ctx.map_il.clone()
            });
            assert_eq!((map_il.ladders.len(), map_il.jump_blocks.len()), (10, 10));

            let mut gaps = vec![];
            for (ladder, landing) in map_il.ladders.iter().zip(&map_il.jump_blocks) {
                let climbable = ladder.climbable();
                let gap = landing.origin.x - (ladder.block.origin.x + ladder.block.size.w);
                assert_eq!(ladder.direction, Direction::East);
                assert_eq!(climbable.origin.x, ladder.block.origin.x + ladder.block.size.w);
                assert_eq!((climbable.origin.y, climbable.size.h, climbable.size.d), (landing.origin.y, landing.size.h, ladder.block.size.d));

                let in_row = |y| y >= landing.origin.y && y < landing.origin.y + landing.size.h;
                let text: String = map_il.text_blocks.iter().filter(|t| in_row(t.origin.y)).map(|t| t.character).collect();
                assert_eq!(text, gap.to_string());

                // Landing faster than 500 hurts
                assert!((2.0 * rules.gravity * ladder.block.size.d as f64).sqrt() < 500.0);
                // You climb about 3 units a tick, so you rarely leave from the very top
                let drop = ladder.block.size.d - 3 - landing.size.d;
                // The first six need no tricks
                if gaps.len() < 6 {
                    assert!((gap as f64) < furthest_ladder_jump(&rules, drop, false), "{game_type:?} {gap}");
                }
                assert!((gap as f64) < furthest_ladder_jump(&rules, drop, true), "{game_type:?} {gap}");
                gaps.push(gap);
            }
            assert!(gaps.is_sorted_by(|a, b| a < b));
            assert_eq!((gaps[0], gaps[9]), (first, last), "{game_type:?}");
        }
    }
}
