use std::fs::File;
use std::io;
use std::io::{BufWriter, Write};
use std::path::Path;
use std::collections::BTreeSet;

use kz_map_il::geometry::{Dimension, Point};
use kz_map_il::map_il::{Block, BlockType, Direction, Ladder, MapIL, SpawnPoint, TeleportDestination, TeleportTrigger, TextBlock};


// The clock and both buttons are all at 0 0 0 in it: the middle of their bottom edge, against the wall
const TIMER: &str = include_str!("../../assets/kz_timer.map");

// The game has room for 64 blocks of 128x128 lightmap, and stops with "AllocBlock: full" when a map needs more.
// Not all of it is used, because blocks can't be filled completely, and the compiler cuts faces into more pieces than counted here.
const MAX_LIGHTMAP: i32 = 64 * 128 * 128 * 5 / 8;
// One pixel of lightmap covers this many pixels of a texture
const LIGHTMAP_PIXEL: i32 = 16;
// The compiler cuts faces into pieces of this many pixels of their texture
const FACE_PIECE: i32 = 240;
const TALL_SIDE: i32 = 256;
const TALL_SIDE_SCALES: [i32; 5] = [1, 2, 4, 8, 16];

// How much to stretch the textures on tall sides, so the lightmaps fit
fn tall_side_scale(map_il: &MapIL) -> i32 {
    let fits = |scale: &i32| {
        let rooms = map_il.blocks.iter().map(|block| lightmap_size(block, *scale, true));
        let jumps = map_il.jump_blocks.iter().map(|block| lightmap_size(block, *scale, false));
        rooms.chain(jumps).sum::<i32>() <= MAX_LIGHTMAP
    };
    TALL_SIDE_SCALES.into_iter().find(fits).unwrap_or(TALL_SIDE_SCALES[TALL_SIDE_SCALES.len() - 1])
}

fn lightmap_size(block: &Block, tall_side_scale: i32, is_room: bool) -> i32 {
    let face = |w: i32, h: i32, scale: i32| {
        let along = |length: i32| (length / scale + LIGHTMAP_PIXEL - 1) / LIGHTMAP_PIXEL + (length / scale + FACE_PIECE - 1) / FACE_PIECE;
        along(w) * along(h)
    };
    let Dimension { w, h, d } = block.size;
    let scale = side_scale(block, tall_side_scale);
    match block.block_type {
        BlockType::Sky => 0,
        // Only the side that faces the room is left after compiling. Walls that stand in a room keep all of them.
        BlockType::Wall if is_room => face(w.max(h), d, scale),
        _ => face(w, h, 1) + 2 * face(w, d, scale) + 2 * face(h, d, scale),
    }
}

fn side_scale(block: &Block, tall_side_scale: i32) -> i32 {
    if block.size.d > TALL_SIDE { tall_side_scale } else { 1 }
}

fn write_timer(w: &mut impl Write, clock: Point, start: Point, end: Point) -> io::Result<()> {
    let mut entity: Vec<&str> = vec![];
    let mut depth = 0;
    for line in TIMER.lines().map(str::trim).filter(|line| !line.is_empty()) {
        entity.push(line);
        match line {
            "{" => depth += 1,
            "}" => depth -= 1,
            _ => {}
        }
        if depth == 0 {
            let offset = if entity.contains(&r#""target" "counter_start""#) {
                start
            } else if entity.contains(&r#""target" "counter_off""#) {
                end
            } else {
                clock
            };
            write_timer_entity(w, &entity, offset)?;
            entity.clear();
        }
    }
    Ok(())
}

