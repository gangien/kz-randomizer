use std::collections::HashSet;
use kz_map_il::geometry::{Dimension, Point, TEXT_BLOCK_SIDE};
use kz_map_il::map_il::{Block, BlockType, Direction, TeleportDestination};
use crate::jump_generators::jump_generator::JumpContext;
use crate::segment::{start_name, IntraSegmentPoint, Segment, SegmentDimension, SegmentIndex};
use crate::settings::GameType;
use super::{MapGenerator, WALL_THICKNESS};

pub const STRAFE_START: &str = "strafe_start";

impl MapGenerator {
    pub fn generate_strafe_segment(&self, ctx: &mut JumpContext) -> Result<Segment, String> {
        let block_length = 128;
        let block_width = 128;
        let block_height = 16;
        let gap = 160;
        let barrier_height = 128;
        let level_height = 224;
        let first_y = 320;
        let (min_strafe, strafe_step) = match self.settings.game_type {
            GameType::CS16 => (20, 2),
            GameType::CS2KZ => (20, 2),
            GameType::CS2Vanilla => (20, 2),
        };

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
                    block_type: BlockType::Structure,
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
                let (left, right) = (0, end.x - block_width);
                // The turnaround has a block on both sides, which go on to the wall
                let (sides, length) = if i < turn {
                    (vec![left], block_length)
                } else if i == turn {
                    (vec![left, right], end.y - y)
                } else {
                    (vec![right], block_length)
                };
                for x in sides {
                    ctx.map_il.jump_blocks.push(Block {
                        block_type: BlockType::Jump,
                        origin: IntraSegmentPoint{x, y, z}.convert(segment),
                        size: Dimension{w: block_width, h: length, d: block_height},
                        group_id: ctx.segment_index.to_string(),
                    });
                }

                if i == last {
                    break;
                }

                let strafe = min_strafe + (level * last + i) * strafe_step;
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
                    block_type: BlockType::Structure,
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

    fn strafe_start_name(level: i32) -> String {
        if level == 0 { STRAFE_START.to_string() } else { format!("strafe{}_start", level + 1) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::map_il_generator::tests::with_game;

    #[test]
    fn every_row_has_a_block_on_each_side() {
        let map_il = with_game(GameType::CS16, |generator, ctx| {
            generator.generate_strafe_segment(ctx).unwrap();
            ctx.map_il.clone()
        });
        let blocks: Vec<&Block> = map_il.jump_blocks.iter().filter(|block| block.block_type == BlockType::Jump).collect();
        assert!(blocks.iter().all(|block| block.size.w == 128));
        for block in &blocks {
            let in_row = blocks.iter().filter(|other| (other.origin.y, other.origin.z) == (block.origin.y, block.origin.z)).count();
            assert_eq!(in_row, 2, "{block:?}");
        }
    }

    #[test]
    fn strafes_fit_the_game() {
        for (game_type, first, last) in [(GameType::CS16, 20, 74), (GameType::CS2KZ, 20, 74), (GameType::CS2Vanilla, 20, 74)] {
            let map_il = with_game(game_type, |generator, ctx| {
                generator.generate_strafe_segment(ctx).unwrap();
                ctx.map_il.clone()
            });
            // The floor of the second level is the same type, but isn't thin
            let walls = map_il.jump_blocks.iter().filter(|block| block.block_type == BlockType::Structure && block.size.h == WALL_THICKNESS);
            let strafes: Vec<i32> = walls.map(|wall| wall.size.w - 128).collect();
            assert_eq!(strafes, (first..=last).step_by(2).collect::<Vec<i32>>(), "{game_type:?}");
        }
    }
}
