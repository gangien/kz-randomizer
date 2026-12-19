#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Point {
    pub(crate) x: i32,
    pub(crate) y: i32,
    pub(crate) z: i32,
}

impl Point {
    pub(crate) fn add(&self, Point { x, y, z }: Point) -> Point {
        Point{
            x: self.x + x,
            y: self.y + y,
            z: self.z + z,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Dimension {
    pub(crate) w: i32,
    pub(crate) h: i32,
    pub(crate) d: i32,
}
