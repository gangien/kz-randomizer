use std::collections::{HashMap, HashSet};

use kz_map_il::geometry::{Dimension, Point};
use crate::jump_generators::jump_generator::MapRules;
use kz_map_il::map_il::MapIL;
use crate::segment::Segment;

// Finds mistakes in a generated map before anything is written or compiled
pub fn check_map(map_il: &MapIL, segments: &[Segment], map_rules: &MapRules) -> Result<(), String> {
    check_rooms(segments, map_rules)?;
    check_blocks(map_il, segments)?;
    check_points(map_il, segments)?;
    check_teleporters(map_il)
}

fn check_rooms(segments: &[Segment], map_rules: &MapRules) -> Result<(), String> {
    let (min, max) = (map_rules.min_unit, map_rules.max_unit);
    let world = Bounds { min: Point { x: min, y: min, z: min }, max: Point { x: max, y: max, z: max } };

    for (i, segment) in segments.iter().enumerate() {
        let room = Bounds::of_room(segment);
        if !world.contains(&room) {
            return Err(format!("room {} is outside the world", segment.index));
        }
        if let Some(other) = segments[..i].iter().find(|other| Bounds::of_room(other).overlaps(&room)) {
            return Err(format!("rooms {} and {} overlap", other.index, segment.index));
        }
    }
    Ok(())
}

fn check_blocks(map_il: &MapIL, segments: &[Segment]) -> Result<(), String> {
    let rooms: HashMap<String, Bounds> = segments.iter().map(|s| (s.index.to_string(), Bounds::of_room(s))).collect();

    let blocks = map_il.blocks.iter().chain(&map_il.jump_blocks).map(|b| ("block", b.origin, b.size, &b.group_id));
    let ladders = map_il.ladders.iter().map(|l| ("ladder", l.block.origin, l.block.size, &l.block.group_id));
    let texts = map_il.text_blocks.iter().map(|t| ("text block", t.origin, t.size, &t.group_id));
    let teleporters = map_il.teleport_trigger.iter().map(|t| ("teleporter", t.block.origin, t.block.size, &t.block.group_id));

    let zones = map_il.start_zone.iter().chain(&map_il.end_zone).map(|b| ("timer zone", b.origin, b.size, &b.group_id));

    let bhop_blocks = map_il.bhop_chains.iter().flat_map(|c| &c.blocks).map(|b| ("bhop block", b.origin, b.size, &b.group_id));

    for (what, origin, size, group_id) in blocks.chain(ladders).chain(texts).chain(teleporters).chain(zones).chain(bhop_blocks) {
        let room = rooms.get(group_id).ok_or_else(|| format!("a {what} belongs to room {group_id}, which doesn't exist"))?;
        if !room.contains(&Bounds::new(origin, size)) {
            return Err(format!("a {what} is outside room {group_id}, at {} {} {}", origin.x, origin.y, origin.z));
        }
    }
    Ok(())
}

fn check_points(map_il: &MapIL, segments: &[Segment]) -> Result<(), String> {
    let spawns = map_il.spawns.iter().map(|s| ("spawn point", s.origin));
    let destinations = map_il.teleport_destination.iter().chain(map_il.bhop_chains.iter().map(|c| &c.start)).map(|d| ("teleport destination", d.origin));
    let timer = [map_il.timer_clock, map_il.timer_start, map_il.timer_end].into_iter().flatten().map(|p| ("part of the timer", p));

    for (what, point) in spawns.chain(destinations).chain(timer).chain([("sky light", map_il.env_light)]) {
        let at = Bounds { min: point, max: point };
        if !segments.iter().any(|s| Bounds::of_room(s).contains(&at)) {
            return Err(format!("a {what} is outside every room, at {} {} {}", point.x, point.y, point.z));
        }
    }
    Ok(())
}

fn check_teleporters(map_il: &MapIL) -> Result<(), String> {
    let mut names: HashSet<&str> = HashSet::new();
    for destination in map_il.teleport_destination.iter().chain(map_il.bhop_chains.iter().map(|c| &c.start)) {
        if !names.insert(&destination.name) {
            return Err(format!("two teleport destinations are called {}", destination.name));
        }
    }
    match map_il.teleport_trigger.iter().find(|t| !names.contains(t.destination.as_str())) {
        Some(trigger) => Err(format!("a teleporter leads to {}, which doesn't exist", trigger.destination)),
        None => Ok(()),
    }
}

struct Bounds {
    min: Point,
    max: Point,
}

impl Bounds {
    fn new(origin: Point, size: Dimension) -> Bounds {
        Bounds { min: origin, max: origin + size }
    }

    fn of_room(segment: &Segment) -> Bounds {
        Bounds::new(segment.origin, segment.size)
    }

    fn contains(&self, other: &Bounds) -> bool {
        self.min.x <= other.min.x && self.min.y <= other.min.y && self.min.z <= other.min.z
            && self.max.x >= other.max.x && self.max.y >= other.max.y && self.max.z >= other.max.z
    }

