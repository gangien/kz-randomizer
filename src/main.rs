mod generator;
mod rng;
mod jump_generators;

use std::{env, fs, io};
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::Path;
use std::process::Command;
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use generator::MapGenerator;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
enum MapType {
    Simple, Block, Bhop, Mixed
}

impl TryFrom<u8> for MapType {
    type Error = u8;

    fn try_from(value: u8) -> Result<Self, Self::Error> {
        match value {
            0 => Ok(MapType::Simple),
            1 => Ok(MapType::Block),
            2 => Ok(MapType::Bhop),
            3 => Ok(MapType::Mixed),
            other => Err(other),
        }
    }
}


#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
enum InputFlags {
    LJRoom = 0, Timer = 1, EmbedTextures = 2, MatchBuild = 3, MatchRevision = 4,
}
impl From<InputFlags> for u32 {
    fn from(f: InputFlags) -> u32 {
        f as u32
    }
}


const VER_MAJOR: u32 = 0;
const VER_MINOR: u32 = 0;
const VER_REVISION: u32 = 0;
const VER_BUILD: u32 = 0;
const MAGIC: &[u8; 8] = b"KZGARAND";
#[derive(Debug)]
struct InputSettings {
    major: u32,
    minor: u32,
    revision: u32,
    build: u32,
    magic: [char; 8],
    map_type: MapType,
    difficulty: u8,
    segments: u8,
    segment_length: u8,
    flags: u32,
}

impl InputSettings {

    fn has_flag(&self, flag: impl Into<u32>) -> bool {
        self.flags & flag.into() != 0
    }


    fn from_base64(text: &str) -> Result<Self, String> {
        let bytes = URL_SAFE_NO_PAD
            .decode(text.trim())
            .map_err(|e| format!("settings string is not valid base64: {e}"))?;
        Self::from_bytes(&bytes)
    }

    fn from_bytes(b: &[u8]) -> Result<Self, String> {

        let read_u32 = |at: usize| u32::from_le_bytes(b[at..at + 4].try_into().unwrap());
        let read_u8 = |at: usize| b[at];

        if &b[16..24] != MAGIC {
            return Err("settings string has the wrong magic".to_string());
        }

        let map_type = MapType::try_from(b[24]).map_err(|v| format!("unknown map type {v}"))?;
        let ret = Self {
            major: read_u32(0),
            minor: read_u32(4),
            revision: read_u32(8),
            build: read_u32(12),
            magic: std::array::from_fn(|i| b[16 + i] as char),
            map_type,
            difficulty: read_u8(25),
            segments: read_u8(26),
            segment_length: read_u8(27),
            flags: read_u32(28),
        };
        if(ret.has_flag(InputFlags::MatchBuild) || ret.has_flag(InputFlags::MatchRevision)) {
            if(ret.has_flag(InputFlags::MatchBuild)) {
                if(ret.major != VER_MAJOR || ret.minor != VER_MINOR || ret.revision != VER_REVISION || ret.build != VER_BUILD) {
                    return Err(format!("miss matching version.  required: {VER_MAJOR}.{VER_MINOR}.{VER_REVISION}.{VER_BUILD}, found: {}.{}.{}.{}", ret.major, ret.minor, ret.revision, ret.build));
                }
            } else if(ret.major != VER_MAJOR || ret.minor != VER_MINOR || ret.revision != VER_REVISION) {
                return Err(format!("miss matching version.  required: {VER_MAJOR}.{VER_MINOR}.{VER_REVISION}, found: {}.{}.{}", ret.major, ret.minor, ret.revision));
            }
        }
        if(ret.has_flag(InputFlags::LJRoom)) {
            return Err(String::from("flag LJ Room not supported"));
        }
        if(ret.has_flag(InputFlags::Timer)) {
            return Err(String::from("flag Timer not supported"));
        }
        if(!ret.has_flag(InputFlags::EmbedTextures)) {
            return Err(String::from("flag EmbedTextures must be on"));
        }
        return Ok(ret);
    }

    fn to_bytes(&self) -> Vec<u8> {
        let mut b = Vec::new();

        b.extend_from_slice(&self.major.to_le_bytes());
        b.extend_from_slice(&self.minor.to_le_bytes());
        b.extend_from_slice(&self.revision.to_le_bytes());
        b.extend_from_slice(&self.build.to_le_bytes());
        b.extend(self.magic.iter().map(|&c| c as u8));
        b.push(self.map_type as u8);
        b.push(self.difficulty);
        b.extend_from_slice(&self.segments.to_le_bytes());
        b.extend_from_slice(&self.segment_length.to_le_bytes());
        b.extend_from_slice(&self.flags.to_le_bytes());

        b
    }

