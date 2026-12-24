use std::collections::HashSet;
use crate::geometry::{Dimension, Point};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Direction {
    Up, Down, North, East, South, West
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum BlockType {
    Jump, Bhop, Structure, Sky, Wall, Floor, Trigger, Ladder, StartPad, EndPad
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Block {
    pub block_type: BlockType,
    pub origin: Point,
    pub size: Dimension,
    pub group_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextBlock {
    pub origin: Point,
    pub size: Dimension,
    pub directions: HashSet<Direction>,
    pub character: char,
    pub group_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ladder {
    pub block: Block,
    pub direction: Direction,
}

const LADDER_THICKNESS: i32 = 4;

impl Ladder {
    pub fn climbable(&self) -> Block {
        let Block { mut origin, mut size, .. } = self.block;
        match self.direction {
            Direction::East => { origin.x += size.w; size.w = LADDER_THICKNESS }
            Direction::West => { origin.x -= LADDER_THICKNESS; size.w = LADDER_THICKNESS }
            Direction::North => { origin.y += size.h; size.h = LADDER_THICKNESS }
            Direction::South => { origin.y -= LADDER_THICKNESS; size.h = LADDER_THICKNESS }
            Direction::Up | Direction::Down => unreachable!("a ladder is on the side of a block"),
        }
        Block { block_type: BlockType::Ladder, origin, size, group_id: self.block.group_id.clone() }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpawnPoint {
    pub origin: Point,
}

impl From<Point> for SpawnPoint {
    fn from(p: Point) -> Self {
        SpawnPoint { origin: p }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TeleportTrigger {
    pub block: Block,
    pub destination: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TeleportDestination {
    pub name: String,
    pub origin: Point,
}

// Blocks to hop over without stopping. A player who stays on one, or lands on it twice, goes back to the start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BhopChain {
    // In the order they're jumped
    pub blocks: Vec<Block>,
    pub start: TeleportDestination,
    // The way a player who's sent back looks, in degrees. 0 is east, and 90 is north.
    pub yaw: i32,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct MapIL {
    pub blocks: Vec<Block>,
    pub jump_blocks: Vec<Block>,
    pub text_blocks: Vec<TextBlock>,
    pub ladders: Vec<Ladder>,
    pub spawns: Vec<SpawnPoint>,
    pub teleport_trigger: Vec<TeleportTrigger>,
    pub teleport_destination: Vec<TeleportDestination>,
    pub env_light: Point,
    pub timer_clock: Option<Point>,
    pub timer_start: Option<Point>,
    pub timer_end: Option<Point>,
    pub start_zone: Option<Block>,
    pub end_zone: Option<Block>,
    pub bhop_chains: Vec<BhopChain>,
}