fn write_timer_entity(w: &mut impl Write, entity: &[&str], offset: Point) -> io::Result<()> {
    let is_world = entity.contains(&r#""classname" "worldspawn""#);
    writeln!(w, "{{")?;
    if is_world {
        writeln!(w, r#""classname" "func_wall""#)?;
    }
    for line in &entity[1..] {
        if line.starts_with('(') {
            writeln!(w, "{}", move_face(line, offset))?;
        } else if let Some(origin) = line.strip_prefix(r#""origin" ""#) {
            let p: Vec<i32> = origin.trim_end_matches('"').split(' ').map(|n| n.parse().unwrap()).collect();
            writeln!(w, r#""origin" "{} {} {}""#, p[0] + offset.x, p[1] + offset.y, p[2] + offset.z)?;
        } else if !(is_world && line.starts_with('"')) {
            writeln!(w, "{line}")?;
        }
    }
    Ok(())
}

// ( x y z ) ( x y z ) ( x y z ) TEXTURE [ ux uy uz shift ] [ vx vy vz shift ] rotation scale_x scale_y
fn move_face(line: &str, offset: Point) -> String {
    let mut words: Vec<String> = line.split_whitespace().map(String::from).collect();
    let offset = [offset.x as f64, offset.y as f64, offset.z as f64];
    let number = |words: &Vec<String>, i: usize| words[i].parse::<f64>().unwrap();

    for point in [1, 6, 11] {
        for axis in 0..3 {
            words[point + axis] = (number(&words, point + axis) + offset[axis]).to_string();
        }
    }
    // Move the texture with the brush
    for (direction, scale) in [(17, 29), (23, 30)] {
        let moved: f64 = (0..3).map(|axis| number(&words, direction + axis) * offset[axis]).sum();
        words[direction + 3] = (number(&words, direction + 3) - moved / number(&words, scale)).to_string();
    }
    words.join(" ")
}

struct Face {
    points: Vec<Point>,
    texture: String,
    horization_direction:[i32; 4],
    vertical_direction:[i32; 4],
    rotation: i32,
    scaleX: i32,
    scaleY: i32,
}

impl Face {
    fn new(point: Point, dimension: Dimension, direction:Direction, texture: String, scale: i32) -> Face {
        let min = point;
        let max = Point {
            x: min.x + dimension.w,
            y: min.y + dimension.h,
            z: min.z + dimension.d,
        };
        let p = |x, y, z| Point { x, y, z };
        let (points, u, v) = match direction {
            Direction::Up      => ([p(max.x, min.y, max.z), p(min.x, min.y, max.z), p(min.x, max.y, max.z)], [1, 0, 0, 0], [0, -1, 0, 0]),
            Direction::Down   => ([p(min.x, max.y, min.z), p(min.x, min.y, min.z), p(max.x, min.y, min.z)], [-1, 0, 0, 0], [0, -1, 0, 0]),
            Direction::East    => ([p(max.x, max.y, min.z), p(max.x, min.y, min.z), p(max.x, min.y, max.z)], [0, 1, 0, 0], [0, 0, -1, 0]),
            Direction::West     => ([p(min.x, min.y, max.z), p(min.x, min.y, min.z), p(min.x, max.y, min.z)], [0, -1, 0, 0], [0, 0, -1, 0]),
            Direction::North  => ([p(min.x, max.y, max.z), p(min.x, max.y, min.z), p(max.x, max.y, min.z)], [-1, 0, 0, 0], [0, 0, -1, 0]),
            Direction::South => ([p(max.x, min.y, min.z), p(min.x, min.y, min.z), p(min.x, min.y, max.z)], [1, 0, 0, 0], [0, 0, -1, 0]),
        };

        Face {
            points: vec![
                points[0], points[1], points[2]],
            texture,
            horization_direction: u,
            vertical_direction: v,
            rotation: 0,
            scaleX: scale,
            scaleY: scale,
        }
    }

    fn write(&self, w: &mut impl Write) -> io::Result<()> {
        let fmt_point = |point: Point| format!("( {} {} {} )", point.x, point.y, point.z);
        let fmt_dir = | a: [i32; 4] | a.iter()
            .map(|n| n.to_string())
            .collect::<Vec<_>>()
            .join(" ");

        writeln!(w, "{} {} {} {} [ {} ] [ {} ] {} {} {}", fmt_point(self.points[0]),fmt_point(self.points[1]), fmt_point(self.points[2]), self.texture, fmt_dir(self.horization_direction), fmt_dir(self.vertical_direction), self.rotation, self.scaleX, self.scaleY)?;
        Ok(())
    }
}

fn write_block(w: &mut impl Write, block: &Block, tall_side_scale: i32) -> io::Result<()> {
    write_faces(w, block, side_scale(block, tall_side_scale), |_| block_texture(block))
}

fn write_ladder(w: &mut impl Write, ladder: &Ladder) -> io::Result<()> {
    write_faces(w, &ladder.block, 1, |side| if side == ladder.direction { "KZ_LADDER".to_string() } else { block_texture(&ladder.block) })
}

fn write_faces(w: &mut impl Write, block: &Block, side_scale: i32, texture: impl Fn(Direction) -> String) -> io::Result<()> {
    writeln!(w, "{{")?;
    for side in [Direction::Up, Direction::Down, Direction::East, Direction::West, Direction::North, Direction::South] {
        let scale = if matches!(side, Direction::Up | Direction::Down) { 1 } else { side_scale };
        Face::new(block.origin, block.size, side, texture(side), scale).write(w)?;
    }
    writeln!(w, "}}")?;
    Ok(())
}

fn block_texture(block: &Block) -> String {
    match block.block_type {
        BlockType::Jump => {String::from("KZ_BLOCK")}
        BlockType::Bhop => {String::from("KZ_BLOCK")}
        BlockType::Structure => {String::from("KZ_FLOOR")}
        BlockType::Sky => {String::from("sky")}
        BlockType::Wall => {String::from("KZ_WALL")}
        BlockType::Floor => {String::from("KZ_FLOOR")}
        // The game makes ladders invisible, so what's on them doesn't matter. The pads are only for CS2 KZ.
        BlockType::Trigger | BlockType::Ladder | BlockType::StartPad | BlockType::EndPad => {String::from("AAATRIGGER")}
    }
}

fn write_text_block(w: &mut impl Write, block: &TextBlock) -> io::Result<()> {
    writeln!(w, "{{")?;
    Face::new(block.origin, block.size, Direction::Up, text_texture(block, block.directions.contains(&Direction::Up)), 1).write(w)?;
    Face::new(block.origin, block.size, Direction::Down, text_texture(block, block.directions.contains(&Direction::Down)), 1).write(w)?;
    Face::new(block.origin, block.size, Direction::East, text_texture(block, block.directions.contains(&Direction::East)), 1).write(w)?;
    Face::new(block.origin, block.size, Direction::West, text_texture(block, block.directions.contains(&Direction::West)), 1).write(w)?;
    Face::new(block.origin, block.size, Direction::North, text_texture(block, block.directions.contains(&Direction::North)), 1).write(w)?;
    Face::new(block.origin, block.size, Direction::South, text_texture(block, block.directions.contains(&Direction::South)), 1).write(w)?;
    writeln!(w, "}}")?;
    Ok(())
}

fn text_texture(block: &TextBlock, display_char: bool) -> String {
    if(display_char) {
        format!("KZ_CHR_{:X}", block.character as u32)
    } else {
        "NULL".to_string()
    }
}

fn write_spawn(w: &mut impl Write, spawn: &SpawnPoint) -> io::Result<()> {
    writeln!(w, "{{")?;
    writeln!(w, "\"classname\" \"info_player_start\"")?;
    writeln!(w, "\"origin\" \"{} {} {}\"", spawn.origin.x, spawn.origin.y, spawn.origin.z + 40)?;
    writeln!(w, "\"angles\" \"0 90 0\"")?;
    writeln!(w, "}}")?;
    Ok(())
}

fn write_teleport_trigger(w: &mut impl Write, trigger: &TeleportTrigger) -> io::Result<()> {
    writeln!(w, "{{")?;
    writeln!(w, r#""classname" "trigger_teleport""#)?;
    writeln!(w, r#""target" "{}""#, trigger.destination)?;

    write_block(w, &trigger.block, 1)?;
    writeln!(w, r#"}}"#)?;

    Ok(())
}

fn write_teleport_destination(w: &mut impl Write, destination: &TeleportDestination) -> io::Result<()> {
    writeln!(w, "{{")?;
    writeln!(w, r#""classname" "info_teleport_destination""#)?;
    writeln!(w, r#""targetname" "{}""#, destination.name)?;
    writeln!(w, r#""origin" "{} {} {}""#, destination.origin.x, destination.origin.y, destination.origin.z)?;
    writeln!(w, r#""angles" "0 90 0""#)?;
    writeln!(w, r#"}}"#)?;

    Ok(())
}

fn write_header(w: &mut impl Write) -> io::Result<()> {
    writeln!(w, "{{")?;
    writeln!(w, "\"classname\" \"worldspawn\"")?;
    writeln!(w, "\"mapversion\" \"220\"")?;
    writeln!(w, "\"wad\" \"kz_randomizer.wad;\"")?;
    writeln!(w, "\"skyname\" \"city1\"")?;
    Ok(())
}

pub fn to_map_file(map_il: &MapIL, filename: impl AsRef<Path>) -> io::Result<()> {
    let mut w = BufWriter::new(File::create(filename)?);
    write_map(&mut w, map_il)?;
    w.flush()
}

pub fn write_map(w: &mut impl Write, map_il: &MapIL) -> io::Result<()> {
    write_header(w)?;
    write_contents(w, map_il)
}

fn write_contents(w: &mut impl Write, map_il: &MapIL) -> io::Result<()> {
    let scale = tall_side_scale(map_il);
    for block in &map_il.blocks {
        write_block(w, block, scale)?;
    }

    writeln!(w, "}}")?;

    for spawn in &map_il.spawns {
        write_spawn(w, spawn)?;
    }

    let group_ids: BTreeSet<&str> = map_il.jump_blocks.iter().map(|b| b.group_id.as_str())
        .chain(map_il.text_blocks.iter().map(|b| b.group_id.as_str()))
        .chain(map_il.ladders.iter().map(|l| l.block.group_id.as_str()))
        .collect();

    for group_id in group_ids {
        let jumps: Vec<&Block> = map_il.jump_blocks.iter().filter(|b| b.group_id == group_id).collect();
        let ladders: Vec<&Ladder> = map_il.ladders.iter().filter(|l| l.block.group_id == group_id).collect();
        if !jumps.is_empty() || !ladders.is_empty() {
            writeln!(w, "{{")?;
            writeln!(w, r#""classname" "func_wall""#)?;
            writeln!(w, r#""zhlt_lightflags" "0""#)?;
            for block in jumps {
                write_block(w, block, scale)?;
            }
            for ladder in &ladders {
                write_ladder(w, ladder)?;
            }
            writeln!(w, "}}")?;
        }

        // One entity each, because the game works out which way a ladder faces from the middle of its entity
        for ladder in ladders {
            writeln!(w, "{{")?;
            writeln!(w, r#""classname" "func_ladder""#)?;
            write_block(w, &ladder.climbable(), 1)?;
            writeln!(w, "}}")?;
        }

        let texts: Vec<&TextBlock> = map_il.text_blocks.iter().filter(|b| b.group_id == group_id).collect();
        if !texts.is_empty() {
            writeln!(w, "{{")?;
            writeln!(w, r#""classname" "func_illusionary""#)?;
            writeln!(w, r#""zhlt_lightflags" "0""#)?;
            for block in texts {
                write_text_block(w, block)?;
            }
            writeln!(w, "}}")?;
        }
    }

    for teleport_trigger in &map_il.teleport_trigger {
        write_teleport_trigger(w, teleport_trigger)?;
    }

    for teleport_destination in &map_il.teleport_destination {
        write_teleport_destination(w, teleport_destination)?;
    }

    if let (Some(clock), Some(start), Some(end)) = (map_il.timer_clock, map_il.timer_start, map_il.timer_end) {
        write_timer(w, clock, start, end)?;
    }

    writeln!(w, "{{")?;
    writeln!(w, r#""classname" "light_environment""#)?;
    writeln!(w, r#""_light" "255 255 255 200""#)?;
    writeln!(w, r#""_fade" "1.0""#)?;
    writeln!(w, r#""angles" "0 270 0""#)?;
    writeln!(w, r#""pitch" "-90""#)?;
    writeln!(w, r#""_diffuse_light" "255 255 128 200""#)?;
    writeln!(w, r#""origin" "{} {} {}""#, map_il.env_light.x, map_il.env_light.y, map_il.env_light.z)?;
    writeln!(w, "}}")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn columns(count: usize) -> MapIL {
        let column = Block { block_type: BlockType::Jump, origin: Point::default(), size: Dimension { w: 64, h: 64, d: 2048 }, group_id: "0".to_string() };
        MapIL { jump_blocks: vec![column; count], ..MapIL::default() }
    }

    #[test]
    fn only_a_map_with_too_much_lightmap_has_its_textures_stretched() {
        let scales = [1, 100, 1000, 3000].map(|count| tall_side_scale(&columns(count)));
        assert_eq!(scales[..2], [1, 1]);
        assert!(scales[1] < scales[2] && scales[2] < scales[3], "{scales:?}");
    }

    #[test]
    fn both_sides_of_a_wall_in_a_room_need_lightmap() {
        let wall = Block { block_type: BlockType::Wall, size: Dimension { w: 512, h: 16, d: 448 }, ..columns(1).jump_blocks[0].clone() };
        let (around, inside) = (lightmap_size(&wall, 1, true), lightmap_size(&wall, 1, false));
        assert!(inside > 2 * around, "{around}, {inside}");
    }

    #[test]
    fn only_the_tall_sides_are_stretched() {
        let mut map = vec![];
        write_block(&mut map, &columns(1).jump_blocks[0], 4).unwrap();
        let map = String::from_utf8(map).unwrap();
        let scales: Vec<&str> = map.lines().filter(|line| line.starts_with("( ")).map(|line| line.rsplit(' ').next().unwrap()).collect();
        assert_eq!(scales, ["1", "1", "4", "4", "4", "4"]);
    }
}
