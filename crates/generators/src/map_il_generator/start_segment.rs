use std::collections::HashSet;
use kz_map_il::geometry::{Dimension, WALL_THICKNESS};
use kz_map_il::map_il::{Block, BlockType, Direction, SpawnPoint, TeleportDestination};
use crate::jump_generators::jump_generator::JumpContext;
use crate::segment::{start_name, IntraSegmentPoint, Segment, SegmentDimension, SegmentIndex, SegmentPoint, SEGMENT_UNIT};
use crate::settings::{GameType, InputFlags};
use super::ladder_segment::LADDER_START;
use super::long_jump_segment::LJ_START;
use super::strafe_segment::STRAFE_START;
use super::MapGenerator;

impl MapGenerator {
    pub fn generate_start_segment(&self, ctx: &mut JumpContext) -> Result<Segment, String> {
        let segment_dimension = SegmentDimension{w: 1, h: 2, d: 1 };
        let segment_point: SegmentPoint = self.find_segment_start_point(ctx, segment_dimension)?;
        let segment_index = SegmentIndex::Start as usize;
        let segment = self.generate_segment(ctx.map_il, segment_point, segment_dimension, segment_index);

        ctx.map_il.env_light = IntraSegmentPoint{x: 2*WALL_THICKNESS, y: 2*WALL_THICKNESS, z:2*WALL_THICKNESS}.convert(segment);

        for a in (0 .. 4) {
            for b in (0 .. 4) {
                ctx.map_il.spawns.append(&mut vec![
                    SpawnPoint {
                        origin: IntraSegmentPoint  {
                            x: a * 3 * WALL_THICKNESS + WALL_THICKNESS,
                            y: b * 3 * WALL_THICKNESS + WALL_THICKNESS,
                            z: 0,
                        }.convert(segment),
                    },
                ]);
            }
        }

        self.generate_starting_text(ctx, segment);
        if self.settings.has_flag(InputFlags::Timer) {
            ctx.map_il.timer_clock = Some(IntraSegmentPoint{x: 224, y: 2 * SEGMENT_UNIT - WALL_THICKNESS * 2, z: 56}.convert(segment));
            ctx.map_il.timer_start = Some(IntraSegmentPoint{x: 168, y: 440, z: 56}.convert(segment));
            if self.settings.game_type == GameType::CS16 {
                ctx.map_il.jump_blocks.push(Block {
                    block_type: BlockType::Wall,
                    origin: IntraSegmentPoint{x: 152, y: 440, z: 0}.convert(segment),
                    size: Dimension{w: 32, h: 16, d: 96},
                    group_id: segment_index.to_string(),
                });
            }
        }
        ctx.map_il.teleport_destination.push(TeleportDestination{ name: start_name(segment_index), origin: segment.player_start});
        ctx.add_teleporter(segment, IntraSegmentPoint{x: 224, y: 480, z: 0}, self.next_start_name(segment_index), "Start".to_string());
        ctx.segments.push(segment);
        if(self.settings.has_flag(InputFlags::LJRoom)) {
            let lj_segment = self.generate_lj_segment(ctx)?;
            ctx.segments.push(lj_segment);
            ctx.add_teleporter(segment, IntraSegmentPoint{x: 100, y: 700, z: 0}, LJ_START.to_string(), "LJs".to_string())
        }
        if(self.settings.has_flag(InputFlags::StrafeRoom)) {
            let strafe_segment = self.generate_strafe_segment(ctx)?;
            ctx.segments.push(strafe_segment);
            ctx.add_teleporter(segment, IntraSegmentPoint{x: 348, y: 700, z: 0}, STRAFE_START.to_string(), "Strafe".to_string())
        }
        if self.settings.has_flag(InputFlags::LadderRoom) {
            let ladder_segment = self.generate_ladder_segment(ctx)?;
            ctx.segments.push(ladder_segment);
            ctx.add_teleporter(segment, IntraSegmentPoint{x: 224, y: 700, z: 0}, LADDER_START.to_string(), "Ladder".to_string())
        }
        Ok(segment)
    }

    fn generate_starting_text(&self, ctx: &mut JumpContext, segment: Segment) {
        let credits = ["KZ Randomizer", "http://github.com/INSERTR HERE","Credits: gangien"].map(String::from);

        let mut credits_origin = IntraSegmentPoint{x: 0, y: WALL_THICKNESS, z: WALL_THICKNESS}.convert(segment);
        for str in credits.iter().rev() {
            ctx.generate_text_blocks(credits_origin, str.clone(), Direction::North, HashSet::from([Direction::East]));
            credits_origin.z += 16;
        }

        let mut settings_lines = vec![
            "Settings:".to_string(),
            self.settings_b64.clone(),
            format!("Seed: {}", self.seed),
            format!("Version: {}", self.version),
            format!("Segments: {}", self.settings.segments),
            format!("Length: {:?}", self.settings.length),
            format!("Game: {:?}", self.settings.game_type),
            "Flags:".to_string(),
        ];
        // TODO make a little nicer I suppose
        settings_lines.append(
            &mut InputFlags::ALL.iter()
                .filter(|f| self.settings.has_flag(**f))
                .map(|f| format!("  {f:?}"))
                .collect::<Vec<_>>().as_mut()
        );
        let mut settings_origin = IntraSegmentPoint{x: SEGMENT_UNIT - WALL_THICKNESS*3, y: 0, z: WALL_THICKNESS}.convert(segment);
        for str in settings_lines.iter().rev() {
            ctx.generate_text_blocks(settings_origin, str.clone(), Direction::West, HashSet::from([Direction::North]));
            settings_origin.z += 16;
        }
    }
}
