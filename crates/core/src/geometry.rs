use std::ops::Add;
use std::ops::Sub;
use crate::map_il_generator::{Segment};

pub const SEGMENT_UNIT: i32 = 512;
pub const WALL_THICKNESS: i32 = 32;
pub const TEXT_BLOCK_SIDE: i32 = 16;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Point {
    pub(crate) x: i32,
    pub(crate) y: i32,
    pub(crate) z: i32,
}

impl Add<Dimension> for Point {
    type Output = Point;
    fn add(self, other: Dimension) -> Point {
        Point { x: self.x + other.w, y: self.y + other.h, z: self.z + other.d }
    }
}

impl Sub<Dimension> for Point {
    type Output = Point;
    fn sub(self, other: Dimension) -> Point {
        Point { x: self.x - other.w, y: self.y - other.h, z: self.z - other.d }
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

impl Add for Point {        // Point + Point
    type Output = Point;
    fn add(self, other: Point) -> Point {
        Point { x: self.x + other.x, y: self.y + other.y, z: self.z + other.z }
    }
}

impl Sub for Point {        // Point + Point
    type Output = Point;
    fn sub(self, other: Point) -> Point {
        Point { x: self.x - other.x, y: self.y - other.y, z: self.z - other.z }
    }
}


#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Dimension {
    pub(crate) w: i32,
    pub(crate) h: i32,
    pub(crate) d: i32,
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
    pub(crate) w: i32,
    pub(crate) h: i32,
    pub(crate) d: i32,
}

impl From<SegmentDimension> for Dimension {
    fn from(c: SegmentDimension) -> Dimension {
        Dimension { w: c.w * SEGMENT_UNIT, h: c.h * SEGMENT_UNIT, d: c.d * SEGMENT_UNIT }
    }
}

struct IntraSegmentPoint {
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
    fn convert(self, segment: Segment) -> Point {
        Point{
            x: self.x + segment.origin.x + WALL_THICKNESS,
            y: self.z + segment.origin.y + WALL_THICKNESS,
            z: self.z + segment.origin.z + WALL_THICKNESS,
        }
    }

}