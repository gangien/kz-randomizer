use kz_map_il::map_il::TeleportDestination;
use crate::jump_generators;
use crate::jump_generators::jump_generator::{JumpContext, JumpGenerator};
use crate::segment::{start_name, Segment, SegmentIndex};
use crate::settings::{GameType, GeneratorType};
use super::end_segment::END_START;
use super::{timer_zone, MapGenerator};

const KZ_COURSE_START: &str = "timer_start";
const START_ZONE_HEIGHT: i32 = 4;

impl MapGenerator {
    // Also returns the name of the generator that made it
    pub fn generate_jump_segment(&self, ctx: &mut JumpContext) -> Result<(Segment, &'static str), String> {
        let chosen: Vec<&dyn JumpGenerator> = GeneratorType::ALL.into_iter()
            .filter(|generator| self.settings.has_generator(*generator)).map(GeneratorType::generator).collect();
        let generator = jump_generators::pick(&chosen, self.settings.game_type, ctx.rng)?;
        let dim = generator.room(self.settings.game_type, self.settings.length);
        let starting_point = self.find_segment_start_point(ctx, dim)?;
        let segment = self.generate_segment(ctx.map_il, starting_point, dim, ctx.segment_index);

        let exit = generator.generate_jumps(ctx, segment)?;
        let (start, free_side) = generator.start(segment);
        ctx.map_il.teleport_destination.push(TeleportDestination{ name: start_name(ctx.segment_index), origin: start});
        // Not in the start room, because the plugin ignores players who have only just been teleported out of a zone
        if self.settings.game_type == GameType::CS2KZ && ctx.segment_index == SegmentIndex::Jump as usize {
            ctx.map_il.start_zone = Some(timer_zone(start, free_side, START_ZONE_HEIGHT, ctx.segment_index));
            ctx.map_il.teleport_destination.push(TeleportDestination{ name: KZ_COURSE_START.to_string(), origin: start});
        }

        let destination = self.next_start_name(ctx.segment_index);
        let text = if destination == END_START { "End" } else { "Next" };
        ctx.add_teleporter(segment, exit, destination, text.to_string());
        Ok((segment, generator.name()))
    }
}
