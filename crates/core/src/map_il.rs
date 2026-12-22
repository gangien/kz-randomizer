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
    Jump, Bhop, Structure, Sky, Wall, Floor, Trigger
}

pub struct Block {
    pub block_type: BlockType,
    pub origin: Point,
    pub size: Dimension,
    pub group_id: String,
}

pub struct TextBlock {
    pub origin: Point,
    pub size: Dimension,
    pub directions: HashSet<Direction>,
    pub character: char,
    pub group_id: String,
}

pub struct SpawnPoint {
    pub origin: Point,
}

impl From<Point> for SpawnPoint {
    fn from(p: Point) -> Self {
        SpawnPoint { origin: p }
    }
}

pub struct TeleportTrigger {
    pub block: Block,
    pub destination: String,
}

pub struct TeleportDestination {
    pub name: String,
    pub origin: Point,
}

pub struct MapIL {
    pub blocks: Vec<Block>,
    pub jump_blocks: Vec<Block>,
    pub text_blocks: Vec<TextBlock>,
    pub spawns: Vec<SpawnPoint>,
    pub teleport_trigger: Vec<TeleportTrigger>,
    pub teleport_destination: Vec<TeleportDestination>,
    pub env_light: Point,
    pub timer_clock: Option<Point>,
    pub timer_start: Option<Point>,
    pub timer_end: Option<Point>,
}
