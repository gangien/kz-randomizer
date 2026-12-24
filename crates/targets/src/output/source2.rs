use std::collections::BTreeMap;
use std::fs::File;
use std::io;
use std::io::{BufWriter, Write};
use std::path::Path;

use kz_map_il::geometry::{Dimension, Point};
use kz_map_il::map_il::{BhopChain, Block, BlockType, Direction, MapIL, SpawnPoint, TeleportDestination, TeleportTrigger, TextBlock};

struct Material {
    path: &'static str,
    // How much of the world the texture covers before it repeats
    units: f64,
}

const FLOOR_MATERIAL: Material = Material { path: "materials/concrete/hr_c/hr_concrete_polished_001.vmat", units: 256.0 };
const WALL_MATERIAL: Material = Material { path: "materials/concrete/hr_c/hr_concrete_wall_001.vmat", units: 256.0 };
const JUMP_MATERIAL: Material = Material { path: "materials/concrete/vertigo_concretewallb.vmat", units: 256.0 };
const SKYBOX_MATERIAL: Material = Material { path: "materials/tools/toolsskybox.vmat", units: 128.0 };
// Players can go through the sky, but not through this
const CLIP_MATERIAL: Material = Material { path: "materials/tools/toolsplayerclip.vmat", units: 128.0 };
const TRIGGER_MATERIAL: Material = Material { path: "materials/tools/toolstrigger.vmat", units: 128.0 };
const LADDER_MATERIAL: Material = Material { path: "materials/tools/toolsinvisibleladder.vmat", units: 128.0 };
// The game doesn't draw toolsblack
const TEXT_BACKGROUND_MATERIAL: Material = Material { path: "materials/models/solids/black_unlit.vmat", units: 128.0 };
const SKY: &str = "materials/skybox/sky_de_dust2.vmat";

const WHITE: &str = "255 255 255 255";
const JUMP_TINT: &str = "255 160 60 255";
const BHOP_TINT: &str = "90 170 255 255";
const START_TINT: &str = "60 220 90 255";
const END_TINT: &str = "230 60 60 255";

// Landing on a bhop block opens the teleporter on it after this many seconds, when someone who hops on is long gone. It
// closes again after a second jump on the same block would have ended.
const BHOP_TELEPORT_OPENS: &str = "0.35";
const BHOP_TELEPORT_CLOSES: &str = "1.25";
const BHOP_TRIGGER_HEIGHT: i32 = 8;

// Don't move, and use activates
const BUTTON_FLAGS: &str = "1025";
const TEXT_BACKGROUND_THICKNESS: i32 = 1;
const TEXT_MARGIN: i32 = 2;
const TEXT_FONT: &str = "Arial Black";
// The widths of the characters from space to ~, in thousandths of the font's size
const TEXT_FONT_WIDTHS: [i32; 95] = [
    334, 333, 500, 660, 667, 1000, 889, 278, 389, 389, 556, 660, 333, 333, 333, 278,
    667, 667, 667, 667, 667, 667, 667, 667, 667, 667, 333, 333, 660, 660, 660, 611,
    740, 778, 778, 778, 778, 722, 667, 833, 833, 389, 667, 833, 667, 944, 833, 833,
    722, 833, 778, 722, 722, 833, 778, 1000, 778, 778, 722, 389, 278, 389, 660, 500,
    333, 667, 667, 667, 667, 667, 389, 667, 667, 333, 333, 667, 333, 1000, 667, 667,
    667, 667, 444, 611, 444, 667, 611, 944, 667, 611, 556, 389, 278, 389, 660,
];
// How high a line of the font is, in thousandths of its size
const TEXT_FONT_HEIGHT: i32 = 1411;
const BUTTON_SIZE: Dimension = Dimension { w: 32, h: 4, d: 32 };

const CEILING_NITS: &str = "12";

// Every block is a box, so the way its corners, edges and faces connect never changes. An edge is stored
// as two halves, one for the face on each side of it: half 0 and 1 are the same edge, then 2 and 3, and so on.
const CORNERS: [[f64; 3]; 8] = [
    [-0.5, -0.5, 0.5], [0.5, -0.5, 0.5], [-0.5, 0.5, 0.5], [0.5, 0.5, -0.5],
    [-0.5, 0.5, -0.5], [0.5, 0.5, 0.5], [0.5, -0.5, -0.5], [-0.5, -0.5, -0.5],
];
const CORNER_HALF_EDGES: [usize; 8] = [0, 1, 22, 15, 8, 14, 6, 18];
const HALF_EDGE_CORNERS: [usize; 24] = [1, 0, 5, 1, 2, 5, 1, 6, 3, 4, 6, 3, 7, 6, 3, 5, 7, 4, 0, 7, 2, 0, 4, 2];
const NEXT_HALF_EDGES: [usize; 24] = [2, 19, 4, 7, 21, 14, 1, 11, 10, 23, 12, 15, 17, 6, 9, 3, 18, 8, 20, 13, 22, 0, 16, 5];
const HALF_EDGE_FACES: [usize; 24] = [0, 5, 0, 3, 0, 4, 5, 3, 1, 4, 1, 3, 1, 5, 4, 3, 2, 1, 2, 5, 2, 0, 2, 4];
const FACE_HALF_EDGES: [usize; 6] = [21, 17, 22, 15, 14, 6];

