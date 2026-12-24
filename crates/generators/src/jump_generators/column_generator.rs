use std::ops::Mul;
use kz_map_il::geometry::{Dimension, Point};
use kz_map_il::map_il::{Block, BlockType};
use crate::map_il_generator::WALL_THICKNESS;
use crate::segment::{IntraSegmentPoint, Segment, SegmentDimension, SEGMENT_UNIT};
use crate::settings::{GameType, Length};
use super::jump_generator::{JumpContext, JumpGenerator};

const REROUTES_PER_CELL: usize = 40;
const CELL: i32 = 32*4;

const STEP_UP: i32 = 40;

pub struct ColumnGenerator;

impl JumpGenerator for ColumnGenerator {
    fn name(&self) -> &'static str {
        "Column"
    }

    fn room(&self, _game_type: GameType, _length: Length) -> SegmentDimension {
        let segDim = SegmentDimension { w: 1, h: 1, d: 1 }.mul(_length as i32 + 1);
        let dim = Dimension::from(segDim);
        let width: i32 = (dim.w / CELL) - 1;
        let height: i32 = (dim.h / CELL) - 1;
        let max_height = (1+height * width) * STEP_UP + 128;
        // Rounded up, or the highest columns would go through the ceiling
        SegmentDimension{ d: (max_height + SEGMENT_UNIT - 1) / SEGMENT_UNIT, ..segDim }
    }

    fn start(&self, segment: Segment) -> (Point, i32) {
        let middle = IntraSegmentPoint{x: CELL / 2, y: CELL / 2, z: 0}.convert(segment);
        (Point { z: segment.player_start.z, ..middle }, CELL)
    }

    // Every column is higher than the one before it
    fn first_platform<'a>(&self, blocks: &'a [Block]) -> Option<&'a Block> {
        blocks.iter().min_by_key(|column| column.size.d)
    }

    fn generate_jumps(&self, _ctx: &mut JumpContext, _segment: Segment) -> Result<IntraSegmentPoint, String> {
        let dim = Dimension::from(_segment.segment_dimension);
        let mut end: IntraSegmentPoint = IntraSegmentPoint{x: 0, y: 0, z: 0};
        let width: usize = (dim.w / CELL) as usize - 1;
        let height: usize = (dim.h / CELL) as usize - 1;


        let mut grid = vec![vec![-1; width]; height];
        for row in &mut grid {
            row.fill(-1);
        }
        ColumnGenerator::fill_maze(_ctx, &mut grid);
        let mut heights = vec![0; width * height];
        for i in 1.. (width * height) as usize {
            heights[i] = heights[i-1] + ColumnGenerator::get_step_up(_ctx);
        }
        for y in 0..height as i32 {
            for x in 0..width as i32 {
                let cur = heights[grid[y as usize][x as usize] as usize];
                if(cur > 0) {
                    let p = IntraSegmentPoint{x: x * CELL + CELL / 2, y: y * CELL + CELL / 2, z: 0};
                    _ctx.map_il.jump_blocks.push(Block {
                        block_type: BlockType::Jump,
                        origin: p.convert(_segment),
                        size: Dimension { w: CELL / 2, h: CELL / 2, d: cur },
                        group_id: _ctx.segment_index.to_string(),
                    });
                }
                if cur > end.z {
                    end = IntraSegmentPoint{x: x * CELL + CELL * 3 / 4, y: y * CELL + CELL * 3 / 4, z: cur};
                }
            }
        }
        Ok(end)
    }


}

impl ColumnGenerator {

    fn fill_maze(ctx: &mut JumpContext, grid: &mut Vec<Vec<i32>>) {
        let width = grid[0].len() as i32;
        let height = grid.len() as i32;
        let mut path: Vec<(i32, i32)> = vec![];
        for y in 0..height {
            for x in 0..width {
                path.push((if y % 2 == 0 { x } else { width - 1 - x }, y));
            }
        }

        let mut reroutes = 0;
        while reroutes < path.len() * REROUTES_PER_CELL || path[0] != (0, 0) {
            reroutes += 1;
            path.reverse();
            let (mut x, mut y) = path[path.len() - 1];
            x += ctx.rng.range(-1, 1);
            y += ctx.rng.range(-1, 1);
            if let Some(neighbour) = path.iter().position(|cell| *cell == (x, y)) {
                path[neighbour + 1..].reverse();
            }
        }

        for (i, (x, y)) in path.into_iter().enumerate() {
            grid[y as usize][x as usize] = i as i32;
        }
    }

    fn get_step_up(ctx: &mut JumpContext) -> i32 {
        STEP_UP - (ctx.rng.weighted(&[50, 30, 20,10, 5]) as i32 * 8)
    }
}
