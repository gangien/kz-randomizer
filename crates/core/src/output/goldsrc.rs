use std::fs::File;
use std::io;
use std::io::{BufWriter, Write};
use std::path::Path;
use std::collections::BTreeSet;

use crate::geometry::{Dimension, Point};
use crate::map_il::{Block, BlockType, Direction, MapIL, SpawnPoint, TeleportDestination, TeleportTrigger, TextBlock};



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
    fn new(point: Point, dimension: Dimension, direction:Direction, texture: String, textureScaleX: i32, textureScaleY: i32) -> Face {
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
            scaleX: 1,
            scaleY: 1,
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

impl Block {
    fn write(&self, w: &mut impl Write) -> io::Result<()> {
        writeln!(w, "{{")?;
        Face::new(self.origin, self.size, Direction::Up, self.get_texture(), 1, 1).write(w)?;
        Face::new(self.origin, self.size, Direction::Down, self.get_texture(), 1, 1).write(w)?;
        Face::new(self.origin, self.size, Direction::East, self.get_texture(), 1, 1).write(w)?;
        Face::new(self.origin, self.size, Direction::West, self.get_texture(), 1, 1).write(w)?;
        Face::new(self.origin, self.size, Direction::North, self.get_texture(), 1, 1).write(w)?;
        Face::new(self.origin, self.size, Direction::South, self.get_texture(), 1, 1).write(w)?;
        writeln!(w, "}}")?;
        Ok(())
    }

    fn get_texture(&self) -> String {
        match self.block_type {
            BlockType::Jump => {String::from("KZ_BLOCK")}
            BlockType::Bhop => {String::from("KZ_BLOCK")}
            BlockType::Structure => {String::from("KZ_FLOOR")}
            BlockType::Sky => {String::from("sky")}
            BlockType::Wall => {String::from("KZ_WALL")}
            BlockType::Floor => {String::from("KZ_FLOOR")}
            BlockType::Trigger => {String::from("AAATRIGGER")}
        }
    }
}

impl TextBlock {
    fn write(&self, w: &mut impl Write) -> io::Result<()> {
        writeln!(w, "{{")?;
        // TODO find a way to null out other sides?
        Face::new(self.origin, self.size, Direction::Up, self.get_texture(self.directions.contains(&Direction::Up)), 1, 1).write(w)?;
        Face::new(self.origin, self.size, Direction::Down, self.get_texture(self.directions.contains(&Direction::Down)), 1, 1).write(w)?;
        Face::new(self.origin, self.size, Direction::East, self.get_texture(self.directions.contains(&Direction::East)), 1, 1).write(w)?;
        Face::new(self.origin, self.size, Direction::West, self.get_texture(self.directions.contains(&Direction::West)), 1, 1).write(w)?;
        Face::new(self.origin, self.size, Direction::North, self.get_texture(self.directions.contains(&Direction::North)), 1, 1).write(w)?;
        Face::new(self.origin, self.size, Direction::South, self.get_texture(self.directions.contains(&Direction::South)), 1, 1).write(w)?;
        writeln!(w, "}}")?;
        Ok(())
    }

    fn get_texture(&self, display_char: bool) -> String {
        if(display_char) {
            format!("KZ_CHR_{:X}", self.character as u32)
        } else {
            "NULL".to_string()
        }
    }
}

impl SpawnPoint {
    fn write(&self, w: &mut impl Write) -> io::Result<()> {
        writeln!(w, "{{")?;
        writeln!(w, "\"classname\" \"info_player_start\"")?;
        writeln!(w, "\"origin\" \"{} {} {}\"", self.origin.x, self.origin.y, self.origin.z + 40)?;
        writeln!(w, "\"angles\" \"0 90 0\"")?;
        writeln!(w, "}}")?;
        Ok(())
    }
}

impl TeleportTrigger {
    fn write(&self, w: &mut impl Write) -> io::Result<()> {
        writeln!(w, "{{")?;
        writeln!(w, r#""classname" "trigger_teleport""#)?;
        writeln!(w, r#""target" "{}""#, self.destination)?;

        self.block.write(w)?;
        writeln!(w, r#"}}"#)?;

        Ok(())
    }
}

impl TeleportDestination {
    fn write(&self, w: &mut impl Write) -> io::Result<()> {
        writeln!(w, "{{")?;
        writeln!(w, r#""classname" "info_teleport_destination""#)?;
        writeln!(w, r#""targetname" "{}""#, self.name)?;
        writeln!(w, r#""origin" "{} {} {}""#, self.origin.x, self.origin.y, self.origin.z)?;
        writeln!(w, r#""angles" "0 90 0""#)?;
        writeln!(w, r#"}}"#)?;

        Ok(())
    }
}

impl MapIL {
    fn write_header(&self, w: &mut impl Write) -> io::Result<()> {
        writeln!(w, "{{")?;
        writeln!(w, "\"classname\" \"worldspawn\"")?;
        writeln!(w, "\"mapversion\" \"220\"")?;
        writeln!(w, "\"wad\" \"kz_randomizer.wad;\"")?;
        writeln!(w, "\"skyname\" \"city1\"")?;
        Ok(())
    }

    pub fn to_map_file(&self, filename: impl AsRef<Path>) -> io::Result<()> {
        // TODO create pattern instead of just hardcode filename
        let mut w = BufWriter::new(File::create(filename)?);
        self.write_header(&mut w)?;

        self.write(&mut w)?;

        w.flush()?;
        Ok(())
    }



    fn write(&self, w: &mut impl Write) -> io::Result<()> {
        for block in &self.blocks {
            block.write(w)?;
        }

        writeln!(w, "}}")?;

        for spawn in &self.spawns {
            spawn.write(w)?;
        }

        let group_ids: BTreeSet<&str> = self.jump_blocks.iter().map(|b| b.group_id.as_str())
            .chain(self.text_blocks.iter().map(|b| b.group_id.as_str()))
            .collect();

        for group_id in group_ids {
            let jumps: Vec<&Block> = self.jump_blocks.iter().filter(|b| b.group_id == group_id).collect();
            if !jumps.is_empty() {
                writeln!(w, "{{")?;
                writeln!(w, r#""classname" "func_wall""#)?;
                writeln!(w, r#""zhlt_lightflags" "0""#)?;
                for block in jumps {
                    block.write(w)?;
                }
                writeln!(w, "}}")?;
            }

            let texts: Vec<&TextBlock> = self.text_blocks.iter().filter(|b| b.group_id == group_id).collect();
            if !texts.is_empty() {
                writeln!(w, "{{")?;
                writeln!(w, r#""classname" "func_illusionary""#)?;
                writeln!(w, r#""zhlt_lightflags" "0""#)?;
                for block in texts {
                    block.write(w)?;
                }
                writeln!(w, "}}")?;
            }
        }

        for teleport_trigger in &self.teleport_trigger {
            teleport_trigger.write(w)?;
        }

        for teleport_destination in &self.teleport_destination {
            teleport_destination.write(w)?;
        }

        writeln!(w, "{{")?;
        writeln!(w, r#""classname" "light_environment""#)?;
        writeln!(w, r#""_light" "255 255 255 200""#)?;
        writeln!(w, r#""_fade" "1.0""#)?;
        writeln!(w, r#""angles" "0 270 0""#)?;
        writeln!(w, r#""pitch" "-90""#)?;
        writeln!(w, r#""_diffuse_light" "255 255 128 200""#)?;
        writeln!(w, r#""origin" "{} {} {}""#, self.env_light.x, self.env_light.y, self.env_light.z)?;
        writeln!(w, "}}")?;
        Ok(())
    }
}