// Something an entity does to another one when something happens to it
struct Connection<'a> {
    output: &'a str,
    target: &'a str,
    input: &'a str,
    delay: &'a str,
}

struct FaceAxes {
    normal: [f64; 3],
    u: [f64; 3],
    v: [f64; 3],
    tangent_sign: i32,
}

const FACES: [FaceAxes; 6] = [
    FaceAxes { normal: [0.0, 0.0, 1.0], u: [1.0, 0.0, 0.0], v: [0.0, -1.0, 0.0], tangent_sign: -1 },
    FaceAxes { normal: [0.0, 0.0, -1.0], u: [1.0, 0.0, 0.0], v: [0.0, -1.0, 0.0], tangent_sign: 1 },
    FaceAxes { normal: [-1.0, 0.0, 0.0], u: [0.0, 1.0, 0.0], v: [0.0, 0.0, -1.0], tangent_sign: 1 },
    FaceAxes { normal: [1.0, 0.0, 0.0], u: [0.0, 1.0, 0.0], v: [0.0, 0.0, -1.0], tangent_sign: -1 },
    FaceAxes { normal: [0.0, 1.0, 0.0], u: [1.0, 0.0, 0.0], v: [0.0, 0.0, -1.0], tangent_sign: 1 },
    FaceAxes { normal: [0.0, -1.0, 0.0], u: [1.0, 0.0, 0.0], v: [0.0, 0.0, -1.0], tangent_sign: -1 },
];

