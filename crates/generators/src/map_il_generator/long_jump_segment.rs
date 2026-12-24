use std::collections::HashSet;
use kz_map_il::geometry::{Dimension, TEXT_BLOCK_SIDE};
use kz_map_il::map_il::{Block, BlockType, Direction, TeleportDestination};
use crate::jump_generators::jump_generator::JumpContext;
use crate::segment::{start_name, IntraSegmentPoint, Segment, SegmentDimension, SegmentIndex};
use crate::settings::GameType;
use super::{MapGenerator, WALL_THICKNESS};

pub const LJ_START: &str = "lj_start";
const KZ_JUMPSTAT_AREA: &str = "timer_jumpstat_area";

impl MapGenerator {
    pub fn generate_lj_segment(&self, ctx: &mut JumpContext) -> Result<Segment, String> {
        let block_length = 128;
        let left_width = 128;
        let block_height = 16;
        let (min_gap, gap_step) = match self.settings.game_type {
            GameType::CS16 => (240, 1),
            GameType::CS2KZ => (262, 1),
            GameType::CS2Vanilla => (226, 1),
        };
        let mut gap = min_gap;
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
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::map_il_generator::tests::with_game;

    #[test]
    fn long_jumps_fit_the_game() {
        for (game_type, first, last) in [(GameType::CS16, 240, 262), (GameType::CS2KZ, 262, 284), (GameType::CS2Vanilla, 226, 248)] {
            let map_il = with_game(game_type, |generator, ctx| {
                generator.generate_lj_segment(ctx).unwrap();
                ctx.map_il.clone()
            });
            let gaps: Vec<i32> = map_il.jump_blocks.chunks(2).map(|row| row[1].origin.x - row[0].origin.x - row[0].size.w).collect();
            assert_eq!(gaps, (first..=last).collect::<Vec<i32>>(), "{game_type:?}");
        }
    }
}
