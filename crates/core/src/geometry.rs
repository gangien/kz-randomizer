use std::ops::Add;
use std::ops::Sub;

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