fn vector(v: impl IntoIterator<Item = f64>) -> String {
    v.into_iter().map(|n| n.to_string()).collect::<Vec<_>>().join(" ")
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn center(origin: Point, size: Dimension) -> [f64; 3] {
    [
        origin.x as f64 + size.w as f64 / 2.0,
        origin.y as f64 + size.h as f64 / 2.0,
        origin.z as f64 + size.d as f64 / 2.0,
    ]
}

// Writes Valve's text DMX format, which is what a .vmap is
struct Dmx<W: Write> {
    w: W,
    last_id: u64,
    last_node: u32,
    needs_comma: bool,
}

impl<W: Write> Dmx<W> {
    fn value(&mut self, name: &str, kind: &str, value: impl std::fmt::Display) -> io::Result<()> {
        let value = value.to_string().replace('\\', "\\\\").replace('"', "\\\"");
        writeln!(self.w, r#""{name}" "{kind}" "{value}""#)
    }

    fn list<T: std::fmt::Display>(&mut self, name: &str, kind: &str, items: impl IntoIterator<Item = T>) -> io::Result<()> {
        let items: Vec<String> = items.into_iter().map(|item| format!("\"{item}\"")).collect();
        writeln!(self.w, "\"{name}\" \"{kind}\"\n[\n{}\n]", items.join(",\n"))
    }

    fn open_id(&mut self) -> io::Result<()> {
        self.last_id += 1;
        let id = format!("00000000-0000-0000-0000-{:012x}", self.last_id);
        writeln!(self.w, "{{")?;
        self.value("id", "elementid", id)
    }

    fn open(&mut self, name: &str, kind: &str) -> io::Result<()> {
        writeln!(self.w, r#""{name}" "{kind}""#)?;
        self.open_id()
    }

    fn open_item(&mut self, kind: &str) -> io::Result<()> {
        if self.needs_comma {
            writeln!(self.w, ",")?;
        }
        writeln!(self.w, r#""{kind}""#)?;
        self.open_id()
    }

    fn close(&mut self) -> io::Result<()> {
        self.needs_comma = true;
        writeln!(self.w, "}}")
    }

    fn open_items(&mut self, name: &str) -> io::Result<()> {
        self.needs_comma = false;
        writeln!(self.w, "\"{name}\" \"element_array\"\n[")
    }

    fn close_items(&mut self) -> io::Result<()> {
        writeln!(self.w, "]")
    }

    fn empty_items(&mut self, name: &str) -> io::Result<()> {
        writeln!(self.w, "\"{name}\" \"element_array\"\n[\n]")
    }

    fn node_ids(&mut self) -> io::Result<()> {
        self.last_node += 1;
        let node = self.last_node;
        self.value("nodeID", "int", node)?;
        self.value("referenceID", "uint64", format!("0x{node:x}"))
    }

    fn variables(&mut self) -> io::Result<()> {
        self.list("variableTargetKeys", "string_array", [""; 0])?;
        self.list("variableNames", "string_array", [""; 0])
    }

    fn transform(&mut self, origin: &str, angles: &str) -> io::Result<()> {
        self.value("origin", "vector3", origin)?;
        self.value("angles", "qangle", angles)?;
        self.value("scales", "vector3", "1 1 1")?;
        self.value("transformLocked", "bool", 0)?;
        self.value("force_hidden", "bool", 0)?;
        self.value("editorOnly", "bool", 0)
    }

    fn properties(&mut self, properties: &[(&str, String)], connections: &[Connection]) -> io::Result<()> {
        self.open("relayPlugData", "DmePlugList")?;
        self.list("names", "string_array", [""; 0])?;
        self.list("dataTypes", "int_array", [0; 0])?;
        self.list("plugTypes", "int_array", [0; 0])?;
        self.list("descriptions", "string_array", [""; 0])?;
        self.close()?;
        self.open_items("connectionsData")?;
        for connection in connections {
            self.open_item("DmeConnectionData")?;
            self.value("outputName", "string", connection.output)?;
            // The target is found by its name
            self.value("targetType", "int", 7)?;
            self.value("targetName", "string", connection.target)?;
            self.value("inputName", "string", connection.input)?;
            self.value("overrideParam", "string", "")?;
            self.value("delay", "float", connection.delay)?;
            // Always
            self.value("timesToFire", "int", -1)?;
            self.close()?;
        }
        self.close_items()?;
        self.open("entity_properties", "EditGameClassProps")?;
        for (name, value) in properties {
            self.value(name, "string", value)?;
        }
        self.close()
    }

    fn entity(&mut self, class: &str, origin: [f64; 3], angles: &str, properties: &[(&str, String)], mesh: Option<&Block>) -> io::Result<()> {
        self.entity_of(class, origin, angles, properties, mesh.map(|block| (block, material(block))), &[])
    }

    fn entity_of(
        &mut self, class: &str, origin: [f64; 3], angles: &str, properties: &[(&str, String)], mesh: Option<(&Block, &Material)>, connections: &[Connection],
    ) -> io::Result<()> {
        self.open_item("CMapEntity")?;
        self.node_ids()?;
        self.open_items("children")?;
        if let Some((block, material)) = mesh {
            self.mesh_of(block, material, false)?;
        }
        self.close_items()?;
        self.variables()?;
        let mut all = vec![("classname", class.to_string())];
        all.extend_from_slice(properties);
        self.properties(&all, connections)?;
        self.value("hitNormal", "vector3", "0 0 1")?;
        self.value("isProceduralEntity", "bool", 0)?;
        self.transform(&vector(origin), angles)?;
        self.close()
    }

    fn stream<T: std::fmt::Display>(&mut self, name: &str, flags: i32, kind: &str, data: impl IntoIterator<Item = T>) -> io::Result<()> {
        self.open_item("CDmePolygonMeshDataStream")?;
        self.value("name", "string", format!("{name}:0"))?;
        self.value("standardAttributeName", "string", name)?;
        self.value("semanticName", "string", name)?;
        self.value("semanticIndex", "int", 0)?;
        self.value("vertexBufferLocation", "int", 0)?;
        self.value("dataStateFlags", "int", flags)?;
        self.value("subdivisionBinding", "element", "")?;
        self.list("data", kind, data)?;
        self.close()
    }

    fn open_streams(&mut self, name: &str, size: usize) -> io::Result<()> {
        self.open(name, "CDmePolygonMeshDataArray")?;
        self.value("size", "int", size)?;
        self.open_items("streams")
    }

    fn close_streams(&mut self) -> io::Result<()> {
        self.close_items()?;
        self.close()
    }

    fn mesh(&mut self, block: &Block, shadows: bool) -> io::Result<()> {
        self.mesh_of(block, material(block), shadows)
    }

    fn mesh_of(&mut self, block: &Block, material: &Material, shadows: bool) -> io::Result<()> {
        let middle = center(block.origin, block.size);
        let size = [block.size.w as f64, block.size.h as f64, block.size.d as f64];
        let corner = |i: usize| [CORNERS[i][0] * size[0], CORNERS[i][1] * size[1], CORNERS[i][2] * size[2]];

        self.open_item("CMapMesh")?;
        self.node_ids()?;
        self.empty_items("children")?;
        self.variables()?;

        self.open("meshData", "CDmePolygonMesh")?;
        self.value("name", "string", "meshData")?;
        self.list("vertexEdgeIndices", "int_array", CORNER_HALF_EDGES)?;
        self.list("vertexDataIndices", "int_array", 0..8)?;
        self.list("edgeVertexIndices", "int_array", HALF_EDGE_CORNERS)?;
        self.list("edgeOppositeIndices", "int_array", (0..24).map(|i| i ^ 1))?;
        self.list("edgeNextIndices", "int_array", NEXT_HALF_EDGES)?;
        self.list("edgeFaceIndices", "int_array", HALF_EDGE_FACES)?;
        self.list("edgeDataIndices", "int_array", (0..24).map(|i| i / 2))?;
        self.list("edgeVertexDataIndices", "int_array", 0..24)?;
        self.list("faceEdgeIndices", "int_array", FACE_HALF_EDGES)?;
        self.list("faceDataIndices", "int_array", 0..6)?;
        self.list("materials", "string_array", [material.path])?;

        self.open_streams("vertexData", 8)?;
        self.stream("position", 3, "vector3_array", (0..8).map(|i| vector(corner(i))))?;
        self.close_streams()?;

        self.open_streams("faceVertexData", 24)?;
        // Lined up with the world rather than the block, like the CS 1.6 textures
        self.stream("texcoord", 1, "vector2_array", (0..24).map(|i| {
            let face = &FACES[HALF_EDGE_FACES[i]];
            let local = corner(HALF_EDGE_CORNERS[i]);
            let world = [local[0] + middle[0], local[1] + middle[1], local[2] + middle[2]];
            vector([dot(world, face.u) / material.units, dot(world, face.v) / material.units])
        }))?;
        self.stream("normal", 1, "vector3_array", HALF_EDGE_FACES.map(|f| vector(FACES[f].normal)))?;
        self.stream("tangent", 1, "vector4_array", HALF_EDGE_FACES.map(|f| format!("{} {}", vector(FACES[f].u), FACES[f].tangent_sign)))?;
        self.close_streams()?;

        self.open_streams("edgeData", 12)?;
        self.stream("flags", 3, "int_array", [0; 12])?;
        self.close_streams()?;

        self.open_streams("faceData", 6)?;
        self.stream("textureScale", 0, "vector2_array", ["0.25 0.25"; 6])?;
        self.stream("textureAxisU", 0, "vector4_array", FACES.map(|f| format!("{} 0", vector(f.u))))?;
        self.stream("textureAxisV", 0, "vector4_array", FACES.map(|f| format!("{} 0", vector(f.v))))?;
        self.stream("materialindex", 8, "int_array", [0; 6])?;
        self.stream("flags", 3, "int_array", [0; 6])?;
        self.stream("lightmapScaleBias", 1, "int_array", [0; 6])?;
        self.close_streams()?;

        self.open("subdivisionData", "CDmePolygonMeshSubdivisionData")?;
        self.list("subdivisionLevels", "int_array", [0; 24])?;
        self.empty_items("streams")?;
        self.close()?;
        self.close()?;

        // 0 is every shadow, and 1 is none, so that light goes through it
        self.value("disableShadows", "int", if shadows { 0 } else { 1 })?;
        self.value("bakelighting", "bool", 1)?;
        self.value("tintColor", "color", tint(block))?;
        self.value("physicsType", "string", "default")?;
        self.transform(&vector(middle), "0 0 0")?;
        self.close()
    }
}

fn material(block: &Block) -> &'static Material {
    match block.block_type {
        BlockType::Jump | BlockType::Bhop | BlockType::StartPad | BlockType::EndPad => &JUMP_MATERIAL,
        BlockType::Structure | BlockType::Floor => &FLOOR_MATERIAL,
        BlockType::Sky => &SKYBOX_MATERIAL,
        BlockType::Wall => &WALL_MATERIAL,
        BlockType::Trigger => &TRIGGER_MATERIAL,
        BlockType::Ladder => &LADDER_MATERIAL,
    }
}

fn tint(block: &Block) -> &'static str {
    match block.block_type {
        BlockType::Jump => JUMP_TINT,
        BlockType::Bhop => BHOP_TINT,
        BlockType::StartPad => START_TINT,
        BlockType::EndPad => END_TINT,
        _ => WHITE,
    }
}

fn write_spawn(dmx: &mut Dmx<impl Write>, spawn: &SpawnPoint, class: &str) -> io::Result<()> {
    let origin = [spawn.origin.x as f64, spawn.origin.y as f64, spawn.origin.z as f64 + 8.0];
    dmx.entity(class, origin, "0 90 0", &[("priority", "0".into()), ("enabled", "1".into())], None)
}

fn write_teleport_trigger(dmx: &mut Dmx<impl Write>, trigger: &TeleportTrigger) -> io::Result<()> {
    let origin = center(trigger.block.origin, trigger.block.size);
    dmx.entity("trigger_teleport", origin, "0 0 0", &[
        ("target", trigger.destination.clone()),
        ("spawnflags", "1".into()),
        ("StartDisabled", "0".into()),
    ], Some(&trigger.block))
}

// Each block has a trigger on top, and a teleporter in the same place that's only open for a moment. The blocks don't move.
fn write_bhop_chain(dmx: &mut Dmx<impl Write>, chain: &BhopChain) -> io::Result<()> {
    for (i, block) in chain.blocks.iter().enumerate() {
        dmx.mesh(block, false)?;
        let on_top = Block {
            block_type: BlockType::Trigger,
            origin: Point { z: block.origin.z + block.size.d, ..block.origin },
            size: Dimension { d: BHOP_TRIGGER_HEIGHT, ..block.size },
            group_id: block.group_id.clone(),
        };
        let origin = center(on_top.origin, on_top.size);
        let teleporter = format!("{}_block{i}", chain.start.name);
        dmx.entity_of("trigger_multiple", origin, "0 0 0", &[
            ("spawnflags", "1".into()),
            ("StartDisabled", "0".into()),
            ("wait", "0".into()),
        ], Some((&on_top, &TRIGGER_MATERIAL)), &[
            Connection { output: "OnStartTouch", target: &teleporter, input: "Enable", delay: BHOP_TELEPORT_OPENS },
            Connection { output: "OnStartTouch", target: &teleporter, input: "Disable", delay: BHOP_TELEPORT_CLOSES },
        ])?;
        dmx.entity("trigger_teleport", origin, "0 0 0", &[
            ("targetname", teleporter),
            ("target", chain.start.name.clone()),
            ("spawnflags", "1".into()),
            ("StartDisabled", "1".into()),
        ], Some(&on_top))?;
    }
    write_teleport_destination(dmx, &chain.start, chain.yaw)
}

// The CS2KZ plugin finds a zone by its name. The pad only shows where it is, so it isn't solid.
fn write_timer_zone(dmx: &mut Dmx<impl Write>, zone: &Block, name: &str, pad_type: BlockType) -> io::Result<()> {
    dmx.entity("trigger_multiple", center(zone.origin, zone.size), "0 0 0", &[
        ("targetname", name.into()),
        ("spawnflags", "1".into()),
        ("StartDisabled", "0".into()),
        ("wait", "1".into()),
    ], Some(zone))?;

    let pad = Block { block_type: pad_type, size: Dimension { d: 1, ..zone.size }, ..zone.clone() };
    dmx.entity("func_brush", center(pad.origin, pad.size), "0 0 0", &[("Solidity", "1".into())], Some(&pad))
}

pub fn has_timer(map_il: &MapIL) -> bool {
    map_il.timer_start.is_some() && map_il.timer_end.is_some()
}

// Presses of these buttons go to the script, which shows the time on the HUD
fn write_timer(dmx: &mut Dmx<impl Write>, start: Point, stop: Point) -> io::Result<()> {
    for (name, point, block_type) in [("kz_timer_start", start, BlockType::StartPad), ("kz_timer_stop", stop, BlockType::EndPad)] {
        let button = Block {
            block_type,
            origin: point - Point { x: BUTTON_SIZE.w / 2, y: BUTTON_SIZE.h, z: 0 },
            size: BUTTON_SIZE,
            group_id: String::new(),
        };
        dmx.entity("func_button", center(button.origin, button.size), "0 0 0", &[
            ("targetname", name.into()),
            ("spawnflags", BUTTON_FLAGS.into()),
            ("wait", "0.25".into()),
            ("use_sound", "Buttons.snd9".into()),
            ("rendercolor", tint(&button).into()),
        ], Some(&button))?;
    }
    let origin = [start.x as f64, start.y as f64, start.z as f64];
    dmx.entity("custom_hud_layout", origin, "0 0 0", &[
        ("targetname", "kz_timer_layout".into()),
        ("layout", "panorama/layout/custom_game/kz_randomizer_timer.vxml".into()),
    ], None)?;
    dmx.entity("point_script", origin, "0 0 0", &[
        ("targetname", "kz_timer_script".into()),
        ("cs_script", "maps/scripts/kz_randomizer_timer.vjs".into()),
    ], None)
}

fn write_teleport_destination(dmx: &mut Dmx<impl Write>, destination: &TeleportDestination, yaw: i32) -> io::Result<()> {
    let origin = [destination.origin.x as f64, destination.origin.y as f64, destination.origin.z as f64];
    dmx.entity("info_teleport_destination", origin, &format!("0 {yaw} 0"), &[("targetname", destination.name.clone())], None)
}

// The way a line of text runs on a face, seen from in front of it, and the yaw that points it that way
fn reading_direction(face: Direction) -> Option<(Point, i32)> {
    match face {
        Direction::South => Some((Point { x: 1, y: 0, z: 0 }, 0)),
        Direction::East => Some((Point { x: 0, y: 1, z: 0 }, 90)),
        Direction::North => Some((Point { x: -1, y: 0, z: 0 }, 180)),
        Direction::West => Some((Point { x: 0, y: -1, z: 0 }, 270)),
        Direction::Up | Direction::Down => None,
    }
}

fn write_text(dmx: &mut Dmx<impl Write>, first: &TextBlock, face: Direction, message: &str) -> io::Result<()> {
    let Some((right, yaw)) = reading_direction(face) else { return Ok(()) };
    let half = first.size.w as f64 / 2.0;
    // Just in front of its background
    let one_sided = first.directions.len() == 1;
    let out = if one_sided { TEXT_BACKGROUND_THICKNESS as f64 - half } else { half } + 0.25;
    let left = if one_sided { half - TEXT_MARGIN as f64 } else { 0.0 };
    let middle = center(first.origin, first.size);
    let right = [right.x as f64, right.y as f64];
    let origin = [
        middle[0] - right[0] * left + right[1] * out,
        middle[1] - right[1] * left - right[0] * out,
        middle[2],
    ];
    dmx.entity("point_worldtext", origin, &format!("0 {yaw} 90"), &[
        ("message", message.to_string()),
        ("enabled", "1".into()),
        ("fullbright", "1".into()),
        ("color", WHITE.into()),
        ("world_units_per_pixel", "0.25".into()),
        ("font_size", (first.size.d * 4).to_string()),
        ("font_name", TEXT_FONT.into()),
        ("justify_horizontal", if one_sided { "0" } else { "1" }.into()),
        ("justify_vertical", "1".into()),
        ("reorient_mode", "0".into()),
        ("depth_render_offset", "0.125".into()),
    ], None)
}

fn text_width(message: &str, height: i32) -> i32 {
    let widths = message.chars().map(|c| {
        // The widest one, for anything that isn't in the list
        (c as usize).checked_sub(' ' as usize).and_then(|i| TEXT_FONT_WIDTHS.get(i)).copied().unwrap_or(1000)
    });
    (widths.sum::<i32>() * height + TEXT_FONT_HEIGHT - 1) / TEXT_FONT_HEIGHT
}

// Players can walk through it, like the text in CS 1.6
fn write_text_background(dmx: &mut Dmx<impl Write>, first: &TextBlock, message: &str) -> io::Result<()> {
    let (mut origin, mut size) = (first.origin, first.size);
    // One sided text goes against the wall behind it. Text you can walk around stays a box.
    if first.directions.len() == 1 {
        let width = text_width(message, first.size.d) + TEXT_MARGIN * 2;
        let thickness = TEXT_BACKGROUND_THICKNESS;
        match first.directions.iter().next() {
            Some(Direction::South) => {
                origin.y += size.h - thickness;
                (size.w, size.h) = (width, thickness);
            }
            Some(Direction::East) => (size.w, size.h) = (thickness, width),
            Some(Direction::North) => {
                origin.x += size.w - width;
                (size.w, size.h) = (width, thickness);
            }
            Some(Direction::West) => {
                origin = origin + Point { x: size.w - thickness, y: size.h - width, z: 0 };
                (size.w, size.h) = (thickness, width);
            }
            _ => return Ok(()),
        }
    }
    let block = Block { block_type: BlockType::Structure, origin, size, group_id: first.group_id.clone() };
    dmx.entity_of("func_brush", center(origin, size), "0 0 0", &[("Solidity", "1".into())], Some((&block, &TEXT_BACKGROUND_MATERIAL)), &[])
}

struct Room {
    min: Point,
    max: Point,
}

pub fn to_vmap_file(map_il: &MapIL, filename: impl AsRef<Path>) -> io::Result<()> {
    let mut w = BufWriter::new(File::create(filename)?);
    write_vmap(&mut w, map_il)?;
    w.flush()
}

pub fn write_vmap(w: &mut impl Write, map_il: &MapIL) -> io::Result<()> {
    let mut dmx = Dmx { w, last_id: 0, last_node: 0, needs_comma: false };
    writeln!(dmx.w, "<!-- dmx encoding keyvalues2 4 format vmap 40 -->")?;
    writeln!(dmx.w, r#""$prefix_element$""#)?;
    dmx.open_id()?;
    let mut materials = vec![
        FLOOR_MATERIAL.path, WALL_MATERIAL.path, JUMP_MATERIAL.path, SKYBOX_MATERIAL.path, CLIP_MATERIAL.path, TRIGGER_MATERIAL.path, SKY,
    ];
    if !map_il.ladders.is_empty() {
        materials.push(LADDER_MATERIAL.path);
    }
    if !map_il.text_blocks.is_empty() {
        materials.push(TEXT_BACKGROUND_MATERIAL.path);
    }
    dmx.list("map_asset_references", "string_array", materials)?;
    dmx.close()?;

    writeln!(dmx.w, r#""CMapRootElement""#)?;
    dmx.open_id()?;
    dmx.value("isprefab", "bool", 0)?;
    dmx.value("editorbuild", "int", 9715)?;
    dmx.value("editorversion", "int", 400)?;
    dmx.value("itemFile", "string", "")?;
    dmx.open("defaultcamera", "CStoredCamera")?;
    dmx.value("position", "vector3", "0 0 0")?;
    dmx.value("lookat", "vector3", "0 1 0")?;
    dmx.close()?;
    dmx.open("3dcameras", "CStoredCameras")?;
    dmx.value("activecamera", "int", -1)?;
    dmx.empty_items("cameras")?;
    dmx.close()?;
    dmx.open("world", "CMapWorld")?;
    dmx.node_ids()?;
    dmx.open_items("children")?;
    write_world(&mut dmx, map_il)?;
    dmx.close_items()?;
    dmx.variables()?;
    dmx.properties(&[
        ("classname", "worldspawn".into()),
        ("skyname", "sky_day01_01".into()),
        ("startdark", "0".into()),
        ("pvstype", "0".into()),
        ("baked_light_index_min", "0".into()),
        ("baked_light_index_max", "256".into()),
        ("max_lightmap_resolution", "0".into()),
        ("lightmap_queries", "1".into()),
    ], &[])?;
    dmx.value("nextDecalID", "int", 0)?;
    dmx.value("fixupEntityNames", "bool", 1)?;
    dmx.value("mapUsageType", "string", "standard")?;
    dmx.transform("0 0 0", "0 0 0")?;
    dmx.close()?;

    dmx.open("visbility", "CVisibilityMgr")?;
    dmx.node_ids()?;
    dmx.empty_items("children")?;
    dmx.variables()?;
    dmx.empty_items("nodes")?;
    dmx.list("hiddenFlags", "int_array", [0; 0])?;
    dmx.transform("0 0 0", "0 0 0")?;
    dmx.close()?;
    dmx.open("mapVariables", "CMapVariableSet")?;
    for name in ["variableNames", "variableValues", "variableTypeNames", "variableTypeParameters"] {
        dmx.list(name, "string_array", [""; 0])?;
    }
    dmx.empty_items("m_ChoiceGroups")?;
    dmx.close()?;
    dmx.open("rootSelectionSet", "CMapSelectionSet")?;
    dmx.empty_items("children")?;
    dmx.value("selectionSetName", "string", "")?;
    dmx.value("selectionSetData", "element", "")?;
    dmx.close()?;
    dmx.empty_items("m_ReferencedMeshSnapshots")?;
    dmx.value("m_bIsCordoning", "bool", 0)?;
    dmx.value("m_bCordonsVisible", "bool", 0)?;
    dmx.empty_items("nodeInstanceData")?;
    dmx.close()
}

fn write_world(dmx: &mut Dmx<impl Write>, map_il: &MapIL) -> io::Result<()> {
    for block in &map_il.blocks {
        dmx.mesh(block, true)?;
        if block.block_type == BlockType::Sky {
            dmx.mesh_of(block, &CLIP_MATERIAL, false)?;
        }
    }
    for block in &map_il.jump_blocks {
        dmx.mesh(block, false)?;
    }
    // The material is what makes a mesh climbable
    for ladder in &map_il.ladders {
        dmx.mesh(&ladder.block, false)?;
        dmx.mesh(&ladder.climbable(), false)?;
    }
    for (i, spawn) in map_il.spawns.iter().enumerate() {
        let class = if i % 2 == 0 { "info_player_terrorist" } else { "info_player_counterterrorist" };
        write_spawn(dmx, spawn, class)?;
    }
    for trigger in &map_il.teleport_trigger {
        write_teleport_trigger(dmx, trigger)?;
    }
    for destination in &map_il.teleport_destination {
        write_teleport_destination(dmx, destination, 90)?;
    }
    for chain in &map_il.bhop_chains {
        write_bhop_chain(dmx, chain)?;
    }
    if let Some(zone) = &map_il.start_zone {
        write_timer_zone(dmx, zone, "timer_startzone", BlockType::StartPad)?;
    }
    if let Some(zone) = &map_il.end_zone {
        write_timer_zone(dmx, zone, "timer_endzone", BlockType::EndPad)?;
    }
    if let (Some(start), Some(stop)) = (map_il.timer_start, map_il.timer_end) {
        write_timer(dmx, start, stop)?;
    }
    write_texts(dmx, map_il)?;
    write_lights(dmx, map_il)
}

// Blocks that read on from each other become one line of text
fn write_texts(dmx: &mut Dmx<impl Write>, map_il: &MapIL) -> io::Result<()> {
    let mut blocks = map_il.text_blocks.iter().peekable();
    while let Some(first) = blocks.next() {
        let mut message = first.character.to_string();
        let only_face = first.directions.iter().next().filter(|_| first.directions.len() == 1);
        if let Some((right, _)) = only_face.and_then(|face| reading_direction(*face)) {
            let mut last = first;
            while let Some(next) = blocks.next_if(|next| {
                let step = last.size.w;
                next.directions == last.directions
                    && next.origin == last.origin + Point { x: right.x * step, y: right.y * step, z: 0 }
            }) {
                message.push(next.character);
                last = next;
            }
        }
        write_text_background(dmx, first, &message)?;
        for face in [Direction::North, Direction::East, Direction::South, Direction::West] {
            if first.directions.contains(&face) {
                write_text(dmx, first, face, &message)?;
            }
        }
    }
    Ok(())
}

fn rooms(map_il: &MapIL) -> BTreeMap<&str, Room> {
    let mut rooms: BTreeMap<&str, Room> = BTreeMap::new();
    for block in &map_il.blocks {
        let min = block.origin;
        let max = min + block.size;
        let room = rooms.entry(&block.group_id).or_insert(Room { min, max });
        room.min = Point { x: room.min.x.min(min.x), y: room.min.y.min(min.y), z: room.min.z.min(min.z) };
        room.max = Point { x: room.max.x.max(max.x), y: room.max.y.max(max.y), z: room.max.z.max(max.z) };
    }
    rooms
}

fn write_lights(dmx: &mut Dmx<impl Write>, map_il: &MapIL) -> io::Result<()> {
    let above = [map_il.env_light.x as f64, map_il.env_light.y as f64, map_il.env_light.z as f64];
    dmx.entity("env_sky", above, "0 0 0", &[
        ("targetname", "sky".into()),
        ("skyname", SKY.into()),
        ("tint_color", "255 255 255".into()),
        ("brightnessscale", "1.0".into()),
    ], None)?;
    // Rooms are stacked, so sunlight would only reach the top ones. Each room gets its own light under the sky.
    for sky in map_il.blocks.iter().filter(|b| matches!(b.block_type, BlockType::Sky)) {
        let middle = center(sky.origin, sky.size);
        dmx.entity("light_rect", [middle[0], middle[1], sky.origin.z as f64 - 1.0], "90 0 0", &[
            ("enabled", "1".into()),
            ("directlight", "1".into()),
            ("bouncelight", "1".into()),
            ("bouncescale", "1.0".into()),
            ("colormode", "0".into()),
            ("color", "255 255 255".into()),
            ("brightness_units", "2".into()),
            ("brightness_nits", CEILING_NITS.into()),
            ("range", "2048.0".into()),
            ("skirt", "0.1".into()),
            ("shape", "0".into()),
            ("size_params", format!("{} {} 0.15", sky.size.h, sky.size.w)),
            ("castshadows", "1".into()),
            ("baked_light_indexing", "0".into()),
        ], None)?;
    }
    for room in rooms(map_il).values() {
        let size = Dimension { w: room.max.x - room.min.x, h: room.max.y - room.min.y, d: room.max.z - room.min.z };
        let half = [size.w as f64 / 2.0, size.h as f64 / 2.0, size.d as f64 / 2.0];
        dmx.entity("env_light_probe_volume", center(room.min, size), "0 0 0", &[
            ("StartDisabled", "0".into()),
            ("moveable", "0".into()),
            ("box_mins", vector(half.map(|n| -n))),
            ("box_maxs", vector(half)),
            ("voxel_size", "48.0".into()),
            ("flood_fill", "1".into()),
            ("voxelize", "1".into()),
            ("storage", "-1".into()),
            ("indoor_outdoor_level", "0".into()),
        ], None)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_is_as_wide_as_its_characters() {
        assert_eq!(text_width("", 16), 0);
        assert_eq!(text_width("228", 16), 23);
        assert_eq!(text_width("i", 16), 4);
        // Not in the font's list, so it gets the most room
        assert_eq!(text_width("é", 16), text_width("W", 16));
    }

    #[test]
    fn a_bhop_block_opens_its_teleporter_for_a_moment() {
        let block = |x| Block {
            block_type: BlockType::Bhop, origin: Point { x, y: 0, z: 100 }, size: Dimension { w: 64, h: 48, d: 24 }, group_id: "0".to_string(),
        };
        let start = TeleportDestination { name: "chain".to_string(), origin: Point { x: -128, y: 0, z: 140 } };
        let map_il = MapIL { bhop_chains: vec![BhopChain { blocks: vec![block(0), block(128)], start, yaw: 45 }], ..MapIL::default() };
        let mut map = vec![];
        write_vmap(&mut map, &map_il).unwrap();
        let map = String::from_utf8(map).unwrap();
        let entities: Vec<&str> = map.split("\"CMapEntity\"").collect();
        let of = |class: &str| -> Vec<&str> {
            entities.iter().filter(|entity| entity.contains(&format!("\"classname\" \"string\" \"{class}\""))).copied().collect()
        };

        let (triggers, teleporters, destinations) = (of("trigger_multiple"), of("trigger_teleport"), of("info_teleport_destination"));
        assert_eq!((triggers.len(), teleporters.len(), destinations.len()), (2, 2, 1));
        for (i, x) in [(0, 32), (1, 160)] {
            let connections: Vec<&str> = triggers[i].split("\"DmeConnectionData\"").skip(1).collect();
            assert_eq!(connections.len(), 2);
            for (connection, (input, delay)) in connections.iter().zip([("Enable", "0.35"), ("Disable", "1.25")]) {
                assert!(connection.contains("\"outputName\" \"string\" \"OnStartTouch\""));
                assert!(connection.contains(&format!("\"targetName\" \"string\" \"chain_block{i}\"\n\"inputName\" \"string\" \"{input}\"")));
                assert!(connection.contains(&format!("\"delay\" \"float\" \"{delay}\"\n\"timesToFire\" \"int\" \"-1\"")));
            }
            for entity in [triggers[i], teleporters[i]] {
                assert!(entity.contains(&format!("\"origin\" \"vector3\" \"{x} 24 128\"")), "it's not on top of the block");
            }
            assert!(triggers[i].contains("\"StartDisabled\" \"string\" \"0\"") && !triggers[i].contains("\"targetname\""));
            for property in [format!("\"targetname\" \"string\" \"chain_block{i}\""), "\"target\" \"string\" \"chain\"".to_string(), "\"StartDisabled\" \"string\" \"1\"".to_string()] {
                assert!(teleporters[i].contains(&property), "{property}");
            }
        }
        assert!(destinations[0].contains("\"angles\" \"qangle\" \"0 45 0\""));
        // The blocks themselves
        assert_eq!(map.matches(&format!("\"tintColor\" \"color\" \"{BHOP_TINT}\"")).count(), 2);
    }
}
