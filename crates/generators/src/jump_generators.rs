pub mod jump_generator;
pub mod jump_physics;
pub mod basic_generator;
pub mod level_generator;
pub mod maze_generator;
pub mod wander_generator;

use crate::rng::Rng;
use crate::settings::GameType;
use jump_generator::JumpGenerator;
use level_generator::LevelGenerator;
use wander_generator::WanderGenerator;

// The generators that jump rooms are made with. A new one only has to be added here.
pub const ALL: &[&dyn JumpGenerator] = &[&WanderGenerator, &LevelGenerator];

// Picks one of these generators that can make rooms for this game
pub fn pick<'a>(generators: &[&'a dyn JumpGenerator], game_type: GameType, rng: &mut dyn Rng) -> Result<&'a dyn JumpGenerator, String> {
    let allowed: Vec<&dyn JumpGenerator> = generators.iter().copied().filter(|g| g.game_types().contains(&game_type)).collect();
    match allowed.as_slice() {
        [] => Err(format!("there is no generator for {game_type:?} maps")),
        // Without a choice there's no need for a random number, which would change the rest of the map
        [only] => Ok(*only),
        several => Ok(several[rng.range(0, several.len() as i32 - 1) as usize]),
    }
}

#[cfg(test)]
mod tests {
    use kz_map_il::map_il::{Block, MapIL};

    use super::jump_generator::{JumpContext, JumpRules, MapRules};
    use super::*;
    use crate::map_il_generator::MapGenerator;
    use crate::rng::SplitMix64;
    use crate::segment::{IntraSegmentPoint, Segment, SegmentDimension, SegmentPoint};
    use crate::settings::{InputFlags, InputSettings, MapType};

    // A generator with a room width to recognise it by
    struct Fake {
        width: i32,
        game_types: &'static [GameType],
    }

    impl JumpGenerator for Fake {
        fn game_types(&self) -> &'static [GameType] {
            self.game_types
        }

        fn room(&self) -> SegmentDimension {
            SegmentDimension { w: self.width, h: 1, d: 1 }
        }

        fn generate_jumps(&self, _ctx: &mut JumpContext, _segment: Segment) -> Result<IntraSegmentPoint, String> {
            Err("this one doesn't make anything".to_string())
        }
    }

    // Fails the test if anyone asks it for a number
    struct NoRng;

    impl Rng for NoRng {
        fn next_u64(&mut self) -> u64 {
            panic!("a random number was used");
        }
    }

    #[test]
    fn every_game_has_a_generator() {
        for game_type in GameType::ALL {
            assert!(pick(ALL, game_type, &mut SplitMix64::new(1)).is_ok(), "{game_type:?}");
        }
    }

    #[test]
    fn a_generator_is_only_picked_for_its_own_games() {
        let anywhere = Fake { width: 1, game_types: &GameType::ALL };
        let only_cs16 = Fake { width: 2, game_types: &[GameType::CS16] };
        let widths = |game_type| -> Vec<i32> {
            let mut rng = SplitMix64::new(1);
            let mut widths: Vec<i32> = (0..100).map(|_| pick(&[&anywhere, &only_cs16], game_type, &mut rng).unwrap().room().w).collect();
            widths.sort();
            widths.dedup();
            widths
        };
        assert_eq!(widths(GameType::CS16), [1, 2]);
        assert_eq!(widths(GameType::CS2KZ), [1]);
        assert_eq!(widths(GameType::CS2Vanilla), [1]);

        let error = pick(&[&only_cs16], GameType::CS2KZ, &mut NoRng).err();
        assert_eq!(error, Some("there is no generator for CS2KZ maps".to_string()));
    }

    #[test]
    fn a_single_choice_uses_no_random_number() {
        let anywhere = Fake { width: 1, game_types: &GameType::ALL };
        let only_cs16 = Fake { width: 2, game_types: &[GameType::CS16] };
        assert!(pick(&[&anywhere, &only_cs16], GameType::CS2KZ, &mut NoRng).is_ok());
    }

    #[test]
    fn every_exit_is_on_solid_ground() {
        for generator in ALL {
            for game_type in generator.game_types() {
                for seed in 0..50 {
                    let settings = InputSettings::new(*game_type, MapType::Simple, 0, 2, 1 << InputFlags::EmbedTextures as u32).unwrap();
                    let mut map_il = MapIL::default();
                    let segment = MapGenerator::new(settings, seed, String::new())
                        .generate_segment(&mut map_il, SegmentPoint { x: 0, y: 0, z: 0 }, generator.room(), 0);
                    let jump_rules = JumpRules::for_game(*game_type);
                    let mut ctx = JumpContext {
                        rng: &mut SplitMix64::new(seed),
                        map_il: &mut map_il,
                        jump_rules: &jump_rules,
                        map_rules: &MapRules::for_game(*game_type),
                        segments: &mut vec![],
                        segment_index: 0,
                    };
                    let exit = generator.generate_jumps(&mut ctx, segment).unwrap().convert(segment);

                    let holds_it = |block: &Block| {
                        let top = block.origin + block.size;
                        (block.origin.x..top.x).contains(&exit.x) && (block.origin.y..top.y).contains(&exit.y)
                            && (0..=jump_rules.step_height).contains(&(exit.z - top.z))
                    };
                    assert!(map_il.blocks.iter().chain(&map_il.jump_blocks).any(holds_it), "{game_type:?}, seed {seed}: nothing is under {exit:?}");
                }
            }
        }
    }
}
