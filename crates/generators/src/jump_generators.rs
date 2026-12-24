pub mod jump_generator;
pub mod jump_physics;
pub mod chunks_generator;
pub mod column_generator;
pub mod evolve_generator;
pub mod ghost_generator;
pub mod maze_generator;
pub mod mission_generator;
pub mod rhythm_generator;
pub mod tree_generator;
pub mod wander_generator;
pub mod wfc_generator;
pub mod bhop_generator;

use crate::rng::Rng;
use crate::settings::{GameType, GeneratorType};
use bhop_generator::BhopGenerator;
use chunks_generator::ChunksGenerator;
use column_generator::ColumnGenerator;
use evolve_generator::EvolveGenerator;
use ghost_generator::GhostGenerator;
use jump_generator::JumpGenerator;
use maze_generator::MazeGenerator;
use mission_generator::MissionGenerator;
use rhythm_generator::RhythmGenerator;
use tree_generator::TreeGenerator;
use wander_generator::WanderGenerator;
use wfc_generator::WfcGenerator;

impl GeneratorType {
    pub fn generator(self) -> &'static dyn JumpGenerator {
        match self {
            GeneratorType::Wander => &WanderGenerator,
            GeneratorType::Column => &ColumnGenerator,
            GeneratorType::Rhythm => &RhythmGenerator,
            GeneratorType::Tree => &TreeGenerator,
            GeneratorType::Evolve => &EvolveGenerator,
            GeneratorType::Chunks => &ChunksGenerator,
            GeneratorType::Wfc => &WfcGenerator,
            GeneratorType::Mission => &MissionGenerator,
            GeneratorType::Ghost => &GhostGenerator,
            GeneratorType::Maze => &MazeGenerator,
            GeneratorType::Bhop => &BhopGenerator,
        }
    }

    pub fn supports(self, game_type: GameType) -> bool {
        self.generator().game_types().contains(&game_type)
    }
}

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
    use crate::settings::{InputFlags, InputSettings, Length, MapType};

    // A generator with a room width to recognise it by
    struct Fake {
        width: i32,
        game_types: &'static [GameType],
    }

    impl JumpGenerator for Fake {
        fn name(&self) -> &'static str {
            "Fake"
        }

        fn game_types(&self) -> &'static [GameType] {
            self.game_types
        }

        fn room(&self, _game_type: GameType, _length: Length) -> SegmentDimension {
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
            assert!(GeneratorType::ALL.into_iter().any(|generator| generator.supports(game_type)), "{game_type:?}");
        }
    }

    #[test]
    fn every_generator_has_its_own_name() {
        let mut names = GeneratorType::ALL.map(|generator| generator.generator().name()).to_vec();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), GeneratorType::ALL.len());
    }

    #[test]
    fn a_generator_is_only_picked_for_its_own_games() {
        let anywhere = Fake { width: 1, game_types: &GameType::ALL };
        let only_cs16 = Fake { width: 2, game_types: &[GameType::CS16] };
        let widths = |game_type| -> Vec<i32> {
            let mut rng = SplitMix64::new(1);
            let mut widths: Vec<i32> = (0..100).map(|_| pick(&[&anywhere, &only_cs16], game_type, &mut rng).unwrap().room(game_type, Length::Medium).w).collect();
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
        const THREADS: u64 = 8;
        std::thread::scope(|scope| {
            for thread in 0..THREADS {
                scope.spawn(move || {
                    for generator in GeneratorType::ALL.map(GeneratorType::generator) {
                        for game_type in generator.game_types() {
                            for (seed, length) in (thread..50).step_by(THREADS as usize).flat_map(|seed| Length::ALL.map(|length| (seed, length))) {
                                check_exit(generator, *game_type, length, seed);
                            }
                        }
                    }
                });
            }
        });
    }

    fn check_exit(generator: &dyn JumpGenerator, game_type: GameType, length: Length, seed: u64) {
        let settings = InputSettings::new(game_type, MapType::Simple, 0, 1, 1 << InputFlags::EmbedTextures as u32).unwrap();
        let mut map_il = MapIL::default();
        let segment = MapGenerator::new(settings, seed, String::new())
            .generate_segment(&mut map_il, SegmentPoint { x: 0, y: 0, z: 0 }, generator.room(game_type, length), 0);
        let jump_rules = JumpRules::for_game(game_type);
        let mut ctx = JumpContext {
            rng: &mut SplitMix64::new(seed),
            map_il: &mut map_il,
            jump_rules: &jump_rules,
            map_rules: &MapRules::for_game(game_type),
            segments: &mut vec![],
            segment_index: 0,
        };
        let exit = generator.generate_jumps(&mut ctx, segment).unwrap().convert(segment);

        let holds_it = |block: &Block| {
            let top = block.origin + block.size;
            (block.origin.x..top.x).contains(&exit.x) && (block.origin.y..top.y).contains(&exit.y)
                && (0..=jump_rules.step_height).contains(&(exit.z - top.z))
        };
        assert!(map_il.blocks.iter().chain(&map_il.jump_blocks).any(holds_it), "{}, {game_type:?}, {length:?}, seed {seed}: nothing is under {exit:?}", generator.name());
    }
}
