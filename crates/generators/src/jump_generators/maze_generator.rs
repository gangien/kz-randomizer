use crate::segment::{IntraSegmentPoint, Segment, SegmentDimension};
use crate::settings::{GameType, Length};
use super::jump_generator::{JumpContext, JumpGenerator};

pub struct MazeGenerator;

impl JumpGenerator for MazeGenerator {
    fn name(&self) -> &'static str {
        "Maze"
    }

    // TODO depend on the length
    fn room(&self, _game_type: GameType, _length: Length) -> SegmentDimension {
        SegmentDimension { w: 1, h: 4, d: 1 }
    }

    // TODO add the blocks to ctx.map_il.jump_blocks, and return where the teleporter goes
    fn generate_jumps(&self, _ctx: &mut JumpContext, _segment: Segment) -> Result<IntraSegmentPoint, String> {
        Err("MazeGenerator isn't made yet".to_string())
    }
}