    fn overlaps(&self, other: &Bounds) -> bool {
        self.min.x < other.max.x && self.min.y < other.max.y && self.min.z < other.max.z
            && other.min.x < self.max.x && other.min.y < self.max.y && other.min.z < self.max.z
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::map_il_generator::MapGenerator;
    use crate::segment::{SegmentDimension, SegmentPoint};
    use kz_map_il::map_il::{BhopChain, Block, BlockType, Direction, SpawnPoint, TeleportDestination, TeleportTrigger, TextBlock};
    use crate::settings::{GameType, InputFlags, InputSettings, MapType};

    // Two rooms side by side, with one of everything the check looks at
    fn small_map() -> (MapIL, Vec<Segment>) {
        let mut map_il = MapIL { env_light: Point { x: 64, y: 64, z: 64 }, ..MapIL::default() };
        let settings = InputSettings::new(GameType::CS16, MapType::Simple, 0, 1, 1 << InputFlags::EmbedTextures as u32).unwrap();
        let generator = MapGenerator::new(settings, 0, String::new());
        let size = SegmentDimension { w: 1, h: 1, d: 1 };
        let rooms: Vec<Segment> = (0..2)
            .map(|i| generator.generate_segment(&mut map_il, SegmentPoint { x: i, y: 0, z: 0 }, size, i as usize))
            .collect();

        let block = Block {
            block_type: BlockType::Jump,
            origin: Point { x: 100, y: 100, z: 32 },
            size: Dimension { w: 64, h: 64, d: 16 },
            group_id: "0".to_string(),
        };
        map_il.text_blocks.push(TextBlock {
            origin: block.origin,
            size: block.size,
            directions: HashSet::from([Direction::North]),
            character: 'A',
            group_id: "0".to_string(),
        });
        map_il.spawns.push(SpawnPoint { origin: rooms[0].player_start });
        map_il.teleport_trigger.push(TeleportTrigger { block: block.clone(), destination: "second".to_string() });
        map_il.teleport_destination.push(TeleportDestination { name: "second".to_string(), origin: rooms[1].player_start });
        map_il.timer_clock = Some(rooms[0].player_start);
        map_il.start_zone = Some(block.clone());
        map_il.bhop_chains.push(BhopChain {
            blocks: vec![block.clone()],
            start: TeleportDestination { name: "chain".to_string(), origin: rooms[0].player_start },
            yaw: 0,
        });
        map_il.jump_blocks.push(block);
        (map_il, rooms)
    }

    fn error_after(break_it: impl FnOnce(&mut MapIL, &mut Vec<Segment>)) -> String {
        let (mut map_il, mut rooms) = small_map();
        break_it(&mut map_il, &mut rooms);
        check_map(&map_il, &rooms, &MapRules::cs16()).unwrap_err()
    }

    #[test]
    fn a_good_map_passes() {
        let (map_il, rooms) = small_map();
        assert_eq!(check_map(&map_il, &rooms, &MapRules::cs16()), Ok(()));
    }

    #[test]
    fn rooms_have_to_fit_the_world_without_overlapping() {
        assert_eq!(error_after(|_, rooms| rooms[1].origin.x = 4096), "room 1 is outside the world");
        assert_eq!(error_after(|_, rooms| rooms[1].origin.x -= 1), "rooms 0 and 1 overlap");
    }

    #[test]
    fn everything_has_to_be_in_its_room() {
        assert_eq!(error_after(|map, _| map.jump_blocks[0].origin.x = 449), "a block is outside room 0, at 449 100 32");
        assert_eq!(error_after(|map, _| map.jump_blocks[0].group_id = "1".to_string()), "a block is outside room 1, at 100 100 32");
        assert_eq!(error_after(|map, _| map.jump_blocks[0].group_id = "7".to_string()), "a block belongs to room 7, which doesn't exist");
        assert_eq!(error_after(|map, _| map.text_blocks[0].origin.y = -1), "a text block is outside room 0, at 100 -1 32");
        assert_eq!(error_after(|map, _| map.teleport_trigger[0].block.origin.z = 500), "a teleporter is outside room 0, at 100 100 500");
        assert_eq!(error_after(|map, _| map.start_zone.as_mut().unwrap().origin.y = -1), "a timer zone is outside room 0, at 100 -1 32");
        assert_eq!(error_after(|map, _| map.bhop_chains[0].blocks[0].origin.y = -1), "a bhop block is outside room 0, at 100 -1 32");
        assert_eq!(error_after(|map, _| map.bhop_chains[0].start.origin.z = 600), "a teleport destination is outside every room, at 96 96 600");
        assert_eq!(error_after(|map, _| map.spawns[0].origin.z = 600), "a spawn point is outside every room, at 96 96 600");
        assert_eq!(error_after(|map, _| map.timer_clock = Some(Point { x: 0, y: 0, z: -1 })), "a part of the timer is outside every room, at 0 0 -1");
    }

    #[test]
    fn teleporters_have_to_lead_to_one_place() {
        assert_eq!(error_after(|map, _| map.teleport_trigger[0].destination = "third".to_string()), "a teleporter leads to third, which doesn't exist");
        assert_eq!(error_after(|map, _| map.teleport_destination.push(map.teleport_destination[0].clone())), "two teleport destinations are called second");
        assert_eq!(error_after(|map, _| map.bhop_chains[0].start.name = "second".to_string()), "two teleport destinations are called second");
    }
}
