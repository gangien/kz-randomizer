use crate::segment::Segment;
use crate::rng::Rng;
use crate::map_il::MapIL;
use crate::settings::GameType;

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

    pub tick_rate: f64,
}

impl JumpRules {
    pub fn for_game(game_type: GameType) -> JumpRules {
        match game_type {
            GameType::CS16 => JumpRules::cs16(),
            GameType::CS2KZ | GameType::CS2Vanilla => JumpRules::cs2(),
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
            tick_rate: 64.0,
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
pub trait JumpGenerator {
    fn generate_jumps(&mut self, ctx: &mut JumpContext, segment: Segment);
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