    fn to_base64(&self) -> String {
        URL_SAFE_NO_PAD.encode(self.to_bytes())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
enum BlockType {
    Jump, Bhop, Structure, Sky, Wall, Floor, Trigger
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Point {
    x: i32,
    y: i32,
    z: i32,
}

impl Point {
    fn add(&self, Point { x, y, z }: Point) -> Point {
        Point{
            x: self.x + x,
            y: self.y + y,
            z: self.z + z,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Dimension {
    w: i32,
    h: i32,
    d: i32,
}

enum FaceDirection {
    Top, Bottom, Right, Left, Forward, Backward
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
    fn new(point: Point, dimension: Dimension, direction:FaceDirection, texture: String, textureScaleX: i32, textureScaleY: i32) -> Face {
        let min = point;
        let max = Point {
            x: min.x + dimension.w,
            y: min.y + dimension.h,
            z: min.z + dimension.d,
        };
        let p = |x, y, z| Point { x, y, z };
        // Texture axes (U, V) must lie along the face, never point into it.
        let (points, u, v) = match direction {
            FaceDirection::Top      => ([p(max.x, min.y, max.z), p(min.x, min.y, max.z), p(min.x, max.y, max.z)], [1, 0, 0, 0], [0, -1, 0, 0]),
            FaceDirection::Bottom   => ([p(min.x, max.y, min.z), p(min.x, min.y, min.z), p(max.x, min.y, min.z)], [1, 0, 0, 0], [0, -1, 0, 0]),
            FaceDirection::Right    => ([p(max.x, max.y, min.z), p(max.x, min.y, min.z), p(max.x, min.y, max.z)], [0, 1, 0, 0], [0, 0, -1, 0]),
            FaceDirection::Left     => ([p(min.x, min.y, max.z), p(min.x, min.y, min.z), p(min.x, max.y, min.z)], [0, 1, 0, 0], [0, 0, -1, 0]),
            FaceDirection::Forward  => ([p(min.x, max.y, max.z), p(min.x, max.y, min.z), p(max.x, max.y, min.z)], [1, 0, 0, 0], [0, 0, -1, 0]),
            FaceDirection::Backward => ([p(max.x, min.y, min.z), p(min.x, min.y, min.z), p(min.x, min.y, max.z)], [1, 0, 0, 0], [0, 0, -1, 0]),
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
struct Block {
    block_type: BlockType,
    origin: Point,
    size: Dimension,
}

impl Block {
    fn write(&self, w: &mut impl Write) -> io::Result<()> {
        writeln!(w, "{{")?;
        Face::new(self.origin, self.size, FaceDirection::Top, self.get_texture(), 1, 1).write(w)?;
        Face::new(self.origin, self.size, FaceDirection::Bottom, self.get_texture(), 1, 1).write(w)?;
        Face::new(self.origin, self.size, FaceDirection::Right, self.get_texture(), 1, 1).write(w)?;
        Face::new(self.origin, self.size, FaceDirection::Left, self.get_texture(), 1, 1).write(w)?;
        Face::new(self.origin, self.size, FaceDirection::Forward, self.get_texture(), 1, 1).write(w)?;
        Face::new(self.origin, self.size, FaceDirection::Backward, self.get_texture(), 1, 1).write(w)?;
        writeln!(w, "}}")?;
        Ok(())
    }

    fn get_texture(&self) -> String {
        match self.block_type {
            BlockType::Jump => {String::from("KZ_BLOCK")}
            BlockType::Bhop => {String::from("KZ_BLOCK")}
            BlockType::Structure => {String::from("KZ_FLOOR")}
            BlockType::Sky => {String::from("sky")} // engine only treats lowercase "sky" as sky
            BlockType::Wall => {String::from("KZ_WALL")}
            BlockType::Floor => {String::from("KZ_FLOOR")}
            BlockType::Trigger => {String::from("AAATRIGGER")}
        }
    }
}

struct SpawnPoint {
    origin: Point,
}

impl From<Point> for SpawnPoint {
    fn from(p: Point) -> Self {
        SpawnPoint { origin: p }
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

struct TeleportTrigger {
    block: Block,
    destination: String,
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

struct TeleportDestination {
    origin: Point,

}

impl TeleportDestination {
    fn write(&self, w: &mut impl Write) -> io::Result<()> {
        writeln!(w, "{{")?;
        writeln!(w, r#""classname" "info_teleport_destination""#)?;
        writeln!(w, r#""targetname" "seg0_start""#)?;
        writeln!(w, r#""origin" "{} {} {}""#, self.origin.x, self.origin.y, self.origin.z)?;
        writeln!(w, r#""angles" "0 90 0""#)?;
        writeln!(w, r#"}}"#)?;

        Ok(())
    }
}
struct Level {
    blocks: Vec<Block>,
    jump_blocks: Vec<Block>,
    spawns: Vec<SpawnPoint>,
    teleport_trigger: Vec<TeleportTrigger>,
    teleport_destination: Vec<TeleportDestination>,
    env_light: Point,
}

impl Level {
    fn write_header(&self, w: &mut impl Write) -> io::Result<()> {
        writeln!(w, "{{")?;
        writeln!(w, "\"classname\" \"worldspawn\"")?;
        writeln!(w, "\"mapversion\" \"220\"")?;
        writeln!(w, "\"wad\" \"kz_randomizer.wad;\"")?;
        writeln!(w, "\"skyname\" \"city1\"")?;
        Ok(())
    }

    fn to_map_file(&self, filename: &str) -> io::Result<()> {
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

        writeln!(w, "{{")?;
        writeln!(w, r#""classname" "func_wall""#)?;
        writeln!(w, r#""zhlt_lightflags" "2""#)?;
        writeln!(w, r#""_minlight" "0.2""#)?;
        for jump_block in &self.jump_blocks {
            jump_block.write(w)?;
        }
        writeln!(w, "}}")?;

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

fn main() {
    let args: Vec<String> = env::args().collect();

    let mut iter = args.iter().skip(1);     // skip the program path
    let mut settingsStr = "";
    let mut seed = "";
    let mut outputPattern = "";
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--settings" => {
                let value = iter.next();
                println!("settingsStr = {:?}", value);
                settingsStr = value.unwrap();
            }
            "--seed" => {
                let value = iter.next();     // step forward: take the next element
                println!("seed = {:?}", value);
                seed = value.unwrap();
            }
            "--output" => {
                let value = iter.next();
                println!("output = {:?}", value);
                outputPattern = value.unwrap();
            }
            other => println!("unknown argument: {other}"),
        }
    }
    if(settingsStr == "") {
        eprintln!("no settings specified");
        return;
    }
    if(seed == "") {
        eprintln!("no seed");
        return;
    }
    if(outputPattern == "") {
        eprintln!("no output");
        return;
    }
    let settingResult = InputSettings::from_base64(settingsStr);
    if(settingResult.is_err()) {
        eprintln!("{}", settingResult.unwrap_err());
        return;
    }
    let settings = settingResult.unwrap();

    println!("settings = {:?}", settings);

    let mut generator = MapGenerator::new(String::from(seed));
    let level = generator.generate_map();

    level.to_map_file("out.map").unwrap();

    create_bsp().expect("TODO: panic message");
}

fn create_bsp() -> Result<(), Box<dyn std::error::Error>> {
    let steps: [(&str, &[&str]); 4] = [
        ("sdHLCSG_x64.exe", &["-wadinclude", "kz_randomizer"]),
        ("sdHLBSP_x64.exe", &[]),
        ("sdHLVIS_x64.exe", &[]),
        ("sdHLRAD_x64.exe", &[]),
    ];
    let tools_dir = Path::new("../SDHLT/tools");
    let current_dir = Path::new("./");
    let map_name = "out";
    for (exe, extra) in steps {
        let status = Command::new(tools_dir.join(exe))
            .args(extra)          // options must come before the map name
            .arg(format!("{map_name}.map"))
            .current_dir(current_dir)
            .status();
    }

    let map_dir = Path::new(r"C:\Users\gangi\Documents\KZRandomizer");
    let cstrike_dir = Path::new(r"C:\Program Files (x86)\Steam\steamapps\common\Half-Life\cstrike");
    let from = map_dir.join(format!("{map_name}.bsp"));
    let to = cstrike_dir.join("maps").join(format!("{map_name}.bsp"));

    fs::copy(&from, &to)?;
    println!("copied {} -> {}", from.display(), to.display());
    Ok(())
}
