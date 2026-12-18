use crate::generator::Segment;
use crate::rng::Rng;
use crate::level::Level;

/// Movement values that decide whether a jump is possible.
/// Distances are in units, speeds in units/second.
/// The values in `cs16()` and `cs2()` are the games' defaults; KZ servers often change some
/// of them (notably `air_accelerate`), so check them against the server you target.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct JumpRules {
    // Vertical motion
    /// sv_gravity: downward acceleration.
    pub gravity: f64,
    /// Upward speed a jump starts with. Peak height = jump_speed² / (2·gravity).
    pub jump_speed: f64,

    // Player size
    /// Width (and depth) of the player's collision box.
    pub player_width: i32,
    /// Height of the standing collision box.
    pub player_height: i32,
    /// Height of the ducked collision box. Ducking in the air pulls the feet up by
    /// half the difference, which is the extra height a duck-jump gains.
    pub player_duck_height: i32,
    /// Highest ledge the player walks up without jumping.
    pub step_height: i32,

    // Horizontal motion
    /// Top ground speed with the lightest weapon (knife / usp).
    pub max_speed: f64,
    /// sv_accelerate: how fast the player reaches max_speed on the ground.
    pub accelerate: f64,
    /// sv_airaccelerate: how much speed strafing can add in the air.
    pub air_accelerate: f64,
    /// Cap on the wish speed used for air acceleration (30 in both engines).
    pub air_max_wish_speed: f64,
    /// sv_friction: ground friction.
    pub friction: f64,
    /// sv_stopspeed: below this speed friction acts as if moving at this speed.
    pub stop_speed: f64,
    /// sv_maxvelocity: hard cap on speed along any axis.
    pub max_velocity: f64,
    /// Speed above which a bunnyhop landing clamps the player's speed.
    /// None means no clamp.
    pub bhop_speed_cap: Option<f64>,

    // Repeated jumps
    /// Stamina lost per jump (CS2). 0 means no stamina system.
    pub stamina_jump_cost: f64,
    /// Stamina lost per landing (CS2).
    pub stamina_land_cost: f64,

    // Simulation
    /// Physics steps per second. 1.6 movement runs per client frame (KZ uses 100 fps);
    /// CS2 runs at 64 tick with sub-tick input.
    pub tick_rate: f64,
}

impl JumpRules {
    /// Counter-Strike 1.6 (GoldSrc).
    pub fn cs16() -> JumpRules {
        JumpRules {
            gravity: 800.0,
            jump_speed: 268.328,      // sqrt(2 * 800 * 45)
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

    /// Counter-Strike 2 (Source 2).
    pub fn cs2() -> JumpRules {
        JumpRules {
            gravity: 800.0,
            jump_speed: 301.993377,   // about 57 units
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

    /// Peak height of a standing jump.
    pub fn jump_height(&self) -> f64 {
        self.jump_speed * self.jump_speed / (2.0 * self.gravity)
    }

    /// Extra height gained by ducking at the top of a jump.
    pub fn duck_jump_bonus(&self) -> i32 {
        (self.player_height - self.player_duck_height) / 2
    }
}
pub struct JumpContext<'a> {
    pub rng: &'a mut dyn Rng,
    pub segment: &'a Segment,
    pub level: &'a mut Level,
    pub jump_rules: &'a JumpRules,
}
pub trait JumpGenerator {
    fn generate_jumps(&mut self, ctx: &mut JumpContext);
}