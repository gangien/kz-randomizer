use kz_map_il::geometry::WALL_THICKNESS;
use kz_map_il::map_il::TeleportDestination;
use crate::jump_generators::jump_generator::JumpContext;
use crate::segment::{start_name, IntraSegmentPoint, Segment, SegmentDimension, SegmentIndex, SEGMENT_UNIT};
use crate::settings::{GameType, InputFlags};
use super::{timer_zone, MapGenerator, ZONE_SIDE};

pub const END_START: &str = "end_start";
const END_ZONE_HEIGHT: i32 = 32;

impl MapGenerator {
    pub fn generate_end_segment(&self, ctx: &mut JumpContext) -> Result<Segment, String> {
        let dim = SegmentDimension{w: 1, h: 1, d: 1 };
        let starting_point = self.find_segment_start_point(ctx, dim)?;

        ctx.segment_index = SegmentIndex::End as usize;
        let segment = self.generate_segment(ctx.map_il, starting_point, dim, ctx.segment_index);

        if self.settings.has_flag(InputFlags::Timer) {
            let far_wall = SEGMENT_UNIT - WALL_THICKNESS * 2;
            ctx.map_il.timer_end = Some(IntraSegmentPoint{x: 224, y: far_wall, z: 40}.convert(segment));
            // Above the button
            ctx.map_il.timer_clock = Some(IntraSegmentPoint{x: 224, y: far_wall, z: 64}.convert(segment));
        }
        if self.settings.game_type == GameType::CS2KZ {
            ctx.map_il.end_zone = Some(timer_zone(segment.player_start, ZONE_SIDE, END_ZONE_HEIGHT, ctx.segment_index));
        }
        ctx.map_il.teleport_destination.push(TeleportDestination{ name: END_START.to_string(), origin: segment.player_start});
        ctx.add_teleporter(segment, IntraSegmentPoint{x: 384, y: 64, z: 0}, start_name(SegmentIndex::Start as usize), "Start".to_string());
        Ok(segment)
    }
}
