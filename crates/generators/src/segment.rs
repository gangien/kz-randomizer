use std::ops::Add;
use std::ops::Sub;
use kz_map_il::geometry::{Dimension, Point, WALL_THICKNESS};

pub const SEGMENT_UNIT: i32 = 512;

// From the floor of one level to the floor of the next
const LEVEL_HEIGHT: i32 = 224;
const LEVELS: i32 = 2;


#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SegmentIndex {
    Jump = 0,
    LongJump = 256,
    Strafe = 257,
    End = 258,
    Start = 259,
    Ladder = 260,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Segment {
    pub index: usize,
    pub origin: Point,
    pub size: Dimension,
    pub player_start: Point,
    pub player_end: Point,
    pub segment_point: SegmentPoint,
    pub segment_dimension: SegmentDimension,
}

// The teleport destination at the start of a room
pub fn start_name(segment_index: usize) -> String {
    format!("seg{segment_index}_start")
}

// The first level starts where its room does
pub fn level_start_name(segment_index: usize, level: i32) -> String {
    if level == 0 { start_name(segment_index) } else { format!("seg{segment_index}_l{}_start", level + 1) }
}

impl Segment {
    // One of the two levels in a room that's one segment high, as if it were a room of its own.
    // The floor of the second level is the ceiling of the first.
    pub fn level(&self, level: i32) -> Segment {
        let up = Point { x: 0, y: 0, z: level * LEVEL_HEIGHT };
        let height = if level == LEVELS - 1 { self.size.d - up.z } else { LEVEL_HEIGHT + WALL_THICKNESS };
        let origin = self.origin + up;
        Segment {
            origin,
            size: Dimension { d: height, ..self.size },
            player_start: self.player_start + up,
            player_end: Point { z: origin.z + height - WALL_THICKNESS * 2, ..self.player_end },
            ..*self
        }
    }

    // The opposite of `IntraSegmentPoint::convert`
    pub fn point_inside(&self, point: Point) -> IntraSegmentPoint {
        IntraSegmentPoint {
            x: point.x - self.origin.x - WALL_THICKNESS,
            y: point.y - self.origin.y - WALL_THICKNESS,
            z: point.z - self.origin.z - WALL_THICKNESS,
        }
    }

    pub fn get_end_point(&self) -> Point {
        self.get_end_intra_segment_point().convert(*self)
    }

    pub fn get_end_intra_segment_point(&self) -> IntraSegmentPoint {
        let dim = self.segment_dimension;
        IntraSegmentPoint {
            x: dim.w * SEGMENT_UNIT - WALL_THICKNESS * 2,
            y: dim.h * SEGMENT_UNIT - WALL_THICKNESS * 2,
            z: dim.d * SEGMENT_UNIT - WALL_THICKNESS * 2,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct SegmentPoint {
    pub x: i32,
    pub y: i32,
    pub z: i32,
}

impl Add for SegmentPoint {
    type Output = SegmentPoint;
    fn add(self, other: Self) -> SegmentPoint {
        SegmentPoint{ x: self.x + other.x, y: self.y + other.y, z: self.z + other.z }
    }
}

impl SegmentPoint {
    pub fn add(&self, SegmentPoint { x, y, z }: SegmentPoint) -> SegmentPoint {
        SegmentPoint{
            x: self.x + x,
            y: self.y + y,
            z: self.z + z,
        }
    }
}
impl From<SegmentPoint> for Point {
    fn from(sp: SegmentPoint) -> Point {
        Point{x: sp.x * SEGMENT_UNIT,y: sp.y * SEGMENT_UNIT,z: sp.z * SEGMENT_UNIT }
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SegmentDimension {
    pub w: i32,
    pub h: i32,
    pub d: i32,
}

impl From<SegmentDimension> for Dimension {
    fn from(c: SegmentDimension) -> Dimension {
        Dimension { w: c.w * SEGMENT_UNIT, h: c.h * SEGMENT_UNIT, d: c.d * SEGMENT_UNIT }
    }
}

pub struct IntraSegmentPoint {
    pub x: i32,
    pub y: i32,
    pub z: i32,
}

impl Add for IntraSegmentPoint {        // Point + Point
    type Output = IntraSegmentPoint;
    fn add(self, other: IntraSegmentPoint) -> IntraSegmentPoint {
        IntraSegmentPoint { x: self.x + other.x, y: self.y + other.y, z: self.z + other.z }
    }
}

impl Sub for IntraSegmentPoint {        // Point + Point
    type Output = IntraSegmentPoint;
    fn sub(self, other: IntraSegmentPoint) -> IntraSegmentPoint {
        IntraSegmentPoint { x: self.x - other.x, y: self.y - other.y, z: self.z - other.z }
    }
}
impl IntraSegmentPoint {
    pub fn convert(self, segment: Segment) -> Point {
        Point{
            x: self.x + segment.origin.x + WALL_THICKNESS,
            y: self.y + segment.origin.y + WALL_THICKNESS,
            z: self.z + segment.origin.z + WALL_THICKNESS,
        }
    }

}

impl Add<SegmentDimension> for Point {
    type Output = Point;
    fn add(self, other: SegmentDimension) -> Point {
        let dim: Dimension = other.into();
        self + dim
    }
}

impl Sub<SegmentDimension> for Point {
    type Output = Point;
    fn sub(self, other: SegmentDimension) -> Point {
        let dim: Dimension = other.into();
        self - dim
    }
}

impl Add<SegmentPoint> for Point {
    type Output = Point;
    fn add(self, other: SegmentPoint) -> Point {
        let p: Point = other.into();
        self + p
    }
}

impl Sub<SegmentPoint> for Point {
    type Output = Point;
    fn sub(self, other: SegmentPoint) -> Point {
        let p: Point = other.into();
        self - p
    }
}
