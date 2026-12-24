use std::collections::HashSet;
use kz_map_il::geometry::{Dimension, Point, TEXT_BLOCK_SIDE};
use kz_map_il::map_il::{Block, BlockType, Direction, MapIL, TeleportTrigger, TextBlock};
use crate::map_il_generator::ZONE_SIDE;
use crate::segment::{IntraSegmentPoint, Segment, SegmentDimension};
use crate::rng::Rng;
use crate::settings::{GameType, Length};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct JumpRules {
    pub gravity: f64,
    pub jump_speed: f64,

    pub player_width: i32,
    pub player_height: i32,
    pub player_duck_height: i32,
    pub step_height: i32,

    pub max_speed: f64,
    pub accelerate: f64,
    pub air_accelerate: f64,
    pub air_max_wish_speed: f64,
    pub friction: f64,
    pub stop_speed: f64,
    pub max_velocity: f64,
    pub bhop_speed_cap: Option<f64>,

    pub stamina_jump_cost: f64,
    pub stamina_land_cost: f64,
    // How much of it comes back in a second
    pub stamina_recovery: f64,

    // CS 1.6 calls this fuser2. For so many seconds after a jump, landing and jumping again is slower and lower:
    // by this part of the speed for each second that's left.
    pub jump_penalty_time: f64,
    pub jump_penalty: f64,

    pub tick_rate: f64,
}

impl JumpRules {
    pub fn for_game(game_type: GameType) -> JumpRules {
        match game_type {
            GameType::CS16 => JumpRules::cs16(),
            GameType::CS2KZ => JumpRules::cs2kz(),
            GameType::CS2Vanilla => JumpRules::cs2(),
        }
    }

    pub fn cs16() -> JumpRules {
        JumpRules {
            gravity: 800.0,
            jump_speed: 268.328,
            player_width: 32,
            player_height: 72,
            player_duck_height: 36,
            step_height: 18,
            max_speed: 250.0,
            accelerate: 5.0,
            air_accelerate: 10.0,
            air_max_wish_speed: 30.0,
            friction: 4.0,
            stop_speed: 75.0,
            max_velocity: 2000.0,
            bhop_speed_cap: Some(1.2 * 250.0),
            stamina_jump_cost: 0.0,
            stamina_land_cost: 0.0,
            stamina_recovery: 0.0,
            jump_penalty_time: 1.315789,
            jump_penalty: 0.19,
            tick_rate: 100.0,
        }
    }

    pub fn cs2() -> JumpRules {
        JumpRules {
            gravity: 800.0,
            jump_speed: 301.993377,
            player_width: 32,
            player_height: 72,
            player_duck_height: 54,
            step_height: 18,
            max_speed: 250.0,
            accelerate: 5.5,
            air_accelerate: 12.0,
            air_max_wish_speed: 30.0,
            friction: 5.2,
            stop_speed: 80.0,
            max_velocity: 3500.0,
            bhop_speed_cap: None,
            stamina_jump_cost: 0.08,
            stamina_land_cost: 0.05,
            stamina_recovery: 60.0,
            jump_penalty_time: 0.0,
            jump_penalty: 0.0,
            tick_rate: 64.0,
        }
    }

    // The CS2KZ plugin's Classic mode
    pub fn cs2kz() -> JumpRules {
        JumpRules {
            jump_speed: 302.0,
            accelerate: 6.5,
            air_accelerate: 100.0,
            stamina_jump_cost: 0.0,
            stamina_land_cost: 0.0,
            ..JumpRules::cs2()
        }
    }

    pub fn jump_height(&self) -> f64 {
        self.jump_speed * self.jump_speed / (2.0 * self.gravity)
    }

    pub fn jump_clearance(&self) -> i32 {
        self.player_height + self.jump_height().ceil() as i32
    }

    pub fn duck_jump_bonus(&self) -> i32 {
        (self.player_height - self.player_duck_height) / 2
    }
}
pub struct JumpContext<'a> {
    pub rng: &'a mut dyn Rng,
    pub map_il: &'a mut MapIL,
    pub jump_rules: &'a JumpRules,
    pub map_rules:  &'a MapRules,
    pub segments: &'a mut Vec<Segment>,
    pub segment_index: usize,
}

