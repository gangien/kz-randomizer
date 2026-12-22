use std::ops::Add;
use std::ops::Sub;

pub const WALL_THICKNESS: i32 = 32;
pub const TEXT_BLOCK_SIDE: i32 = 16;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Point {
    pub x: i32,
    pub y: i32,
    pub z: i32,
}

impl Point {
    pub fn snap_to_grid(self, grid: i32) -> Point {
        let snap = |v: i32| (v + grid / 2).div_euclid(grid) * grid;
        Point { x: snap(self.x), y: snap(self.y), z: snap(self.z) }
    }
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
    pub w: i32,
    pub h: i32,
    pub d: i32,
}
