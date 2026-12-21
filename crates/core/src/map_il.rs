use crate::geometry::{Dimension, Point};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Direction {
    Up, Down, North, East, South, West
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum BlockType {
    Jump, Bhop, Structure, Sky, Wall, Floor, Trigger
}

pub struct Block {
    pub(crate) block_type: BlockType,
    pub(crate) origin: Point,
    pub(crate) size: Dimension,
    pub segment_index: usize,
}

pub struct TextBlock {
    pub origin: Point,
    pub size: Dimension,
    pub direction: Direction,
    pub character: char,
    pub segment_index: usize,
}

pub struct SpawnPoint {
    pub(crate) origin: Point,
}

impl From<Point> for SpawnPoint {
    fn from(p: Point) -> Self {
        SpawnPoint { origin: p }
    }
}

pub struct TeleportTrigger {
    pub(crate) block: Block,
    pub(crate) destination: String,
}

pub struct TeleportDestination {
    pub(crate) name: String,
    pub(crate) origin: Point,
}

pub struct MapIL {
    pub(crate) blocks: Vec<Block>,
    pub(crate) jump_blocks: Vec<Block>,
    pub(crate) text_blocks: Vec<TextBlock>,
    pub(crate) spawns: Vec<SpawnPoint>,
    pub(crate) teleport_trigger: Vec<TeleportTrigger>,
    pub(crate) teleport_destination: Vec<TeleportDestination>,
    pub(crate) env_light: Point,
}