impl JumpContext<'_> {
    pub fn generate_text_blocks(&mut self, origin: Point, str: String, direction: Direction, face_directions: HashSet<Direction>) {
        let mut origin = origin.snap_to_grid(TEXT_BLOCK_SIDE);

        for (i, c) in str.chars().enumerate() {
            let block = TextBlock {
                origin,
                size: Dimension {d: TEXT_BLOCK_SIDE, h: TEXT_BLOCK_SIDE, w: TEXT_BLOCK_SIDE},
                directions: face_directions.clone(),
                character: c,
                group_id: self.segment_index.to_string(),
            };
            self.map_il.text_blocks.push(block);
            match direction {
                Direction::Up => {origin.z += TEXT_BLOCK_SIDE},
                Direction::Down => {origin.z -= TEXT_BLOCK_SIDE}
                Direction::North => {origin.y += TEXT_BLOCK_SIDE}
                Direction::East => {origin.x += TEXT_BLOCK_SIDE}
                Direction::South => {origin.y -= TEXT_BLOCK_SIDE}
                Direction::West => {origin.x -= TEXT_BLOCK_SIDE}
            }
        }
    }

    pub fn add_teleporter(&mut self, segment: Segment, point: IntraSegmentPoint, destination: String, text: String) {
        let base = point.convert(segment);
        let text_height = text.chars().count() as i32 * TEXT_BLOCK_SIDE;

        let text_origin = base + Point{x: -TEXT_BLOCK_SIDE / 2, y: -TEXT_BLOCK_SIDE / 2, z: text_height - TEXT_BLOCK_SIDE};
        let sides = HashSet::from([Direction::North, Direction::East, Direction::South, Direction::West]);
        self.generate_text_blocks(text_origin, text, Direction::Down, sides);

        let trigger_side = TEXT_BLOCK_SIDE * 3;
        self.map_il.teleport_trigger.push(TeleportTrigger {
            block: Block {
                block_type: BlockType::Trigger,
                origin: base - Point{x: trigger_side / 2, y: trigger_side / 2, z: 0},
                size: Dimension{w: trigger_side, h: trigger_side, d: text_height.max(self.jump_rules.player_height)},
                group_id: self.segment_index.to_string(),
            },
            destination,
        });
    }
}

pub trait JumpGenerator {
    // What the start room calls it
    fn name(&self) -> &'static str;

    // The games it can make rooms for
    fn game_types(&self) -> &'static [GameType] {
        &GameType::ALL
    }

    // The size of the room it needs
    fn room(&self, game_type: GameType, length: Length) -> SegmentDimension;

    // Where the player starts, and how wide the free floor around that is
    fn start(&self, segment: Segment) -> (Point, i32) {
        (segment.player_start, ZONE_SIDE)
    }

    // If the floor sends players back to the start, except where they need it to get to the first platform
    fn floor_teleports(&self) -> bool {
        true
    }

    // The platform that players get onto from the floor, out of the blocks of the room. None if they start above the floor.
    fn first_platform<'a>(&self, blocks: &'a [Block]) -> Option<&'a Block> {
        blocks.first()
    }

    // Fills the room, and returns where the teleporter to the next one goes
    fn generate_jumps(&self, ctx: &mut JumpContext, segment: Segment) -> Result<IntraSegmentPoint, String>;
}

pub struct MapRules {
    pub min_unit: i32,
    pub max_unit: i32,
}

impl MapRules {
    pub fn for_game(game_type: GameType) -> MapRules {
        match game_type {
            GameType::CS16 => MapRules::cs16(),
            GameType::CS2KZ | GameType::CS2Vanilla => MapRules::cs2(),
        }
    }

    pub fn cs16() -> MapRules {
        MapRules {
            min_unit: -4096,
            max_unit: 4096,
        }
    }

    pub fn cs2() -> MapRules {
        MapRules {
            min_unit: -8192,
            max_unit: 8192,
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jump_clearance_is_player_height_plus_jump_height() {
        assert_eq!(JumpRules::cs16().jump_clearance(), 117);
        assert_eq!(JumpRules::cs2().jump_clearance(), 129);
    }
}
