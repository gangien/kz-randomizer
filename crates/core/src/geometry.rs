use std::ops::Add;
use std::ops::Sub;
use crate::map_il_generator::{Segment, SegmentDimension, SegmentPoint, WALL_THICKNESS};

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


struct IntraSegmentPoint {
    pub x: i32,
    pub y: i32,
    pub z: i32,
    pub segment_index: usize,
}

impl Add for IntraSegmentPoint {        // Point + Point
    type Output = IntraSegmentPoint;
    fn add(self, other: IntraSegmentPoint) -> IntraSegmentPoint {
        assert_eq!(self.segment_index, other.segment_index);
        IntraSegmentPoint { x: self.x + other.x, y: self.y + other.y, z: self.z + other.z, segment_index: self.segment_index }
    }
}

impl Sub for IntraSegmentPoint {        // Point + Point
    type Output = IntraSegmentPoint;
    fn sub(self, other: IntraSegmentPoint) -> IntraSegmentPoint {
        assert_eq!(self.segment_index, other.segment_index);
        IntraSegmentPoint { x: self.x - other.x, y: self.y - other.y, z: self.z - other.z, segment_index: self.segment_index }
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